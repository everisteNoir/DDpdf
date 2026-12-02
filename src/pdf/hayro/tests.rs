//! End-to-end checks of the Hayro backend on a small PDF built in memory.

use super::*;
use crate::color::ColorMode;
use crate::pdf::{ColorOptionsKey, PdfLinkTarget, PdfTileSpec};

/// Assembles a PDF from numbered object bodies, computing the xref table.
pub(crate) fn build_pdf(objects: &[&[u8]], trailer_extra: &str) -> Vec<u8> {
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R {trailer_extra} >>\nstartxref\n{xref_offset}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

pub(crate) fn sample_pdf() -> Vec<u8> {
    let content = b"BT /F1 12 Tf 20 50 Td (Hello Dragon) Tj ET";
    let content_object = [
        format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(),
        content.to_vec(),
        b"\nendstream".to_vec(),
    ]
    .concat();
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R /Names << /EmbeddedFiles << /Names [(note.txt) 8 0 R] >> >> >>",
        b"<< /Type /Pages /Kids [3 0 R 10 0 R] /Count 2 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> /Annots [9 0 R 11 0 R] >>",
        &content_object,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        b"<< /Type /Outlines /First 7 0 R /Last 7 0 R /Count 1 >>",
        b"<< /Title (Chapter 2) /Parent 6 0 R /Dest [10 0 R /Fit] >>",
        b"<< /Type /Filespec /F (note.txt) /UF (note.txt) /EF << /F 12 0 R >> >>",
        b"<< /Type /Annot /Subtype /Link /Rect [20 40 120 70] /A << /S /URI /URI (https://example.com) >> >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Rotate 90 >>",
        b"<< /Type /Annot /Subtype /Link /Rect [0 0 10 10] /Dest [10 0 R /Fit] >>",
        b"<< /Type /EmbeddedFile /Length 5 >>\nstream\nhello\nendstream",
        b"<< /Title (Test Doc) /Author (DD) >>",
    ];
    build_pdf(&objects, "/Info 13 0 R")
}

