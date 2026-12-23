//! Text extraction for the Hayro backend.
//!
//! A drawing device records every glyph Hayro's interpreter shows, with its
//! Unicode text and a box in displayed page coordinates (points, top-left
//! origin). `layout` then turns glyphs into a character stream with spaces and
//! line breaks inferred from glyph positions, which is what search, selection
//! and text export consume.

use super::HayroDocument;
use crate::math::{FontInfo, GlyphText, RawGlyph};
use crate::pdf::doc_types::normalized_rect_to_absolute;
use hayro::hayro_interpret::font::{Glyph, GlyphRun, PositionedGlyph};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::hayro_syntax::object::{Array, Dict, Name};
use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, RenderContent, SoftMask,
};
use hayro::kurbo::{Affine, BezPath, Point, Rect};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Glyph outlines use 1000 units per em. A box from the descender to the
/// ascender of a typical Latin font covers this vertical range.
const GLYPH_BOTTOM: f64 = -200.0;
const GLYPH_TOP: f64 = 800.0;
/// Advance used when a font does not report one.
const DEFAULT_ADVANCE: f64 = 500.0;
/// The smallest text size a Type3 font is taken to have, in points.
const MIN_TEXT_SIZE: f64 = 4.0;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PageGlyph {
    pub text: GlyphText,
    /// `[left, top, right, bottom]` in displayed page points.
    pub bounds: [f32; 4],
}

#[derive(Default)]
struct TextCollector {
    glyphs: Vec<PageGlyph>,
}

impl<'a> Device<'a> for TextCollector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        let glyphs = collect_run(run, &props);
        // Fill+stroke text shows each glyph twice; record it once.
        if matches!(mode, DrawMode::Stroke(_))
            && !glyphs.is_empty()
            && self.glyphs.ends_with(&glyphs)
        {
            return;
        }
        self.glyphs.extend(glyphs);
    }
}

/// The text, box (displayed page points) and font size of one glyph, or
/// `None` for a glyph that shows nothing readable.
fn glyph_box(
    positioned: &PositionedGlyph<'_>,
    props: &DrawProps<'_>,
) -> Option<(GlyphText, Rect, f32)> {
    let text = match positioned.as_unicode()? {
        BfString::Char(character) => GlyphText::Char(character),
        BfString::String(text) => GlyphText::new(text)?,
    };
    let glyph: &Glyph<'_> = positioned;
    let advance = match glyph {
        Glyph::Outline(outline) => outline.advance_width(),
        Glyph::Type3(type3) => type3.advance_width(),
    }
    .map(f64::from)
    .filter(|advance| advance.is_finite() && *advance > 0.0)
    .unwrap_or(DEFAULT_ADVANCE);
    let transform = props.transform * positioned.transform();
    // Outline fonts are scaled to 1000 units to the em; a Type3 font draws in
    // whatever units its font matrix undoes (often 100000 to the em).
    let em = match glyph {
        Glyph::Outline(_) => 1000.0,
        Glyph::Type3(_) => type3_em(&transform),
    };
    let (bottom, top) = (GLYPH_BOTTOM * em / 1000.0, GLYPH_TOP * em / 1000.0);
    let corners = [
        Point::new(0.0, bottom),
        Point::new(advance, bottom),
        Point::new(0.0, top),
        Point::new(advance, top),
    ]
    .map(|corner| transform * corner);
    let bounds = corners
        .iter()
        .skip(1)
        .fold(Rect::from_points(corners[0], corners[0]), |rect, point| {
            rect.union_pt(*point)
        });
    if !bounds.is_finite() || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return None;
    }
    // The length of the em's vertical edge is the size in points.
    let size = ((transform * Point::new(0.0, em)) - (transform * Point::ZERO)).hypot() as f32;
    Some((text, bounds, size))
}

/// Glyph units to the em of a Type3 font. Its font matrix is not visible, but
/// it is almost always a power of ten, and a text size is between 4 and 40
/// points, which leaves one power of ten.
fn type3_em(transform: &Affine) -> f64 {
    let points_per_unit =
        ((*transform * Point::new(0.0, 1.0)) - (*transform * Point::ZERO)).hypot();
    if !points_per_unit.is_finite() || points_per_unit <= 0.0 {
        return 1000.0;
    }
    10_f64.powf((MIN_TEXT_SIZE / points_per_unit).log10().ceil())
}

