//! Reading document-level data with PDFium: outline, metadata, attachments and signatures.

use super::*;

pub(super) fn collect_attachments(document: &PdfDocument<'_>) -> Vec<AttachmentInfo> {
    document
        .attachments()
        .iter()
        .enumerate()
        .map(|(index, attachment)| AttachmentInfo {
            // Pdfium exposes attachment indices as u16.
            index: u16::try_from(index).unwrap_or(u16::MAX),
            name: attachment.name(),
            size_bytes: attachment.len(),
        })
        .collect()
}

pub(super) fn collect_signatures(document: &PdfDocument<'_>) -> Vec<SignatureInfo> {
    document
        .signatures()
        .iter()
        .enumerate()
        .map(|(index, signature)| SignatureInfo {
            index: u16::try_from(index).unwrap_or(u16::MAX),
            reason: signature.reason(),
            signing_date: signature.signing_date(),
            contents_size: signature.bytes().len(),
        })
        .collect()
}

pub(super) fn first_page_size(document: &PdfDocument<'_>) -> [f32; 2] {
    document
        .pages()
        .get(0)
        .map(|page| [page.width().value.max(1.0), page.height().value.max(1.0)])
        .unwrap_or([612.0, 792.0])
}

pub(super) fn collect_outline(document: &PdfDocument<'_>) -> Vec<OutlineEntry> {
    fn append_level<'a>(
        mut current: Option<PdfBookmark<'a>>,
        depth: usize,
        output: &mut Vec<OutlineEntry>,
    ) {
        while let Some(bookmark) = current {
            if output.len() >= 20_000 {
                break;
            }
            // Capture the next sibling before descending into the child branch.
            let next_sibling = bookmark.next_sibling();
            let first_child = bookmark.first_child();
            if let Some(title) = bookmark.title() {
                let page_index = bookmark
                    .destination()
                    .and_then(|destination| destination.page_index().ok())
                    .map(usize::from);
                output.push(OutlineEntry {
                    title,
                    page_index,
                    depth,
                });
            }
            if depth < 64 {
                append_level(first_child, depth.saturating_add(1), output);
            }
            current = next_sibling;
        }
    }

    let mut output = Vec::new();
    append_level(document.bookmarks().root(), 0, &mut output);
    output
}

pub(super) fn collect_metadata(document: &PdfDocument<'_>) -> Vec<(String, String)> {
    let mut metadata: Vec<(String, String)> = document
        .metadata()
        .iter()
        .map(|tag| {
            let label = match tag.tag_type() {
                PdfDocumentMetadataTagType::Title => "Title",
                PdfDocumentMetadataTagType::Author => "Author",
                PdfDocumentMetadataTagType::Subject => "Subject",
                PdfDocumentMetadataTagType::Keywords => "Keywords",
                PdfDocumentMetadataTagType::Creator => "Creator",
                PdfDocumentMetadataTagType::Producer => "Producer",
                PdfDocumentMetadataTagType::CreationDate => "Creation date",
                PdfDocumentMetadataTagType::ModificationDate => "Modification date",
            };
            (label.to_owned(), tag.value().to_owned())
        })
        .collect();

    if let Ok(first_page) = document.pages().get(0) {
        metadata.push((
            "First page size".to_owned(),
            format!(
                "{:.1} × {:.1} pt",
                first_page.width().value,
                first_page.height().value
            ),
        ));
    }
    metadata
}
