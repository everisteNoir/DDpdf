//! Rasterizing pages and tiles with Hayro.
//!
//! One affine transform maps the page into the requested output raster:
//! the page's own /Rotate and crop (Hayro's initial transform), the user's
//! quarter-turn rotation, scaling to the full raster, optional mirroring, and
//! finally the tile offset. Only `tile.width × tile.height` pixels are ever
//! allocated, so full-page and tile requests share one code path.

use super::{HayroDocument, RenderedPage};
use crate::color::{transform_rgba, ColorOptions, Photos};
use crate::pdf::raster::rgba_into_color_image;
use crate::pdf::{ContentBounds, PdfRenderRequest, PdfTileSpec};
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::{Affine, Point, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, TargetInit};
use hayro::RenderSettings;
use std::time::{Duration, Instant};

/// Largest tile edge the UI requests.
const MAX_TILE_EDGE: i32 = 1024;
/// Most pixels of one raster. A4 at 1600 px wide is about 3.6 million; a page of
/// extreme shape could ask for gigabytes, so anything past this is refused.
const MAX_RASTER_PIXELS: i64 = 150_000_000;

/// The output-raster rectangle to render, in full-page raster pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct RasterWindow {
    pub full_width: i32,
    pub full_height: i32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The page after the reader's rotation and mirroring, and the part of it that
/// is shown (the whole page unless a crop is set). All sizes are in points.
#[derive(Debug, Clone, Copy)]
pub(super) struct PageView {
    /// Page points (displayed with the page's own /Rotate) to rotated, mirrored points.
    pub transform: Affine,
    /// The shown region of the transformed page: `[x0, y0, x1, y1]`.
    pub shown: [f64; 4],
}

impl PageView {
    pub(super) fn new(
        page_size: [f32; 2],
        rotation_quarters: u8,
        mirror: bool,
        crop: Option<[f32; 4]>,
    ) -> Self {
        let width = f64::from(page_size[0]);
        let height = f64::from(page_size[1]);
        // Clockwise quarter turns, each followed by the shift that brings the
        // rotated page back to the positive quadrant.
        let (rotate, out_width) = match rotation_quarters % 4 {
            1 => (Affine::new([0.0, 1.0, -1.0, 0.0, height, 0.0]), height),
            2 => (Affine::new([-1.0, 0.0, 0.0, -1.0, width, height]), width),
            3 => (Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, width]), height),
            _ => (Affine::IDENTITY, width),
        };
        let mirror = if mirror {
            Affine::new([-1.0, 0.0, 0.0, 1.0, out_width, 0.0])
        } else {
            Affine::IDENTITY
        };
        let transform = mirror * rotate;
        let [x0, y0, x1, y1] = crop.unwrap_or([0.0, 0.0, 1.0, 1.0]).map(f64::from);
        let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
            .map(|(x, y)| transform * Point::new(x * width, y * height));
        let shown = corners.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |[left, top, right, bottom], point| {
                [
                    left.min(point.x),
                    top.min(point.y),
                    right.max(point.x),
                    bottom.max(point.y),
                ]
            },
        );
        Self { transform, shown }
    }

    pub(super) fn width(&self) -> f64 {
        self.shown[2] - self.shown[0]
    }

    pub(super) fn height(&self) -> f64 {
        self.shown[3] - self.shown[1]
    }
}

