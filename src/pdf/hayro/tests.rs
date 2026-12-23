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
        b"<< /Type /Annot /Subtype /Link /C [1 0 0] /BS << /W 1 >> /Rect [20 40 120 70] /A << /S /URI /URI (https://example.com) >> >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Rotate 90 >>",
        b"<< /Type /Annot /Subtype /Link /Rect [0 0 10 10] /Dest [10 0 R /Fit] >>",
        b"<< /Type /EmbeddedFile /Length 5 >>\nstream\nhello\nendstream",
        b"<< /Title (Test Doc) /Author (DD) >>",
    ];
    build_pdf(&objects, "/Info 13 0 R")
}

fn with_sample(check: impl FnOnce(&dyn PdfDocumentBackend)) {
    with_pdf(sample_pdf(), check);
}

fn with_pdf(pdf: Vec<u8>, check: impl FnOnce(&dyn PdfDocumentBackend)) {
    let path = std::env::temp_dir().join(format!(
        "ddpdf-hayro-test-{}-{:?}.pdf",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&path, pdf).expect("write sample PDF");
    let mut check = Some(check);
    let result = HayroEngine::new().with_document(&path, None, &mut |document| {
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
        crop: None,
    }
}

fn rendered(document: &dyn PdfDocumentBackend, request: PdfRenderRequest) -> RenderedPage {
    match document.render(request) {
        Ok(page) => page,
        Err(message) => panic!("render failed: {message}"),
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
fn tiles_of_a_cropped_page_stitch_into_the_cropped_page() {
    use crate::pdf::CropKey;
    with_sample(|document| {
        let crop = CropKey::from_rect([0.1, 0.15, 0.85, 0.9]);
        for (rotation, mirror) in [(0, false), (1, false), (2, true), (3, true)] {
            let mut whole = request(0, 300);
            whole.crop = crop;
            whole.rotation_quarters = rotation;
            whole.mirror_pages = mirror;
            let full = rendered(document, whole);
            let [width, height] = full.image.size;
            let mut worst = 0_u8;
            for y in (0..height).step_by(48) {
                for x in (0..width).step_by(48) {
                    let mut request = whole;
                    request.tile = Some(PdfTileSpec {
                        full_width: width as i32,
                        full_height: height as i32,
                        x: x as i32,
                        y: y as i32,
                        width: 48.min(width - x) as i32,
                        height: 48.min(height - y) as i32,
                    });
                    let tile = rendered(document, request);
                    let [tile_width, tile_height] = tile.image.size;
                    for ty in 0..tile_height {
                        for tx in 0..tile_width {
                            let a = tile.image.pixels[ty * tile_width + tx].to_array();
                            let b = full.image.pixels[(y + ty) * width + x + tx].to_array();
                            for (ca, cb) in a.iter().zip(b) {
                                worst = worst.max(ca.abs_diff(cb));
                            }
                        }
                    }
                }
            }
            assert!(
                worst <= 8,
                "rotation {rotation} mirror {mirror}: tiles differ from the page by {worst}"
            );
        }
    });
}

#[test]
fn extracts_and_searches_text() {
    with_sample(|document| {
        let text = document.page_text(0, None).expect("page text");
        assert!(text.contains("Hello Dragon"), "extracted {text:?}");
        let hits = document.search("dragon", false, true, SearchScope::All);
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
        // The border colour is kept when the border is drawn.
        assert_eq!(links[0].color, Some([255, 0, 0]));
        assert_eq!(links[1].color, None);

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
    let result = HayroEngine::new()
        .with_document(&path, None, &mut |_| panic!("a damaged file must not open"));
    let _ = std::fs::remove_file(&path);
    assert!(result.is_err());
}

#[test]
fn bounded_cache_evicts_oldest_pages_within_its_budget() {
    let mut cache = BoundedCache::<Vec<u8>>::new(100);
    let value = || Rc::new(Vec::new());
    cache.insert(0, value(), 50);
    cache.insert(1, value(), 50);
    assert!(cache.get(0).is_some() && cache.get(1).is_some());
    cache.insert(2, value(), 25);
    assert!(cache.get(0).is_none(), "oldest page is evicted first");
    assert!(cache.get(1).is_some() && cache.get(2).is_some());
    assert_eq!(cache.used(), 75);
    cache.insert(3, value(), 101);
    assert!(cache.get(3).is_none(), "oversized values are not kept");
    // Re-inserting a page replaces it instead of double counting its cost.
    cache.insert(2, value(), 10);
    assert_eq!(cache.used(), 60);
}

#[test]
fn repeated_searches_reuse_cached_text() {
    with_sample(|document| {
        let first = document.search("hello", false, false, SearchScope::All);
        let second = document.search("hello", false, false, SearchScope::All);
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
    let result = HayroEngine::new().with_document(&path, None, &mut |document| {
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

/// A PDF whose page `n` (1-based) shows the text "marker n end".
fn numbered_pages_pdf(pages: usize) -> Vec<u8> {
    let font = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec();
    let mut bodies: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        Vec::new(),
        font,
    ];
    let mut kids = String::new();
    for page in 0..pages {
        let page_object = 4 + page * 2;
        kids.push_str(&format!("{page_object} 0 R "));
        bodies.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
                page_object + 1
            )
            .into_bytes(),
        );
        let content = format!("BT /F1 12 Tf 20 50 Td (marker {} end) Tj ET", page + 1);
        bodies.push(
            [
                format!(
                    "<< /Length {} >>
stream
",
                    content.len()
                )
                .into_bytes(),
                content.into_bytes(),
                b"
endstream"
                    .to_vec(),
            ]
            .concat(),
        );
    }
    bodies[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>").into_bytes();
    let objects: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    build_pdf(&objects, "")
}

#[test]
fn parallel_search_finds_the_same_hits_as_sequential_search() {
    let pdf = Pdf::new(Arc::new(numbered_pages_pdf(60))).expect("numbered PDF parses");
    let document = HayroDocument::new(&pdf);
    // More pages than SEARCH_PARALLEL_MIN_PAGES, so the first search prefills
    // the cache on several threads.
    let hits = document.search("marker 37 end", false, false, SearchScope::All);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].page_index, 36);
    assert!(
        document.search_pages.borrow().get(59).is_some(),
        "the whole document's text should now be cached"
    );
    // Every page reports its own number once, in page order.
    let all = document.search("marker", false, false, SearchScope::All);
    assert_eq!(all.len(), 60);
    assert!(all.iter().enumerate().all(|(i, hit)| hit.page_index == i));
    // A later search is answered from the cache with the same boxes.
    let again = document.search("marker 37 end", false, false, SearchScope::All);
    assert_eq!(again[0].bounds, hits[0].bounds);
}

#[test]
fn links_are_normalized_to_the_visible_box_not_the_media_origin() {
    // The media box starts at (50, 50): a link rectangle's position must be
    // measured from that corner, not from the origin of user space.
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [50 50 350 450] /Annots [4 0 R] >>",
        b"<< /Type /Annot /Subtype /Link /Rect [50 350 200 450] /A << /S /URI /URI (https://example.com) >> >>",
    ];
    let pdf = Pdf::new(Arc::new(build_pdf(&objects, ""))).expect("parses");
    let document = HayroDocument::new(&pdf);
    let links = rendered(&document, request(0, 300)).links;
    assert_eq!(links.len(), 1);
    let [x0, y0, x1, y1] = links[0].bounds;
    // 300 x 400 visible box; the link covers its top-left 150 x 100.
    assert!(
        (x0 - 0.0).abs() < 1e-4 && (x1 - 0.5).abs() < 1e-4,
        "{:?}",
        links[0].bounds
    );
    assert!(
        (y0 - 0.0).abs() < 1e-4 && (y1 - 0.25).abs() < 1e-4,
        "{:?}",
        links[0].bounds
    );
}

#[test]
fn remote_links_and_empty_outline_titles_are_not_listed() {
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R /Outlines 5 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Annots [4 0 R] >>",
        b"<< /Type /Annot /Subtype /Link /Rect [0 0 50 50] /A << /S /GoToR /F (other.pdf) /D (somewhere) >> >>",
        b"<< /Type /Outlines /First 6 0 R /Last 6 0 R /Count 2 >>",
        b"<< /Title () /Parent 5 0 R /First 7 0 R /Last 7 0 R /Count 1 /Dest [3 0 R /Fit] >>",
        b"<< /Title (Child\r\nentry) /Parent 6 0 R /Dest [3 0 R /Fit] >>",
    ];
    let pdf = Pdf::new(Arc::new(build_pdf(&objects, ""))).expect("parses");
    let document = HayroDocument::new(&pdf);
    assert!(rendered(&document, request(0, 100)).links.is_empty());
    let outline = document.outline();
    assert_eq!(outline.len(), 1, "{outline:?}");
    assert_eq!(outline[0].title, "Child entry");
    // The skipped empty parent still counts as a level.
    assert_eq!(outline[0].depth, 1);
}

#[test]
fn a_file_attachment_icon_is_a_link_that_can_be_saved() {
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Annots [4 0 R] >>",
        b"<< /Type /Annot /Subtype /FileAttachment /Rect [10 10 30 30] /FS << /Type /Filespec /F (note.txt) /EF << /F 5 0 R >> >> >>",
        b"<< /Length 5 >>
stream
hello
endstream",
    ];
    let pdf = Pdf::new(Arc::new(build_pdf(&objects, ""))).expect("parses");
    let document = HayroDocument::new(&pdf);
    let links = rendered(&document, request(0, 100)).links;
    assert_eq!(links.len(), 1, "{links:?}");
    match &links[0].target {
        PdfLinkTarget::PageAttachment { annotation, name } => {
            assert_eq!((*annotation, name.as_str()), (0, "note.txt"));
        }
        other => panic!("not an attachment: {other:?}"),
    }
    let destination = std::env::temp_dir().join("ddpdf-page-attachment-test.txt");
    let name = document
        .save_page_attachment(0, 0, &destination)
        .expect("saves");
    assert_eq!(name, "note.txt");
    assert_eq!(std::fs::read(&destination).expect("reads"), b"hello");
    let _ = std::fs::remove_file(destination);
}

/// A PDF of math-like pages, each exercising a way content can hide near an edge.
fn math_pages_pdf() -> Vec<u8> {
    let font = b"<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >>".to_vec();
    let pages: Vec<String> = vec![
        // 0: ordinary body with margins.
        "BT /F1 12 Tf 90 700 Td (Let f be a continuous function on [a, b].) Tj ET \
         BT /F1 12 Tf 90 680 Td (Then the integral exists and is finite.) Tj ET"
            .to_owned(),
        // 1: a fraction bar, a radical and a tiny superscript far out in the corner.
        "0.6 w 140 500 m 260 500 l S 140 600 m 150 590 l 160 620 l 300 620 l S \
         BT /F1 7 Tf 585 740 Td (2) Tj ET BT /F1 12 Tf 150 520 Td (x + 1) Tj ET"
            .to_owned(),
        // 2: a thin coloured graph with a faint grid, reaching close to the edge.
        "0.2 G 0.25 w 20 100 m 592 100 l S 20 100 m 20 700 l S 0.9 0.2 0.1 RG 0.4 w \
         20 100 m 200 300 l 400 250 l 590 690 l S 0.1 0.3 0.9 RG 30 690 m 300 120 l S"
            .to_owned(),
        // 3: running header, a paragraph of body text and a page number.
        {
            let mut content = String::from("BT /F1 9 Tf 200 770 Td (Chapter 3. Integrals) Tj ET ");
            for line in 0..16 {
                content.push_str(&format!(
                    "BT /F1 12 Tf 80 {} Td (The integral of a continuous function over a closed interval exists.) Tj ET ",
                    650 - line * 16
                ));
            }
            content.push_str("BT /F1 12 Tf 300 30 Td (47) Tj ET");
            content
        },
        // 4: blank.
        String::new(),
    ];
    let mut bodies: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        Vec::new(),
        font,
    ];
    let mut kids = String::new();
    for (index, content) in pages.iter().enumerate() {
        let page_object = 4 + index * 2;
        kids.push_str(&format!("{page_object} 0 R "));
        bodies.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
                page_object + 1
            )
            .into_bytes(),
        );
        bodies.push(
            [
                format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(),
                content.clone().into_bytes(),
                b"\nendstream".to_vec(),
            ]
            .concat(),
        );
    }
    bodies[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes();
    let objects: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    build_pdf(&objects, "")
}

#[test]
fn analysis_never_leaves_ink_outside_the_content_box() {
    let pdf = Pdf::new(Arc::new(math_pages_pdf())).expect("math pages parse");
    let document = HayroDocument::new(&pdf);
    for page_index in 0..4 {
        let bounds = document
            .analyze_content(page_index)
            .unwrap_or_else(|| panic!("page {page_index} has content"));
        let [x0, y0, x1, y1] = bounds.rect;
        assert!(x1 > x0 && y1 > y0, "page {page_index}: {:?}", bounds.rect);
        // Render the whole page at twice the analysis resolution and look for
        // any pixel that differs from white outside the box.
        let page = rendered(&document, request(page_index, 1224));
        let [width, height] = page.image.size;
        let mut stray = 0;
        for (index, pixel) in page.image.pixels.iter().enumerate() {
            let (x, y) = (
                (index % width) as f32 / width as f32,
                (index / width) as f32 / height as f32,
            );
            let outside = x < x0 || x > x1 || y < y0 || y > y1;
            if outside && pixel.to_array()[..3].iter().any(|channel| *channel < 235) {
                stray += 1;
            }
        }
        assert_eq!(
            stray, 0,
            "page {page_index}: {stray} inked pixels outside {:?}",
            bounds.rect
        );
    }
    assert!(
        document.analyze_content(4).is_none(),
        "a blank page has no content"
    );
}

#[test]
fn analysis_separates_the_header_and_page_number_of_a_page() {
    let pdf = Pdf::new(Arc::new(math_pages_pdf())).expect("math pages parse");
    let document = HayroDocument::new(&pdf);
    let bounds = document.analyze_content(3).expect("content");
    // Header near the top and page number at the bottom are inside `rect` but
    // not inside the body.
    assert!(
        bounds.rect[1] < 0.06 && bounds.rect[3] > 0.94,
        "{:?}",
        bounds.rect
    );
    assert!(
        bounds.body[1] > 0.15 && bounds.body[3] < 0.85,
        "{:?}",
        bounds.body
    );
}

/// A page with a 2 × 2 colour image (red, green, blue, yellow) over a white page.
fn photo_pdf() -> Vec<u8> {
    let content = b"q 80 0 0 60 20 20 cm /Im1 Do Q";
    let content_object = [
        format!(
            "<< /Length {} >>
stream
",
            content.len()
        )
        .into_bytes(),
        content.to_vec(),
        b"
endstream"
            .to_vec(),
    ]
    .concat();
    let mut image = b"<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length 12 >>
stream
".to_vec();
    image.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]);
    image.extend_from_slice(
        b"
endstream",
    );
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << /XObject << /Im1 5 0 R >> >> >>",
        &content_object,
        &image,
    ];
    build_pdf(&objects, "")
}

