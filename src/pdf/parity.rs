//! Engine parity check used for the PDFium-removal gate (`docs/hayro-migration.md`).
//!
//! ```text
//! ddpdf --parity <file.pdf> [--pages N] [--width PX]
//! ```
//!
//! Opens the file with Hayro and PDFium, compares everything the reader
//! uses, and prints `key=value` lines. Anything that differs beyond a small
//! tolerance is printed with a `FLAG` prefix. This module is deleted together
//! with the PDFium backend.

use super::backend::{create_engine, BackendKind, PdfDocumentBackend, RenderError};
use super::{ColorOptionsKey, PdfLinkArea, PdfLinkTarget, PdfRenderRequest};
use crate::color::ColorMode;
use eframe::egui::ColorImage;
use std::ffi::OsString;
use std::path::PathBuf;

pub const PARITY_ARGUMENT: &str = "--parity";

/// Beyond these, a page's raster is flagged for visual review.
const PIXEL_MEAN_FLAG: f64 = 8.0;
const PIXEL_CHANGED_FLAG: f64 = 0.2;
const TEXT_SIMILARITY_FLAG: f64 = 0.97;

struct Options {
    file: PathBuf,
    pages: usize,
    width: i32,
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
    let mut args = args.into_iter();
    let (mut file, mut pages, mut width) = (None, 40_usize, 800_i32);
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--pages") => {
                pages = args
                    .next()
                    .and_then(|value| value.into_string().ok())
                    .and_then(|value| value.parse().ok())
                    .ok_or("--pages needs a number")?;
            }
            Some("--width") => {
                width = args
                    .next()
                    .and_then(|value| value.into_string().ok())
                    .and_then(|value| value.parse().ok())
                    .ok_or("--width needs a number")?;
            }
            _ if file.is_none() => file = Some(PathBuf::from(argument)),
            _ => return Err("only one file can be checked at a time".to_owned()),
        }
    }
    Ok(Options {
        file: file.ok_or("missing PDF file")?,
        pages,
        width,
    })
}

/// Returns the process exit code: 0 when nothing was flagged, 1 otherwise.
pub fn run(args: impl IntoIterator<Item = OsString>) -> i32 {
    let options = match parse(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\nusage: ddpdf --parity <file.pdf> [--pages N] [--width PX]");
            return 2;
        }
    };
    let name = options
        .file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (hayro, pdfium) = match (
        create_engine(BackendKind::Hayro),
        create_engine(BackendKind::Pdfium),
    ) {
        (Ok(hayro), Ok(pdfium)) => (hayro, pdfium),
        (Err(error), _) | (_, Err(error)) => {
            println!("FLAG file={name} engine_unavailable={error:?}");
            return 1;
        }
    };

    let mut flags = 0_usize;
    let mut flag = |message: String| {
        println!("FLAG file={name} {message}");
        flags += 1;
    };

    // Run both sessions nested so both documents are open at once.
    let mut hayro_error = None;
    let mut pdfium_error = None;
    let mut compared = false;
    let hayro_result = hayro.with_document(&options.file, &mut |hayro_doc| {
        let pdfium_result = pdfium.with_document(&options.file, &mut |pdfium_doc| {
            compared = true;
            compare_documents(&name, &options, hayro_doc, pdfium_doc, &mut flag);
        });
        if let Err(error) = pdfium_result {
            pdfium_error = Some(error);
        }
    });
    if let Err(error) = hayro_result {
        hayro_error = Some(error);
    }
    if !compared {
        // At least one engine refused to open the file.
        match (&hayro_error, &pdfium_error) {
            (Some(error), _) => {
                // Hayro refused; does PDFium open it?
                if pdfium.with_document(&options.file, &mut |_| {}).is_ok() {
                    flag(format!("open_regression hayro_error={error:?}"));
                } else {
                    println!("parity file={name} both_engines_refuse_to_open=true");
                }
            }
            (None, error) => println!(
                "parity file={name} only_hayro_opens=true pdfium_error={:?}",
                error.clone().unwrap_or_default()
            ),
        }
    }
    println!("parity_summary file={name} flags={flags}");
    i32::from(flags > 0)
}