fn box_array(bounds: Rect) -> [f32; 4] {
    [
        bounds.x0 as f32,
        bounds.y0 as f32,
        bounds.x1 as f32,
        bounds.y1 as f32,
    ]
}

fn collect_run(run: &GlyphRun<'_, '_>, props: &DrawProps<'_>) -> Vec<PageGlyph> {
    run.glyphs()
        .iter()
        .filter_map(|positioned| {
            let (text, bounds, _) = glyph_box(positioned, props)?;
            Some(PageGlyph {
                text,
                bounds: box_array(bounds),
            })
        })
        .collect()
}

/// Like `TextCollector`, and keeps what structure detection needs besides the
/// text: size and font of every glyph.
#[derive(Default)]
struct RichCollector {
    glyphs: Vec<RawGlyph>,
    fonts: Vec<FontInfo>,
    font_index: HashMap<u128, u16>,
    /// Fonts the engine does not describe (Type 1, as TeX embeds them): their
    /// place in `fonts`, and the width of every character code seen.
    undescribed: HashMap<u128, (u16, HashMap<u32, f32>)>,
}

/// What a page's resources say of one of its fonts.
struct DeclaredFont {
    name: Option<String>,
    italic: bool,
    first_code: u32,
    widths: Vec<f32>,
}

impl DeclaredFont {
    /// Whether every character seen has the width this font gives it.
    fn draws(&self, seen: &HashMap<u32, f32>) -> bool {
        seen.iter().all(|(code, width)| {
            code.checked_sub(self.first_code)
                .and_then(|at| self.widths.get(at as usize))
                .is_some_and(|declared| (declared - width).abs() < 0.5)
        })
    }
}

fn declared_fonts(page: &Page<'_>) -> Vec<DeclaredFont> {
    let fonts = &page.resources().fonts;
    fonts
        .keys()
        .filter_map(|key| {
            let font = fonts.get::<Dict<'_>>(key.as_ref())?;
            let name = font
                .get::<Name>(&b"BaseFont"[..])
                .map(|name| String::from_utf8_lossy(name.as_ref()).into_owned());
            let angle = font
                .get::<Dict<'_>>(&b"FontDescriptor"[..])
                .and_then(|descriptor| descriptor.get::<f32>(&b"ItalicAngle"[..]))
                .unwrap_or(0.0);
            Some(DeclaredFont {
                name,
                italic: angle != 0.0,
                first_code: font.get::<u32>(&b"FirstChar"[..])?,
                widths: font
                    .get::<Array<'_>>(&b"Widths"[..])?
                    .iter::<f32>()
                    .collect(),
            })
        })
        .collect()
}

impl RichCollector {
    /// The page-wide index of the font of a run. Type 3 fonts have none; one
    /// the engine does not describe is named later (see `name_fonts`).
    fn font_of(&mut self, run: &[PositionedGlyph<'_>]) -> Option<u16> {
        let Glyph::Outline(outline) = &**run.first()? else {
            return None;
        };
        let Some(data) = outline.font_data() else {
            let key = outline.identifier().font_key();
            if !self.undescribed.contains_key(&key) {
                let index = u16::try_from(self.fonts.len()).ok()?;
                self.fonts.push(FontInfo {
                    name: None,
                    weight: None,
                    italic: false,
                });
                self.undescribed.insert(key, (index, HashMap::new()));
            }
            let (index, seen) = self.undescribed.get_mut(&key)?;
            for glyph in run {
                if let Glyph::Outline(outline) = &**glyph {
                    if let Some(width) = outline.advance_width() {
                        seen.insert(outline.char_code(), width);
                    }
                }
            }
            return Some(*index);
        };
        if let Some(index) = self.font_index.get(&data.cache_key) {
            return Some(*index);
        }
        let index = u16::try_from(self.fonts.len()).ok()?;
        self.fonts.push(FontInfo {
            name: data.postscript_name,
            weight: data.weight.and_then(|weight| u16::try_from(weight).ok()),
            italic: data.is_italic,
        });
        self.font_index.insert(data.cache_key, index);
        Some(index)
    }

    /// Finds which of the page's fonts each undescribed font is, by the widths
    /// of its characters. What fits no font, or both upright and italic ones,
    /// stays unknown.
    fn name_fonts(&mut self, declared: &[DeclaredFont]) {
        for (index, seen) in self.undescribed.values() {
            let mut fitting = declared
                .iter()
                .filter(|font| !seen.is_empty() && font.draws(seen));
            let first = fitting.next();
            match first {
                Some(first) if fitting.all(|other| other.italic == first.italic) => {
                    if let Some(info) = self.fonts.get_mut(usize::from(*index)) {
                        info.name = first.name.clone();
                        info.italic = first.italic;
                    }
                }
                _ => {
                    for glyph in &mut self.glyphs {
                        if glyph.font == Some(*index) {
                            glyph.font = None;
                        }
                    }
                }
            }
        }
    }
}

impl<'a> Device<'a> for RichCollector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        let font = self.font_of(run.glyphs());
        let glyphs: Vec<RawGlyph> = run
            .glyphs()
            .iter()
            .filter_map(|positioned| {
                let (text, bounds, size) = glyph_box(positioned, &props)?;
                Some(RawGlyph {
                    text,
                    bounds: box_array(bounds),
                    size,
                    font,
                })
            })
            .collect();
        // Fill+stroke text shows each glyph twice; record it once.
        if matches!(mode, DrawMode::Stroke(_))
            && !glyphs.is_empty()
            && self.glyphs.ends_with(&glyphs)
        {
            return;
        }
        self.glyphs.extend(glyphs);
    }
}

