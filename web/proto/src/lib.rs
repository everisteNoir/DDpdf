//! Prototype: open a PDF with Hayro in the browser, render a page, recolour
//! it with the app's colour engine and search the text. Raw C exports, so a
//! page (or Node.js) can drive it without wasm-bindgen.

#[path = "../../../src/color.rs"]
mod color;
mod links;

use color::{ColorMode, ColorOptions, transform_rgba};
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::hayro_syntax::Pdf;
use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, RenderContent, SoftMask, interpret_page,
};
use hayro::kurbo::{Affine, BezPath, Point, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};
use std::cell::RefCell;
use std::sync::Arc;

struct State {
    pdf: &'static Pdf,
    render_cache: RenderCache<'static>,
    text_cache: InterpreterCache<'static>,
    settings: InterpreterSettings,
    context: RenderContext,
    resources: Resources,
    out: Vec<u8>,
    text: Vec<u8>,
    boxes: Vec<f32>,
    targets: links::Targets,
    links: String,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| state.borrow_mut().as_mut().map(f))
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len);
    let ptr = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    ptr
}

/// # Safety
/// `ptr` and `len` must come from `alloc` with the same length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn free_buf(ptr: *mut u8, len: usize) {
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len) });
}

/// Opens a PDF held at `ptr..ptr+len` (taken over); returns the page count or
/// -1 on failure.
///
/// # Safety
/// `ptr` and `len` must come from `alloc` with the same length and be filled.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn open(ptr: *mut u8, len: usize) -> i32 {
    let bytes = unsafe { Vec::from_raw_parts(ptr, len, len) };
    let Ok(pdf) = Pdf::new(Arc::new(bytes)) else {
        return -1;
    };
    let pdf: &'static Pdf = Box::leak(Box::new(pdf));
    let pages = pdf.pages().len() as i32;
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            pdf,
            render_cache: RenderCache::new(),
            text_cache: InterpreterCache::new(),
            settings: InterpreterSettings::default(),
            context: RenderContext::new(1, 1),
            resources: Resources::default(),
            out: Vec::new(),
            text: Vec::new(),
            boxes: Vec::new(),
            targets: links::Targets::new(pdf),
            links: String::new(),
        });
    });
    pages
}

fn page_of(state: &State, index: usize) -> Option<&'static Page<'static>> {
    state.pdf.pages().get(index)
}

/// Width (`axis` 0) or height (`axis` 1) of a page in points.
#[unsafe(no_mangle)]
pub extern "C" fn page_size(index: usize, axis: u32) -> f32 {
    with_state(|state| {
        page_of(state, index).map_or(0.0, |page| {
            let (w, h) = page.render_dimensions();
            if axis == 0 { w } else { h }
        })
    })
    .unwrap_or(0.0)
}

/// Renders a page at `width` pixels and recolours it with `mode` (0 original,
/// 1 smart dark, 2 warm paper, 3 full invert). Returns a pointer to RGBA
/// pixels (`width × height`, see `out_len`), or null.
#[unsafe(no_mangle)]
pub extern "C" fn render(index: usize, width: u32, mode: u32) -> *const u8 {
    with_state(|state| {
        let page = page_of(state, index)?;
        let (page_w, page_h) = page.render_dimensions();
        let width = width.clamp(1, 4096);
        let height = ((page_h / page_w) * width as f32).round().clamp(1.0, 8192.0) as u32;
        let context = &mut state.context;
        context.reset_and_resize(width as u16, height as u16);
        let scale = width as f64 / f64::from(page_w);
        let transform = Affine::scale(scale) * page.initial_transform(true).to_kurbo();
        hayro::render_into(
            page,
            &state.render_cache,
            &state.settings,
            &RenderSettings::default(),
            context,
            transform,
        );
        context.flush();
        let mut pixmap = Pixmap::new(context.width(), context.height());
        context.render_with(
            &mut pixmap,
            &mut state.resources,
            RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );
        let mut rgba = pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied);
        let mode = match mode {
            1 => ColorMode::SmartDark,
            2 => ColorMode::WarmPaper,
            3 => ColorMode::FullInvert,
            _ => ColorMode::Original,
        };
        transform_rgba(&mut rgba, mode, ColorOptions::default());
        state.out = rgba;
        Some(state.out.as_ptr())
    })
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
pub extern "C" fn out_len() -> usize {
    with_state(|state| state.out.len()).unwrap_or(0)
}