#[test]
fn a_colour_photograph_keeps_its_colours_in_a_dark_mode() {
    with_pdf(photo_pdf(), |document| {
        let pixel = |page: &RenderedPage, x: usize, y: usize| page.image.pixels[y * 200 + x];
        let original = rendered(document, request(0, 200));
        let mut dark = request(0, 200);
        dark.color_mode = ColorMode::SmartDark;
        let kept = rendered(document, dark);
        // Inside the image the pixels are the page's own; the page is dark.
        assert_eq!(pixel(&kept, 30, 25), pixel(&original, 30, 25));
        assert_eq!(pixel(&kept, 90, 70), pixel(&original, 90, 70));
        assert_ne!(pixel(&kept, 5, 5), pixel(&original, 5, 5));
        // Without the option the image is recoloured with the rest.
        dark.color_options.preserve_color_pixels = false;
        let recoloured = rendered(document, dark);
        assert_ne!(pixel(&recoloured, 30, 25), pixel(&original, 30, 25));
    });
}

#[test]
fn trees_that_point_back_at_themselves_and_huge_labels_do_not_hang_or_balloon() {
    let long_prefix = "x".repeat(5000);
    let labels = format!(
        "<< /Nums [0 << /S /A /St 9000000000000000000 /P ({long_prefix}) >>] /Kids [4 0 R 4 0 R] >>"
    );
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R /PageLabels 4 0 R /Names << /EmbeddedFiles 5 0 R >> >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
        labels.as_bytes(),
        b"<< /Kids [5 0 R 5 0 R] >>",
    ];
    let pdf = Pdf::new(Arc::new(build_pdf(&objects, ""))).expect("parses");
    let document = HayroDocument::new(&pdf);
    let started = std::time::Instant::now();
    let page_labels = document.page_labels();
    assert!(document.attachments().is_empty());
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(page_labels.len(), 1);
    assert!(page_labels[0].len() < 100, "{}", page_labels[0].len());
}

