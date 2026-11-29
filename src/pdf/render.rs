//! Rendering pages and tiles to RGBA bitmaps and egui images.

use super::*;

pub(super) const TILE_RENDER_UNSUPPORTED_FORM_WIDGETS: &str = "DDPDF_TILE_UNSUPPORTED_FORM_WIDGETS";

/// Raster output and clickable link areas produced by rendering one PDF page or tile.
pub(super) type RenderedPageData = (ColorImage, [f32; 2], Vec<PdfLinkArea>);

pub(super) fn render_page(
    document: &PdfDocument<'_>,
    request: PdfRenderRequest,
) -> Result<RenderedPageData, String> {
    let page_number = u16::try_from(request.page_index)
        .map_err(|_| "Page index exceeds PDFium's page-number range".to_owned())?;
    let page = document.pages().get(page_number).map_err(|error| {
        format!(
            "Could not access page {}: {error:?}",
            request.page_index + 1
        )
    })?;
    let page_size = [page.width().value.max(1.0), page.height().value.max(1.0)];

    if let Some(tile) = request.tile {
        return render_page_tile(&page, request, tile, page_size);
    }

    // Reverse byte order makes PDFium write RGBA directly, so `as_rgba_bytes`
    // returns its single buffer copy instead of copying again to swap channels.
    let mut render_config = PdfRenderConfig::new()
        // Page views request at least 420 px; sidebar thumbnails ask for 190 px
        // and are rendered at that size instead of being inflated to 320 px.
        .set_target_width(request.target_width.max(160))
        .set_reverse_byte_order(true);
    let rotation = match request.rotation_quarters % 4 {
        1 => Some(PdfPageRenderRotation::Degrees90),
        2 => Some(PdfPageRenderRotation::Degrees180),
        3 => Some(PdfPageRenderRotation::Degrees270),
        _ => None,
    };
    if let Some(rotation) = rotation {
        render_config = render_config.rotate(rotation, true);
    }
    if request.mirror_pages {
        // PDFium applies transformations at render time; the source document remains unchanged.
        render_config = render_config.flip_horizontally().map_err(|error| {
            format!(
                "Could not mirror page {}: {error:?}",
                request.page_index + 1
            )
        })?;
    }
    let bitmap = page.render_with_config(&render_config).map_err(|error| {
        format!(
            "Could not render page {}: {error:?}",
            request.page_index + 1
        )
    })?;

    let width = bitmap.width() as usize;
    let height = bitmap.height() as usize;
    if width == 0 || height == 0 {
        return Err("PDFium returned an empty page bitmap".to_owned());
    }

    let links = collect_page_links(&page);
    let mut rgba = bitmap.as_rgba_bytes();
    drop(bitmap);
    transform_rgba(&mut rgba, request.color_mode, request.color_options.into());
    Ok((
        rgba_into_color_image(width, height, rgba)?,
        page_size,
        links,
    ))
}