/// Collects the characters of a page in content-stream order, with a space
/// when the pen moves right of the previous glyph and a newline when it drops.
/// Every character has a box (`left, top, right, bottom`, page points, top-left
/// origin); the inserted spaces and newlines have an empty one.
#[derive(Default)]
struct TextCollector {
    text: String,
    boxes: Vec<f32>,
    last: Option<(f64, f64)>,
}

impl TextCollector {
    fn push(&mut self, text: &str, bounds: [f32; 4]) {
        for c in text.chars() {
            self.text.push(c);
            self.boxes.extend_from_slice(&bounds);
        }
    }
}

impl<'a> Device<'a> for TextCollector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        if matches!(mode, DrawMode::Stroke(_)) {
            return;
        }
        for positioned in run.glyphs() {
            let Some(text) = positioned.as_unicode() else {
                continue;
            };
            let transform = props.transform * positioned.transform();
            let [a, b, _, _, x, y] = transform.as_coeffs();
            let (advance, em) = match &**positioned {
                Glyph::Outline(outline) => (outline.advance_width(), 1000.0),
                Glyph::Type3(type3) => (type3.advance_width(), type3_em(&transform)),
            };
            let advance = advance.map_or(500.0, f64::from);
            if let Some((last_x, last_y)) = self.last {
                if (y - last_y).abs() > 3.0 {
                    self.push("
", [0.0; 4]);
                } else if x - last_x > 1.0 && !self.text.ends_with(' ') {
                    self.push(" ", [0.0; 4]);
                }
            }
            // The box runs from the descender to the ascender of a typical
            // Latin font, one advance wide.
            let (bottom, top) = (-200.0 * em / 1000.0, 800.0 * em / 1000.0);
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
            let bounds = [bounds.x0 as f32, bounds.y0 as f32, bounds.x1 as f32, bounds.y1 as f32];
            let bounds = if bounds.iter().all(|v| v.is_finite()) { bounds } else { [0.0; 4] };
            match text {
                BfString::Char(c) => self.push(c.encode_utf8(&mut [0; 4]), bounds),
                BfString::String(s) => self.push(&s, bounds),
            }
            // The next glyph of the same word starts about one advance on.
            self.last = Some((x + (a * a + b * b).sqrt() * advance + 0.5, y));
        }
    }
}

/// Glyph units to the em of a Type3 font; see the app's `text.rs`.
fn type3_em(transform: &Affine) -> f64 {
    let points_per_unit =
        ((*transform * Point::new(0.0, 1.0)) - (*transform * Point::ZERO)).hypot();
    if !points_per_unit.is_finite() || points_per_unit <= 0.0 {
        return 1000.0;
    }
    10_f64.powf((4.0 / points_per_unit).log10().ceil())
}

/// Extracts the text of a page; returns a pointer to UTF-8 (length by
/// `text_len`), or null.
#[unsafe(no_mangle)]
pub extern "C" fn page_text(index: usize) -> *const u8 {
    with_state(|state| {
        let page = page_of(state, index)?;
        let (w, h) = page.render_dimensions();
        let mut settings = state.settings.clone();
        settings.render_content = RenderContent::PAGE;
        let mut context = Context::new(
            page.initial_transform(true).to_kurbo(),
            Rect::new(0.0, 0.0, f64::from(w), f64::from(h)),
            &state.text_cache,
            page.xref(),
            settings,
        );
        let mut collector = TextCollector::default();
        interpret_page(page, &mut context, &mut collector);
        state.text = collector.text.into_bytes();
        state.boxes = collector.boxes;
        Some(state.text.as_ptr())
    })
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
pub extern "C" fn text_len() -> usize {
    with_state(|state| state.text.len()).unwrap_or(0)
}

/// The boxes of the characters of the page last given to `page_text`, four
/// `f32` for each character (`box_count` of them in all).
#[unsafe(no_mangle)]
pub extern "C" fn page_boxes() -> *const f32 {
    with_state(|state| state.boxes.as_ptr()).unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
pub extern "C" fn box_count() -> usize {
    with_state(|state| state.boxes.len()).unwrap_or(0)
}

/// The links of a page as JSON (see `links.rs`); a pointer to UTF-8, length by
/// `links_len`.
#[unsafe(no_mangle)]
pub extern "C" fn page_links(index: usize) -> *const u8 {
    with_state(|state| {
        let page = page_of(state, index)?;
        state.links = state.targets.page_links_json(page);
        Some(state.links.as_ptr())
    })
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
pub extern "C" fn links_len() -> usize {
    with_state(|state| state.links.len()).unwrap_or(0)
}