fn with_sample(check: impl FnOnce(&dyn PdfDocumentBackend)) {
    let path = std::env::temp_dir().join(format!(
        "ddpdf-hayro-test-{}-{:?}.pdf",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&path, sample_pdf()).expect("write sample PDF");
    let mut check = Some(check);
    let result = HayroEngine::new().with_document(&path, &mut |document| {
        (check.take().expect("session runs once"))(document)
    });
    let _ = std::fs::remove_file(&path);
    result.expect("sample PDF opens");
}

fn request(page_index: usize, target_width: i32) -> PdfRenderRequest {
    PdfRenderRequest {
        generation: 1,
        page_index,
        target_width,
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

fn rendered(document: &dyn PdfDocumentBackend, request: PdfRenderRequest) -> RenderedPage {
    match document.render(request) {
        Ok(page) => page,
        Err(RenderError::Failed(message)) => panic!("render failed: {message}"),
        Err(RenderError::TileUnsupported) => panic!("tile unsupported"),
    }
}

#[test]
fn opens_and_reports_page_geometry() {
    with_sample(|document| {
        assert_eq!(document.page_count(), 2);
        assert_eq!(document.first_page_size(), [200.0, 100.0]);
        // Page 2 carries /Rotate 90, so it is displayed in portrait.
        let page = rendered(document, request(1, 200));
        assert_eq!(page.page_size, [100.0, 200.0]);
        assert_eq!(page.image.size, [200, 400]);
    });
}

#[test]
fn renders_text_and_tiles_match_the_full_page() {
    with_sample(|document| {
        let full = rendered(document, request(0, 400));
        assert_eq!(full.image.size, [400, 200]);
        assert!(
            full.image.pixels.iter().all(|pixel| pixel.a() == 255),
            "a page raster must be fully opaque"
        );
        let dark = full.image.pixels.iter().filter(|p| p.r() < 128).count();
        assert!(
            dark > 50,
            "expected rendered text, found {dark} dark pixels"
        );

        let mut tile_request = request(0, 400);
        tile_request.tile = Some(PdfTileSpec {
            full_width: 400,
            full_height: 200,
            x: 32,
            y: 64,
            width: 128,
            height: 64,
        });
        let tile = rendered(document, tile_request);
        assert_eq!(tile.image.size, [128, 64]);
        assert!(tile.links.is_empty());
        let mut max_difference = 0;
        for y in 0..64 {
            for x in 0..128 {
                let a = tile.image.pixels[y * 128 + x];
                let b = full.image.pixels[(y + 64) * 400 + x + 32];
                for (ca, cb) in a.to_array().iter().zip(b.to_array()) {
                    max_difference = max_difference.max(ca.abs_diff(cb));
                }
            }
        }
        assert!(
            max_difference <= 8,
            "tile differs from page by {max_difference}"
        );
    });
}

#[test]
fn extracts_and_searches_text() {
    with_sample(|document| {
        let text = document.page_text(0, None).expect("page text");
        assert!(text.contains("Hello Dragon"), "extracted {text:?}");
        let hits = document.search("dragon", false, true);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 0);
        let [x0, y0, x1, y1] = hits[0].bounds[0];
        assert!(x0 > 0.1 && x1 < 0.7 && x1 > x0, "{:?}", hits[0].bounds);
        assert!(y0 > 0.2 && y1 < 0.7 && y1 > y0, "{:?}", hits[0].bounds);
        // "Hello " ends near x = 51 pt on the 200 pt page; "D" starts after it.
        let selected = document
            .page_text(0, Some([0.0, 0.0, 0.25, 1.0]))
            .expect("selected text");
        assert_eq!(selected.trim(), "Hello");
    });
}

#[test]
fn reads_links_outline_metadata_and_attachments() {
    with_sample(|document| {
        let links = rendered(document, request(0, 400)).links;
        assert_eq!(links.len(), 2);
        assert!(
            matches!(&links[0].target, PdfLinkTarget::ExternalUri(uri) if uri == "https://example.com")
        );
        let [x0, y0, x1, y1] = links[0].bounds;
        assert!((x0 - 0.1).abs() < 1e-4 && (x1 - 0.6).abs() < 1e-4);
        assert!((y0 - 0.3).abs() < 1e-4 && (y1 - 0.6).abs() < 1e-4);
        assert!(matches!(links[1].target, PdfLinkTarget::InternalPage(1)));

        let outline = document.outline();
        assert_eq!(outline.len(), 1);
        assert_eq!(outline[0].title, "Chapter 2");
        assert_eq!(outline[0].page_index, Some(1));

        let metadata = document.metadata();
        assert!(metadata.contains(&("Title".to_owned(), "Test Doc".to_owned())));
        assert!(metadata.contains(&("Author".to_owned(), "DD".to_owned())));

        let attachments = document.attachments();
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].name, "note.txt");
        assert_eq!(attachments[0].size_bytes, 5);
        let destination =
            std::env::temp_dir().join(format!("ddpdf-hayro-attachment-{}.txt", std::process::id()));
        assert_eq!(
            document.save_attachment(0, &destination).as_deref(),
            Ok("note.txt")
        );
        assert_eq!(std::fs::read(&destination).unwrap(), b"hello");
        let _ = std::fs::remove_file(&destination);
        assert!(document.signatures().is_empty());
    });
}

#[test]
fn damaged_files_fail_to_open_with_a_message() {
    let path = std::env::temp_dir().join(format!("ddpdf-hayro-bad-{}.pdf", std::process::id()));
    std::fs::write(&path, b"not a pdf at all").unwrap();
    let result =
        HayroEngine::new().with_document(&path, &mut |_| panic!("a damaged file must not open"));
    let _ = std::fs::remove_file(&path);
    assert!(result.is_err());
}

#[test]
fn text_cache_evicts_oldest_pages_within_its_budget() {
    use super::text::PageGlyph;
    let page = |count: usize| {
        Rc::new(vec![
            PageGlyph {
                text: "a".to_owned(),
                bounds: [0.0, 0.0, 1.0, 1.0],
            };
            count
        ])
    };
    let mut cache = TextCache::default();
    cache.insert(0, page(TEXT_CACHE_GLYPH_BUDGET / 2));
    cache.insert(1, page(TEXT_CACHE_GLYPH_BUDGET / 2));
    assert_eq!(cache.pages.len(), 2);
    cache.insert(2, page(TEXT_CACHE_GLYPH_BUDGET / 4));
    assert!(
        !cache.pages.contains_key(&0),
        "oldest page is evicted first"
    );
    assert!(cache.pages.contains_key(&1) && cache.pages.contains_key(&2));
    assert!(cache.glyphs <= TEXT_CACHE_GLYPH_BUDGET);
    cache.insert(3, page(TEXT_CACHE_GLYPH_BUDGET + 1));
    assert!(
        !cache.pages.contains_key(&3),
        "oversized pages are not kept"
    );
}

