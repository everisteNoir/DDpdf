//! Rasterizing pages and tiles with Hayro.
//!
//! One affine transform maps the page into the requested output raster:
//! the page's own /Rotate and crop (Hayro's initial transform), the user's
//! quarter-turn rotation, scaling to the full raster, optional mirroring, and
//! finally the tile offset. Only `tile.width × tile.height` pixels are ever
//! allocated, so full-page and tile requests share one code path.

use super::{HayroDocument, RenderError, RenderedPage};
use crate::color::transform_rgba;
use crate::pdf::raster::rgba_into_color_image_hinted;
use crate::pdf::{PdfRenderRequest, PdfTileSpec};
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, TargetInit};
use hayro::RenderSettings;
use std::time::{Duration, Instant};

/// Largest tile edge the UI requests; matches the PDFium backend's limit.
const MAX_TILE_EDGE: i32 = 1024;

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

pub(super) fn raster_window(
    request: &PdfRenderRequest,
    page_size: [f32; 2],
) -> Result<RasterWindow, String> {
    let [width, height] = page_size;
    let (out_width, out_height) = if request.rotation_quarters % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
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
            let full_height = ((out_height / out_width) * full_width as f32).round() as i32;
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
    if window.width > i32::from(u16::MAX) || window.height > i32::from(u16::MAX) {
        return Err("Requested page raster is too large".to_owned());
    }
    Ok(window)
}

/// Maps displayed page coordinates (top-left origin, points, after the page's
/// own /Rotate) to pixels of the raster window.
pub(super) fn page_to_window(
    page_size: [f32; 2],
    rotation_quarters: u8,
    mirror: bool,
    window: RasterWindow,
) -> Affine {
    let width = f64::from(page_size[0]);
    let height = f64::from(page_size[1]);
    // Clockwise quarter turns, each followed by the shift that brings the
    // rotated page back to the positive quadrant.
    let (rotate, out_width, out_height) = match rotation_quarters % 4 {
        1 => (
            Affine::new([0.0, 1.0, -1.0, 0.0, height, 0.0]),
            height,
            width,
        ),
        2 => (
            Affine::new([-1.0, 0.0, 0.0, -1.0, width, height]),
            width,
            height,
        ),
        3 => (
            Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, width]),
            height,
            width,
        ),
        _ => (Affine::IDENTITY, width, height),
    };
    let full_width = f64::from(window.full_width);
    let full_height = f64::from(window.full_height);
    let scale = Affine::scale_non_uniform(full_width / out_width, full_height / out_height);
    let mirror = if mirror {
        Affine::new([-1.0, 0.0, 0.0, 1.0, full_width, 0.0])
    } else {
        Affine::IDENTITY
    };
    let shift = Affine::translate((-f64::from(window.x), -f64::from(window.y)));
    shift * mirror * scale * rotate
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
}

pub(super) struct CachedRaster {
    key: RasterKey,
    width: usize,
    /// Opaque RGBA before recoloring.
    rgba: Vec<u8>,
}

impl<'p> HayroDocument<'p> {
    pub(super) fn render_page(
        &self,
        request: PdfRenderRequest,
    ) -> Result<RenderedPage, RenderError> {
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
                    window,
                ) * page.initial_transform(true).to_kurbo();
                let rgba = self.rasterize(page, transform, window.width, window.height);
                if request.tile.is_some() && started.elapsed() >= SLOW_TILE {
                    self.heavy_pages.borrow_mut().insert(request.page_index);
                }
                rgba
            }
        };

        transform_rgba(&mut rgba, request.color_mode, request.color_options.into());
        let image = rgba_into_color_image_hinted(
            window.width as usize,
            window.height as usize,
            rgba,
            true,
        )?;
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
            let transform = page_to_window(page_size, key.rotation_quarters, key.mirror, full)
                * page.initial_transform(true).to_kurbo();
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
        let transform = page_to_window([600.0, 800.0], 0, false, window(1200, 1600));
        assert_maps(transform, (0.0, 0.0), (0.0, 0.0));
        assert_maps(transform, (600.0, 800.0), (1200.0, 1600.0));
    }

    #[test]
    fn quarter_turns_rotate_clockwise_and_stay_in_the_raster() {
        // The page's top-left corner moves to the top-right after 90°,
        // bottom-right after 180° and bottom-left after 270°.
        let t90 = page_to_window([600.0, 800.0], 1, false, window(800, 600));
        assert_maps(t90, (0.0, 0.0), (800.0, 0.0));
        assert_maps(t90, (600.0, 800.0), (0.0, 600.0));
        let t180 = page_to_window([600.0, 800.0], 2, false, window(600, 800));
        assert_maps(t180, (0.0, 0.0), (600.0, 800.0));
        let t270 = page_to_window([600.0, 800.0], 3, false, window(800, 600));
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
        let plain = page_to_window([600.0, 800.0], 0, false, tile);
        assert_maps(plain, (300.0, 200.0), (88.0, 144.0));
        let mirrored = page_to_window([600.0, 800.0], 0, true, tile);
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
}