pub(super) fn tile_output_matrix(
    page_width: f32,
    page_height: f32,
    full_width: i32,
    full_height: i32,
    rotation_quarters: u8,
    offset_x: i32,
    offset_y: i32,
) -> Result<PdfMatrix, String> {
    if !page_width.is_finite()
        || !page_height.is_finite()
        || page_width <= 0.0
        || page_height <= 0.0
        || full_width <= 0
        || full_height <= 0
    {
        return Err("Invalid page or raster dimensions for tile rendering".to_owned());
    }

    // PdfMatrix composes these calls so the translation vector is rotated too.
    // Therefore the pre-rotation offsets differ from PdfRenderConfig's internal
    // page-origin shifts: choose the inverse-rotated vector that moves the
    // rotated page's bounding box back to the positive raster quadrant.
    //
    // With clockwise PDF-space rotations:
    //   90:  (x, y) -> ( y, -x), so (-page_width, 0) becomes (0, page_width).
    //   180: (x, y) -> (-x, -y), so (-page_width, -page_height) becomes
    //        (page_width, page_height).
    //   270: (x, y) -> (-y, x), so (0, -page_height) becomes
    //        (page_height, 0).
    // These offsets keep all four rotated page corners inside the full raster
    // before the final tile-pixel translation is applied.
    let (delta_x, delta_y, rotated_width, rotated_height, degrees) = match rotation_quarters % 4 {
        1 => (-page_width, 0.0, page_height, page_width, 90.0),
        2 => (-page_width, -page_height, page_width, page_height, 180.0),
        3 => (0.0, -page_height, page_height, page_width, 270.0),
        _ => (0.0, 0.0, page_width, page_height, 0.0),
    };
    let scale_x = full_width as f32 / rotated_width;
    let scale_y = full_height as f32 / rotated_height;
    if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
        return Err("Invalid scale for PDF tile rendering".to_owned());
    }

    let mut matrix = PdfMatrix::identity();
    if delta_x != 0.0 || delta_y != 0.0 {
        matrix = matrix
            .translate(PdfPoints::new(delta_x), PdfPoints::new(delta_y))
            .map_err(|error| format!("Could not position PDF tile transform: {error:?}"))?;
    }
    if degrees != 0.0 {
        matrix = matrix
            .rotate_clockwise_degrees(degrees)
            .map_err(|error| format!("Could not rotate PDF tile transform: {error:?}"))?;
    }

    // Tile translation is appended after rotation and scaling, so its values
    // are in output pixels rather than PDF points.
    matrix = matrix
        .scale(scale_x, scale_y)
        .and_then(|matrix| {
            matrix.translate(
                PdfPoints::new(-(offset_x as f32)),
                PdfPoints::new(-(offset_y as f32)),
            )
        })
        .map_err(|error| format!("Could not scale PDF tile transform: {error:?}"))?;

    Ok(matrix)
}

pub(super) fn render_page_tile(
    page: &PdfPage<'_>,
    request: PdfRenderRequest,
    tile: PdfTileSpec,
    page_size: [f32; 2],
) -> Result<RenderedPageData, String> {
    let valid = tile.full_width > 0
        && tile.full_height > 0
        && tile.x >= 0
        && tile.y >= 0
        && tile.width > 0
        && tile.height > 0
        && tile.x.saturating_add(tile.width) <= tile.full_width
        && tile.y.saturating_add(tile.height) <= tile.full_height
        && tile.width <= 1024
        && tile.height <= 1024;
    if !valid {
        return Err("Invalid PDF tile geometry".to_owned());
    }

    // Pdfium can render form widgets with its ordinary full-page pipeline, but
    // the custom matrix+clip pipeline used for partial bitmaps disables form
    // data. Keep the low-resolution full-page preview for such pages instead
    // of painting opaque high-resolution tiles over visible widget appearances.
    if page
        .annotations()
        .iter()
        .any(|annotation| annotation.as_form_field().is_some())
    {
        return Err(TILE_RENDER_UNSUPPORTED_FORM_WIDGETS.to_owned());
    }

    // A mirrored tile maps to the corresponding horizontal source rectangle,
    // then only this small tile buffer is flipped in memory. This preserves the
    // displayed-coordinate tile grid without mutating the source PDF page.
    let source_x = if request.mirror_pages {
        tile.full_width - tile.x - tile.width
    } else {
        tile.x
    };
    let mut bitmap = PdfBitmap::empty(
        tile.width,
        tile.height,
        PdfBitmapFormat::BGRA,
        page.bindings(),
    )
    .map_err(|error| format!("Could not allocate tile bitmap: {error:?}"))?;

    // pdfium-render 0.8.37 (PDFium API 7543) predates PdfRenderConfig::set_origin(),
    // which was added in 0.9.3. Use the matrix + clipping APIs already available
    // in 0.8.37. PDFium writes directly into the small tile bitmap; no full-size
    // high-resolution page bitmap is allocated.
    let matrix = tile_output_matrix(
        page.width().value,
        page.height().value,
        tile.full_width,
        tile.full_height,
        request.rotation_quarters,
        source_x,
        tile.y,
    )?;

    let config = PdfRenderConfig::new()
        .set_fixed_size(tile.full_width, tile.full_height)
        .reset_matrix(matrix)
        .map_err(|error| format!("Could not apply PDF tile transform: {error:?}"))?
        .clip(0, 0, tile.width, tile.height)
        .set_reverse_byte_order(true);
    page.render_into_bitmap_with_config(&mut bitmap, &config)
        .map_err(|error| format!("Could not render PDF tile: {error:?}"))?;

    let width = bitmap.width() as usize;
    let height = bitmap.height() as usize;
    let mut rgba = bitmap.as_rgba_bytes();
    drop(bitmap);
    if request.mirror_pages {
        flip_rgba_horizontally(&mut rgba, width, height);
    }
    transform_rgba(&mut rgba, request.color_mode, request.color_options.into());
    Ok((
        rgba_into_color_image(width, height, rgba)?,
        page_size,
        Vec::new(),
    ))
}

