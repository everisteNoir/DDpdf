//! The links a PDF already has: internal ones (citations, equation and
//! section references, contents) and external addresses. Adapted from the
//! app's `objects.rs`; every walk is bounded because the file is untrusted.

use hayro::hayro_interpret::hayro_syntax::Pdf;
use hayro::hayro_interpret::hayro_syntax::object::{
    Array, Dict, MaybeRef, Name, Object, ObjectIdentifier, Rect as PdfRect, String as PdfString,
};
use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::util::TransformExt;
use hayro::kurbo::Rect;
use std::collections::HashMap;

const MAX_TREE_DEPTH: usize = 64;
const MAX_NAME_TREE_ENTRIES: usize = 100_000;
/// Nodes of a name tree visited in all, so that /Kids pointing back at
/// themselves cannot be walked on every branch.
const MAX_TREE_NODES: usize = 200_000;

/// The longest external address that is kept; real links are far shorter.
const MAX_URI_LEN: usize = 2048;

/// An address from a PDF that may be handed to the system, or `None`.
///
/// Only `http`, `https` and `mailto` are accepted, in any letter case. An
/// address with a control, white-space or direction-changing character, longer
/// than 2048 bytes, or with a user name before the host
/// ("https://trusted.example@other.example", which goes to the host after the
/// `@`) is refused. The desktop app has the same rules in `src/pdf/document.rs`.
pub fn safe_external_uri(raw: &str) -> Option<String> {
    let uri = raw.trim();
    if uri.len() > MAX_URI_LEN
        || uri.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || matches!(character, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    let (scheme, rest) = uri.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => {
            let authority = rest.strip_prefix("//")?;
            let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();
            (!authority.is_empty() && !authority.contains('@')).then(|| uri.to_owned())
        }
        "mailto" => (!rest.is_empty()).then(|| uri.to_owned()),
        _ => None,
    }
}

/// What the links of a document need to find their targets.
pub struct Targets {
    pdf: &'static Pdf,
    page_ids: HashMap<ObjectIdentifier, usize>,
    names: HashMap<Vec<u8>, Object<'static>>,
}

