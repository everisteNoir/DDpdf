//! The DDpdf-owned boundary between the worker and the PDF engine.
//!
//! The worker and the UI only see the types in this module and in `types.rs`;
//! every engine-specific object stays inside the engine's own module. An
//! engine opens a document and hands a borrowed view of it to a session
//! callback, so engines whose document types borrow from a parent object (a
//! parsed file and its caches) need no self-referential storage.

use super::{
    AttachmentInfo, ContentBounds, OutlineEntry, PdfLinkArea, PdfRenderRequest, SearchHit,
    SearchScope, SignatureInfo,
};
use eframe::egui::ColorImage;
use std::path::Path;

/// Raster output and clickable link areas produced by rendering one page or tile.
pub(super) struct RenderedPage {
    pub image: ColorImage,
    /// Page size in PDF points, as displayed (after the page's own /Rotate).
    pub page_size: [f32; 2],
    pub links: Vec<PdfLinkArea>,
}

/// An open document. Only the worker thread that opened it uses it.
pub(super) trait PdfDocumentBackend {
    fn page_count(&self) -> usize;
    fn first_page_size(&self) -> [f32; 2];
    /// The size of a page in points, as displayed; `None` past the end.
    fn page_size(&self, page_index: usize) -> Option<[f32; 2]>;
    fn outline(&self) -> Vec<OutlineEntry>;
    /// The label of every page ("iii", "12", "Cover").
    fn page_labels(&self) -> Vec<String>;
    fn metadata(&self) -> Vec<(String, String)>;
    fn attachments(&self) -> Vec<AttachmentInfo>;
    fn signatures(&self) -> Vec<SignatureInfo>;
    /// Renders a page or one tile of it; the error is a message for the user.
    fn render(&self, request: PdfRenderRequest) -> Result<RenderedPage, String>;
    /// Where a page's content is (for Smart Margin); `None` for a blank or unreadable page.
    fn analyze_content(&self, page_index: usize) -> Option<ContentBounds>;
    fn search(
        &self,
        query: &str,
        match_case: bool,
        whole_word: bool,
        scope: SearchScope,
    ) -> Vec<SearchHit>;
    /// Text of one page, or only of the part inside a normalized top-left rectangle.
    /// `None` when the page cannot be read.
    fn page_text(&self, page_index: usize, normalized_rect: Option<[f32; 4]>) -> Option<String>;
    /// The normalized box of the word, or of the whole line, under a normalized
    /// top-left point. `None` when no text is near it.
    fn text_unit_bounds(
        &self,
        page_index: usize,
        normalized_point: [f32; 2],
        whole_line: bool,
    ) -> Option<[f32; 4]>;
    /// The text of one page as spans, lines and blocks in reading order, for
    /// structure detection. `None` when the page cannot be read.
    fn extract_page(&self, page_index: usize) -> Option<crate::math::ExtractedPage>;
    /// Writes one embedded file and returns its name from the PDF.
    fn save_attachment(&self, index: u16, destination: &Path) -> Result<String, String>;
    /// Writes the file of a file-attachment icon on a page.
    fn save_page_attachment(
        &self,
        page_index: usize,
        annotation: u16,
        destination: &Path,
    ) -> Result<String, String>;
}

/// The PDF engine. Created once on the worker thread.
pub(super) trait PdfEngine {
    /// The engine's name, shown in the document properties.
    fn name(&self) -> &'static str;
    /// Opens `path` (with `password`, when one was given) and runs `session`
    /// with the document. The document is closed when `session` returns.
    fn with_document(
        &self,
        path: &Path,
        password: Option<&str>,
        session: &mut dyn FnMut(&dyn PdfDocumentBackend),
    ) -> Result<(), OpenError>;
}

/// Why a document could not be opened.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum OpenError {
    /// The file is encrypted and no password, or a wrong one, was given.
    NeedsPassword,
    /// Anything else, as a message for the reader.
    Failed(String),
}

impl From<OpenError> for String {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::NeedsPassword => "Could not open PDF: it needs a password".to_owned(),
            OpenError::Failed(message) => message,
        }
    }
}

pub(super) fn create_engine() -> Box<dyn PdfEngine> {
    Box::new(super::hayro::HayroEngine::new())
}
