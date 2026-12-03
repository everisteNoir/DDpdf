//! Unit tests for zoom anchoring, scroll restoration, tiling and cache lookup.

use super::render_cache::{best_cached_resolution, same_render_variant};
use super::{
    restored_continuous_scroll_offset, scroll_offset_after_hand_drag, tile_raster_dimensions,
    visible_tile_specs, zoom_anchor_scroll_offset_at_pointer, RowMetrics, TextureKey,
};
use crate::color::ColorMode;
use crate::pdf::ColorOptionsKey;
use eframe::egui::Vec2;

fn texture_key(target_width: i32, page_index: usize) -> TextureKey {
    TextureKey {
        document_path: std::path::PathBuf::from("document.pdf"),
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
        crop: None,
    }
}

#[test]
fn cached_resolution_reuses_nearest_raster_for_zoom_preview() {
    let requested = texture_key(1800, 2);
    let candidates = [
        texture_key(900, 2),
        texture_key(1600, 2),
        texture_key(2400, 2),
    ];
    let best = best_cached_resolution(&requested, candidates.iter()).unwrap();
    assert_eq!(best.target_width, 1600);
}

#[test]
fn cached_resolution_does_not_cross_document_or_render_variants() {
    let requested = texture_key(1800, 2);
    let mut other_document = texture_key(1600, 2);
    other_document.document_path = std::path::PathBuf::from("other.pdf");
    let other_page = texture_key(1600, 3);
    let mut other_color = texture_key(1600, 2);
    other_color.color_mode = ColorMode::SmartDark;
    let mut other_rotation = texture_key(1600, 2);
    other_rotation.rotation_quarters = 1;
    let mut other_mirror = texture_key(1600, 2);
    other_mirror.mirror_pages = true;
    let candidates = [
        other_document,
        other_page,
        other_color,
        other_rotation,
        other_mirror,
    ];
    assert!(best_cached_resolution(&requested, candidates.iter()).is_none());
    for candidate in &candidates {
        assert!(!same_render_variant(&requested, candidate));
    }
}

#[test]
fn continuous_tab_restore_preserves_page_row_and_fraction_after_resize() {
    let before_resize =
        restored_continuous_scroll_offset(18.0, 12, &RowMetrics::uniform(980.0), 0.35);
    assert_eq!(before_resize, Vec2::new(18.0, 12.0 * 980.0 + 0.35 * 980.0));

    let after_resize =
        restored_continuous_scroll_offset(18.0, 12, &RowMetrics::uniform(1260.0), 0.35);
    assert_eq!(after_resize, Vec2::new(18.0, 12.0 * 1260.0 + 0.35 * 1260.0));
    assert!((after_resize.y / 1260.0 - 12.35).abs() < 0.001);
}

#[test]
fn invalid_row_stride_restores_to_safe_top_position() {
    assert_eq!(
        restored_continuous_scroll_offset(24.0, 5, &RowMetrics::uniform(0.0), 0.7),
        Vec2::new(24.0, 0.0),
    );
}

#[test]
fn continuous_zoom_keeps_the_point_under_the_pointer_fixed() {
    let old_offset = Vec2::new(100.0, 1000.0);
    let pointer = Vec2::new(300.0, 200.0);
    let new_offset = zoom_anchor_scroll_offset_at_pointer(
        old_offset,
        &RowMetrics::uniform(1000.0),
        &RowMetrics::uniform(1250.0),
        700.0,
        875.0,
        pointer,
        Vec2::ZERO,
        900.0,
        800.0,
        1000.0,
    );

    // The point at the cursor was x=350/y=1200 in document space before zoom.
    // After scaling it must still appear at the exact same viewport coordinates.
    let old_margin = 50.0;
    let new_margin = 0.0;
    let old_document_x = old_offset.x + pointer.x - old_margin;
    let new_document_x = new_margin + old_document_x * 1.25;
    assert!((new_document_x - new_offset.x - pointer.x).abs() < 0.01);
    let new_document_y = 1.0 * 1250.0 + 200.0 * 1.25;
    assert!((new_document_y - new_offset.y - pointer.y).abs() < 0.01);
    assert!((new_offset.x - 137.5).abs() < 0.01);
    assert!((new_offset.y - 1300.0).abs() < 0.01);
}

