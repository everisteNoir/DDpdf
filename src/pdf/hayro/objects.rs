//! Document-level data read from the PDF object graph with `hayro-syntax`:
//! outline, link annotations, metadata, embedded files and signature fields.
//! Every walk is bounded in depth and size and guards against reference
//! cycles, because these structures come straight from untrusted files.

use super::HayroDocument;
use crate::pdf::{AttachmentInfo, OutlineEntry, PdfLinkArea, PdfLinkTarget, SignatureInfo};
use hayro::hayro_interpret::hayro_syntax::object::{
    Array, DateTime, Dict, MaybeRef, Name, Object, ObjectIdentifier, Rect as PdfRect, Stream,
    String as PdfString,
};
use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::util::TransformExt;
use hayro::kurbo::Rect;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const MAX_OUTLINE_ENTRIES: usize = 20_000;
const MAX_TREE_DEPTH: usize = 64;
const MAX_NAME_TREE_ENTRIES: usize = 100_000;
/// Nodes of a name or number tree visited in all. A file whose /Kids point back
/// at themselves would otherwise be walked until the depth runs out on every
/// branch; no real tree comes near this.
const MAX_TREE_NODES: usize = 200_000;
/// The longest page-label prefix kept (real ones are a few characters).
const MAX_LABEL_PREFIX_CHARS: usize = 64;
/// A letter label repeats its letter once per 26 pages (A..Z, AA..ZZ); past this
/// many repeats the number is written in digits instead of a huge string.
const MAX_LABEL_LETTER_REPEAT: i64 = 64;
/// Embedded files up to this encoded size are decoded to tell their size when
/// the file does not say it; larger ones show their encoded size.
const MAX_SIZE_PROBE_BYTES: usize = 4 << 20;
const MAX_FORM_FIELDS: usize = 20_000;
const MAX_CACHED_LINK_PAGES: usize = 2_000;

/// A link that names a height from here down may be one left behind at a page
/// break (see `past_the_break`); shares of the page from the top.
const ANCHOR_FROM: f32 = 0.5;
/// A page number stands below this and has this many characters at most.
const FOOT_FROM: f32 = 0.85;
const FOOT_CHARS: usize = 8;
/// A page with less text than this above the height may be a scan or a plate.
const TEXT_ABOVE: usize = 40;

/// The top of every character of a page (a share of its height), and whether
/// it could be part of a page number.
type GlyphTops = Vec<(f32, bool)>;