impl<'p> HayroDocument<'p> {
    /// Interprets one page's content stream and returns its glyphs in
    /// content-stream order, or `None` if the interpreter fails on it.
    pub(super) fn page_glyphs(&self, page: &Page<'p>) -> Option<Vec<PageGlyph>> {
        let [width, height] = Self::page_size(page);
        let mut settings = self.settings.clone();
        // Annotation appearances are drawings, not page text.
        settings.render_content = RenderContent::PAGE;
        catch_unwind(AssertUnwindSafe(|| {
            let mut context = Context::new(
                page.initial_transform(true).to_kurbo(),
                Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                &self.text_cache,
                page.xref(),
                settings,
            );
            let mut collector = TextCollector::default();
            interpret_page(page, &mut context, &mut collector);
            collector.glyphs
        }))
        .ok()
    }
}

impl<'p> HayroDocument<'p> {
    /// Interprets one page for structure detection: glyphs with their size and
    /// font, and the fonts of the page. Not cached; it is meant to run once
    /// per page in the background.
    pub(super) fn page_rich_glyphs(
        &self,
        page: &Page<'p>,
    ) -> Option<(Vec<RawGlyph>, Vec<FontInfo>)> {
        let [width, height] = Self::page_size(page);
        let mut settings = self.settings.clone();
        settings.render_content = RenderContent::PAGE;
        catch_unwind(AssertUnwindSafe(|| {
            let mut context = Context::new(
                page.initial_transform(true).to_kurbo(),
                Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                &self.text_cache,
                page.xref(),
                settings,
            );
            let mut collector = RichCollector::default();
            interpret_page(page, &mut context, &mut collector);
            collector.name_fonts(&declared_fonts(page));
            (collector.glyphs, collector.fonts)
        }))
        .ok()
    }
}

/// Colour photographs are found by looking at the images a page draws.
/// An image is probed at this size, which the decoder may meet cheaply.
const PHOTO_PROBE: u32 = 64;
/// A coloured pixel has this much difference between its channels at least.
const PHOTO_CHROMA: u8 = 24;
/// Share of coloured pixels (of a hundred) from which an image is a photograph
/// and not a gray picture with a few coloured marks.
const PHOTO_COLOURED_PERCENT: usize = 5;
/// An image that covers this share of the page (of a hundred) is a scanned
/// page or a background, which the colour mode recolours like the rest.
const PHOTO_PAGE_PERCENT: f64 = 85.0;
/// An image smaller than this (points, each way) is an icon or a bullet.
const PHOTO_MIN_EDGE: f64 = 12.0;

/// A drawing device that keeps the box of every colour image of a page.
struct PhotoCollector {
    page_area: f64,
    boxes: Vec<[f32; 4]>,
}

