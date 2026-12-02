//! The pure-Rust Hayro backend: `hayro-syntax` parses the file, `hayro`
//! rasterizes pages, and a small text device built on `hayro-interpret`
//! extracts text with glyph boxes. Document-level data (outline, links,
//! attachments, signatures) is read directly from the PDF object graph.

mod objects;
mod render;
mod text;

use super::backend::{BackendKind, PdfDocumentBackend, PdfEngine, RenderError, RenderedPage};
use super::search::SearchQuery;
use super::{AttachmentInfo, OutlineEntry, PdfRenderRequest, SearchHit, SignatureInfo};
use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::object::ObjectIdentifier;
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::{RenderContext, Resources};
use hayro::RenderCache;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;

pub(super) struct HayroEngine;

impl HayroEngine {
    pub(super) fn new() -> Self {
        Self
    }
}

impl PdfEngine for HayroEngine {
    fn kind(&self) -> BackendKind {
        BackendKind::Hayro
    }

    fn with_document(
        &self,
        path: &Path,
        session: &mut dyn FnMut(&dyn PdfDocumentBackend),
    ) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|error| format!("Could not read PDF: {error}"))?;
        let pdf = catch_unwind(|| Pdf::new(Arc::new(bytes)))
            .map_err(|_| "Could not open PDF: the Hayro parser failed on this file".to_owned())?
            .map_err(describe_load_error)?;
        // Every engine object below borrows `pdf`, which lives on this stack
        // frame for the whole session.
        let document = HayroDocument::new(&pdf);
        session(&document);
        Ok(())
    }
}

fn describe_load_error(error: LoadPdfError) -> String {
    match error {
        LoadPdfError::Decryption(error) => format!(
            "Could not open PDF: it is password-protected or uses unsupported encryption ({error:?})"
        ),
        LoadPdfError::Invalid => "Could not open PDF: the file is damaged or not a PDF".to_owned(),
    }
}

pub(super) struct HayroDocument<'p> {
    pdf: &'p Pdf,
    render_cache: RenderCache<'p>,
    text_cache: InterpreterCache<'p>,
    settings: InterpreterSettings,
    // Reused between renders so consecutive tiles do not reallocate the
    // rasterizer's working buffers.
    context: RefCell<RenderContext>,
    resources: RefCell<Resources>,
    page_ids: OnceCell<HashMap<ObjectIdentifier, usize>>,
}

impl<'p> HayroDocument<'p> {
    fn new(pdf: &'p Pdf) -> Self {
        Self {
            pdf,
            render_cache: RenderCache::new(),
            text_cache: InterpreterCache::new(),
            settings: InterpreterSettings::default(),
            context: RefCell::new(RenderContext::new(1, 1)),
            resources: RefCell::new(Resources::default()),
            page_ids: OnceCell::new(),
        }
    }

    fn page(&self, page_index: usize) -> Option<&'p Page<'p>> {
        self.pdf.pages().get(page_index)
    }

    /// Displayed page size in points, after the page's own /Rotate.
    fn page_size(page: &Page<'_>) -> [f32; 2] {
        let (width, height) = page.render_dimensions();
        [width.max(1.0), height.max(1.0)]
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

    fn render(&self, request: PdfRenderRequest) -> Result<RenderedPage, RenderError> {
        // Hayro is young; a panic on an unusual file must cost one page, not
        // the worker thread that serves every open document.
        match catch_unwind(AssertUnwindSafe(|| self.render_page(request))) {
            Ok(result) => result,
            Err(_) => {
                self.context.replace(RenderContext::new(1, 1));
                self.resources.replace(Resources::default());
                Err(RenderError::Failed(format!(
                    "Hayro could not render page {}",
                    request.page_index + 1
                )))
            }
        }
    }

    fn search(&self, query: &str, match_case: bool, whole_word: bool) -> Vec<SearchHit> {
        let Some(query) = SearchQuery::new(query, match_case, whole_word) else {
            return Vec::new();
        };
        let mut hits = Vec::new();
        for page_index in 0..self.page_count() {
            let Some(page) = self.page(page_index) else {
                continue;
            };
            let Some(glyphs) = self.page_glyphs(page) else {
                continue;
            };
            let [width, height] = Self::page_size(page);
            let (chars, bounds): (Vec<char>, Vec<Option<[f32; 4]>>) =
                text::layout(&glyphs).into_iter().unzip();
            let glyph_bounds = |offset: usize| {
                bounds
                    .get(offset)
                    .copied()
                    .flatten()
                    .map(|[x0, y0, x1, y1]| {
                        [
                            (x0 / width).clamp(0.0, 1.0),
                            (y0 / height).clamp(0.0, 1.0),
                            (x1 / width).clamp(0.0, 1.0),
                            (y1 / height).clamp(0.0, 1.0),
                        ]
                    })
            };
            if query.search_page(page_index, &chars, glyph_bounds, &mut hits) {
                break;
            }
        }
        hits
    }

    fn page_text(&self, page_index: usize, normalized_rect: Option<[f32; 4]>) -> Option<String> {
        let page = self.page(page_index)?;
        let glyphs = self.page_glyphs(page)?;
        let [width, height] = Self::page_size(page);
        Some(text::page_text(&glyphs, normalized_rect, width, height))
    }

    fn save_attachment(&self, index: u16, destination: &Path) -> Result<String, String> {
        self.write_attachment(usize::from(index), destination)
    }
}

#[cfg(test)]
mod tests;