impl<'p> HayroDocument<'p> {
    fn catalog(&self) -> Option<Dict<'p>> {
        let xref = self.pdf.xref();
        xref.get::<Dict<'p>>(xref.root_id())
    }

    // ----- destinations -------------------------------------------------

    /// The document's `/Names /Dests` name tree, read once. Looking a name up
    /// by walking the tree for every link made reading a page's links slower
    /// than rasterizing it.
    fn named_destinations(&self) -> &HashMap<Vec<u8>, Object<'p>> {
        self.named_dests.get_or_init(|| {
            let mut entries = Vec::new();
            if let Some(tree) = self
                .catalog()
                .and_then(|catalog| catalog.get::<Dict<'p>>(b"Names"))
                .and_then(|names| names.get::<Dict<'p>>(b"Dests"))
            {
                collect_name_tree(&tree, 0, &mut entries);
            }
            entries.into_iter().collect()
        })
    }

    /// Resolves an explicit or named destination to a page index.
    fn destination_page(&self, destination: Object<'p>, depth: usize) -> Option<usize> {
        self.destination(destination, depth).map(|(page, _)| page)
    }

    /// A destination's page and, when it names one, the height on that page
    /// (PDF units from the bottom) where the target starts.
    fn destination(&self, destination: Object<'p>, depth: usize) -> Option<(usize, Option<f64>)> {
        if depth > 4 {
            return None;
        }
        match destination {
            Object::Array(array) => {
                let mut items = array.raw_iter();
                let page = match items.next()? {
                    MaybeRef::Ref(reference) => {
                        let id: ObjectIdentifier = reference.into();
                        self.page_ids().get(&id).copied()?
                    }
                    // Remote-style destinations name the page by number.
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
            // A named destination's value may be a dictionary holding /D.
            Object::Dict(dict) => self.destination(dict.get::<Object<'p>>(b"D")?, depth + 1),
            Object::Name(name) => {
                let dests = self.catalog()?.get::<Dict<'p>>(b"Dests")?;
                let target = dests.get::<Object<'p>>(name.as_ref())?;
                self.destination(target, depth + 1)
            }
            Object::String(key) => {
                let target = self.named_destinations().get(key.as_bytes())?.clone();
                self.destination(target, depth + 1)
            }
            _ => None,
        }
    }

    /// Where on its page an internal link lands: the height as a share of the
    /// displayed page, from the top.
    fn link_top(&self, item: &Dict<'p>) -> Option<f32> {
        let destination = match item.get::<Object<'p>>(b"Dest") {
            Some(destination) => destination,
            None => item.get::<Dict<'p>>(b"A")?.get::<Object<'p>>(b"D")?,
        };
        let (index, top) = self.destination(destination, 0)?;
        let top = top?;
        let page = self.pdf.pages().get(index)?;
        let [_, height] = Self::page_size(page);
        let displayed = page
            .initial_transform(true)
            .to_kurbo()
            .transform_rect_bbox(Rect::new(0.0, top, 1.0, top));
        Some((displayed.y0 as f32 / height).clamp(0.0, 1.0))
    }

    /// The target of an item that carries either /Dest or a GoTo/URI action.
    fn link_target(&self, item: &Dict<'p>) -> Option<PdfLinkTarget> {
        if let Some(destination) = item.get::<Object<'p>>(b"Dest") {
            return self
                .destination_page(destination, 0)
                .map(PdfLinkTarget::InternalPage);
        }
        let action = item.get::<Dict<'p>>(b"A")?;
        match action.get::<Name<'_>>(b"S")?.as_ref() {
            b"GoTo" => self
                .destination_page(action.get::<Object<'p>>(b"D")?, 0)
                .map(PdfLinkTarget::InternalPage),
            b"URI" => {
                let uri = decode_text_string(action.get::<PdfString<'_>>(b"URI")?.as_bytes());
                crate::pdf::document::safe_external_uri(&uri).map(PdfLinkTarget::ExternalUri)
            }
            _ => None,
        }
    }

    // ----- links ---------------------------------------------------------

    /// Links of a page, read once per page: the viewer re-renders a page at
    /// every zoom level and each render needs them.
    pub(super) fn page_links(&self, page_index: usize, page: &Page<'p>) -> Vec<PdfLinkArea> {
        if let Some(links) = self.link_pages.borrow().get(&page_index) {
            return links.clone();
        }
        let links = self.read_page_links(page);
        let mut cache = self.link_pages.borrow_mut();
        // Links are small, but a book can have thousands of pages.
        if cache.len() >= MAX_CACHED_LINK_PAGES {
            cache.clear();
        }
        cache.insert(page_index, links.clone());
        links
    }

    fn read_page_links(&self, page: &Page<'p>) -> Vec<PdfLinkArea> {
        let Some(annotations) = page.raw().get::<Array<'p>>(b"Annots") else {
            return Vec::new();
        };
        let [width, height] = Self::page_size(page);
        let to_displayed = page.initial_transform(true).to_kurbo();
        let mut links = Vec::new();
        // The text of the pages linked to, read once for all links of this one.
        let mut texts = HashMap::new();
        for (position, annotation) in annotations.iter::<Dict<'p>>().enumerate() {
            let subtype = annotation.get::<Name<'_>>(b"Subtype");
            let is_link = subtype
                .as_ref()
                .is_some_and(|name| name.as_ref() == b"Link");
            let is_attachment = subtype
                .as_ref()
                .is_some_and(|name| name.as_ref() == b"FileAttachment");
            if !is_link && !is_attachment {
                continue;
            }
            let Some(rect) = annotation.get::<PdfRect>(b"Rect") else {
                continue;
            };
            let target = if is_attachment {
                annotation_attachment(&annotation).map(|(name, _)| PdfLinkTarget::PageAttachment {
                    annotation: u16::try_from(position).unwrap_or(u16::MAX),
                    name,
                })
            } else {
                self.link_target(&annotation)
            };
            let Some(target) = target else {
                continue;
            };
            let displayed =
                to_displayed.transform_rect_bbox(Rect::new(rect.x0, rect.y0, rect.x1, rect.y1));
            let bounds = [
                (displayed.x0 as f32 / width).clamp(0.0, 1.0),
                (displayed.y0 as f32 / height).clamp(0.0, 1.0),
                (displayed.x1 as f32 / width).clamp(0.0, 1.0),
                (displayed.y1 as f32 / height).clamp(0.0, 1.0),
            ];
            if bounds[2] > bounds[0] && bounds[3] > bounds[1] {
                let mut target = target;
                let mut top = self.link_top(&annotation);
                if let (PdfLinkTarget::InternalPage(page), Some(at)) = (&target, top) {
                    let (page, at) = self.past_the_break(*page, at, &mut texts);
                    (target, top) = (PdfLinkTarget::InternalPage(page), Some(at));
                }
                links.push(PdfLinkArea {
                    bounds,
                    target,
                    top,
                    color: link_color(&annotation),
                });
            }
        }
        links
    }

    /// Where a link that names `top` on `page` really lands. LaTeX can leave
    /// the anchor of what begins a page at the foot of the page before
    /// ("Proposition 2.2", or a theorem moved over whole): when nothing but
    /// the page number stands below the height named, the link means the head
    /// of the next page.
    fn past_the_break(
        &self,
        page: usize,
        top: f32,
        texts: &mut HashMap<usize, GlyphTops>,
    ) -> (usize, f32) {
        if top < ANCHOR_FROM || page + 1 >= self.pdf.pages().len() {
            return (page, top);
        }
        let here = texts.entry(page).or_insert_with(|| self.glyph_tops(page));
        let (mut above, mut below) = (0_usize, 0_usize);
        for (at, numeral) in here.iter() {
            if *at < top - 0.005 {
                above += 1;
            } else if *at >= FOOT_FROM && *numeral {
                below += 1;
            } else {
                return (page, top);
            }
        }
        if above < TEXT_ABOVE || below > FOOT_CHARS {
            return (page, top);
        }
        let next = texts
            .entry(page + 1)
            .or_insert_with(|| self.glyph_tops(page + 1));
        // The very first text, a running head included: what is looked up
        // there reaches a little further down.
        let head = next.iter().map(|(at, _)| *at).fold(f32::MAX, f32::min);
        if head < ANCHOR_FROM {
            (page + 1, head)
        } else {
            (page, top)
        }
    }

    fn glyph_tops(&self, page_index: usize) -> GlyphTops {
        let Some(page) = self.pdf.pages().get(page_index) else {
            return Vec::new();
        };
        let [_, height] = Self::page_size(page);
        self.page_glyphs(page)
            .unwrap_or_default()
            .iter()
            .filter(|glyph| !glyph.text.is_blank())
            .map(|glyph| {
                let numeral = glyph
                    .text
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '–' | '—'));
                (glyph.bounds[1] / height.max(1.0), numeral)
            })
            .collect()
    }

    // ----- outline -------------------------------------------------------

    /// The label of every page (`/PageLabels`): "i", "ii", "1", "A-3", a cover
    /// named "Cover" ... Pages before the first range, and a document without
    /// labels, are numbered 1, 2, 3.
    pub(super) fn collect_page_labels(&self, page_count: usize) -> Vec<String> {
        let mut ranges: Vec<(usize, LabelRange)> = Vec::new();
        if let Some(tree) = self
            .catalog()
            .and_then(|catalog| catalog.get::<Dict<'p>>(b"PageLabels"))
        {
            collect_number_tree(&tree, 0, &mut ranges);
        }
        ranges.sort_by_key(|(start, _)| *start);
        page_labels_from_ranges(&ranges, page_count)
    }

    pub(super) fn collect_outline(&self) -> Vec<OutlineEntry> {
        let mut output = Vec::new();
        let first = self
            .catalog()
            .and_then(|catalog| catalog.get::<Dict<'p>>(b"Outlines"))
            .and_then(|outlines| outlines.get::<Dict<'p>>(b"First"));
        let mut visited = HashSet::new();
        self.append_outline_level(first, 0, &mut output, &mut visited);
        output
    }

    fn append_outline_level(
        &self,
        mut current: Option<Dict<'p>>,
        depth: usize,
        output: &mut Vec<OutlineEntry>,
        visited: &mut HashSet<ObjectIdentifier>,
    ) {
        while let Some(item) = current {
            if output.len() >= MAX_OUTLINE_ENTRIES {
                break;
            }
            if let Some(id) = item.obj_id() {
                if !visited.insert(id) {
                    break;
                }
            }
            // Items with an empty title (some converters write hundreds of
            // `/Title ()` entries) are not shown, but their children still are.
            let title = item
                .get::<PdfString<'_>>(b"Title")
                .map(|title| single_line(&decode_text_string(title.as_bytes())))
                .filter(|title| !title.is_empty());
            if let Some(title) = title {
                let page_index = match self.link_target(&item) {
                    Some(PdfLinkTarget::InternalPage(index)) => Some(index),
                    _ => None,
                };
                output.push(OutlineEntry {
                    title,
                    page_index,
                    depth,
                });
            }
            if depth < MAX_TREE_DEPTH {
                self.append_outline_level(
                    item.get::<Dict<'p>>(b"First"),
                    depth + 1,
                    output,
                    visited,
                );
            }
            current = item.get::<Dict<'p>>(b"Next");
        }
    }

    // ----- metadata ------------------------------------------------------

    pub(super) fn collect_metadata(&self) -> Vec<(String, String)> {
        let info = self.pdf.metadata();
        let mut metadata = Vec::new();
        let text_fields = [
            ("Title", &info.title),
            ("Author", &info.author),
            ("Subject", &info.subject),
            ("Keywords", &info.keywords),
            ("Creator", &info.creator),
            ("Producer", &info.producer),
        ];
        for (label, value) in text_fields {
            let text = value.as_ref().map(|value| decode_text_string(value));
            if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
                metadata.push((label.to_owned(), text));
            }
        }
        for (label, value) in [
            ("Creation date", info.creation_date),
            ("Modification date", info.modification_date),
        ] {
            if let Some(value) = value {
                metadata.push((label.to_owned(), format_date(&value)));
            }
        }
        if let Some(page) = self.page(0) {
            let [width, height] = Self::page_size(page);
            metadata.push((
                "First page size".to_owned(),
                format!("{width:.1} × {height:.1} pt"),
            ));
        }
        metadata
    }

    // ----- attachments ---------------------------------------------------

    /// Embedded files in name-tree order, as (display name, file specification).
    fn embedded_files(&self) -> Vec<(String, Dict<'p>)> {
        let Some(tree) = self
            .catalog()
            .and_then(|catalog| catalog.get::<Dict<'p>>(b"Names"))
            .and_then(|names| names.get::<Dict<'p>>(b"EmbeddedFiles"))
        else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        collect_name_tree(&tree, 0, &mut entries);
        entries
            .into_iter()
            .filter_map(|(key, value)| {
                let Object::Dict(spec) = value else {
                    return None;
                };
                let name = spec
                    .get::<PdfString<'_>>(b"UF")
                    .or_else(|| spec.get::<PdfString<'_>>(b"F"))
                    .map(|name| decode_text_string(name.as_bytes()))
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| decode_text_string(&key));
                Some((name, spec))
            })
            .collect()
    }

    pub(super) fn collect_attachments(&self) -> Vec<AttachmentInfo> {
        self.embedded_files()
            .into_iter()
            .take(usize::from(u16::MAX))
            .enumerate()
            .map(|(index, (name, spec))| {
                let stream = embedded_stream(&spec);
                let declared = stream
                    .as_ref()
                    .and_then(|stream| stream.dict().get::<Dict<'_>>(b"Params"))
                    .and_then(|params| params.get::<i64>(b"Size"))
                    .and_then(|size| usize::try_from(size).ok());
                let size_bytes = declared
                    .or_else(|| {
                        stream.and_then(|stream| {
                            let encoded = stream.raw_data().len();
                            if encoded > MAX_SIZE_PROBE_BYTES {
                                // Not decoded just to be listed: a compressed
                                // stream can be far larger than its data.
                                return Some(encoded);
                            }
                            stream.decoded().ok().map(|data| data.len())
                        })
                    })
                    .unwrap_or(0);
                AttachmentInfo {
                    index: index as u16,
                    name,
                    size_bytes,
                }
            })
            .collect()
    }

    /// The name and bytes of the file of a file-attachment icon on a page.
    pub(super) fn page_attachment_data(
        &self,
        page_index: usize,
        annotation: usize,
    ) -> Result<(String, Vec<u8>), String> {
        let page = self
            .page(page_index)
            .ok_or_else(|| "The page no longer exists".to_owned())?;
        let (name, spec) = page
            .raw()
            .get::<Array<'p>>(b"Annots")
            .and_then(|annotations| annotations.iter::<Dict<'p>>().nth(annotation))
            .and_then(|annotation| annotation_attachment(&annotation))
            .ok_or_else(|| "The attachment no longer exists".to_owned())?;
        Ok((name, embedded_bytes(&spec)?))
    }

    /// The name and bytes of one of the document's embedded files.
    pub(super) fn attachment_data(&self, index: usize) -> Result<(String, Vec<u8>), String> {
        let (name, spec) = self
            .embedded_files()
            .into_iter()
            .nth(index)
            .ok_or_else(|| "The attachment no longer exists".to_owned())?;
        Ok((name, embedded_bytes(&spec)?))
    }

    /// Writes the file of a file-attachment icon on a page.
    pub(super) fn write_page_attachment(
        &self,
        page_index: usize,
        annotation: usize,
        destination: &Path,
    ) -> Result<String, String> {
        let (name, data) = self.page_attachment_data(page_index, annotation)?;
        write_file(&data, destination)?;
        Ok(name)
    }

    pub(super) fn write_attachment(
        &self,
        index: usize,
        destination: &Path,
    ) -> Result<String, String> {
        let (name, data) = self.attachment_data(index)?;
        write_file(&data, destination)?;
        Ok(name)
    }

    // ----- signatures ----------------------------------------------------

    pub(super) fn collect_signatures(&self) -> Vec<SignatureInfo> {
        let Some(fields) = self
            .catalog()
            .and_then(|catalog| catalog.get::<Dict<'p>>(b"AcroForm"))
            .and_then(|form| form.get::<Array<'p>>(b"Fields"))
        else {
            return Vec::new();
        };
        let mut signatures = Vec::new();
        let mut visited = HashSet::new();
        for field in fields.iter::<Dict<'p>>() {
            collect_signature_fields(&field, false, 0, &mut visited, &mut signatures);
        }
        signatures
    }
}

/// The name and file specification of a FileAttachment annotation.
fn annotation_attachment<'a>(annotation: &Dict<'a>) -> Option<(String, Dict<'a>)> {
    let spec = annotation.get::<Dict<'a>>(b"FS")?;
    embedded_stream(&spec)?;
    let name = spec
        .get::<PdfString<'_>>(b"UF")
        .or_else(|| spec.get::<PdfString<'_>>(b"F"))
        .map(|name| decode_text_string(name.as_bytes()))
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "attachment".to_owned());
    Some((name, spec))
}

fn embedded_bytes(spec: &Dict<'_>) -> Result<Vec<u8>, String> {
    let stream = embedded_stream(spec)
        .ok_or_else(|| "The attachment has no embedded file data".to_owned())?;
    let data = stream
        .decoded()
        .map_err(|error| format!("Could not decode the attachment: {error:?}"))?;
    Ok(data.as_ref().to_vec())
}

fn write_file(data: &[u8], destination: &Path) -> Result<(), String> {
    std::fs::write(destination, data)
        .map_err(|error| format!("Could not write the attachment: {error}"))
}

fn embedded_stream<'a>(spec: &Dict<'a>) -> Option<Stream<'a>> {
    let files = spec.get::<Dict<'a>>(b"EF")?;
    files
        .get::<Stream<'a>>(b"UF")
        .or_else(|| files.get::<Stream<'a>>(b"F"))
}

fn collect_signature_fields<'a>(
    field: &Dict<'a>,
    inherited_signature: bool,
    depth: usize,
    visited: &mut HashSet<ObjectIdentifier>,
    output: &mut Vec<SignatureInfo>,
) {
    if depth > MAX_TREE_DEPTH || visited.len() >= MAX_FORM_FIELDS {
        return;
    }
    if let Some(id) = field.obj_id() {
        if !visited.insert(id) {
            return;
        }
    }
    let is_signature = field
        .get::<Name<'_>>(b"FT")
        .map(|kind| kind.as_ref() == b"Sig")
        .unwrap_or(inherited_signature);
    if is_signature {
        if let Some(value) = field.get::<Dict<'a>>(b"V") {
            output.push(SignatureInfo {
                index: u16::try_from(output.len()).unwrap_or(u16::MAX),
                reason: value
                    .get::<PdfString<'_>>(b"Reason")
                    .map(|reason| decode_text_string(reason.as_bytes())),
                signing_date: value
                    .get::<PdfString<'_>>(b"M")
                    .map(|date| decode_text_string(date.as_bytes())),
                contents_size: value
                    .get::<PdfString<'_>>(b"Contents")
                    .map(|contents| contents.as_bytes().len())
                    .unwrap_or(0),
            });
        }
    }
    if let Some(kids) = field.get::<Array<'a>>(b"Kids") {
        for kid in kids.iter::<Dict<'a>>() {
            collect_signature_fields(&kid, is_signature, depth + 1, visited, output);
        }
    }
}