fn compare_documents(
    name: &str,
    options: &Options,
    hayro: &dyn PdfDocumentBackend,
    pdfium: &dyn PdfDocumentBackend,
    flag: &mut dyn FnMut(String),
) {
    let (hayro_pages, pdfium_pages) = (hayro.page_count(), pdfium.page_count());
    println!("parity file={name} pages_hayro={hayro_pages} pages_pdfium={pdfium_pages}");
    if hayro_pages != pdfium_pages {
        flag(format!(
            "page_count hayro={hayro_pages} pdfium={pdfium_pages}"
        ));
    }
    let (a, b) = (hayro.first_page_size(), pdfium.first_page_size());
    if (a[0] - b[0]).abs() > 0.6 || (a[1] - b[1]).abs() > 0.6 {
        flag(format!("first_page_size hayro={a:?} pdfium={b:?}"));
    }

    compare_outline(hayro, pdfium, flag);
    compare_metadata(hayro, pdfium, flag);
    compare_attachments(hayro, pdfium, flag);
    compare_signatures(hayro, pdfium, flag);

    let pages = hayro_pages.min(pdfium_pages).min(options.pages);
    for page_index in 0..pages {
        compare_page(options, hayro, pdfium, page_index, flag);
    }
    // Search: a word known to be in some generated samples plus a few words
    // taken from the first page's own text.
    let mut queries = vec!["dragon".to_owned(), "marker7".to_owned()];
    if let Some(text) = pdfium.page_text(0, None) {
        queries.extend(
            text.split_whitespace()
                .filter(|word| word.chars().count() >= 4 && word.chars().all(char::is_alphanumeric))
                .take(3)
                .map(str::to_owned),
        );
    }
    for query in queries {
        let (a, b) = (
            hayro.search(&query, false, false).len(),
            pdfium.search(&query, false, false).len(),
        );
        println!("parity file={name} search={query:?} hayro={a} pdfium={b}");
        if a.abs_diff(b) > 1 + a.max(b) / 50 {
            flag(format!("search_hits query={query:?} hayro={a} pdfium={b}"));
        }
    }
}

fn compare_outline(
    hayro: &dyn PdfDocumentBackend,
    pdfium: &dyn PdfDocumentBackend,
    flag: &mut dyn FnMut(String),
) {
    let (a, b) = (hayro.outline(), pdfium.outline());
    if a.len() != b.len() {
        flag(format!("outline_len hayro={} pdfium={}", a.len(), b.len()));
    }
    for (index, (x, y)) in a.iter().zip(&b).enumerate() {
        if x.title != y.title || x.depth != y.depth || x.page_index != y.page_index {
            flag(format!(
                "outline_item index={index} hayro=({:?},{},{:?}) pdfium=({:?},{},{:?})",
                x.title, x.depth, x.page_index, y.title, y.depth, y.page_index
            ));
        }
    }
}

fn compare_metadata(
    hayro: &dyn PdfDocumentBackend,
    pdfium: &dyn PdfDocumentBackend,
    flag: &mut dyn FnMut(String),
) {
    let (a, b) = (hayro.metadata(), pdfium.metadata());
    let find = |list: &[(String, String)], key: &str| {
        list.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    };
    for key in [
        "Title",
        "Author",
        "Subject",
        "Keywords",
        "Creator",
        "Producer",
        "Creation date",
        "Modification date",
    ] {
        let (x, y) = (find(&a, key), find(&b, key));
        // Dates are formatted differently by the two engines; presence must agree.
        let is_date = key.ends_with("date");
        let differs = if is_date {
            x.is_some() != y.is_some()
        } else {
            x != y
        };
        if differs {
            flag(format!("metadata key={key} hayro={x:?} pdfium={y:?}"));
        }
    }
}