impl<'a> Device<'a> for PhotoCollector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn draw_glyph_run(&mut self, _: &GlyphRun<'_, 'a>, _: DrawProps<'a>, _: &DrawMode) {}

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        // A stencil is a mask the text colour is painted through.
        let Image::Raster(raster) = image else {
            return;
        };
        let local = Rect::new(
            0.0,
            0.0,
            f64::from(raster.width()),
            f64::from(raster.height()),
        );
        let bounds = props.transform.transform_rect_bbox(local);
        if !bounds.is_finite()
            || bounds.width() < PHOTO_MIN_EDGE
            || bounds.height() < PHOTO_MIN_EDGE
            || bounds.area() * 100.0 >= self.page_area * PHOTO_PAGE_PERCENT
        {
            return;
        }
        let mut coloured = false;
        raster.with_rgba(
            |data, _| coloured = is_coloured(&data),
            Some((PHOTO_PROBE, PHOTO_PROBE)),
        );
        if coloured {
            self.boxes.push([
                bounds.x0 as f32,
                bounds.y0 as f32,
                bounds.x1 as f32,
                bounds.y1 as f32,
            ]);
        }
    }
}

/// Whether enough of an image's pixels have a colour (a gray image has none).
fn is_coloured(data: &hayro::hayro_interpret::ImageData) -> bool {
    use hayro::hayro_interpret::ImageData;
    let ImageData::Rgb(rgb) = data else {
        return false;
    };
    let pixels = rgb.data.len() / 3;
    // At most about four thousand pixels are looked at.
    let step = (pixels / 4096).max(1);
    let (mut seen, mut coloured) = (0_usize, 0_usize);
    for pixel in rgb.data.as_chunks::<3>().0.iter().step_by(step) {
        seen += 1;
        let max = pixel[0].max(pixel[1]).max(pixel[2]);
        let min = pixel[0].min(pixel[1]).min(pixel[2]);
        coloured += usize::from(max - min > PHOTO_CHROMA);
    }
    seen > 0 && coloured * 100 >= seen * PHOTO_COLOURED_PERCENT
}

impl<'p> HayroDocument<'p> {
    /// The boxes (displayed page points) of the colour photographs a page draws.
    /// Not cached; `cached_photo_boxes` is.
    pub(super) fn page_photo_boxes(&self, page: &Page<'p>) -> Vec<[f32; 4]> {
        let [width, height] = Self::page_size(page);
        let mut settings = self.settings.clone();
        settings.render_content = RenderContent::PAGE;
        catch_unwind(AssertUnwindSafe(|| {
            let mut context = Context::new(
                page.initial_transform(true).to_kurbo(),
                Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                &self.text_cache,
                page.xref(),
                settings,
            );
            let mut collector = PhotoCollector {
                page_area: f64::from(width) * f64::from(height),
                boxes: Vec::new(),
            };
            interpret_page(page, &mut context, &mut collector);
            collector.boxes
        }))
        .unwrap_or_default()
    }
}

/// A page's characters with their boxes as fractions of the page, for search.
/// Boxes are stored as `u16` (precision about 1/65535 of the page) so a long
/// book's text stays small: 12 bytes per character.
pub(super) struct SearchText {
    pub chars: Vec<char>,
    bounds: Vec<[u16; 4]>,
}

/// Marks characters without a box (inferred spaces and line breaks).
const NO_BOX: [u16; 4] = [u16::MAX; 4];

impl SearchText {
    pub(super) fn bounds(&self, index: usize) -> Option<[f32; 4]> {
        let bounds = *self.bounds.get(index)?;
        (bounds != NO_BOX).then(|| bounds.map(|value| f32::from(value) / f32::from(u16::MAX)))
    }
}