/// Appends every (key, value) pair of a name tree in key order.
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

/// One range of the `/PageLabels` tree.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct LabelRange {
    /// `D`, `R`, `r`, `A`, `a`, or `None` for a label that is only the prefix.
    style: Option<u8>,
    prefix: String,
    first_number: i64,
}

fn collect_number_tree(node: &Dict<'_>, depth: usize, output: &mut Vec<(usize, LabelRange)>) {
    let mut budget = MAX_TREE_NODES;
    walk_number_tree(node, depth, &mut budget, output);
}

fn walk_number_tree(
    node: &Dict<'_>,
    depth: usize,
    budget: &mut usize,
    output: &mut Vec<(usize, LabelRange)>,
) {
    if depth > MAX_TREE_DEPTH || output.len() >= MAX_NAME_TREE_ENTRIES || *budget == 0 {
        return;
    }
    *budget -= 1;
    if let Some(numbers) = node.get::<Array<'_>>(b"Nums") {
        let mut items = numbers.flex_iter();
        while let (Some(key), Some(value)) = (items.next::<i64>(), items.next::<Dict<'_>>()) {
            let style = value
                .get::<Name<'_>>(b"S")
                .and_then(|name| name.as_ref().first().copied());
            let prefix = value
                .get::<PdfString<'_>>(b"P")
                .map(|text| {
                    decode_text_string(text.as_bytes())
                        .chars()
                        .take(MAX_LABEL_PREFIX_CHARS)
                        .collect::<String>()
                })
                .unwrap_or_default();
            let first_number = value.get::<i64>(b"St").unwrap_or(1);
            if let Ok(start) = usize::try_from(key) {
                output.push((
                    start,
                    LabelRange {
                        style,
                        prefix,
                        first_number,
                    },
                ));
            }
            if output.len() >= MAX_NAME_TREE_ENTRIES {
                return;
            }
        }
    }
    if let Some(kids) = node.get::<Array<'_>>(b"Kids") {
        for kid in kids.iter::<Dict<'_>>() {
            walk_number_tree(&kid, depth + 1, budget, output);
        }
    }
}

