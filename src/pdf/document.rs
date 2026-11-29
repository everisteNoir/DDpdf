//! Reading document-level data: outline, metadata, attachments and signatures.

use super::*;

/// Turns an attachment name from a PDF into a file name that is safe to save.
pub fn safe_attachment_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect();
    let sanitized = sanitized.trim().trim_matches('.').trim().to_owned();
    if sanitized.is_empty() {
        return "attachment.bin".to_owned();
    }
    let stem = sanitized
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if reserved {
        format!("_{sanitized}")
    } else {
        sanitized
    }
}

pub(super) fn unique_attachment_path(directory: &std::path::Path, name: &str) -> PathBuf {
    let original = directory.join(name);
    if !original.exists() {
        return original;
    }
    let path = std::path::Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("attachment");
    let extension = path.extension().and_then(|value| value.to_str());
    for suffix in 2..=99_999 {
        let filename = match extension {
            Some(extension) if !extension.is_empty() => format!("{stem} ({suffix}).{extension}"),
            _ => format!("{stem} ({suffix})"),
        };
        let candidate = directory.join(filename);
        if !candidate.exists() {
            return candidate;
        }
    }
    directory.join(format!("{stem}-{}", std::process::id()))
}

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
