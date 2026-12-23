//! The pure-Rust Hayro backend: `hayro-syntax` parses the file, `hayro`
//! rasterizes pages, and a small text device built on `hayro-interpret`
//! extracts text with glyph boxes. Document-level data (outline, links,
//! attachments, signatures) is read directly from the PDF object graph.

mod analysis;
mod cache;
mod objects;
mod render;
mod system_fonts;
mod text;

use self::cache::BoundedCache;
use super::backend::{OpenError, PdfDocumentBackend, PdfEngine, RenderedPage};
use super::search::{SearchQuery, SearchScope};
use super::{
    AttachmentInfo, ContentBounds, OutlineEntry, PdfLinkArea, PdfRenderRequest, SearchHit,
    SignatureInfo,
};
use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::object::ObjectIdentifier;
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::vello_cpu::{RenderContext, RenderSettings as RasterSettings, Resources};
use hayro::RenderCache;
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

pub(super) struct HayroEngine;

impl HayroEngine {
    pub(super) fn new() -> Self {
        Self
    }
}

impl PdfEngine for HayroEngine {
    fn name(&self) -> &'static str {
        "Hayro"
    }

    fn with_document(
        &self,
        path: &Path,
        password: Option<&str>,
        session: &mut dyn FnMut(&dyn PdfDocumentBackend),
    ) -> Result<(), OpenError> {
        let bytes = std::fs::read(path)
            .map_err(|error| OpenError::Failed(format!("Could not read PDF: {error}")))?;
        let password = password.unwrap_or("");
        let pdf = catch_unwind(|| Pdf::new_with_password(Arc::new(bytes), password))
            .map_err(|_| {
                OpenError::Failed(
                    "Could not open PDF: the Hayro parser failed on this file".to_owned(),
                )
            })?
            .map_err(open_error)?;
        // Every engine object below borrows `pdf`, which lives on this stack
        // frame for the whole session.
        let document = HayroDocument::new(&pdf).with_password(password);
        session(&document);
        Ok(())
    }
}

/// A password asks the reader for one; every other failure is a message.
fn open_error(error: LoadPdfError) -> OpenError {
    match error {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => OpenError::NeedsPassword,
        other => OpenError::Failed(describe_load_error(other)),
    }
}

fn describe_load_error(error: LoadPdfError) -> String {
    match error {
        LoadPdfError::Decryption(error) => {
            format!("Could not open PDF: it uses unsupported or invalid encryption ({error:?})")
        }
        LoadPdfError::Invalid => "Could not open PDF: the file is damaged or not a PDF".to_owned(),
    }
}

/// Environment variable that overrides the number of rasterizer worker threads
/// (0 renders on the worker thread alone). For benchmarking and tuning.
pub(super) const RENDER_THREADS_ENV_VAR: &str = "DDPDF_RENDER_THREADS";
/// Measured on a text-heavy 260-page book (8-core x64): 3 workers cut render
/// time by a third; more workers gave no further gain.
const MAX_RENDER_THREADS: usize = 3;

/// Rasterizer worker threads besides the PDF worker thread itself.
fn render_thread_count() -> u16 {
    let requested = std::env::var(RENDER_THREADS_ENV_VAR)
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok());
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    requested
        .unwrap_or_else(|| cores.saturating_sub(1).min(MAX_RENDER_THREADS))
        .min(usize::from(u16::MAX)) as u16
}

fn new_render_context() -> RenderContext {
    RenderContext::new_with(
        1,
        1,
        RasterSettings {
            num_threads: render_thread_count(),
            ..Default::default()
        },
    )
}