/// Turns an unmultiplied RGBA buffer into an egui image, reusing the buffer's
/// allocation instead of building a second full-size pixel vector.
pub(super) fn rgba_into_color_image(
    width: usize,
    height: usize,
    mut rgba: Vec<u8>,
) -> Result<ColorImage, String> {
    if width == 0 || height == 0 || rgba.len() != width.saturating_mul(height).saturating_mul(4) {
        return Err("Renderer returned an invalid bitmap".to_owned());
    }
    // egui stores premultiplied alpha. Rendered pages are normally opaque, where
    // both forms are identical, so only translucent pixels need rewriting.
    for pixel in rgba.chunks_exact_mut(4) {
        if pixel[3] != u8::MAX {
            let premultiplied =
                Color32::from_rgba_unmultiplied(pixel[0], pixel[1], pixel[2], pixel[3]);
            pixel.copy_from_slice(&premultiplied.to_array());
        }
    }
    Ok(ColorImage {
        size: [width, height],
        pixels: bytes_into_color32(rgba),
    })
}

pub(super) fn bytes_into_color32(bytes: Vec<u8>) -> Vec<Color32> {
    debug_assert_eq!(bytes.len() % 4, 0);
    // `Color32` is four `u8`s with alignment 1, so bytemuck can reuse the
    // allocation whenever its capacity is a whole number of pixels.
    bytemuck::allocation::try_cast_vec(bytes).unwrap_or_else(|(_, bytes)| {
        bytes
            .chunks_exact(4)
            .map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3]))
            .collect()
    })
}

pub(super) fn flip_rgba_horizontally(rgba: &mut [u8], width: usize, height: usize) {
    let Some(row_bytes) = width.checked_mul(4) else {
        return;
    };
    if rgba.len() != row_bytes.saturating_mul(height) {
        return;
    }
    for row in rgba.chunks_exact_mut(row_bytes) {
        for x in 0..(width / 2) {
            let left = x * 4;
            let right = (width - 1 - x) * 4;
            for channel in 0..4 {
                row.swap(left + channel, right + channel);
            }
        }
    }
}