impl Targets {
    pub fn new(pdf: &'static Pdf) -> Self {
        let page_ids = pdf
            .pages()
            .iter()
            .enumerate()
            .filter_map(|(index, page)| page.raw().obj_id().map(|id| (id, index)))
            .collect();
        let mut entries = Vec::new();
        let xref = pdf.xref();
        if let Some(tree) = xref
            .get::<Dict<'static>>(xref.root_id())
            .and_then(|catalog| catalog.get::<Dict<'static>>(b"Names"))
            .and_then(|names| names.get::<Dict<'static>>(b"Dests"))
        {
            collect_name_tree(&tree, 0, &mut entries);
        }
        Self {
            pdf,
            page_ids,
            names: entries.into_iter().collect(),
        }
    }

    fn catalog(&self) -> Option<Dict<'static>> {
        let xref = self.pdf.xref();
        xref.get::<Dict<'static>>(xref.root_id())
    }

    /// A destination's page and, when it names one, the height on that page
    /// (PDF units from the bottom) where the target starts.
    fn destination(&self, destination: Object<'static>, depth: usize) -> Option<(usize, Option<f64>)> {
        if depth > 4 {
            return None;
        }
        match destination {
            Object::Array(array) => {
                let mut items = array.raw_iter();
                let page = match items.next()? {
                    MaybeRef::Ref(reference) => {
                        let id: ObjectIdentifier = reference.into();
                        self.page_ids.get(&id).copied()?
                    }
                    MaybeRef::NotRef(Object::Number(number)) => usize::try_from(number.as_i64())
                        .ok()
                        .filter(|index| *index < self.pdf.pages().len())?,
                    MaybeRef::NotRef(_) => return None,
                };
                let kind = match items.next() {
                    Some(MaybeRef::NotRef(Object::Name(name))) => name.as_ref().to_vec(),
                    _ => Vec::new(),
                };
                let numbers: Vec<Option<f64>> = items
                    .map(|item| match item {
                        MaybeRef::NotRef(Object::Number(number)) => Some(number.as_f64()),
                        _ => None,
                    })
                    .collect();
                let top = match kind.as_slice() {
                    b"XYZ" => numbers.get(1),
                    b"FitH" | b"FitBH" => numbers.first(),
                    b"FitR" => numbers.get(3),
                    _ => None,
                };
                Some((page, top.copied().flatten()))
            }
            Object::Dict(dict) => self.destination(dict.get::<Object<'static>>(b"D")?, depth + 1),
            Object::Name(name) => {
                let dests = self.catalog()?.get::<Dict<'static>>(b"Dests")?;
                let target = dests.get::<Object<'static>>(name.as_ref())?;
                self.destination(target, depth + 1)
            }
            Object::String(key) => {
                let target = self.names.get(key.as_bytes())?.clone();
                self.destination(target, depth + 1)
            }
            _ => None,
        }
    }

    /// Where on its page an internal link lands, as a share of the displayed
    /// page from the top.
    fn top_share(&self, index: usize, top: f64) -> Option<f32> {
        let page = self.pdf.pages().get(index)?;
        let (_, height) = page.render_dimensions();
        let displayed = page
            .initial_transform(true)
            .to_kurbo()
            .transform_rect_bbox(Rect::new(0.0, top, 1.0, top));
        Some((displayed.y0 as f32 / height).clamp(0.0, 1.0))
    }

    /// The links of a page as JSON: `[{"b":[x0,y0,x1,y1],"p":page,"t":top}` for
    /// an internal link, `"u":"address"` for an external one`]`. Boxes and
    /// `t` are shares of the displayed page, from the top left.
    pub fn page_links_json(&self, page: &Page<'static>) -> String {
        let mut out = String::from("[");
        let Some(annotations) = page.raw().get::<Array<'static>>(b"Annots") else {
            return "[]".to_owned();
        };
        let (width, height) = page.render_dimensions();
        let to_displayed = page.initial_transform(true).to_kurbo();
        let mut first = true;
        for annotation in annotations.iter::<Dict<'static>>() {
            let is_link = annotation
                .get::<Name<'_>>(b"Subtype")
                .is_some_and(|subtype| subtype.as_ref() == b"Link");
            let Some(rect) = annotation.get::<PdfRect>(b"Rect").filter(|_| is_link) else {
                continue;
            };
            let Some(target) = self.target(&annotation) else {
                continue;
            };
            let d = to_displayed.transform_rect_bbox(Rect::new(rect.x0, rect.y0, rect.x1, rect.y1));
            let b = [
                (d.x0 as f32 / width).clamp(0.0, 1.0),
                (d.y0 as f32 / height).clamp(0.0, 1.0),
                (d.x1 as f32 / width).clamp(0.0, 1.0),
                (d.y1 as f32 / height).clamp(0.0, 1.0),
            ];
            if b[2] <= b[0] || b[3] <= b[1] {
                continue;
            }
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&format!("{{\"b\":[{},{},{},{}],", b[0], b[1], b[2], b[3]));
            match target {
                Target::Page(index, top) => {
                    let top = top.and_then(|top| self.top_share(index, top));
                    out.push_str(&format!("\"p\":{index}"));
                    if let Some(top) = top {
                        out.push_str(&format!(",\"t\":{top}"));
                    }
                }
                Target::Uri(uri) => {
                    out.push_str("\"u\":\"");
                    for c in uri.chars() {
                        match c {
                            '"' => out.push_str("\\\""),
                            '\\' => out.push_str("\\\\"),
                            c if (c as u32) < 0x20 => out.push(' '),
                            c => out.push(c),
                        }
                    }
                    out.push('"');
                }
            }
            out.push('}');
        }
        out.push(']');
        out
    }

    fn target(&self, item: &Dict<'static>) -> Option<Target> {
        if let Some(destination) = item.get::<Object<'static>>(b"Dest") {
            return self
                .destination(destination, 0)
                .map(|(page, top)| Target::Page(page, top));
        }
        let action = item.get::<Dict<'static>>(b"A")?;
        match action.get::<Name<'_>>(b"S")?.as_ref() {
            b"GoTo" => self
                .destination(action.get::<Object<'static>>(b"D")?, 0)
                .map(|(page, top)| Target::Page(page, top)),
            b"URI" => {
                let uri = String::from_utf8_lossy(action.get::<PdfString<'_>>(b"URI")?.as_bytes())
                    .into_owned();
                safe_external_uri(&uri).map(Target::Uri)
            }
            _ => None,
        }
    }
}

enum Target {
    Page(usize, Option<f64>),
    Uri(String),
}

fn collect_name_tree<'a>(node: &Dict<'a>, depth: usize, output: &mut Vec<(Vec<u8>, Object<'a>)>) {
    let mut budget = MAX_TREE_NODES;
    walk_name_tree(node, depth, &mut budget, output);
}

fn walk_name_tree<'a>(
    node: &Dict<'a>,
    depth: usize,
    budget: &mut usize,
    output: &mut Vec<(Vec<u8>, Object<'a>)>,
) {
    if depth > MAX_TREE_DEPTH || output.len() >= MAX_NAME_TREE_ENTRIES || *budget == 0 {
        return;
    }
    *budget -= 1;
    if let Some(names) = node.get::<Array<'a>>(b"Names") {
        let mut items = names.flex_iter();
        while let (Some(key), Some(value)) =
            (items.next::<PdfString<'a>>(), items.next::<Object<'a>>())
        {
            output.push((key.as_bytes().to_vec(), value));
            if output.len() >= MAX_NAME_TREE_ENTRIES {
                return;
            }
        }
    }
    if let Some(kids) = node.get::<Array<'a>>(b"Kids") {
        for kid in kids.iter::<Dict<'a>>() {
            walk_name_tree(&kid, depth + 1, budget, output);
        }
    }
}