pub(super) fn search_text(glyphs: &[PageGlyph], width: f32, height: f32) -> SearchText {
    let quantize = |value: f32, extent: f32| {
        ((value / extent).clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16
    };
    let laid_out = layout(glyphs);
    let mut chars = Vec::with_capacity(laid_out.len());
    let mut bounds = Vec::with_capacity(laid_out.len());
    for (character, bounding_box) in laid_out {
        chars.push(character);
        bounds.push(match bounding_box {
            Some([x0, y0, x1, y1]) => [
                quantize(x0, width),
                quantize(y0, height),
                quantize(x1, width),
                quantize(y1, height),
            ],
            None => NO_BOX,
        });
    }
    SearchText { chars, bounds }
}

/// Text of `glyphs`, limited to glyphs whose centre lies inside the
/// normalized rectangle when one is given.
pub(super) fn page_text(
    glyphs: &[PageGlyph],
    normalized_rect: Option<[f32; 4]>,
    width: f32,
    height: f32,
) -> String {
    let chars = match normalized_rect {
        None => layout(glyphs),
        Some(rect) => {
            let [left, top, right, bottom] = normalized_rect_to_absolute(rect, width, height);
            let inside: Vec<PageGlyph> = glyphs
                .iter()
                .filter(|glyph| {
                    let [x0, y0, x1, y1] = glyph.bounds;
                    let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
                    cx >= left && cx <= right && cy >= top && cy <= bottom
                })
                .cloned()
                .collect();
            layout(&inside)
        }
    };
    chars.into_iter().map(|(character, _)| character).collect()
}

/// The box of the word (or the whole line) under an absolute point, as a
/// normalized top-left rectangle. A point near no text gives `None`.
pub(super) fn unit_bounds(
    glyphs: &[PageGlyph],
    point: [f32; 2],
    whole_line: bool,
    width: f32,
    height: f32,
) -> Option<[f32; 4]> {
    let chars = layout(glyphs);
    let [px, py] = point;
    // The character under the point, else the nearest one within a line's height.
    let (hit, distance) = chars
        .iter()
        .enumerate()
        .filter_map(|(index, (character, bounds))| {
            let [x0, y0, x1, y1] = (*bounds)?;
            if character.is_whitespace() {
                return None;
            }
            let dx = (x0 - px).max(px - x1).max(0.0);
            let dy = (y0 - py).max(py - y1).max(0.0);
            Some((index, dx.hypot(dy), y1 - y0))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, distance, glyph_height)| (index, (distance, glyph_height)))
        .map(|(index, (distance, glyph_height))| (index, distance <= glyph_height))?;
    if !distance {
        return None;
    }
    let boundary = |character: char, bounds: Option<[f32; 4]>| {
        if whole_line {
            character == '\n'
        } else {
            character.is_whitespace() || bounds.is_none()
        }
    };
    let mut start = hit;
    while start > 0 && !boundary(chars[start - 1].0, chars[start - 1].1) {
        start -= 1;
    }
    let mut end = hit;
    while end + 1 < chars.len() && !boundary(chars[end + 1].0, chars[end + 1].1) {
        end += 1;
    }
    let mut union: Option<[f32; 4]> = None;
    for (_, bounds) in &chars[start..=end] {
        if let Some([x0, y0, x1, y1]) = *bounds {
            union = Some(match union {
                None => [x0, y0, x1, y1],
                Some([a, b, c, d]) => [a.min(x0), b.min(y0), c.max(x1), d.max(y1)],
            });
        }
    }
    let [x0, y0, x1, y1] = union?;
    Some([x0 / width, y0 / height, x1 / width, y1 / height])
}

/// Flattens glyphs into characters. Each character from a glyph gets a share
/// of that glyph's box; inferred spaces and line breaks have no box.
pub(super) fn layout(glyphs: &[PageGlyph]) -> Vec<(char, Option<[f32; 4]>)> {
    let mut output: Vec<(char, Option<[f32; 4]>)> = Vec::new();
    let mut previous: Option<&PageGlyph> = None;
    for glyph in glyphs {
        let [x0, y0, x1, y1] = glyph.bounds;
        let glyph_height = y1 - y0;
        if let Some(previous) = previous {
            let [px0, py0, px1, py1] = previous.bounds;
            let line_height = glyph_height.max(py1 - py0);
            let vertical_shift = ((y0 + y1) - (py0 + py1)).abs() * 0.5;
            let ends_with_space = output
                .last()
                .is_some_and(|(character, _)| character.is_whitespace());
            let starts_with_space = glyph.text.starts_with_whitespace();
            if vertical_shift > line_height * 0.5 {
                while output
                    .last()
                    .is_some_and(|(character, bounds)| *character == ' ' && bounds.is_none())
                {
                    output.pop();
                }
                output.push(('\n', None));
            } else if !ends_with_space && !starts_with_space {
                let gap = x0 - px1;
                // A clear gap, or a jump backwards on the same line (the next
                // column or a re-ordered run), separates words.
                if gap > glyph_height * 0.15 || x1 < px0 {
                    output.push((' ', None));
                }
            }
        }
        let count = glyph.text.chars().count().max(1) as f32;
        let share = (x1 - x0) / count;
        for (index, character) in glyph.text.chars().enumerate() {
            let left = x0 + share * index as f32;
            output.push((character, Some([left, y0, left + share, y1])));
        }
        previous = Some(glyph);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(text: &str, x: f32, y: f32, width: f32) -> PageGlyph {
        PageGlyph {
            text: text.into(),
            bounds: [x, y, x + width, y + 10.0],
        }
    }

    fn text(glyphs: &[PageGlyph]) -> String {
        layout(glyphs).into_iter().map(|(c, _)| c).collect()
    }

    #[test]
    fn a_word_or_a_line_is_found_under_a_point() {
        let glyphs = [
            glyph("a", 0.0, 0.0, 5.0),
            glyph("b", 5.0, 0.0, 5.0),
            glyph("c", 20.0, 0.0, 5.0),
            glyph("d", 0.0, 30.0, 5.0),
        ];
        let word = unit_bounds(&glyphs, [6.0, 5.0], false, 100.0, 100.0).unwrap();
        assert_eq!(word, [0.0, 0.0, 0.1, 0.1]);
        let line = unit_bounds(&glyphs, [6.0, 5.0], true, 100.0, 100.0).unwrap();
        assert_eq!(line, [0.0, 0.0, 0.25, 0.1]);
        assert!(unit_bounds(&glyphs, [80.0, 80.0], false, 100.0, 100.0).is_none());
    }

    #[test]
    fn adjacent_glyphs_join_and_gaps_become_spaces() {
        let glyphs = [
            glyph("H", 0.0, 0.0, 6.0),
            glyph("i", 6.0, 0.0, 3.0),
            glyph("y", 15.0, 0.0, 5.0),
        ];
        assert_eq!(text(&glyphs), "Hi y");
    }

    #[test]
    fn a_new_baseline_starts_a_new_line() {
        let glyphs = [glyph("a", 0.0, 0.0, 5.0), glyph("b", 0.0, 14.0, 5.0)];
        assert_eq!(text(&glyphs), "a\nb");
    }

    #[test]
    fn explicit_space_glyphs_are_not_doubled() {
        let glyphs = [
            glyph("a", 0.0, 0.0, 5.0),
            glyph(" ", 5.0, 0.0, 3.0),
            glyph("b", 20.0, 0.0, 5.0),
        ];
        assert_eq!(text(&glyphs), "a b");
    }

    #[test]
    fn ligatures_split_their_box_between_characters() {
        let chars = layout(&[glyph("fi", 10.0, 0.0, 8.0)]);
        assert_eq!(chars.len(), 2);
        assert_eq!(chars[0].1, Some([10.0, 0.0, 14.0, 10.0]));
        assert_eq!(chars[1].1, Some([14.0, 0.0, 18.0, 10.0]));
    }

    #[test]
    fn search_text_keeps_boxes_within_quantization_error() {
        let glyphs = [glyph("a", 10.0, 20.0, 5.0), glyph("b", 40.0, 20.0, 5.0)];
        let text = search_text(&glyphs, 100.0, 200.0);
        assert_eq!(text.chars, vec!['a', ' ', 'b']);
        let [x0, y0, x1, y1] = text.bounds(0).expect("glyph box");
        assert!((x0 - 0.10).abs() < 1e-4 && (x1 - 0.15).abs() < 1e-4);
        assert!((y0 - 0.10).abs() < 1e-4 && (y1 - 0.15).abs() < 1e-4);
        assert!(text.bounds(1).is_none(), "inferred spaces have no box");
        assert!(text.bounds(99).is_none());
    }

    #[test]
    fn rectangle_selection_keeps_glyphs_whose_centre_is_inside() {
        let glyphs = [glyph("a", 0.0, 0.0, 10.0), glyph("b", 50.0, 0.0, 10.0)];
        let selected = page_text(&glyphs, Some([0.0, 0.0, 0.2, 1.0]), 100.0, 100.0);
        assert_eq!(selected, "a");
    }

    #[test]
    fn a_font_the_engine_does_not_describe_is_known_by_its_widths() {
        let declared = |name: &str, italic, widths: &[f32]| DeclaredFont {
            name: Some(name.into()),
            italic,
            first_code: 65,
            widths: widths.to_vec(),
        };
        let fonts = [
            declared("Roman", false, &[750.0, 708.0]),
            declared("Italic", true, &[743.0, 704.0]),
        ];
        let unnamed = FontInfo {
            name: None,
            weight: None,
            italic: false,
        };
        let mut collector = RichCollector {
            fonts: vec![unnamed],
            ..RichCollector::default()
        };
        let seen = HashMap::from([(65, 743.0), (66, 704.0)]);
        collector.undescribed.insert(1, (0, seen));
        collector.name_fonts(&fonts);
        assert_eq!(collector.fonts[0].name.as_deref(), Some("Italic"));
        assert!(collector.fonts[0].italic);
    }
}