#[test]
fn only_a_missing_or_wrong_password_asks_for_one() {
    assert_eq!(
        open_error(LoadPdfError::Decryption(DecryptionError::PasswordProtected)),
        OpenError::NeedsPassword
    );
    for error in [
        LoadPdfError::Invalid,
        LoadPdfError::Decryption(DecryptionError::InvalidEncryption),
        LoadPdfError::Decryption(DecryptionError::UnsupportedAlgorithm),
    ] {
        assert!(matches!(open_error(error), OpenError::Failed(_)));
    }
}

#[test]
fn a_link_left_at_the_foot_of_a_page_lands_at_the_head_of_the_next() {
    // Page 1: two lines of text, a page number, and two links. Page 2 starts
    // with the text the first link means; the second names the middle of the
    // text of page 1 and stays there.
    let stream = |content: &str| {
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        )
        .into_bytes()
    };
    let first = stream(
        "BT /F1 10 Tf 20 700 Td (A line of text that fills the upper part of this page.) Tj \
         0 -600 Td (And the last line of the text, a good way down the page.) Tj \
         180 -60 Td (1) Tj ET",
    );
    let second = stream("BT /F1 10 Tf 20 700 Td (Proposition 2.2. The next page.) Tj ET");
    let page = |content: u8, annotations: &str| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 800] /Contents {content} 0 R \
             /Resources << /Font << /F1 5 0 R >> >> {annotations} >>"
        )
        .into_bytes()
    };
    let (one, two) = (page(6, "/Annots [8 0 R 9 0 R]"), page(7, ""));
    let objects: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
        &one,
        &two,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        &first,
        &second,
        b"<< /Type /Annot /Subtype /Link /Rect [20 700 60 710] /Dest [3 0 R /XYZ 0 80 0] >>",
        b"<< /Type /Annot /Subtype /Link /Rect [80 700 120 710] /Dest [3 0 R /XYZ 0 400 0] >>",
    ];
    with_pdf(build_pdf(&objects, ""), |document| {
        let links = rendered(document, request(0, 100)).links;
        assert!(matches!(links[0].target, PdfLinkTarget::InternalPage(1)));
        let top = links[0].top.expect("a height");
        assert!((0.1..0.15).contains(&top), "{top}");
        assert!(matches!(links[1].target, PdfLinkTarget::InternalPage(0)));
    });
}