/// Total glyphs kept in the per-document text cache used for selection and
/// copying (a few tens of MiB at most). Pages are evicted oldest-first.
const TEXT_CACHE_GLYPH_BUDGET: usize = 250_000;
/// Characters kept in the compact search cache (12 bytes each, so about
/// 24 MiB at the limit). A full search of a long book is dominated by
/// interpreting every page; once its text is cached, further searches are
/// nearly instant.
const SEARCH_CACHE_CHAR_BUDGET: usize = 2_000_000;
/// Pages interpreted together by the parallel search prefill; bounds the
/// transient memory a worker round can hold.
const SEARCH_PREFILL_ROUND: usize = 256;
/// Fewer uncached pages than this are not worth starting threads for.
const SEARCH_PARALLEL_MIN_PAGES: usize = 24;
/// Stack of the helper threads that read pages for search (see `WORKER_STACK_BYTES`).
const SEARCH_THREAD_STACK_BYTES: usize = 32 << 20;

pub(super) struct HayroDocument<'p> {
    pdf: &'p Pdf,
    /// The password the file was opened with, for the helper threads that
    /// read it again. Empty for a file that needs none.
    password: String,
    render_cache: RenderCache<'p>,
    text_cache: InterpreterCache<'p>,
    settings: InterpreterSettings,
    // Reused between renders so consecutive tiles do not reallocate the
    // rasterizer's working buffers.
    context: RefCell<RenderContext>,
    resources: RefCell<Resources>,
    page_ids: OnceCell<HashMap<ObjectIdentifier, usize>>,
    text_pages: RefCell<BoundedCache<Vec<text::PageGlyph>>>,
    search_pages: RefCell<BoundedCache<text::SearchText>>,
    named_dests: OnceCell<HashMap<Vec<u8>, hayro::hayro_syntax::object::Object<'p>>>,
    link_pages: RefCell<HashMap<usize, Vec<PdfLinkArea>>>,
    /// Pages whose tiles were slow to render; see `render::SLOW_TILE`.
    heavy_pages: RefCell<HashSet<usize>>,
    page_raster: RefCell<Option<render::CachedRaster>>,
    /// The colour photographs of each page seen in a colour mode (a few boxes
    /// a page).
    photo_pages: RefCell<HashMap<usize, Rc<Vec<[f32; 4]>>>>,
}

impl<'p> HayroDocument<'p> {
    fn with_password(mut self, password: &str) -> Self {
        self.password = password.to_owned();
        self
    }

    fn new(pdf: &'p Pdf) -> Self {
        Self {
            pdf,
            password: String::new(),
            render_cache: RenderCache::new(),
            text_cache: InterpreterCache::new(),
            settings: InterpreterSettings {
                font_resolver: system_fonts::resolver(),
                ..Default::default()
            },
            context: RefCell::new(new_render_context()),
            resources: RefCell::new(Resources::default()),
            page_ids: OnceCell::new(),
            text_pages: RefCell::new(BoundedCache::new(TEXT_CACHE_GLYPH_BUDGET)),
            search_pages: RefCell::new(BoundedCache::new(SEARCH_CACHE_CHAR_BUDGET)),
            named_dests: OnceCell::new(),
            link_pages: RefCell::new(HashMap::new()),
            heavy_pages: RefCell::new(HashSet::new()),
            page_raster: RefCell::new(None),
            photo_pages: RefCell::new(HashMap::new()),
        }
    }

    /// The boxes of a page's colour photographs, found once.
    fn cached_photo_boxes(&self, page_index: usize, page: &Page<'p>) -> Rc<Vec<[f32; 4]>> {
        if let Some(boxes) = self.photo_pages.borrow().get(&page_index) {
            return Rc::clone(boxes);
        }
        let boxes = Rc::new(self.page_photo_boxes(page));
        self.photo_pages
            .borrow_mut()
            .insert(page_index, Rc::clone(&boxes));
        boxes
    }

    fn page(&self, page_index: usize) -> Option<&'p Page<'p>> {
        self.pdf.pages().get(page_index)
    }

    /// Displayed page size in points, after the page's own /Rotate.
    fn page_size(page: &Page<'_>) -> [f32; 2] {
        let (width, height) = page.render_dimensions();
        [width.max(1.0), height.max(1.0)]
    }

