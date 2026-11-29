//! Requests, results and events exchanged between the UI and the PDF worker.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PdfRenderRequest {
    pub generation: u64,
    pub page_index: usize,
    /// Width of the complete rendered page, including when this is a tile request.
    pub target_width: i32,
    pub color_mode: ColorMode,
    pub color_options: ColorOptionsKey,
    pub rotation_quarters: u8,
    pub mirror_pages: bool,
    /// `None` renders the complete page. `Some` renders only the requested output-pixel tile.
    pub tile: Option<PdfTileSpec>,
}

/// A rectangle in the complete, rotated page raster coordinate space.
/// The renderer allocates only `width × height` pixels for this request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PdfTileSpec {
    pub full_width: i32,
    pub full_height: i32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColorOptionsKey {
    pub preserve_color_pixels: bool,
    pub text_rgb: [u8; 3],
    pub background_rgb: [u8; 3],
}

impl From<ColorOptions> for ColorOptionsKey {
    fn from(value: ColorOptions) -> Self {
        Self {
            preserve_color_pixels: value.preserve_color_pixels,
            text_rgb: value.text_rgb,
            background_rgb: value.background_rgb,
        }
    }
}

impl From<ColorOptionsKey> for ColorOptions {
    fn from(value: ColorOptionsKey) -> Self {
        Self {
            preserve_color_pixels: value.preserve_color_pixels,
            text_rgb: value.text_rgb,
            background_rgb: value.background_rgb,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OutlineEntry {
    pub title: String,
    pub page_index: Option<usize>,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct AttachmentInfo {
    pub index: u16,
    pub name: String,
    pub size_bytes: usize,
}

#[derive(Debug, Clone)]
pub struct SignatureInfo {
    pub index: u16,
    pub reason: Option<String>,
    pub signing_date: Option<String>,
    pub contents_size: usize,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub page_index: usize,
    pub preview: String,
    /// One or more normalized highlight rectangles in top-left page coordinates.
    pub bounds: Vec<[f32; 4]>,
}

#[derive(Debug, Clone)]
pub enum PdfLinkTarget {
    InternalPage(usize),
    ExternalUri(String),
}

#[derive(Debug, Clone)]
pub struct PdfLinkArea {
    /// Normalized coordinates in top-left origin order: x0, y0, x1, y1.
    pub bounds: [f32; 4],
    pub target: PdfLinkTarget,
}

#[derive(Debug)]
pub enum PdfEvent {
    DocumentOpened {
        generation: u64,
        page_count: usize,
        first_page_size: [f32; 2],
    },
    OutlineLoaded {
        generation: u64,
        outline: Vec<OutlineEntry>,
    },
    MetadataLoaded {
        generation: u64,
        metadata: Vec<(String, String)>,
    },
    AttachmentsLoaded {
        generation: u64,
        attachments: Vec<AttachmentInfo>,
    },
    SignaturesLoaded {
        generation: u64,
        signatures: Vec<SignatureInfo>,
    },
    DocumentOpenFailed {
        generation: u64,
        message: String,
    },
    PageRendered {
        request: PdfRenderRequest,
        /// Ready for upload: converted on the worker so the UI thread does no
        /// per-pixel work and holds no second copy of the bitmap.
        image: ColorImage,
        page_size: [f32; 2],
        links: Vec<PdfLinkArea>,
    },
    PageRenderFailed {
        request: PdfRenderRequest,
        message: String,
    },
    /// High-resolution tile rendering is intentionally skipped for a page with
    /// interactive form widgets because PDFium's matrix+clip path cannot draw
    /// form data. The full-page preview remains available underneath.
    TileRenderingUnsupported {
        generation: u64,
        page_index: usize,
    },
    SearchCompleted {
        generation: u64,
        search_id: u64,
        hits: Vec<SearchHit>,
    },
    TextExtracted {
        generation: u64,
        page_index: usize,
        text: String,
    },
    DocumentTextExported {
        generation: u64,
        path: PathBuf,
        page_count: usize,
    },
    DocumentTextExportFailed {
        generation: u64,
        message: String,
    },
    AttachmentSaved {
        generation: u64,
        name: String,
        path: PathBuf,
    },
    AttachmentSaveFailed {
        generation: u64,
        message: String,
    },
    AttachmentsSaved {
        generation: u64,
        saved_count: usize,
        failures: Vec<String>,
        directory: PathBuf,
    },
    WorkerFailed(String),
}
