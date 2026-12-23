//! Prototype: open a PDF with Hayro in the browser, render a page, recolour
//! it with the app's colour engine and search the text. Raw C exports, so a
//! page (or Node.js) can drive it without wasm-bindgen.

#[path = "../../../src/color.rs"]
mod color;
mod shared;
// The app's own PDF reading code, built here too (see `shared.rs`). The paths
// `crate::math` and `crate::pdf` are the ones that code was written against.
use shared::{math, pdf};

use color::{ColorMode, ColorOptions, transform_rgba};
use hayro::hayro_interpret::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

struct State {
    pdf: &'static Pdf,
    render_cache: RenderCache<'static>,
    settings: InterpreterSettings,
    context: RenderContext,
    resources: Resources,
    out: Vec<u8>,
    text: Vec<u8>,
    boxes: Vec<f32>,
    doc: pdf::hayro::HayroDocument<'static>,
    /// The statements and references of the pages read for a peek so far.
    analysed: HashMap<usize, (Vec<math::structure::MathItem>, math::structure::PageReferences)>,
    /// The last JSON answer (links, outline, labels, attachments, a word box).
    json: String,
    /// The last file taken out of the PDF.
    file: Vec<u8>,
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

/// Opens a PDF held at `ptr..ptr+len` (taken over); returns the page count,
/// -1 on failure, or -2 when it needs a password (or the one given is wrong).
/// The password is `password_len` bytes of UTF-8 at `password` (none for the
/// empty one) and stays in this page's memory only.
///
/// # Safety
/// `ptr` and `len` must come from `alloc` with the same length and be filled;
/// so must `password` and `password_len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn open(
    ptr: *mut u8,
    len: usize,
    password: *mut u8,
    password_len: usize,
) -> i32 {
    let bytes = unsafe { Vec::from_raw_parts(ptr, len, len) };
    let password = if password_len == 0 {
        String::new()
    } else {
        let given = unsafe { Vec::from_raw_parts(password, password_len, password_len) };
        String::from_utf8_lossy(&given).into_owned()
    };
    let pdf = match Pdf::new_with_password(Arc::new(bytes), &password) {
        Ok(pdf) => pdf,
        Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) => return -2,
        Err(_) => return -1,
    };
    let pdf: &'static Pdf = Box::leak(Box::new(pdf));
    let pages = pdf.pages().len() as i32;
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            pdf,
            render_cache: RenderCache::new(),
            settings: InterpreterSettings::default(),
            context: RenderContext::new(1, 1),
            resources: Resources::default(),
            out: Vec::new(),
            text: Vec::new(),
            boxes: Vec::new(),
            doc: pdf::hayro::HayroDocument::new(pdf),
            analysed: HashMap::new(),
            json: String::new(),
            file: Vec::new(),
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

/// Extracts the text of a page with the app's own layout (spaces and line
/// breaks from the glyph positions); returns a pointer to UTF-8 (length by
/// `text_len`), or null. The box of every character (`left, top, right,
/// bottom` in page points, top-left origin; zeros for an inferred space or
/// break) is read with `page_boxes`.
#[unsafe(no_mangle)]
pub extern "C" fn page_text(index: usize) -> *const u8 {
    with_state(|state| {
        let chars = state.doc.chars(index)?;
        let mut text = String::with_capacity(chars.len());
        let mut boxes = Vec::with_capacity(chars.len() * 4);
        for (character, bounds) in chars {
            text.push(character);
            boxes.extend_from_slice(&bounds.unwrap_or([0.0; 4]));
        }
        state.text = text.into_bytes();
        state.boxes = boxes;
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

fn json_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Keeps `json` as the answer and returns a pointer to it (length by `json_len`).
fn answer(state: &mut State, json: String) -> *const u8 {
    state.json = json;
    state.json.as_ptr()
}

/// The links of a page as JSON: `[{"b":[x0,y0,x1,y1],"p":page,"t":top}` for an
/// internal link, `"u":"address"` for an external one (already checked by the
/// app's `safe_external_uri`), `"a":annotation,"n":"name"` for a file-attachment
/// icon`]`. Boxes and `t` are shares of the displayed page, from the top left.
#[unsafe(no_mangle)]
pub extern "C" fn page_links(index: usize) -> *const u8 {
    with_state(|state| {
        let mut out = String::from("[");
        for (position, link) in state.doc.links(index).into_iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            let [x0, y0, x1, y1] = link.bounds;
            out.push_str(&format!("{{\"b\":[{x0},{y0},{x1},{y1}],"));
            match link.target {
                pdf::PdfLinkTarget::InternalPage(page) => {
                    out.push_str(&format!("\"p\":{page}"));
                    if let Some(top) = link.top {
                        out.push_str(&format!(",\"t\":{top}"));
                    }
                }
                pdf::PdfLinkTarget::ExternalUri(uri) => {
                    out.push_str("\"u\":");
                    json_string(&mut out, &uri);
                }
                pdf::PdfLinkTarget::PageAttachment { annotation, name } => {
                    out.push_str(&format!("\"a\":{annotation},\"n\":"));
                    json_string(&mut out, &name);
                }
            }
            out.push('}');
        }
        out.push(']');
        answer(state, out)
    })
    .unwrap_or(std::ptr::null())
}

/// Reads a page for statements and references, once.
fn analyse(state: &mut State, page: usize) {
    if state.analysed.contains_key(&page) {
        return;
    }
    let found = state
        .doc
        .extract(page)
        .map(|extracted| {
            let items = math::structure::detect_page(&extracted);
            let references = math::structure::find_references(&extracted, &items);
            (items, references)
        })
        .unwrap_or_default();
    state.analysed.insert(page, found);
}

/// Where a link of the PDF that names the height `top` (a share of the page
/// from the top; negative for none) of `page` lands, by the app's own reading
/// (`math::structure::spot_at`): `{"k":found,"parts":[[page,x0,y0,x1,y1],...]}`,
/// the first part the place itself (the statement, entry, equation or figure
/// there, else a band of the page), the others what goes on from it on later
/// pages. Boxes are shares of the page.
#[unsafe(no_mangle)]
pub extern "C" fn peek_spot(page: usize, top: f32) -> *const u8 {
    with_state(|state| {
        let named = top >= 0.0;
        let known = if named {
            analyse(state, page);
            let (items, references) = &state.analysed[&page];
            math::structure::spot_at(items, references, top)
        } else {
            None
        };
        let bounds = known.unwrap_or(if named {
            [0.05, (top - 0.01).max(0.0), 0.95, (top + 0.09).min(1.0)]
        } else {
            [0.0, 0.0, 1.0, 0.25]
        });
        let mut parts = vec![(page, bounds)];
        if known.is_some() {
            let (items, references) = &state.analysed[&page];
            let goes_on = items.iter().any(|item| item.bounds == bounds && item.open_end);
            let is_caption = references.captions.iter().any(|caption| caption.bounds == bounds);
            let reach = if goes_on { 1 } else if is_caption { 3 } else { 0 };
            for next in page + 1..=page + reach {
                analyse(state, next);
            }
            let (items, references) = &state.analysed[&page];
            parts.extend(math::structure::more_after(page, items, references, bounds, |next| {
                state.analysed.get(&next).map(|(_, references)| references)
            }));
        }
        let mut out = format!("{{\"k\":{},\"parts\":[", known.is_some());
        for (position, (page, [x0, y0, x1, y1])) in parts.into_iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{page},{x0},{y0},{x1},{y1}]"));
        }
        out.push_str("]}");
        answer(state, out)
    })
    .unwrap_or(std::ptr::null())
}