    /// Glyphs of a page, interpreted at most once while they stay in the cache.
    fn cached_page_glyphs(
        &self,
        page_index: usize,
        page: &Page<'p>,
    ) -> Option<Rc<Vec<text::PageGlyph>>> {
        if let Some(glyphs) = self.text_pages.borrow().get(page_index) {
            return Some(glyphs);
        }
        let glyphs = Rc::new(self.page_glyphs(page)?);
        self.text_pages
            .borrow_mut()
            .insert(page_index, Rc::clone(&glyphs), glyphs.len());
        Some(glyphs)
    }

    /// Compact searchable text of a page, interpreted at most once while it
    /// stays in the cache.
    fn cached_search_text(
        &self,
        page_index: usize,
        page: &Page<'p>,
    ) -> Option<Rc<text::SearchText>> {
        if let Some(text) = self.search_pages.borrow().get(page_index) {
            return Some(text);
        }
        let [width, height] = Self::page_size(page);
        let text = Rc::new(text::search_text(&self.page_glyphs(page)?, width, height));
        let cost = text.chars.len();
        self.search_pages
            .borrow_mut()
            .insert(page_index, Rc::clone(&text), cost);
        Some(text)
    }

    /// Fills the search cache for `pages` using several threads. Each worker
    /// opens its own parse of the same file bytes, so no engine object crosses
    /// threads. This is only an accelerator: pages it skips or fails on are
    /// interpreted later by `cached_search_text`, with identical results.
    fn prefill_search_cache(&self, pages: std::ops::Range<usize>) {
        let missing: Vec<usize> = pages
            .filter(|index| *index < self.page_count())
            .filter(|index| self.search_pages.borrow().get(*index).is_none())
            .collect();
        let workers = usize::from(render_thread_count()) + 1;
        if workers < 2 || missing.len() < SEARCH_PARALLEL_MIN_PAGES {
            return;
        }
        let data = self.pdf.data().clone();
        let password = self.password.as_str();
        let results: Vec<(usize, text::SearchText)> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..workers)
                .map(|worker| {
                    let data = data.clone();
                    let missing = &missing;
                    // A bigger stack than the default, for deeply nested pages.
                    std::thread::Builder::new()
                        .stack_size(SEARCH_THREAD_STACK_BYTES)
                        .spawn_scoped(scope, move || {
                            let Ok(pdf) = Pdf::new_with_password(data, password) else {
                                return Vec::new();
                            };
                            let document = HayroDocument::new(&pdf);
                            let mut done = Vec::new();
                            for &index in missing.iter().skip(worker).step_by(workers) {
                                let Some(page) = document.page(index) else {
                                    continue;
                                };
                                let [width, height] = Self::page_size(page);
                                if let Some(glyphs) = document.page_glyphs(page) {
                                    done.push((index, text::search_text(&glyphs, width, height)));
                                }
                            }
                            done
                        })
                        .ok()
                })
                .collect();
            handles
                .into_iter()
                .flatten()
                .flat_map(|handle| handle.join().unwrap_or_default())
                .collect()
        });
        let mut cache = self.search_pages.borrow_mut();
        for (index, text) in results {
            let cost = text.chars.len();
            cache.insert(index, Rc::new(text), cost);
        }
    }

    /// Maps page-object identifiers to page indices, for link and outline targets.
    fn page_ids(&self) -> &HashMap<ObjectIdentifier, usize> {
        self.page_ids.get_or_init(|| {
            self.pdf
                .pages()
                .iter()
                .enumerate()
                .filter_map(|(index, page)| page.raw().obj_id().map(|id| (id, index)))
                .collect()
        })
    }
}

