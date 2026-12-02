//! The PDFium backend. Kept as the default engine and as the comparison
//! baseline until the Hayro backend passes the migration gates in
//! `docs/hayro-migration.md`.

mod document;
mod render;

use super::backend::{
    normalized_rect_to_absolute, BackendKind, PdfDocumentBackend, PdfEngine, RenderError,
    RenderedPage,
};
use super::raster::{flip_rgba_horizontally, rgba_into_color_image};
use super::search::SearchQuery;
use super::{
    AttachmentInfo, OutlineEntry, PdfLinkArea, PdfLinkTarget, PdfRenderRequest, PdfTileSpec,
    SearchHit, SignatureInfo,
};
use crate::color::transform_rgba;
use pdfium_render::prelude::*;
use std::path::Path;

pub(super) struct PdfiumEngine {
    pdfium: Pdfium,
}

impl PdfiumEngine {
    pub(super) fn load() -> Result<Self, String> {
        Ok(Self {
            pdfium: Pdfium::new(bind_pdfium()?),
        })
    }
}

impl PdfEngine for PdfiumEngine {
    fn kind(&self) -> BackendKind {
        BackendKind::Pdfium
    }

    fn with_document(
        &self,
        path: &Path,
        session: &mut dyn FnMut(&dyn PdfDocumentBackend),
    ) -> Result<(), String> {
        let document = self
            .pdfium
            .load_pdf_from_file(path, None)
            .map_err(|error| format!("Could not open PDF: {error:?}"))?;
        session(&PdfiumDocument { document });
        Ok(())
    }
}

struct PdfiumDocument<'a> {
    document: PdfDocument<'a>,
}

impl PdfiumDocument<'_> {
    fn page(&self, page_index: usize) -> Option<PdfPage<'_>> {
        let page_number = u16::try_from(page_index).ok()?;
        self.document.pages().get(page_number).ok()
    }
}

impl PdfDocumentBackend for PdfiumDocument<'_> {
    fn page_count(&self) -> usize {
        usize::from(self.document.pages().len())
    }

    fn first_page_size(&self) -> [f32; 2] {
        document::first_page_size(&self.document)
    }

    fn outline(&self) -> Vec<OutlineEntry> {
        document::collect_outline(&self.document)
    }

    fn metadata(&self) -> Vec<(String, String)> {
        document::collect_metadata(&self.document)
    }

    fn attachments(&self) -> Vec<AttachmentInfo> {
        document::collect_attachments(&self.document)
    }

    fn signatures(&self) -> Vec<SignatureInfo> {
        document::collect_signatures(&self.document)
    }

    fn render(&self, request: PdfRenderRequest) -> Result<RenderedPage, RenderError> {
        render::render_page(&self.document, request)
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
            let Ok(page_text) = page.text() else {
                continue;
            };

            let page_width = page.width().value.max(1.0);
            let page_height = page.height().value.max(1.0);
            // Glyph boxes cost a PDFium call each, so collect only the text and each
            // character's PDFium index here; boxes are fetched for matches only.
            let chars = page_text.chars();
            let mut original_chars = Vec::new();
            let mut char_indices = Vec::new();
            for character in chars.iter() {
                let Some(value) = character.unicode_char() else {
                    continue;
                };
                original_chars.push(value);
                char_indices.push(character.index());
            }
            let glyph_bounds = |offset: usize| -> Option<[f32; 4]> {
                let character = chars.get(*char_indices.get(offset)?).ok()?;
                let rect = character
                    .tight_bounds()
                    .or_else(|_| character.loose_bounds())
                    .ok()?;
                Some([
                    (rect.left().value / page_width).clamp(0.0, 1.0),
                    (1.0 - rect.top().value / page_height).clamp(0.0, 1.0),
                    (rect.right().value / page_width).clamp(0.0, 1.0),
                    (1.0 - rect.bottom().value / page_height).clamp(0.0, 1.0),
                ])
            };
            if query.search_page(page_index, &original_chars, glyph_bounds, &mut hits) {
                break;
            }
        }
        hits
    }

    fn page_text(&self, page_index: usize, normalized_rect: Option<[f32; 4]>) -> Option<String> {
        let page = self.page(page_index)?;
        let page_text = page.text().ok()?;
        let Some(rect) = normalized_rect else {
            return Some(page_text.all());
        };
        let page_width = page.width().value.max(1.0);
        let page_height = page.height().value.max(1.0);
        let [left, top, right, bottom] = normalized_rect_to_absolute(rect, page_width, page_height);
        // PDFium rectangles use a bottom-left origin.
        Some(page_text.inside_rect(PdfRect::new_from_values(
            page_height - bottom,
            left,
            page_height - top,
            right,
        )))
    }

    fn save_attachment(&self, index: u16, destination: &Path) -> Result<String, String> {
        self.document
            .attachments()
            .get(index)
            .and_then(|attachment| {
                let name = attachment.name();
                attachment.save_to_file(destination).map(|()| name)
            })
            .map_err(|error| format!("{error:?}"))
    }
}

fn bind_pdfium() -> Result<Box<dyn PdfiumLibraryBindings>, String> {
    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            candidates.push(Pdfium::pdfium_platform_library_name_at_path(directory));
        }
    }
    candidates.push(Pdfium::pdfium_platform_library_name_at_path("."));

    let mut errors = Vec::new();
    for candidate in candidates {
        if !candidate.exists() {
            continue;
        }
        match Pdfium::bind_to_library(&candidate) {
            Ok(bindings) => return Ok(bindings),
            Err(error) => errors.push(format!("{}: {error:?}", candidate.display())),
        }
    }

    match Pdfium::bind_to_system_library() {
        Ok(bindings) => Ok(bindings),
        Err(error) => {
            errors.push(format!("system lookup: {error:?}"));
            Err(format!(
                "Could not load PDFium. Put the matching 64-bit pdfium.dll beside DDpdf.exe. Tried: {}",
                errors.join("; ")
            ))
        }
    }
}
