//! What is read from a PDF's own objects (outline, attachments, links,
//! signatures). No window toolkit and no operating system code, so the web
//! reader builds this file too.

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
    fn normalized_rect_is_ordered_and_clamped() {
        let rect = normalized_rect_to_absolute([0.8, 0.9, 0.2, -0.5], 100.0, 200.0);
        assert_eq!(rect, [20.0, 0.0, 80.0, 180.0]);
    }
}
