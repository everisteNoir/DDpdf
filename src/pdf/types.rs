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
    /// Shows only this part of the page; `None` shows all of it. The raster
    /// (`target_width`, tiles) is that of the cropped region.
    pub crop: Option<CropKey>,
}

/// A part of a page, in fractions of the page as displayed with its own
/// `/Rotate` (top-left origin, before the reader's rotation and mirroring),
/// the same coordinates as links, text boxes and search highlights. Stored
/// in ten-thousandths so that it can be part of cache keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CropKey(pub [u16; 4]);

impl CropKey {
    const SCALE: f32 = 10_000.0;
    /// A crop must keep at least this share of the page in each direction.
    pub const MIN_SPAN: f32 = 0.05;

    /// `None` for rectangles that are empty, not finite or cover the whole
    /// page (no crop is needed then).
    pub fn from_rect(rect: [f32; 4]) -> Option<Self> {
        if rect.iter().any(|value| !value.is_finite()) {
            return None;
        }
        let [x0, y0, x1, y1] = rect.map(|value| value.clamp(0.0, 1.0));
        if x1 - x0 < Self::MIN_SPAN || y1 - y0 < Self::MIN_SPAN {
            return None;
        }
        let quantized = [x0, y0, x1, y1].map(|value| (value * Self::SCALE).round() as u16);
        if quantized == [0, 0, Self::SCALE as u16, Self::SCALE as u16] {
            return None;
        }
        Some(Self(quantized))
    }

    pub fn rect(self) -> [f32; 4] {
        self.0.map(|value| f32::from(value) / Self::SCALE)
    }
}

/// Most bands a page is divided into; a page with more is not divided.
pub const MAX_BANDS: usize = 7;

/// A horizontal slice of a page body, as fractions of the page height.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Band {
    pub top: f32,
    pub bottom: f32,
    /// Two columns side by side; otherwise the slice spans the whole width.
    pub columns: bool,
}

/// What a page contains and where, found by analysing it for Smart Margin.
/// Rectangles are `[x0, y0, x1, y1]` fractions of the page as displayed with
/// its own `/Rotate`.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ContentBounds {
    /// Everything drawn on the page.
    pub rect: [f32; 4],
    /// The body: `rect` without a running header or footer band.
    pub body: [f32; 4],
    /// Share of the analysed raster that is ink (0–1).
    pub ink: f32,
    /// Text columns found in the body (1 or 2).
    pub columns: u8,
    /// Where the gap between two columns is (a fraction of the page width).
    pub split: Option<f32>,
    /// The body from top to bottom as bands: runs that span the whole width
    /// (a title, an abstract, a wide figure or equation) and runs of two
    /// columns. `band_count` of them are in use; none for a page of one column.
    pub bands: [Band; MAX_BANDS],
    pub band_count: u8,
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
    /// A file-attachment icon on the page: the position of its annotation in
    /// the page's /Annots and the file name it carries.
    PageAttachment {
        annotation: u16,
        name: String,
    },
}

#[derive(Debug, Clone)]
pub struct PdfLinkArea {
    /// Normalized coordinates in top-left origin order: x0, y0, x1, y1.
    pub bounds: [f32; 4],
    pub target: PdfLinkTarget,
    /// For an internal link: where the target starts on its page, as a share
    /// of the page from the top, when the link says so.
    pub top: Option<f32>,
    /// The colour of the border the PDF gives the link, when it has one.
    pub color: Option<[u8; 3]>,
}

#[derive(Debug)]
pub enum PdfEvent {
    DocumentOpened {
        generation: u64,
        page_count: usize,
        first_page_size: [f32; 2],
        /// The label of every page, as the PDF names them.
        page_labels: Vec<String>,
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
    /// Result of a content analysis; `bounds` is `None` for a blank or
    /// unreadable page.
    ContentAnalyzed {
        generation: u64,
        page_index: usize,
        bounds: Option<ContentBounds>,
    },
    /// The text inside a note's anchor; `None` when the page cannot be read.
    AnchorText {
        generation: u64,
        note: u64,
        text: Option<String>,
    },
    /// The structure found on a page; `None` when the page has no text to read
    /// (a scan, a blank page, a page that cannot be read).
    StructureExtracted {
        generation: u64,
        page_index: usize,
        items: Option<Vec<crate::math::structure::MathItem>>,
        /// What the page's text refers to; empty when `items` is `None`.
        references: crate::math::structure::PageReferences,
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
    TextUnitFound {
        generation: u64,
        page_index: usize,
        bounds: Option<[f32; 4]>,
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
    /// One request could not be served because the engine hit something it could
    /// not handle (a panic, caught). The worker goes on with the next request.
    RequestFailed(String),
}