pub(super) fn raster_window(
    request: &PdfRenderRequest,
    page_size: [f32; 2],
) -> Result<RasterWindow, String> {
    let view = PageView::new(
        page_size,
        request.rotation_quarters,
        request.mirror_pages,
        request.crop.map(|crop| crop.rect()),
    );
    let window = match request.tile {
        Some(tile) => {
            let valid = tile.full_width > 0
                && tile.full_height > 0
                && tile.x >= 0
                && tile.y >= 0
                && tile.width > 0
                && tile.height > 0
                && tile.x.saturating_add(tile.width) <= tile.full_width
                && tile.y.saturating_add(tile.height) <= tile.full_height
                && tile.width <= MAX_TILE_EDGE
                && tile.height <= MAX_TILE_EDGE;
            if !valid {
                return Err("Invalid PDF tile geometry".to_owned());
            }
            RasterWindow {
                full_width: tile.full_width,
                full_height: tile.full_height,
                x: tile.x,
                y: tile.y,
                width: tile.width,
                height: tile.height,
            }
        }
        None => {
            // Page views request at least 420 px; sidebar thumbnails ask for 190 px.
            let full_width = request.target_width.max(160);
            let full_height =
                ((view.height() / view.width()) * f64::from(full_width)).round() as i32;
            let full_height = full_height.max(1);
            RasterWindow {
                full_width,
                full_height,
                x: 0,
                y: 0,
                width: full_width,
                height: full_height,
            }
        }
    };
    if window.width > i32::from(u16::MAX)
        || window.height > i32::from(u16::MAX)
        || i64::from(window.width) * i64::from(window.height) > MAX_RASTER_PIXELS
    {
        return Err("Requested page raster is too large".to_owned());
    }
    Ok(window)
}

/// Maps displayed page coordinates (top-left origin, points, after the page's
/// own /Rotate) to pixels of the raster window: rotate, mirror, keep the shown
/// region, scale it to the full raster, then offset to the window (tile).
pub(super) fn page_to_window(
    page_size: [f32; 2],
    rotation_quarters: u8,
    mirror: bool,
    crop: Option<[f32; 4]>,
    window: RasterWindow,
) -> Affine {
    let view = PageView::new(page_size, rotation_quarters, mirror, crop);
    let scale = Affine::scale_non_uniform(
        f64::from(window.full_width) / view.width(),
        f64::from(window.full_height) / view.height(),
    );
    let crop_origin = Affine::translate((-view.shown[0], -view.shown[1]));
    let shift = Affine::translate((-f64::from(window.x), -f64::from(window.y)));
    shift * scale * crop_origin * view.transform
}

/// A tile that takes this long marks its page as expensive to interpret
/// (large images, heavy vector art): Hayro re-decodes and re-draws the whole
/// page for every tile.
const SLOW_TILE: Duration = Duration::from_millis(20);
/// Largest full-page raster kept so that later tiles of an expensive page are
/// cut from it instead of re-interpreting the page (16 M pixels = 64 MiB).
const RASTER_CACHE_MAX_PIXELS: i64 = 16_000_000;

/// Identifies a full-page raster: everything that changes its pixels before recoloring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RasterKey {
    page_index: usize,
    full_width: i32,
    full_height: i32,
    rotation_quarters: u8,
    mirror: bool,
    crop: Option<crate::pdf::CropKey>,
}

pub(super) struct CachedRaster {
    key: RasterKey,
    width: usize,
    /// Opaque RGBA before recoloring.
    rgba: Vec<u8>,
}