fn compare_attachments(
    hayro: &dyn PdfDocumentBackend,
    pdfium: &dyn PdfDocumentBackend,
    flag: &mut dyn FnMut(String),
) {
    let key = |list: Vec<super::AttachmentInfo>| {
        let mut items: Vec<(String, usize)> = list
            .into_iter()
            .map(|item| (item.name, item.size_bytes))
            .collect();
        items.sort();
        items
    };
    let (a, b) = (key(hayro.attachments()), key(pdfium.attachments()));
    if a != b {
        flag(format!("attachments hayro={a:?} pdfium={b:?}"));
    }
}

fn compare_signatures(
    hayro: &dyn PdfDocumentBackend,
    pdfium: &dyn PdfDocumentBackend,
    flag: &mut dyn FnMut(String),
) {
    let (a, b) = (hayro.signatures(), pdfium.signatures());
    if a.len() != b.len() {
        flag(format!("signatures hayro={} pdfium={}", a.len(), b.len()));
    }
    for (x, y) in a.iter().zip(&b) {
        if x.reason != y.reason || x.signing_date != y.signing_date {
            flag(format!(
                "signature_fields hayro=({:?},{:?}) pdfium=({:?},{:?})",
                x.reason, x.signing_date, y.reason, y.signing_date
            ));
        }
    }
}

fn request(page_index: usize, width: i32) -> PdfRenderRequest {
    PdfRenderRequest {
        generation: 0,
        page_index,
        target_width: width,
        color_mode: ColorMode::Original,
        color_options: ColorOptionsKey {
            preserve_color_pixels: true,
            text_rgb: [0, 0, 0],
            background_rgb: [255, 255, 255],
        },
        rotation_quarters: 0,
        mirror_pages: false,
        tile: None,
    }
}

fn compare_page(
    options: &Options,
    hayro: &dyn PdfDocumentBackend,
    pdfium: &dyn PdfDocumentBackend,
    page_index: usize,
    flag: &mut dyn FnMut(String),
) {
    let page = page_index + 1;
    let render = |document: &dyn PdfDocumentBackend| {
        // A panic inside an engine counts as a failure of that engine.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            document.render(request(page_index, options.width))
        }))
        .unwrap_or_else(|_| Err(RenderError::Failed("panic".to_owned())))
    };
    let (a, b) = (render(hayro), render(pdfium));
    match (a, b) {
        (Ok(a), Ok(b)) => {
            let size = |size: [f32; 2]| (size[0].round() as i32, size[1].round() as i32);
            if size(a.page_size) != size(b.page_size) {
                flag(format!(
                    "page_size page={page} hayro={:?} pdfium={:?}",
                    a.page_size, b.page_size
                ));
            }
            match pixel_difference(&a.image, &b.image) {
                Some((mean, changed)) => {
                    println!(
                        "parity page={page} pixel_mean={mean:.2} changed_pct={:.2}",
                        changed * 100.0
                    );
                    if mean > PIXEL_MEAN_FLAG || changed > PIXEL_CHANGED_FLAG {
                        flag(format!(
                            "pixels page={page} mean={mean:.2} changed_pct={:.2}",
                            changed * 100.0
                        ));
                    }
                }
                None => flag(format!(
                    "raster_size page={page} hayro={:?} pdfium={:?}",
                    a.image.size, b.image.size
                )),
            }
            compare_links(page, &a.links, &b.links, flag);
        }
        (Err(error), Ok(_)) => flag(format!(
            "render_fail page={page} engine=hayro {}",
            describe(&error)
        )),
        (Ok(_), Err(error)) => {
            println!("parity page={page} pdfium_render_fail {}", describe(&error))
        }
        (Err(_), Err(_)) => println!("parity page={page} both_render_fail"),
    }
    let (text_a, text_b) = (
        hayro.page_text(page_index, None),
        pdfium.page_text(page_index, None),
    );
    match (text_a, text_b) {
        (Some(a), Some(b)) => {
            let similarity = text_similarity(&a, &b);
            if similarity < TEXT_SIMILARITY_FLAG {
                let sample = |text: &str| -> String {
                    text.split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(160)
                        .collect()
                };
                flag(format!(
                    "text page={page} similarity={similarity:.3} chars_hayro={} chars_pdfium={} hayro_sample={:?} pdfium_sample={:?}",
                    a.chars().filter(|c| !c.is_whitespace()).count(),
                    b.chars().filter(|c| !c.is_whitespace()).count(),
                    sample(&a),
                    sample(&b)
                ));
            }
        }
        (None, Some(b)) if !b.trim().is_empty() => {
            flag(format!("text_missing page={page} engine=hayro"))
        }
        _ => {}
    }
}

