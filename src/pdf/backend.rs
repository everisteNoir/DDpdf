//! The DDpdf-owned boundary between the worker and a PDF engine.
//!
//! The worker and the UI only see the types in this module and in `types.rs`;
//! every engine-specific object stays inside its backend module. A backend
//! opens a document and hands a borrowed view of it to a session callback, so
//! engines whose document types borrow from a parent object (PDFium's library
//! handle, Hayro's parsed file and caches) need no self-referential storage.

use super::{
    AttachmentInfo, OutlineEntry, PdfLinkArea, PdfRenderRequest, SearchHit, SignatureInfo,
};
use eframe::egui::ColorImage;
use std::path::Path;

/// Environment variable that selects the engine when several are compiled in.
pub const BACKEND_ENV_VAR: &str = "DDPDF_PDF_BACKEND";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    #[cfg(feature = "pdfium")]
    Pdfium,
    #[cfg(feature = "hayro")]
    Hayro,
}

impl BackendKind {
    /// Every engine compiled into this build, default first.
    pub fn available() -> &'static [BackendKind] {
        &[
            #[cfg(feature = "hayro")]
            BackendKind::Hayro,
            #[cfg(feature = "pdfium")]
            BackendKind::Pdfium,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            #[cfg(feature = "pdfium")]
            BackendKind::Pdfium => "pdfium",
            #[cfg(feature = "hayro")]
            BackendKind::Hayro => "hayro",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::available()
            .iter()
            .copied()
            .find(|kind| kind.name().eq_ignore_ascii_case(value.trim()))
    }

    /// The engine named by `DDPDF_PDF_BACKEND`, or the build's default.
    pub fn from_env() -> Self {
        std::env::var(BACKEND_ENV_VAR)
            .ok()
            .and_then(|value| Self::parse(&value))
            .unwrap_or(Self::available()[0])
    }
}

/// Raster output and clickable link areas produced by rendering one page or tile.
pub(super) struct RenderedPage {
    pub image: ColorImage,
    /// Page size in PDF points, as displayed (after the page's own /Rotate).
    pub page_size: [f32; 2],
    pub links: Vec<PdfLinkArea>,
}

pub(super) enum RenderError {
    /// The engine cannot render this page as tiles; the full-page preview stays.
    #[cfg_attr(not(feature = "pdfium"), allow(dead_code))]
    TileUnsupported,
    Failed(String),
}

impl From<String> for RenderError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

/// An open document. Only the worker thread that opened it uses it.
pub(super) trait PdfDocumentBackend {
    fn page_count(&self) -> usize;
    fn first_page_size(&self) -> [f32; 2];
    fn outline(&self) -> Vec<OutlineEntry>;
    fn metadata(&self) -> Vec<(String, String)>;
    fn attachments(&self) -> Vec<AttachmentInfo>;
    fn signatures(&self) -> Vec<SignatureInfo>;
    fn render(&self, request: PdfRenderRequest) -> Result<RenderedPage, RenderError>;
    fn search(&self, query: &str, match_case: bool, whole_word: bool) -> Vec<SearchHit>;
    /// Text of one page, or only of the part inside a normalized top-left rectangle.
    /// `None` when the page cannot be read.
    fn page_text(&self, page_index: usize, normalized_rect: Option<[f32; 4]>) -> Option<String>;
    /// Writes one embedded file and returns its name from the PDF.
    fn save_attachment(&self, index: u16, destination: &Path) -> Result<String, String>;
}

/// A loaded PDF engine. Created once on the worker thread.
pub(super) trait PdfEngine {
    fn kind(&self) -> BackendKind;
    /// Opens `path` and runs `session` with the document. The document is
    /// closed when `session` returns.
    fn with_document(
        &self,
        path: &Path,
        session: &mut dyn FnMut(&dyn PdfDocumentBackend),
    ) -> Result<(), String>;
}

pub(super) fn create_engine(kind: BackendKind) -> Result<Box<dyn PdfEngine>, String> {
    match kind {
        #[cfg(feature = "pdfium")]
        BackendKind::Pdfium => Ok(Box::new(super::pdfium::PdfiumEngine::load()?)),
        #[cfg(feature = "hayro")]
        BackendKind::Hayro => Ok(Box::new(super::hayro::HayroEngine::new())),
    }
}

/// Converts a normalized top-left rectangle to absolute coordinates, ordered
/// as `[left, top, right, bottom]`.
pub(super) fn normalized_rect_to_absolute(rect: [f32; 4], width: f32, height: f32) -> [f32; 4] {
    let [x0, y0, x1, y1] = rect;
    [
        x0.min(x1).clamp(0.0, 1.0) * width,
        y0.min(y1).clamp(0.0, 1.0) * height,
        x0.max(x1).clamp(0.0, 1.0) * width,
        y0.max(y1).clamp(0.0, 1.0) * height,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_compiled_backend_round_trips_through_its_name() {
        for kind in BackendKind::available() {
            assert_eq!(BackendKind::parse(kind.name()), Some(*kind));
            assert_eq!(BackendKind::parse(&kind.name().to_uppercase()), Some(*kind));
        }
        assert_eq!(BackendKind::parse("no-such-engine"), None);
    }

    #[test]
    fn normalized_rect_is_ordered_and_clamped() {
        let rect = normalized_rect_to_absolute([0.8, 0.9, 0.2, -0.5], 100.0, 200.0);
        assert_eq!(rect, [20.0, 0.0, 80.0, 180.0]);
    }
}