impl<'p> HayroDocument<'p> {
    pub(super) fn render_page(&self, request: PdfRenderRequest) -> Result<RenderedPage, String> {
        let page = self
            .page(request.page_index)
            .ok_or_else(|| format!("Could not access page {}", request.page_index + 1))?;
        let page_size = Self::page_size(page);
        let window = raster_window(&request, page_size)?;

        let started = Instant::now();
        let from_cache = match request.tile {
            Some(tile) => self.tile_from_page_raster(page, &request, tile, page_size),
            None => None,
        };
        let mut rgba = match from_cache {
            Some(rgba) => rgba,
            None => {
                let transform = page_to_window(
                    page_size,
                    request.rotation_quarters,
                    request.mirror_pages,
                    request.crop.map(|crop| crop.rect()),
                    window,
                ) * page.initial_transform(true).to_kurbo();
                let rgba = self.rasterize(page, transform, window.width, window.height);
                if request.tile.is_some() && started.elapsed() >= SLOW_TILE {
                    self.heavy_pages.borrow_mut().insert(request.page_index);
                }
                rgba
            }
        };

        let options: ColorOptions = request.color_options.into();
        // Colour photographs are put back as they were, once the page is recoloured.
        let photos = if request.color_mode.keeps_photos() && options.preserve_color_pixels {
            let to_window = page_to_window(
                page_size,
                request.rotation_quarters,
                request.mirror_pages,
                request.crop.map(|crop| crop.rect()),
                window,
            );
            let rects: Vec<[f64; 4]> = self
                .cached_photo_boxes(request.page_index, page)
                .iter()
                .map(|[x0, y0, x1, y1]| {
                    let bounds = to_window.transform_rect_bbox(Rect::new(
                        f64::from(*x0),
                        f64::from(*y0),
                        f64::from(*x1),
                        f64::from(*y1),
                    ));
                    [bounds.x0, bounds.y0, bounds.x1, bounds.y1]
                })
                .collect();
            Photos::keep(&rgba, window.width as usize, &rects)
        } else {
            Photos::default()
        };
        transform_rgba(&mut rgba, request.color_mode, options);
        photos.restore(&mut rgba, window.width as usize);
        let image =
            rgba_into_color_image(window.width as usize, window.height as usize, rgba, true)?;
        let links = if request.tile.is_none() {
            self.page_links(request.page_index, page)
        } else {
            Vec::new()
        };
        Ok(RenderedPage {
            image,
            page_size,
            links,
        })
    }

    /// Finds where the content of a page is: a low-resolution raster plus the
    /// boxes of its glyphs (see `analysis`).
    pub(super) fn analyze_page(&self, page_index: usize) -> Option<ContentBounds> {
        let page = self.page(page_index)?;
        let page_size = Self::page_size(page);
        let width = super::analysis::ANALYSIS_WIDTH;
        let height = ((f64::from(page_size[1]) / f64::from(page_size[0])) * f64::from(width))
            .round()
            .clamp(1.0, f64::from(u16::MAX)) as i32;
        let window = RasterWindow {
            full_width: width,
            full_height: height,
            x: 0,
            y: 0,
            width,
            height,
        };
        let transform = page_to_window(page_size, 0, false, None, window)
            * page.initial_transform(true).to_kurbo();
        let rgba = self.rasterize(page, transform, width, height);
        let [page_width, page_height] = page_size;
        let text_boxes: Vec<[f32; 4]> = self
            .cached_page_glyphs(page_index, page)
            .map(|glyphs| {
                glyphs
                    .iter()
                    .filter(|glyph| !glyph.text.is_blank())
                    .map(|glyph| {
                        let [x0, y0, x1, y1] = glyph.bounds;
                        [
                            x0 / page_width,
                            y0 / page_height,
                            x1 / page_width,
                            y1 / page_height,
                        ]
                    })
                    .collect()
            })
            .unwrap_or_default();
        super::analysis::analyze(&rgba, width as usize, height as usize, &text_boxes)
    }