impl PdfDocumentBackend for HayroDocument<'_> {
    fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    fn first_page_size(&self) -> [f32; 2] {
        self.page(0).map(Self::page_size).unwrap_or([612.0, 792.0])
    }

    fn page_size(&self, page_index: usize) -> Option<[f32; 2]> {
        self.page(page_index).map(Self::page_size)
    }

    fn page_labels(&self) -> Vec<String> {
        self.collect_page_labels(self.page_count())
    }

    fn outline(&self) -> Vec<OutlineEntry> {
        self.collect_outline()
    }

    fn metadata(&self) -> Vec<(String, String)> {
        self.collect_metadata()
    }

    fn attachments(&self) -> Vec<AttachmentInfo> {
        self.collect_attachments()
    }

    fn signatures(&self) -> Vec<SignatureInfo> {
        self.collect_signatures()
    }

    fn render(&self, request: PdfRenderRequest) -> Result<RenderedPage, String> {
        // Hayro is young; a panic on an unusual file must cost one page, not
        // the worker thread that serves every open document.
        match catch_unwind(AssertUnwindSafe(|| self.render_page(request))) {
            Ok(result) => result,
            Err(_) => {
                self.context.replace(new_render_context());
                self.resources.replace(Resources::default());
                Err(format!(
                    "Hayro could not render page {}",
                    request.page_index + 1
                ))
            }
        }
    }

    fn analyze_content(&self, page_index: usize) -> Option<ContentBounds> {
        // Like rendering, analysis must not take the worker down with it.
        catch_unwind(AssertUnwindSafe(|| self.analyze_page(page_index)))
            .ok()
            .flatten()
    }

    fn search(
        &self,
        query: &str,
        match_case: bool,
        whole_word: bool,
        scope: SearchScope,
    ) -> Vec<SearchHit> {
        let Some(query) = SearchQuery::new(query, match_case, whole_word, scope) else {
            return Vec::new();
        };
        let mut hits = Vec::new();
        for page_index in 0..self.page_count() {
            if page_index % SEARCH_PREFILL_ROUND == 0 {
                // Interpret the next round of pages on several threads at once;
                // the loop below then finds their text already cached.
                self.prefill_search_cache(page_index..page_index + SEARCH_PREFILL_ROUND);
            }
            let Some(page) = self.page(page_index) else {
                continue;
            };
            let Some(text) = self.cached_search_text(page_index, page) else {
                continue;
            };
            let glyph_bounds = |offset: usize| text.bounds(offset);
            if query.search_page(page_index, &text.chars, glyph_bounds, &mut hits) {
                break;
            }
        }
        hits
    }

    fn page_text(&self, page_index: usize, normalized_rect: Option<[f32; 4]>) -> Option<String> {
        let page = self.page(page_index)?;
        let glyphs = self.cached_page_glyphs(page_index, page)?;
        let [width, height] = Self::page_size(page);
        Some(text::page_text(&glyphs, normalized_rect, width, height))
    }

    fn text_unit_bounds(
        &self,
        page_index: usize,
        normalized_point: [f32; 2],
        whole_line: bool,
    ) -> Option<[f32; 4]> {
        let page = self.page(page_index)?;
        let glyphs = self.cached_page_glyphs(page_index, page)?;
        let [width, height] = Self::page_size(page);
        let point = [normalized_point[0] * width, normalized_point[1] * height];
        text::unit_bounds(&glyphs, point, whole_line, width, height)
    }

    fn extract_page(&self, page_index: usize) -> Option<crate::math::ExtractedPage> {
        let page = self.page(page_index)?;
        let [width, height] = Self::page_size(page);
        let (glyphs, fonts) = self.page_rich_glyphs(page)?;
        Some(crate::math::build_page(
            page_index as u32,
            width,
            height,
            glyphs,
            fonts,
        ))
    }

    fn save_attachment(&self, index: u16, destination: &Path) -> Result<String, String> {
        self.write_attachment(usize::from(index), destination)
    }

    fn save_page_attachment(
        &self,
        page_index: usize,
        annotation: u16,
        destination: &Path,
    ) -> Result<String, String> {
        self.write_page_attachment(page_index, usize::from(annotation), destination)
    }
}

#[cfg(test)]
pub(super) mod tests;