#[test]
fn repeated_searches_reuse_cached_text() {
    with_sample(|document| {
        let first = document.search("hello", false, false);
        let second = document.search("hello", false, false);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].bounds, second[0].bounds);
        assert_eq!(
            document.page_text(0, None),
            document.page_text(0, None),
            "cached text stays identical"
        );
    });
}

#[test]
fn named_destinations_resolve_for_links_and_outline() {
    // Page 2 is reached through the name tree entry "chap", both from a link
    // on page 1 and from an outline item.
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R /Outlines 5 0 R /Names << /Dests << /Names [(other) [3 0 R /Fit] (chap) [4 0 R /Fit]] >> >> >>",
        b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Annots [6 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
        b"<< /Type /Outlines /First 7 0 R /Last 7 0 R /Count 1 >>",
        b"<< /Type /Annot /Subtype /Link /Rect [10 10 50 50] /Dest (chap) >>",
        b"<< /Title (Go) /Parent 5 0 R /Dest (chap) >>",
    ];
    let path = std::env::temp_dir().join(format!("ddpdf-hayro-named-{}.pdf", std::process::id()));
    std::fs::write(&path, build_pdf(&objects, "")).unwrap();
    let result = HayroEngine::new().with_document(&path, &mut |document| {
        let links = rendered(document, request(0, 100)).links;
        assert_eq!(links.len(), 1);
        assert!(matches!(links[0].target, PdfLinkTarget::InternalPage(1)));
        // A second render is served from the link cache and is identical.
        let again = rendered(document, request(0, 200)).links;
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].bounds, links[0].bounds);
        assert_eq!(document.outline()[0].page_index, Some(1));
    });
    let _ = std::fs::remove_file(&path);
    result.expect("named destination PDF opens");
}

#[test]
fn tiles_of_an_expensive_page_match_tile_by_tile_rendering() {
    let pdf = Pdf::new(Arc::new(sample_pdf())).expect("sample PDF parses");
    let document = HayroDocument::new(&pdf);
    let tile = |x: i32, y: i32, mirror: bool, rotation: u8| {
        let mut tile_request = request(0, 400);
        tile_request.mirror_pages = mirror;
        tile_request.rotation_quarters = rotation;
        let (full_width, full_height) = if rotation % 2 == 1 {
            (200, 400)
        } else {
            (400, 200)
        };
        tile_request.tile = Some(PdfTileSpec {
            full_width,
            full_height,
            x,
            y,
            width: 128,
            height: 64,
        });
        tile_request
    };
    for (mirror, rotation) in [(false, 0), (true, 0), (false, 1), (true, 2)] {
        document.heavy_pages.borrow_mut().clear();
        *document.page_raster.borrow_mut() = None;
        let direct = rendered(&document, tile(32, 64, mirror, rotation));
        assert!(
            document.page_raster.borrow().is_none(),
            "an ordinary page renders tile by tile"
        );

        document.heavy_pages.borrow_mut().insert(0);
        let cached = rendered(&document, tile(32, 64, mirror, rotation));
        assert!(
            document.page_raster.borrow().is_some(),
            "an expensive page keeps its full raster"
        );
        assert_eq!(cached.image.size, direct.image.size);
        let largest = cached
            .image
            .pixels
            .iter()
            .zip(&direct.image.pixels)
            .flat_map(|(a, b)| a.to_array().into_iter().zip(b.to_array()))
            .map(|(a, b)| a.abs_diff(b))
            .max()
            .unwrap();
        assert!(
            largest <= 8,
            "mirror={mirror} rotation={rotation}: cached tile differs by {largest}"
        );
    }
}