/// The label of each of `page_count` pages from ranges sorted by first page.
pub(super) fn page_labels_from_ranges(
    ranges: &[(usize, LabelRange)],
    page_count: usize,
) -> Vec<String> {
    let default = LabelRange {
        style: Some(b'D'),
        prefix: String::new(),
        first_number: 1,
    };
    // Ranges come sorted by first page, so the one a page falls in is found by
    // bisection (a file can hold a hundred thousand of them).
    let sorted = ranges.windows(2).all(|pair| pair[0].0 <= pair[1].0);
    (0..page_count)
        .map(|page| {
            let found = if sorted {
                ranges
                    .partition_point(|(start, _)| *start <= page)
                    .checked_sub(1)
                    .map(|index| &ranges[index])
            } else {
                ranges.iter().rev().find(|(start, _)| *start <= page)
            };
            let (start, range) = found.map_or((0, &default), |(start, range)| (*start, range));
            let number = range
                .first_number
                .saturating_add(i64::try_from(page - start).unwrap_or(i64::MAX));
            let digits = match range.style {
                Some(b'D') => number.to_string(),
                Some(b'R') => roman(number, true),
                Some(b'r') => roman(number, false),
                Some(b'A') => letters(number, true),
                Some(b'a') => letters(number, false),
                _ => String::new(),
            };
            format!("{}{digits}", range.prefix)
        })
        .collect()
}