    /// Rasterizes `transform` into an opaque `width × height` RGBA buffer.
    fn rasterize(&self, page: &'p Page<'p>, transform: Affine, width: i32, height: i32) -> Vec<u8> {
        let mut context = self.context.borrow_mut();
        context.reset_and_resize(width as u16, height as u16);
        hayro::render_into(
            page,
            &self.render_cache,
            &self.settings,
            &RenderSettings::default(),
            &mut context,
            transform,
        );
        context.flush();
        let mut pixmap = Pixmap::new(context.width(), context.height());
        context.render_with(
            &mut pixmap,
            &mut self.resources.borrow_mut(),
            RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );
        // The raster starts as opaque white and everything is drawn over it,
        // so every pixel is opaque and premultiplied equals straight alpha:
        // no conversion pass is needed.
        pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied)
    }

    /// For a page known to be expensive, renders the whole page raster once
    /// and cuts tiles out of it. Returns `None` for ordinary pages and for
    /// rasters too large to keep, which are rendered tile by tile.
    fn tile_from_page_raster(
        &self,
        page: &'p Page<'p>,
        request: &PdfRenderRequest,
        tile: PdfTileSpec,
        page_size: [f32; 2],
    ) -> Option<Vec<u8>> {
        if !self.heavy_pages.borrow().contains(&request.page_index) {
            return None;
        }
        let pixels = i64::from(tile.full_width) * i64::from(tile.full_height);
        if pixels > RASTER_CACHE_MAX_PIXELS
            || tile.full_width > i32::from(u16::MAX)
            || tile.full_height > i32::from(u16::MAX)
        {
            return None;
        }
        let key = RasterKey {
            page_index: request.page_index,
            full_width: tile.full_width,
            full_height: tile.full_height,
            rotation_quarters: request.rotation_quarters % 4,
            mirror: request.mirror_pages,
            crop: request.crop,
        };
        let mut cache = self.page_raster.borrow_mut();
        if cache.as_ref().is_none_or(|cached| cached.key != key) {
            // Drop the previous raster before allocating the next.
            *cache = None;
            let full = RasterWindow {
                full_width: tile.full_width,
                full_height: tile.full_height,
                x: 0,
                y: 0,
                width: tile.full_width,
                height: tile.full_height,
            };
            let transform = page_to_window(
                page_size,
                key.rotation_quarters,
                key.mirror,
                key.crop.map(|crop| crop.rect()),
                full,
            ) * page.initial_transform(true).to_kurbo();
            let rgba = self.rasterize(page, transform, full.width, full.height);
            *cache = Some(CachedRaster {
                key,
                width: full.width as usize,
                rgba,
            });
        }
        let cached = cache.as_ref()?;
        let (x, y) = (tile.x as usize, tile.y as usize);
        let (width, height) = (tile.width as usize, tile.height as usize);
        let mut out = Vec::with_capacity(width * height * 4);
        for row in y..y + height {
            let start = (row * cached.width + x) * 4;
            out.extend_from_slice(cached.rgba.get(start..start + width * 4)?);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hayro::kurbo::Point;

    fn window(full_width: i32, full_height: i32) -> RasterWindow {
        RasterWindow {
            full_width,
            full_height,
            x: 0,
            y: 0,
            width: full_width,
            height: full_height,
        }
    }

    fn assert_maps(transform: Affine, from: (f64, f64), to: (f64, f64)) {
        let point = transform * Point::new(from.0, from.1);
        assert!(
            (point.x - to.0).abs() < 1e-6 && (point.y - to.1).abs() < 1e-6,
            "{from:?} mapped to {point:?}, expected {to:?}"
        );
    }

    #[test]
    fn unrotated_page_scales_to_the_full_raster() {
        let transform = page_to_window([600.0, 800.0], 0, false, None, window(1200, 1600));
        assert_maps(transform, (0.0, 0.0), (0.0, 0.0));
        assert_maps(transform, (600.0, 800.0), (1200.0, 1600.0));
    }

    #[test]
    fn quarter_turns_rotate_clockwise_and_stay_in_the_raster() {
        // The page's top-left corner moves to the top-right after 90°,
        // bottom-right after 180° and bottom-left after 270°.
        let t90 = page_to_window([600.0, 800.0], 1, false, None, window(800, 600));
        assert_maps(t90, (0.0, 0.0), (800.0, 0.0));
        assert_maps(t90, (600.0, 800.0), (0.0, 600.0));
        let t180 = page_to_window([600.0, 800.0], 2, false, None, window(600, 800));
        assert_maps(t180, (0.0, 0.0), (600.0, 800.0));
        let t270 = page_to_window([600.0, 800.0], 3, false, None, window(800, 600));
        assert_maps(t270, (0.0, 0.0), (0.0, 600.0));
        assert_maps(t270, (600.0, 800.0), (800.0, 0.0));
    }

    #[test]
    fn mirroring_and_tile_offset_apply_in_output_pixels() {
        let tile = RasterWindow {
            full_width: 1200,
            full_height: 1600,
            x: 512,
            y: 256,
            width: 256,
            height: 256,
        };
        let plain = page_to_window([600.0, 800.0], 0, false, None, tile);
        assert_maps(plain, (300.0, 200.0), (88.0, 144.0));
        let mirrored = page_to_window([600.0, 800.0], 0, true, None, tile);
        // x = 300 pt -> 600 px -> mirrored 600 px -> minus tile x 512.
        assert_maps(mirrored, (300.0, 200.0), (88.0, 144.0));
        assert_maps(mirrored, (0.0, 0.0), (688.0, -256.0));
    }

    #[test]
    fn full_page_window_keeps_the_rotated_aspect_ratio() {
        let mut request = crate::pdf::PdfRenderRequest {
            generation: 1,
            page_index: 0,
            target_width: 800,
            color_mode: crate::color::ColorMode::Original,
            color_options: crate::pdf::ColorOptionsKey {
                preserve_color_pixels: true,
                text_rgb: [0, 0, 0],
                background_rgb: [255, 255, 255],
            },
            rotation_quarters: 0,
            mirror_pages: false,
            tile: None,
            crop: None,
        };
        let portrait = raster_window(&request, [600.0, 800.0]).unwrap();
        assert_eq!((portrait.width, portrait.height), (800, 1067));
        request.rotation_quarters = 1;
        let landscape = raster_window(&request, [600.0, 800.0]).unwrap();
        assert_eq!((landscape.width, landscape.height), (800, 600));
    }

    #[test]
    fn invalid_tiles_are_rejected() {
        let mut request = crate::pdf::PdfRenderRequest {
            generation: 1,
            page_index: 0,
            target_width: 800,
            color_mode: crate::color::ColorMode::Original,
            color_options: crate::pdf::ColorOptionsKey {
                preserve_color_pixels: true,
                text_rgb: [0, 0, 0],
                background_rgb: [255, 255, 255],
            },
            rotation_quarters: 0,
            mirror_pages: false,
            crop: None,
            tile: Some(crate::pdf::PdfTileSpec {
                full_width: 1000,
                full_height: 1000,
                x: 900,
                y: 0,
                width: 200,
                height: 100,
            }),
        };
        assert!(raster_window(&request, [600.0, 800.0]).is_err());
        request.tile = Some(crate::pdf::PdfTileSpec {
            full_width: 4000,
            full_height: 4000,
            x: 0,
            y: 0,
            width: 2048,
            height: 100,
        });
        assert!(raster_window(&request, [600.0, 800.0]).is_err());
    }

    #[test]
    fn a_raster_of_too_many_pixels_is_refused_whatever_its_sides() {
        let mut request = PdfRenderRequest {
            generation: 1,
            page_index: 0,
            target_width: 1600,
            color_mode: crate::color::ColorMode::Original,
            color_options: crate::pdf::ColorOptionsKey {
                preserve_color_pixels: true,
                text_rgb: [0, 0, 0],
                background_rgb: [255, 255, 255],
            },
            rotation_quarters: 0,
            mirror_pages: false,
            tile: None,
            crop: None,
        };
        // A4 at 1600 px wide is a normal request.
        assert!(raster_window(&request, [595.0, 842.0]).is_ok());
        // Each side is under 65 535, but 60 000 x 60 000 is 14 GB of pixels.
        request.target_width = 60_000;
        assert!(raster_window(&request, [100.0, 100.0]).is_err());
    }

    #[test]
    fn a_crop_is_scaled_to_fill_the_raster_in_every_rotation() {
        // The crop covers page x 150..450 and y 200..400 of a 600 x 800 page.
        let crop = Some([0.25, 0.25, 0.75, 0.5]);
        for (rotation, mirror, size) in [
            (0, false, (300, 200)),
            (1, false, (200, 300)),
            (2, true, (300, 200)),
            (3, false, (200, 300)),
        ] {
            let window = window(size.0, size.1);
            let transform = page_to_window([600.0, 800.0], rotation, mirror, crop, window);
            let corners = [
                (150.0, 200.0),
                (450.0, 200.0),
                (150.0, 400.0),
                (450.0, 400.0),
            ]
            .map(|(x, y)| transform * Point::new(x, y));
            let min_x = corners.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
            let max_x = corners
                .iter()
                .map(|p| p.x)
                .fold(f64::NEG_INFINITY, f64::max);
            let min_y = corners.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
            let max_y = corners
                .iter()
                .map(|p| p.y)
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(
                min_x.abs() < 1e-6
                    && min_y.abs() < 1e-6
                    && (max_x - f64::from(size.0)).abs() < 1e-6
                    && (max_y - f64::from(size.1)).abs() < 1e-6,
                "rotation {rotation} mirror {mirror}: {min_x} {min_y} {max_x} {max_y}"
            );
        }
    }

    #[test]
    fn a_cropped_request_has_the_aspect_ratio_of_the_crop() {
        let mut request = crate::pdf::PdfRenderRequest {
            generation: 1,
            page_index: 0,
            target_width: 600,
            color_mode: crate::color::ColorMode::Original,
            color_options: crate::pdf::ColorOptionsKey {
                preserve_color_pixels: true,
                text_rgb: [0, 0, 0],
                background_rgb: [255, 255, 255],
            },
            rotation_quarters: 0,
            mirror_pages: false,
            tile: None,
            crop: crate::pdf::CropKey::from_rect([0.25, 0.25, 0.75, 0.5]),
        };
        // 300 x 200 pt of a 600 x 800 pt page.
        let window = raster_window(&request, [600.0, 800.0]).unwrap();
        assert_eq!((window.width, window.height), (600, 400));
        request.rotation_quarters = 1;
        let window = raster_window(&request, [600.0, 800.0]).unwrap();
        assert_eq!((window.width, window.height), (600, 900));
    }

    #[test]
    fn view_coordinates_match_where_the_renderer_draws_a_point() {
        // The application places highlights and links with `geometry::to_view`;
        // the renderer draws with `page_to_window`. They must agree for every
        // rotation, mirror and crop.
        let page_size = [600.0_f32, 800.0];
        let crop = [0.1_f32, 0.2, 0.8, 0.9];
        for rotation in 0..4_u8 {
            for mirror in [false, true] {
                let view = PageView::new(page_size, rotation, mirror, Some(crop));
                let (w, h) = (
                    1000,
                    ((view.height() / view.width()) * 1000.0).round() as i32,
                );
                let transform =
                    page_to_window(page_size, rotation, mirror, Some(crop), window(w, h));
                for page_point in [(0.3_f32, 0.4_f32), (0.55, 0.8), (0.12, 0.25)] {
                    let drawn = transform
                        * Point::new(
                            f64::from(page_point.0 * page_size[0]),
                            f64::from(page_point.1 * page_size[1]),
                        );
                    let expected = crate::pdf::geometry::to_view(
                        rotation,
                        mirror,
                        Some(crop),
                        [page_point.0, page_point.1, page_point.0, page_point.1],
                    );
                    assert!(
                        (drawn.x / f64::from(w) - f64::from(expected[0])).abs() < 2e-3
                            && (drawn.y / f64::from(h) - f64::from(expected[1])).abs() < 2e-3,
                        "rotation {rotation} mirror {mirror} point {page_point:?}: drawn ({}, {}) expected {expected:?}",
                        drawn.x / f64::from(w),
                        drawn.y / f64::from(h)
                    );
                }
            }
        }
    }
}