#[test]
fn spread_zoom_preserves_pointer_position_below_fixed_top_inset() {
    let old_offset = Vec2::new(100.0, 900.0);
    let pointer = Vec2::new(300.0, 250.0);
    let origin = Vec2::new(0.0, 20.0);
    let new_offset = zoom_anchor_scroll_offset_at_pointer(
        old_offset,
        &RowMetrics::uniform(1000.0),
        &RowMetrics::uniform(1250.0),
        700.0,
        875.0,
        pointer,
        origin,
        900.0,
        800.0,
        1000.0,
    );
    let old_document_y = old_offset.y + pointer.y - origin.y;
    let row = (old_document_y / 1000.0).floor();
    let within = old_document_y - row * 1000.0;
    let new_document_y = origin.y + row * 1250.0 + within * 1.25;
    assert!((new_document_y - new_offset.y - pointer.y).abs() < 0.01);
    assert!((new_offset.y - 1182.5).abs() < 0.01);
}

#[test]
fn zoom_anchor_accounts_for_centering_margin_when_page_fits_viewport() {
    let old_offset = Vec2::ZERO;
    let pointer = Vec2::new(450.0, 200.0);
    let new_offset = zoom_anchor_scroll_offset_at_pointer(
        old_offset,
        &RowMetrics::uniform(1000.0),
        &RowMetrics::uniform(1250.0),
        600.0,
        750.0,
        pointer,
        Vec2::ZERO,
        900.0,
        600.0,
        750.0,
    );
    // Old/new margins are 150/75. The point below the cursor remains anchored.
    let old_document_x = pointer.x - 150.0;
    let new_document_x = 75.0 + old_document_x * 1.25;
    assert!((new_document_x - new_offset.x - pointer.x).abs() < 0.01);
}

#[test]
fn zoom_anchor_preserves_pointer_with_fixed_page_pan_offset() {
    let pointer = Vec2::new(320.0, 180.0);
    let fixed_origin = Vec2::new(35.0, 12.0);
    let old_offset = Vec2::new(40.0, 700.0);
    let new_offset = zoom_anchor_scroll_offset_at_pointer(
        old_offset,
        &RowMetrics::uniform(900.0),
        &RowMetrics::uniform(1125.0),
        650.0,
        812.5,
        pointer,
        fixed_origin,
        900.0,
        650.0,
        812.5,
    );

    let old_margin = fixed_origin.x + (900.0 - 650.0) * 0.5;
    let new_margin = fixed_origin.x + (900.0 - 812.5) * 0.5;
    let old_point_x = old_offset.x + pointer.x - old_margin;
    let new_point_x = new_margin + old_point_x * 1.25;
    assert!((new_point_x - new_offset.x - pointer.x).abs() < 0.01);

    let old_point_y = old_offset.y + pointer.y - fixed_origin.y;
    let row = (old_point_y / 900.0).floor();
    let within = old_point_y - row * 900.0;
    let new_point_y = fixed_origin.y + row * 1125.0 + within * 1.25;
    assert!((new_point_y - new_offset.y - pointer.y).abs() < 0.01);
}

#[test]
fn hand_drag_moves_the_document_with_the_pointer() {
    let current = Vec2::new(240.0, 900.0);
    let pointer_delta = Vec2::new(30.0, -45.0);
    assert_eq!(
        scroll_offset_after_hand_drag(current, pointer_delta),
        Vec2::new(210.0, 945.0),
    );
    assert_eq!(
        scroll_offset_after_hand_drag(Vec2::ZERO, Vec2::new(-50.0, 25.0)),
        Vec2::new(50.0, 0.0),
    );
}

#[test]
fn invalid_zoom_geometry_leaves_scroll_offset_unchanged() {
    let old_offset = Vec2::new(30.0, 400.0);
    assert_eq!(
        zoom_anchor_scroll_offset_at_pointer(
            old_offset,
            &RowMetrics::uniform(0.0),
            &RowMetrics::uniform(900.0),
            700.0,
            900.0,
            Vec2::new(10.0, 20.0),
            Vec2::ZERO,
            800.0,
            700.0,
            900.0,
        ),
        old_offset,
    );
}
#[test]
fn tile_raster_dimensions_keep_page_aspect_and_bound_extreme_dimensions() {
    let (width, height) = tile_raster_dimensions(8000, 1.0 / 1.414);
    assert_eq!(width, 8000);
    assert!(height <= 16_000);
    assert!((width as f32 / height as f32 - 1.0 / 1.414).abs() < 0.002);

    let (width, height) = tile_raster_dimensions(9000, 0.1);
    assert!(width <= 16_000 && height <= 16_000);
    assert!((width as f32 / height as f32 - 0.1).abs() < 0.002);
}