fn describe(error: &RenderError) -> String {
    match error {
        RenderError::TileUnsupported => "tile_unsupported".to_owned(),
        RenderError::Failed(message) => format!("message={message:?}"),
    }
}

fn compare_links(page: usize, a: &[PdfLinkArea], b: &[PdfLinkArea], flag: &mut dyn FnMut(String)) {
    let key = |links: &[PdfLinkArea]| {
        let mut items: Vec<String> = links
            .iter()
            .map(|link| match &link.target {
                PdfLinkTarget::InternalPage(index) => format!("page:{index}"),
                PdfLinkTarget::ExternalUri(uri) => format!("uri:{uri}"),
            })
            .collect();
        items.sort();
        items
    };
    let (ka, kb) = (key(a), key(b));
    if ka != kb {
        flag(format!("links page={page} hayro={ka:?} pdfium={kb:?}"));
        return;
    }
    // Same targets: compare the boxes pairwise after sorting by position.
    let sorted = |links: &[PdfLinkArea]| {
        let mut boxes: Vec<[f32; 4]> = links.iter().map(|link| link.bounds).collect();
        boxes.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        boxes
    };
    for (x, y) in sorted(a).iter().zip(sorted(b)) {
        if x.iter().zip(y).any(|(p, q)| (p - q).abs() > 0.01) {
            flag(format!("link_bounds page={page} hayro={x:?} pdfium={y:?}"));
        }
    }
}

/// Mean absolute channel difference (0–255) and the share of pixels where
/// some channel differs by more than 32.
fn pixel_difference(a: &ColorImage, b: &ColorImage) -> Option<(f64, f64)> {
    if a.size != b.size || a.pixels.is_empty() {
        return None;
    }
    let (mut total, mut changed) = (0_u64, 0_usize);
    for (pa, pb) in a.pixels.iter().zip(&b.pixels) {
        let mut largest = 0;
        for (ca, cb) in pa.to_array().iter().zip(pb.to_array()) {
            let difference = ca.abs_diff(cb);
            total += u64::from(difference);
            largest = largest.max(difference);
        }
        changed += usize::from(largest > 32);
    }
    Some((
        total as f64 / (a.pixels.len() * 4) as f64,
        changed as f64 / a.pixels.len() as f64,
    ))
}

/// 1 − normalized edit distance between the non-whitespace characters of two
/// texts; for very long pages a character-histogram comparison is used.
fn text_similarity(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().filter(|c| !c.is_whitespace()).collect();
    let b: Vec<char> = b.chars().filter(|c| !c.is_whitespace()).collect();
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.0;
    }
    if longest > 6000 {
        let mut counts = std::collections::HashMap::<char, i64>::new();
        for c in &a {
            *counts.entry(*c).or_default() += 1;
        }
        for c in &b {
            *counts.entry(*c).or_default() -= 1;
        }
        let difference: i64 = counts.values().map(|count| count.abs()).sum();
        return 1.0 - difference as f64 / (a.len() + b.len()) as f64;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            current.push(
                (previous[j] + usize::from(ca != cb))
                    .min(previous[j + 1] + 1)
                    .min(current[j] + 1),
            );
        }
        previous = current;
    }
    1.0 - previous[b.len()] as f64 / longest as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_texts_are_fully_similar_and_edits_lower_the_score() {
        assert_eq!(text_similarity("a b c", "abc"), 1.0);
        assert!((text_similarity("abcd", "abxd") - 0.75).abs() < 1e-9);
        assert_eq!(text_similarity("", ""), 1.0);
    }
}