pub(super) fn collect_page_links(page: &PdfPage<'_>) -> Vec<PdfLinkArea> {
    let width = page.width().value.max(1.0);
    let height = page.height().value.max(1.0);
    let mut result = Vec::new();

    for link in page.links().iter() {
        let Ok(rect) = link.rect() else {
            continue;
        };
        let target = if let Some(destination) = link.destination() {
            destination
                .page_index()
                .ok()
                .map(usize::from)
                .map(PdfLinkTarget::InternalPage)
        } else {
            link.action().and_then(|action| match action {
                PdfAction::Uri(uri) => uri.uri().ok().and_then(|uri| {
                    let safe = uri.starts_with("https://")
                        || uri.starts_with("http://")
                        || uri.starts_with("mailto:");
                    safe.then_some(PdfLinkTarget::ExternalUri(uri))
                }),
                _ => None,
            })
        };
        let Some(target) = target else {
            continue;
        };

        let x0 = (rect.left().value / width).clamp(0.0, 1.0);
        let x1 = (rect.right().value / width).clamp(0.0, 1.0);
        let y0 = (1.0 - rect.top().value / height).clamp(0.0, 1.0);
        let y1 = (1.0 - rect.bottom().value / height).clamp(0.0, 1.0);
        if x1 > x0 && y1 > y0 {
            result.push(PdfLinkArea {
                bounds: [x0, y0, x1, y1],
                target,
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_matrix_maps_unrotated_page_to_full_raster_then_offsets_tile() {
        let matrix = super::tile_output_matrix(600.0, 800.0, 1200, 1600, 0, 512, 256)
            .expect("valid tile matrix");
        let (left_top_x, left_top_y) =
            matrix.apply_to_points(PdfPoints::new(0.0), PdfPoints::new(0.0));
        let (right_bottom_x, right_bottom_y) =
            matrix.apply_to_points(PdfPoints::new(600.0), PdfPoints::new(800.0));
        assert!((left_top_x.value + 512.0).abs() < 0.01);
        assert!((left_top_y.value + 256.0).abs() < 0.01);
        assert!((right_bottom_x.value - 688.0).abs() < 0.01);
        assert!((right_bottom_y.value - 1344.0).abs() < 0.01);
    }

    #[test]
    fn tile_matrix_preserves_raster_bounds_for_all_quarter_turns() {
        for rotation in 0..4 {
            let matrix = super::tile_output_matrix(600.0, 800.0, 1600, 1200, rotation, 300, 200)
                .expect("valid rotated tile matrix");
            let corners = [(0.0, 0.0), (600.0, 0.0), (0.0, 800.0), (600.0, 800.0)];
            let mapped: Vec<_> = corners
                .iter()
                .map(|(x, y)| matrix.apply_to_points(PdfPoints::new(*x), PdfPoints::new(*y)))
                .collect();
            let min_x = mapped
                .iter()
                .map(|point| point.0.value)
                .fold(f32::INFINITY, f32::min);
            let max_x = mapped
                .iter()
                .map(|point| point.0.value)
                .fold(f32::NEG_INFINITY, f32::max);
            let min_y = mapped
                .iter()
                .map(|point| point.1.value)
                .fold(f32::INFINITY, f32::min);
            let max_y = mapped
                .iter()
                .map(|point| point.1.value)
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(
                (min_x + 300.0).abs() < 0.1,
                "rotation {rotation}: min_x={min_x}"
            );
            assert!(
                (max_x - 1300.0).abs() < 0.1,
                "rotation {rotation}: max_x={max_x}"
            );
            assert!(
                (min_y + 200.0).abs() < 0.1,
                "rotation {rotation}: min_y={min_y}"
            );
            assert!(
                (max_y - 1000.0).abs() < 0.1,
                "rotation {rotation}: max_y={max_y}"
            );
        }
    }

    #[test]
    fn tile_matrix_rejects_invalid_geometry() {
        assert!(super::tile_output_matrix(0.0, 800.0, 1200, 1600, 0, 0, 0).is_err());
        assert!(super::tile_output_matrix(600.0, 800.0, 0, 1600, 0, 0, 0).is_err());
    }

    #[test]
    fn horizontal_tile_flip_swaps_complete_rgba_pixels() {
        let mut pixels = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        super::flip_rgba_horizontally(&mut pixels, 3, 1);
        assert_eq!(pixels, vec![9, 10, 11, 12, 5, 6, 7, 8, 1, 2, 3, 4]);
    }

    #[test]
    fn opaque_rgba_becomes_color_image_unchanged() {
        let rgba = vec![10, 20, 30, 255, 40, 50, 60, 255];
        let image = super::rgba_into_color_image(2, 1, rgba).unwrap();
        assert_eq!(image.size, [2, 1]);
        assert_eq!(
            image.pixels,
            vec![
                eframe::egui::Color32::from_rgb(10, 20, 30),
                eframe::egui::Color32::from_rgb(40, 50, 60),
            ]
        );
    }

    #[test]
    fn translucent_rgba_is_premultiplied() {
        let image = super::rgba_into_color_image(1, 1, vec![200, 100, 50, 128]).unwrap();
        assert_eq!(
            image.pixels[0],
            eframe::egui::Color32::from_rgba_unmultiplied(200, 100, 50, 128)
        );
    }

    #[test]
    fn rgba_with_wrong_length_is_rejected() {
        assert!(super::rgba_into_color_image(2, 2, vec![0; 12]).is_err());
        assert!(super::rgba_into_color_image(0, 1, Vec::new()).is_err());
    }

    #[test]
    fn spare_capacity_falls_back_to_copy() {
        let mut bytes = Vec::with_capacity(11);
        bytes.extend_from_slice(&[1, 2, 3, 255, 4, 5, 6, 255]);
        let pixels = super::bytes_into_color32(bytes);
        assert_eq!(
            pixels,
            vec![
                eframe::egui::Color32::from_rgb(1, 2, 3),
                eframe::egui::Color32::from_rgb(4, 5, 6),
            ]
        );
    }
}