#[test]
fn visible_tiles_include_only_cells_intersecting_the_viewport() {
    let page = eframe::egui::Rect::from_min_max(
        eframe::egui::pos2(0.0, 0.0),
        eframe::egui::pos2(1024.0, 1024.0),
    );
    let viewport = eframe::egui::Rect::from_min_max(
        eframe::egui::pos2(510.0, 0.0),
        eframe::egui::pos2(1024.0, 510.0),
    );
    let tiles = visible_tile_specs(page, viewport, 1024, 1024, 512);
    assert_eq!(tiles.len(), 2);
    assert!(tiles.iter().all(|tile| tile.x == 0 || tile.x == 512));
    assert!(tiles.iter().all(|tile| tile.y == 0));
    assert!(tiles.iter().all(|tile| tile.width > 0 && tile.height > 0));
}

#[test]
fn visible_tiles_prioritize_the_center_of_the_viewport() {
    let page = eframe::egui::Rect::from_min_max(
        eframe::egui::pos2(0.0, 0.0),
        eframe::egui::pos2(2048.0, 2048.0),
    );
    let viewport = eframe::egui::Rect::from_min_max(
        eframe::egui::pos2(700.0, 700.0),
        eframe::egui::pos2(1300.0, 1300.0),
    );
    let tiles = visible_tile_specs(page, viewport, 2048, 2048, 512);
    assert!(!tiles.is_empty());
    assert_eq!((tiles[0].x, tiles[0].y), (512, 512));
}

#[test]
fn completely_offscreen_page_does_not_schedule_tiles() {
    let page = eframe::egui::Rect::from_min_max(
        eframe::egui::pos2(0.0, 1500.0),
        eframe::egui::pos2(800.0, 2600.0),
    );
    let viewport = eframe::egui::Rect::from_min_max(
        eframe::egui::pos2(0.0, 0.0),
        eframe::egui::pos2(800.0, 800.0),
    );
    assert!(visible_tile_specs(page, viewport, 1600, 2200, 512).is_empty());
}

#[test]
fn small_pages_are_rendered_finer_when_fine_strokes_are_preserved() {
    use super::render_oversample;
    // Off: the fixed factor of before.
    assert_eq!(render_oversample(false, 300.0), 1.15);
    assert_eq!(render_oversample(false, 3000.0), 1.15);
    // On: finer when the page is shown small, never below the fixed factor,
    // never above 1.5, and falling smoothly in between.
    assert_eq!(render_oversample(true, 0.0), 1.5);
    assert!(render_oversample(true, 600.0) > render_oversample(true, 900.0));
    assert_eq!(render_oversample(true, 1500.0), 1.15);
    assert_eq!(render_oversample(true, 9000.0), 1.15);
}

#[test]
fn rows_of_different_heights_are_found_by_position() {
    // A short band, two tall columns, a short band.
    let rows = RowMetrics::variable([300.0, 1200.0, 1200.0, 300.0].into_iter());
    assert!(rows.is_valid());
    assert_eq!(rows.top(2), 1500.0);
    assert_eq!(rows.height(1), 1200.0);
    assert_eq!(rows.total(4), 3000.0);
    assert_eq!(rows.row_at(0.0), (0, 0.0));
    assert_eq!(rows.row_at(299.0), (0, 299.0));
    assert_eq!(rows.row_at(300.0), (1, 0.0));
    assert_eq!(rows.row_at(2750.0), (3, 50.0));
    // Past the end is the last row.
    assert_eq!(rows.row_at(9999.0).0, 3);
}

#[test]
fn a_zoom_keeps_the_row_and_the_place_in_it_when_rows_differ() {
    let old = RowMetrics::variable([300.0, 1200.0, 300.0].into_iter());
    let new = RowMetrics::variable([450.0, 1800.0, 450.0].into_iter());
    // 600 px down is 300 px into the tall row; the view is 1.5 times larger.
    let offset = zoom_anchor_scroll_offset_at_pointer(
        Vec2::new(0.0, 600.0),
        &old,
        &new,
        800.0,
        1200.0,
        Vec2::ZERO,
        Vec2::ZERO,
        800.0,
        800.0,
        1200.0,
    );
    assert!(
        (offset.y - (450.0 + 300.0 * 1.5)).abs() < 0.01,
        "{offset:?}"
    );
    let restored = restored_continuous_scroll_offset(0.0, 1, &new, 0.5);
    assert_eq!(restored.y, 450.0 + 900.0);
}