/// Roman numerals; numbers that have none (zero, negative, huge) are written in digits.
fn roman(number: i64, upper: bool) -> String {
    if !(1..4000).contains(&number) {
        return number.to_string();
    }
    const PARTS: [(i64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rest = number;
    let mut text = String::new();
    for (value, symbol) in PARTS {
        while rest >= value {
            text.push_str(symbol);
            rest -= value;
        }
    }
    if upper {
        text
    } else {
        text.to_lowercase()
    }
}

/// A, B ... Z, AA, BB ... ZZ, AAA ... (the PDF way: the letter repeats).
fn letters(number: i64, upper: bool) -> String {
    if number < 1 {
        return number.to_string();
    }
    let index = (number - 1) % 26;
    let repeat = (number - 1) / 26 + 1;
    if repeat > MAX_LABEL_LETTER_REPEAT {
        return number.to_string();
    }
    let base = if upper { b'A' } else { b'a' };
    let letter = char::from(base + index as u8);
    std::iter::repeat_n(letter, repeat as usize).collect()
}

/// Collapses line breaks and runs of whitespace into single spaces, for
/// titles that are shown on one line (outline entries often contain CR LF).
fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decodes a PDF text string: UTF-16 with a byte-order mark, UTF-8 with a
/// BOM, or PDFDocEncoding.
pub(super) fn decode_text_string(bytes: &[u8]) -> String {
    let decoded = if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        decode_utf16(rest, u16::from_be_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        decode_utf16(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        bytes.iter().map(|byte| pdf_doc_encoding(*byte)).collect()
    };
    decoded.trim_end_matches('\0').to_owned()
}

fn decode_utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| read(*pair));
    char::decode_utf16(units)
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn pdf_doc_encoding(byte: u8) -> char {
    const HIGH: [char; 33] = [
        '•', '†', '‡', '…', '—', '–', 'ƒ', '⁄', '‹', '›', '−', '‰', '„', '“', '”', '‘', '’', '‚',
        '™', 'ﬁ', 'ﬂ', 'Ł', 'Œ', 'Š', 'Ÿ', 'Ž', 'ı', 'ł', 'œ', 'š', 'ž', '\u{FFFD}', '€',
    ];
    match byte {
        0x80..=0xA0 => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

fn format_date(date: &DateTime) -> String {
    let sign = if date.utc_offset_hour < 0 { '-' } else { '+' };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {sign}{:02}:{:02}",
        date.year,
        date.month,
        date.day,
        date.hour,
        date.minute,
        date.second,
        date.utc_offset_hour.unsigned_abs(),
        date.utc_offset_minute,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_strings_decode_every_pdf_encoding() {
        assert_eq!(decode_text_string(b"Plain"), "Plain");
        assert_eq!(
            decode_text_string(&[0xFE, 0xFF, 0x00, 0x44, 0x1E, 0xA1]),
            "D\u{1EA1}"
        );
        assert_eq!(decode_text_string(&[0xEF, 0xBB, 0xBF, 0xC3, 0xA9]), "é");
        assert_eq!(decode_text_string(&[0x93, 0xA0]), "ﬁ€");
        assert_eq!(decode_text_string(&[0xE9]), "é");
    }

    #[test]
    fn dates_are_formatted_with_their_offset() {
        let date = DateTime {
            year: 2026,
            month: 12,
            day: 2,
            hour: 9,
            minute: 5,
            second: 7,
            utc_offset_hour: -3,
            utc_offset_minute: 30,
        };
        assert_eq!(format_date(&date), "2026-12-02 09:05:07 -03:30");
    }

    #[test]
    fn titles_are_shown_on_one_line() {
        assert_eq!(
            single_line("ON COMMON\r\nINDEX  DIVISORS\n"),
            "ON COMMON INDEX DIVISORS"
        );
        assert_eq!(single_line("  \r\n "), "");
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    fn range(style: Option<u8>, prefix: &str, first_number: i64) -> LabelRange {
        LabelRange {
            style,
            prefix: prefix.to_owned(),
            first_number,
        }
    }

    #[test]
    fn a_document_without_labels_is_numbered_from_one() {
        assert_eq!(page_labels_from_ranges(&[], 3), ["1", "2", "3"]);
    }

    #[test]
    fn front_matter_in_roman_numerals_then_arabic_from_one() {
        let ranges = [(0, range(Some(b'r'), "", 1)), (4, range(Some(b'D'), "", 1))];
        assert_eq!(
            page_labels_from_ranges(&ranges, 7),
            ["i", "ii", "iii", "iv", "1", "2", "3"]
        );
    }

    #[test]
    fn covers_prefixes_letters_and_a_start_number_are_honoured() {
        let ranges = [
            (0, range(None, "Cover", 1)),
            (1, range(Some(b'R'), "", 9)),
            (3, range(Some(b'D'), "A-", 5)),
            (5, range(Some(b'a'), "", 27)),
        ];
        assert_eq!(
            page_labels_from_ranges(&ranges, 7),
            ["Cover", "IX", "X", "A-5", "A-6", "aa", "bb"]
        );
    }

    #[test]
    fn pages_before_the_first_range_use_plain_numbers() {
        let ranges = [(2, range(Some(b'r'), "", 1))];
        assert_eq!(page_labels_from_ranges(&ranges, 4), ["1", "2", "i", "ii"]);
    }

    #[test]
    fn roman_numerals_follow_the_subtractive_rule() {
        assert_eq!(roman(4, false), "iv");
        assert_eq!(roman(1994, true), "MCMXCIV");
        assert_eq!(roman(0, true), "0");
    }

    #[test]
    fn a_huge_start_number_or_letter_run_makes_no_huge_label() {
        let ranges = [
            (0, range(Some(b'A'), "", i64::MAX)),
            (1, range(Some(b'a'), "", 27 * 1000)),
            (2, range(Some(b'D'), "", i64::MAX)),
        ];
        let labels = page_labels_from_ranges(&ranges, 4);
        assert!(labels.iter().all(|label| label.len() < 40), "{labels:?}");
        // The number counts up from the start without overflowing.
        assert_eq!(labels[3], i64::MAX.to_string());
    }

    #[test]
    fn unsorted_ranges_are_still_read_and_many_ranges_are_quick() {
        let unsorted = [(4, range(Some(b'D'), "", 1)), (0, range(Some(b'r'), "", 1))];
        assert_eq!(page_labels_from_ranges(&unsorted, 6)[5], "vi"); // as before: the last one listed that fits
        let many: Vec<_> = (0..100_000)
            .map(|n| (n, range(Some(b'D'), "", n as i64)))
            .collect();
        let started = std::time::Instant::now();
        let labels = page_labels_from_ranges(&many, 100_000);
        assert_eq!(labels[99_999], "99999");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}

/// The colour of the border of a link annotation (`/C`) when the border is
/// drawn: a width other than zero in `/BS` or `/Border`.
fn link_color(annotation: &Dict<'_>) -> Option<[u8; 3]> {
    let width = annotation
        .get::<Dict<'_>>(b"BS")
        .and_then(|style| style.get::<f32>(b"W"))
        .or_else(|| {
            let border = annotation.get::<Array<'_>>(b"Border")?;
            border.iter::<f32>().nth(2)
        })
        .unwrap_or(1.0);
    if width <= 0.0 {
        return None;
    }
    let parts: Vec<f32> = annotation.get::<Array<'_>>(b"C")?.iter::<f32>().collect();
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    match parts.as_slice() {
        [gray] => Some([byte(*gray); 3]),
        [red, green, blue] => Some([byte(*red), byte(*green), byte(*blue)]),
        _ => None,
    }
}