/// The outline as JSON: `[{"t":title,"p":page or null,"d":depth}]`.
#[unsafe(no_mangle)]
pub extern "C" fn outline() -> *const u8 {
    with_state(|state| {
        let mut out = String::from("[");
        for (position, entry) in state.doc.outline().into_iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            out.push_str("{\"t\":");
            json_string(&mut out, &entry.title);
            match entry.page_index {
                Some(page) => out.push_str(&format!(",\"p\":{page}")),
                None => out.push_str(",\"p\":null"),
            }
            out.push_str(&format!(",\"d\":{}}}", entry.depth));
        }
        out.push(']');
        answer(state, out)
    })
    .unwrap_or(std::ptr::null())
}

/// The label of every page ("i", "ii", "1", "12L") as a JSON array of strings.
#[unsafe(no_mangle)]
pub extern "C" fn page_labels() -> *const u8 {
    with_state(|state| {
        let count = state.pdf.pages().len();
        let mut out = String::from("[");
        for (position, label) in state.doc.labels(count).into_iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            json_string(&mut out, &label);
        }
        out.push(']');
        answer(state, out)
    })
    .unwrap_or(std::ptr::null())
}

/// The embedded files as JSON: `[{"i":index,"n":name,"s":size}]`.
#[unsafe(no_mangle)]
pub extern "C" fn attachments() -> *const u8 {
    with_state(|state| {
        let mut out = String::from("[");
        for (position, file) in state.doc.attachments().into_iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            out.push_str(&format!("{{\"i\":{},\"n\":", file.index));
            json_string(&mut out, &file.name);
            out.push_str(&format!(",\"s\":{}}}", file.size_bytes));
        }
        out.push(']');
        answer(state, out)
    })
    .unwrap_or(std::ptr::null())
}

/// Takes a file out of the PDF: an embedded file (`page` is `usize::MAX`,
/// `which` its index) or the file of an icon on a page. Returns a pointer to
/// its bytes (length by `file_len`) and keeps the name, made safe to save under, as the JSON answer
/// (`json_len`), or returns null.
#[unsafe(no_mangle)]
pub extern "C" fn attachment_file(page: usize, which: usize) -> *const u8 {
    with_state(|state| {
        let result = if page == usize::MAX {
            state.doc.attachment_file(which)
        } else {
            state.doc.page_attachment_file(page, which)
        };
        let (name, data) = result.ok()?;
        let mut out = String::new();
        json_string(&mut out, &pdf::document::safe_attachment_filename(&name));
        state.json = out;
        state.file = data;
        Some(state.file.as_ptr())
    })
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
pub extern "C" fn file_len() -> usize {
    with_state(|state| state.file.len()).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn json_ptr() -> *const u8 {
    with_state(|state| state.json.as_ptr()).unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
pub extern "C" fn json_len() -> usize {
    with_state(|state| state.json.len()).unwrap_or(0)
}
