//! The mathematical structure of the open documents (sections, definitions,
//! theorems, proofs ...): which pages have been read, what was found, the
//! reader's corrections, and the scheduling of the reading.
//!
//! Pages are read only while the Structure view is open or references are
//! shown as links, nearest to the reading position first. Without the Structure
//! view, only the pages near the reading position are read, unless the reader
//! asked for the whole document to be read while idle.

use crate::app::structure_store::{self, Correction, Corrections, StoredPage};
use crate::app::*;
use crate::math::structure::{
    Confidence, Graph, Kind, MathItem, Method, PageReferences, PageView, Spot,
};
use std::collections::HashSet;
use std::path::Path;

/// Pages asked for per frame at most; the worker's background queue is small.
const PAGES_PER_FRAME: usize = 2;
/// Pages outstanding at once.
const MAX_OUTSTANDING: usize = 3;
/// A section label on this many pages is a running head.
const RUNNING_HEAD_PAGES: usize = 3;
/// A stretch of this many pages or more with no bookmark is filled with the
/// sections found in the text.
const BOOKMARK_GAP: usize = 60;
/// Results are written at most this often while pages are read.
const SAVE_EVERY: Duration = Duration::from_secs(3);
/// Pages each side of the reading position read when only references need them.
const NEAR_PAGES: usize = 12;
/// Nothing done for this long counts as idle.
const IDLE_AFTER: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq)]
enum PageStructure {
    Unknown,
    Requested,
    /// A scan or a damaged page: nothing to read.
    Unreadable,
    Items(Vec<MathItem>),
}

#[derive(Debug, Default)]
struct DocumentStructure {
    pages: Vec<PageStructure>,
    /// What each page refers to, parallel to `pages`.
    references: Vec<PageReferences>,
    /// The relations of the pages read so far; dropped when a page is added.
    graph: Option<std::rc::Rc<Graph>>,
    /// A page was read since the graph was built.
    graph_stale: bool,
    graph_built: Option<Instant>,
    corrections: Corrections,
    /// The stored index and corrections were looked for.
    restored: bool,
    /// Pages read since the last write.
    unsaved: bool,
    saved_at: Option<Instant>,
}

impl DocumentStructure {
    fn stored(&self) -> Vec<StoredPage> {
        self.pages
            .iter()
            .map(|page| match page {
                PageStructure::Items(items) => StoredPage::Items(items.clone()),
                PageStructure::Unreadable => StoredPage::Unreadable,
                PageStructure::Unknown | PageStructure::Requested => StoredPage::Unknown,
            })
            .collect()
    }

    fn flush(&mut self, path: &Path) {
        if self.unsaved {
            structure_store::save_index(path, &self.stored(), &self.references);
            self.unsaved = false;
            self.saved_at = Some(Instant::now());
        }
    }

    /// Section labels that come back on several pages: running heads, which
    /// the page-by-page detector cannot tell from a section.
    fn running_heads(&self) -> HashSet<&str> {
        let mut pages_of: HashMap<&str, usize> = HashMap::new();
        for page in &self.pages {
            if let PageStructure::Items(items) = page {
                for item in items.iter().filter(|item| item.kind == Kind::Section) {
                    *pages_of.entry(item.label.as_str()).or_default() += 1;
                }
            }
        }
        pages_of
            .into_iter()
            .filter(|(_, count)| *count >= RUNNING_HEAD_PAGES)
            .map(|(label, _)| label)
            .collect()
    }

    /// The heading on `page` that a bookmark names, as printed (with its
    /// number), when the bookmark has no number of its own.
    fn heading_label(&self, page: usize, entry: &OutlineEntry) -> Option<String> {
        let PageStructure::Items(items) = self.pages.get(page)? else {
            return None;
        };
        if entry.title.chars().any(|c| c.is_ascii_digit()) {
            return None;
        }
        let plain = |text: &str| -> String {
            text.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        };
        let title = plain(&entry.title);
        let sections: Vec<&MathItem> = items
            .iter()
            .filter(|item| {
                item.kind == Kind::Section
                    && item.number.is_some()
                    && item.confidence != Confidence::Low
                    && !self.corrections.get(&item.id()).is_some_and(|c| c.hidden)
            })
            .collect();
        // The title after the number: "1.1. Giới thiệu" → "giớithiệu".
        let found = sections.iter().find(|item| {
            let rest = item
                .label
                .split_once(char::is_whitespace)
                .map_or("", |(_, rest)| rest);
            let rest = plain(rest);
            item.depth > 0
                && rest.chars().count() >= 3
                && (title.contains(&rest) || (title.chars().count() >= 4 && rest.contains(&title)))
        });
        if let Some(item) = found {
            // The number as printed, then the bookmark's own title: the label
            // of the item can stop at the end of the first line of a heading.
            let number = item.label.split_whitespace().next().unwrap_or("");
            return Some(format!("{number} {}", entry.title));
        }
        // "Chương 1" with the title set on lines of its own.
        let chapters: Vec<&&MathItem> = sections.iter().filter(|item| item.depth == 0).collect();
        match (entry.depth, chapters.as_slice()) {
            (0, [chapter]) if entry.page_index == Some(page) => {
                Some(format!("{}. {}", chapter.label, entry.title))
            }
            _ => None,
        }
    }

    /// Pages not read yet, or being read.
    fn pending(&self) -> bool {
        self.pages
            .iter()
            .any(|page| matches!(page, PageStructure::Unknown | PageStructure::Requested))
    }

    /// Pages within `reach` of `current` remain to be read.
    fn pending_within(&self, current: usize, reach: usize) -> bool {
        let from = current.saturating_sub(reach);
        let to = (current + reach + 1).min(self.pages.len());
        self.pages.get(from..to).is_some_and(|pages| {
            pages
                .iter()
                .any(|page| matches!(page, PageStructure::Unknown | PageStructure::Requested))
        })
    }
}

/// What the Structure list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) struct StructureFilter {
    /// Only this kind (by the reader's correction when there is one).
    pub kind: Option<Kind>,
    /// Weak matches (Low confidence) are listed too.
    pub candidates: bool,
    /// Items the reader hid are listed too.
    pub hidden: bool,
}

impl Default for StructureFilter {
    fn default() -> Self {
        Self {
            kind: None,
            candidates: true,
            hidden: false,
        }
    }
}

/// Pinned statements per document, at most.
const MAX_PINS: usize = 4;
/// While pages are still being read, the relations are rebuilt at most this often.
const GRAPH_REFRESH: Duration = Duration::from_millis(400);

/// A statement kept on screen: where it is, as a page and a box.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) struct Pin {
    pub path: PathBuf,
    pub title: String,
    pub page: usize,
    pub bounds: [f32; 4],
}

/// Where an item is in a document's pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) struct ItemRef {
    pub page: usize,
    pub index: usize,
}

#[derive(Default)]
pub(in crate::app) struct StructureState {
    documents: HashMap<PathBuf, DocumentStructure>,
    pub filter: StructureFilter,
    /// The item last chosen in the list, drawn on its page: page and bounds.
    pub highlight: Option<(usize, [f32; 4])>,
    /// Statements kept on screen while reading on.
    pub pins: Vec<Pin>,
    /// The item whose relations are shown.
    pub selected: Option<ItemRef>,
    /// The local map of the selected item is open.
    pub map_open: bool,
    /// When the reader last did anything (scrolled, moved the mouse, typed).
    last_activity: Option<Instant>,
}

impl StructureState {
    fn idle(&self) -> bool {
        self.last_activity
            .is_none_or(|at| at.elapsed() >= IDLE_AFTER)
    }

    /// Forgets requests that were never answered (the document was reopened).
    pub(in crate::app) fn forget_outstanding(&mut self, path: &Path) {
        if let Some(document) = self.documents.get_mut(path) {
            for page in &mut document.pages {
                if *page == PageStructure::Requested {
                    *page = PageStructure::Unknown;
                }
            }
        }
    }

    pub(in crate::app) fn flush_all(&mut self) {
        for (path, document) in &mut self.documents {
            document.flush(path);
        }
    }

    pub(in crate::app) fn forget_document(&mut self, path: &Path) {
        if let Some(document) = self.documents.get_mut(path) {
            document.flush(path);
        }
        self.documents.remove(path);
        self.highlight = None;
        self.selected = None;
        self.map_open = false;
        self.pins.retain(|pin| pin.path != path);
    }

    pub(in crate::app) fn record(
        &mut self,
        path: &Path,
        page_index: usize,
        items: Option<Vec<MathItem>>,
        references: PageReferences,
    ) {
        let Some(document) = self.documents.get_mut(path) else {
            return;
        };
        let Some(page) = document.pages.get_mut(page_index) else {
            return;
        };
        if let Some(slot) = document.references.get_mut(page_index) {
            *slot = references;
        }
        document.graph_stale = true;
        *page = match items {
            Some(items) => PageStructure::Items(items),
            None => PageStructure::Unreadable,
        };
        document.unsaved = true;
    }

    /// The items of `path` that pass the filter, in reading order.
    pub(in crate::app) fn visible(&self, path: &Path) -> Vec<ItemRef> {
        let Some(document) = self.documents.get(path) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for (page, entry) in document.pages.iter().enumerate() {
            let PageStructure::Items(items) = entry else {
                continue;
            };
            for (index, item) in items.iter().enumerate() {
                let correction = document.corrections.get(&item.id());
                let kind = correction.and_then(|c| c.kind).unwrap_or(item.kind);
                let hidden = correction.is_some_and(|c| c.hidden);
                let confirmed = correction.is_some_and(|c| c.confirmed);
                let candidate = item.confidence == Confidence::Low && !confirmed;
                // Sections are in the Outline view, not here.
                if kind == Kind::Section {
                    continue;
                }
                if (hidden && !self.filter.hidden)
                    || (candidate && !self.filter.candidates)
                    || self.filter.kind.is_some_and(|wanted| wanted != kind)
                {
                    continue;
                }
                found.push(ItemRef { page, index });
            }
        }
        found
    }

    pub(in crate::app) fn item(&self, path: &Path, at: ItemRef) -> Option<&MathItem> {
        match self.documents.get(path)?.pages.get(at.page)? {
            PageStructure::Items(items) => items.get(at.index),
            _ => None,
        }
    }

    /// The sections found in the text, as the entries of a table of contents,
    /// for a document that has no outline of its own.
    pub(in crate::app) fn contents(&self, path: &Path) -> Vec<OutlineEntry> {
        let Some(document) = self.documents.get(path) else {
            return Vec::new();
        };
        let running = document.running_heads();
        let mut started = HashSet::new();
        let mut heads = HashSet::new();
        // Titles that are set as headings somewhere: their running heads add nothing.
        let bodied: HashSet<&str> = document
            .pages
            .iter()
            .filter_map(|page| match page {
                PageStructure::Items(items) => Some(items),
                _ => None,
            })
            .flatten()
            .filter(|item| item.kind == Kind::Section && item.method != Method::RunningHead)
            .map(|item| item.label.as_str())
            .collect();
        let mut candidates = Vec::new();
        for (page, entry) in document.pages.iter().enumerate() {
            let PageStructure::Items(items) = entry else {
                continue;
            };
            for item in items {
                let correction = document.corrections.get(&item.id());
                let kind = correction.and_then(|c| c.kind).unwrap_or(item.kind);
                let confirmed = correction.is_some_and(|c| c.confirmed);
                if kind != Kind::Section
                    || correction.is_some_and(|c| c.hidden)
                    || (item.confidence == Confidence::Low && !confirmed)
                {
                    continue;
                }
                // A running head names the section from where it first shows.
                if item.method == Method::RunningHead
                    && (bodied.contains(item.label.as_str()) || !heads.insert(item.label.as_str()))
                {
                    continue;
                }
                // A heading repeated at the top of many pages is one section.
                if item.kind == Kind::Section
                    && !confirmed
                    && running.contains(item.label.as_str())
                    && !started.insert(item.label.as_str())
                {
                    continue;
                }
                let chapter = item
                    .number
                    .as_deref()
                    .and_then(|number| number.split('.').next())
                    .and_then(|first| first.parse::<u32>().ok());
                // The second number of "1.4": where the section stands in its chapter.
                let part = item
                    .number
                    .as_deref()
                    .and_then(|number| number.split('.').nth(1))
                    .and_then(|second| second.parse::<u32>().ok());
                candidates.push((
                    (chapter, part, item.confidence != Confidence::High),
                    OutlineEntry {
                        title: item.label.clone(),
                        page_index: Some(page),
                        depth: usize::from(item.depth),
                    },
                ));
            }
        }
        // Where the headings say "Chapter 4", a heading numbered "1." or "2."
        // is a section of the chapter above it, whatever its own number.
        if candidates
            .iter()
            .any(|(_, entry)| crate::math::structure::is_chapter_label(&entry.title))
        {
            let mut current: Option<u32> = None;
            for ((chapter, part, _), entry) in &mut candidates {
                if crate::math::structure::is_chapter_label(&entry.title) {
                    current = *chapter;
                } else if let (1, Some(number), Some(_)) = (entry.depth, *chapter, current) {
                    *part = Some(number);
                    *chapter = current;
                    entry.depth = 2;
                }
            }
        }
        // Chapters count up from the first one found: "17. Prove that ..." in
        // a list of exercises, or the entries of a table of contents ("13.4"
        // before chapter 1), do not continue the count and are left out. When
        // that leaves nothing, everything found is shown.
        let first = candidates
            .iter()
            .filter_map(|((chapter, ..), _)| *chapter)
            .min();
        let mut found: Vec<OutlineEntry> = Vec::new();
        let mut last = first.map_or(0, |first| i64::from(first) - 1);
        let mut added: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        let mut parts: std::collections::HashMap<i64, u32> = std::collections::HashMap::new();
        for ((chapter, part, guess), entry) in &candidates {
            let Some(chapter) = chapter.map(i64::from) else {
                found.push(entry.clone());
                continue;
            };
            if entry.depth <= 1 {
                // The heading of a chapter that was added at its first section
                // gives it its real title.
                if let Some(at) = added.remove(&chapter).filter(|_| chapter == last) {
                    found[at].title = entry.title.clone();
                    continue;
                }
                // A chapter: the next one in the count.
                if chapter != last + 1 {
                    continue;
                }
                last = chapter;
            } else if chapter > last && chapter <= last + 2 {
                // "2.3" under a chapter "2" that was never found as a heading:
                // the chapter is added at the first section of it, so the
                // sections are grouped instead of all standing at one level.
                last = chapter;
                added.insert(chapter, found.len());
                found.push(OutlineEntry {
                    title: format!("Chapter {chapter}"),
                    page_index: entry.page_index,
                    depth: 1,
                });
            } else if chapter > last + 2 {
                continue;
            }
            // A guess at a section ("1.4 Consider ..." in a list of exercises)
            // has to follow the sections before it in its chapter.
            if let (true, Some(part), true) = (entry.depth == 2, part, *guess) {
                if parts
                    .get(&chapter)
                    .is_some_and(|before| *part < *before || *part > before + 2)
                {
                    continue;
                }
            }
            if let (2, Some(part)) = (entry.depth, part) {
                parts.insert(chapter, *part);
            }
            found.push(entry.clone());
        }
        if found.is_empty() {
            return candidates.into_iter().map(|(_, entry)| entry).collect();
        }
        found
    }

    /// Whether any page read so far has the lines of a table of contents.
    pub(in crate::app) fn has_contents(&self, path: &Path) -> bool {
        self.documents.get(path).is_some_and(|document| {
            document
                .references
                .iter()
                .any(|page| !page.contents.is_empty())
        })
    }

    /// The table of contents the document prints for itself, as outline
    /// entries. `labels` is what each page shows as its number; an entry goes
    /// to the page that shows the number it names. `None` when the text has no
    /// such table, or too few of its entries can be placed.
    pub(in crate::app) fn document_contents(
        &self,
        path: &Path,
        labels: &[String],
    ) -> Option<Vec<OutlineEntry>> {
        let document = self.documents.get(path)?;
        let placed = crate::math::structure::place(
            document.references.iter().flat_map(|page| &page.contents),
            labels,
        )?;
        Some(
            placed
                .into_iter()
                .map(|found| OutlineEntry {
                    title: if found.entry.number.is_empty() {
                        found.entry.title.clone()
                    } else {
                        format!("{} {}", found.entry.number, found.entry.title)
                    },
                    page_index: found.page,
                    depth: usize::from(found.entry.depth),
                })
                .collect(),
        )
    }

    /// The bookmarks of a document, made fuller with what the text says: a
    /// bookmark gets the number its heading has ("Giới thiệu" → "1.1. Giới
    /// thiệu"), and a long stretch of pages with no bookmark gets the sections
    /// found there.
    pub(in crate::app) fn fuller_outline(
        &self,
        path: &Path,
        outline: &[OutlineEntry],
    ) -> Vec<OutlineEntry> {
        let Some(document) = self.documents.get(path) else {
            return outline.to_vec();
        };
        let marks: Vec<usize> = outline
            .iter()
            .filter_map(|entry| entry.page_index)
            .collect();
        let last_page = document.pages.len();
        let mut pending: Vec<OutlineEntry> = self
            .contents(path)
            .into_iter()
            .filter(|entry| {
                let page = entry.page_index.unwrap_or(0);
                let before = marks.iter().copied().filter(|mark| *mark <= page).max();
                let after = marks.iter().copied().filter(|mark| *mark > page).min();
                // A section next to a bookmark is that bookmark's own.
                !marks.iter().any(|mark| mark.abs_diff(page) <= 2)
                    && after.unwrap_or(last_page) - before.unwrap_or(0) >= BOOKMARK_GAP
            })
            .collect();
        pending.reverse();
        let mut result = Vec::with_capacity(outline.len() + pending.len());
        for entry in outline {
            while let Some(next) = pending.last() {
                if next.page_index >= entry.page_index {
                    break;
                }
                result.extend(pending.pop());
            }
            let mut entry = entry.clone();
            // A bookmark can land on the page before its heading.
            if let Some(label) = entry.page_index.and_then(|page| {
                [Some(page), page.checked_add(1), page.checked_sub(1)]
                    .into_iter()
                    .flatten()
                    .find_map(|near| document.heading_label(near, &entry))
            }) {
                entry.title = label;
            }
            result.push(entry);
        }
        pending.reverse();
        result.extend(pending);
        result
    }

    /// The relations between the objects read so far, built when asked for and
    /// kept until another page is read.
    pub(in crate::app) fn graph(&mut self, path: &Path) -> Option<std::rc::Rc<Graph>> {
        let document = self.documents.get_mut(path)?;
        let recent = document
            .graph_built
            .is_some_and(|at| at.elapsed() < GRAPH_REFRESH);
        let usable =
            document.graph.is_some() && (!document.graph_stale || (document.pending() && recent));
        if !usable {
            crate::math::structure::settle_captions(&mut document.references);
            let empty = PageReferences::default();
            let views: Vec<PageView<'_>> = document
                .pages
                .iter()
                .enumerate()
                .map(|(page, entry)| PageView {
                    items: match entry {
                        PageStructure::Items(items) => items,
                        _ => &[],
                    },
                    references: document.references.get(page).unwrap_or(&empty),
                })
                .collect();
            document.graph = Some(std::rc::Rc::new(Graph::new(&views)));
            document.graph_stale = false;
            document.graph_built = Some(Instant::now());
        }
        document.graph.clone()
    }

    /// What a link points at: its label, page and box.
    pub(in crate::app) fn spot_info(
        &self,
        path: &Path,
        spot: Spot,
    ) -> Option<(String, usize, [f32; 4])> {
        match spot {
            Spot::Item(loc) => self
                .item(
                    path,
                    ItemRef {
                        page: loc.page,
                        index: loc.index,
                    },
                )
                .map(|item| (item.label.clone(), item.page as usize, item.bounds)),
            Spot::Equation { page, index } => self
                .references(path, page)
                .and_then(|found| found.equations.get(index))
                .map(|label| (format!("Equation ({})", label.number), page, label.bounds)),
            Spot::Entry { page, index } => self
                .references(path, page)
                .and_then(|found| found.entries.get(index))
                .map(|entry| (format!("Reference [{}]", entry.number), page, entry.bounds)),
            Spot::Caption { page, index } => self
                .references(path, page)
                .and_then(|found| found.captions.get(index))
                .map(|caption| (caption.label(), page, caption.bounds)),
        }
    }

    /// What the document has at about `top` (a share of the page from the
    /// top) on `page`: the statement, entry of the references or numbered
    /// equation that starts there, for a link of the PDF that names a height.
    pub(in crate::app) fn spot_at(&self, path: &Path, page: usize, top: f32) -> Option<[f32; 4]> {
        let document = self.documents.get(path)?;
        let mut found: Vec<[f32; 4]> = Vec::new();
        if let Some(PageStructure::Items(items)) = document.pages.get(page) {
            found.extend(
                items
                    .iter()
                    .filter(|item| item.kind != Kind::Section)
                    .map(|item| item.bounds),
            );
        }
        if let Some(references) = document.references.get(page) {
            // A link to a figure or table lands on its caption or on the
            // object (hyperref puts the anchor where the float starts), and
            // what it names is all of it.
            if let Some(caption) = references
                .captions
                .iter()
                .find(|caption| top >= caption.bounds[1] - 0.03 && top <= caption.bounds[3])
            {
                return Some(caption.bounds);
            }
            found.extend(references.entries.iter().map(|entry| entry.bounds));
            found.extend(references.equations.iter().map(|label| label.bounds));
        }
        // A destination sits a little above what it names.
        found
            .into_iter()
            .filter(|bounds| bounds[1] >= top - 0.03 && bounds[1] <= top + 0.06)
            .min_by(|a, b| (a[1] - top).abs().total_cmp(&(b[1] - top).abs()))
    }

    /// Whether a link of the PDF that names `top` on `page` lands on an entry
    /// of the list of references (a citation, whatever its text looks like:
    /// "Smith (2010)", "[Ri2]", a bare number).
    pub(in crate::app) fn lands_on_entry(
        &self,
        path: &Path,
        page: usize,
        top: Option<f32>,
    ) -> bool {
        self.documents
            .get(path)
            .and_then(|document| document.references.get(page))
            .is_some_and(|references| match top {
                Some(top) => references
                    .entries
                    .iter()
                    .any(|entry| entry.bounds[1] >= top - 0.03 && entry.bounds[1] <= top + 0.06),
                // A link to a page as a whole: a list of references is what it
                // names when the page is mostly one.
                None => references.entries.len() >= 5,
            })
    }

    /// Keeps a statement on screen; the same place is kept once and the
    /// oldest goes when there are more than `MAX_PINS`.
    pub(in crate::app) fn pin(&mut self, pin: Pin) {
        if self.pins.iter().any(|other| {
            other.path == pin.path && other.page == pin.page && other.bounds == pin.bounds
        }) {
            return;
        }
        let path = pin.path.clone();
        self.pins.push(pin);
        let kept = self.pins.iter().filter(|other| other.path == path).count();
        if kept > MAX_PINS {
            if let Some(oldest) = self.pins.iter().position(|other| other.path == path) {
                self.pins.remove(oldest);
            }
        }
    }

    /// The labels the numbers printed on the pages read so far make.
    pub(in crate::app) fn printed_labels(
        &self,
        path: &Path,
        page_count: usize,
    ) -> Vec<Option<String>> {
        let Some(document) = self.documents.get(path) else {
            return vec![None; page_count];
        };
        let numbers: Vec<&[crate::math::structure::PrintedNumber]> = (0..page_count)
            .map(|page| {
                document
                    .references
                    .get(page)
                    .map_or(&[][..], |found| found.numbers.as_slice())
            })
            .collect();
        crate::math::structure::infer_labels(&numbers)
    }

    pub(in crate::app) fn references(&self, path: &Path, page: usize) -> Option<&PageReferences> {
        self.documents.get(path)?.references.get(page)
    }

    pub(in crate::app) fn correction(&self, path: &Path, item: &MathItem) -> Correction {
        self.documents
            .get(path)
            .and_then(|document| document.corrections.get(&item.id()))
            .cloned()
            .unwrap_or_default()
    }

    /// Changes the reader's decision about `item` and stores it at once:
    /// corrections are the reader's work, and rare.
    pub(in crate::app) fn correct(
        &mut self,
        path: &Path,
        item: &MathItem,
        change: impl FnOnce(&mut Correction),
    ) {
        let Some(document) = self.documents.get_mut(path) else {
            return;
        };
        let entry = document.corrections.entry(item.id()).or_default();
        change(entry);
        if *entry == Correction::default() {
            document.corrections.remove(&item.id());
        }
        structure_store::save_corrections(path, &document.corrections);
    }

    /// Pages read and pages to read, for the list's footer.
    pub(in crate::app) fn progress(&self, path: &Path) -> (usize, usize) {
        self.documents.get(path).map_or((0, 0), |document| {
            let done = document
                .pages
                .iter()
                .filter(|page| matches!(page, PageStructure::Items(_) | PageStructure::Unreadable))
                .count();
            (done, document.pages.len())
        })
    }

    pub(in crate::app) fn unreadable_pages(&self, path: &Path) -> usize {
        self.documents.get(path).map_or(0, |document| {
            document
                .pages
                .iter()
                .filter(|page| **page == PageStructure::Unreadable)
                .count()
        })
    }
}

impl DdPdfApp {
    /// The Structure view is on screen, or references are shown as links on the
    /// pages: either way the pages are worth reading.
    fn reading_structure(&self) -> bool {
        (self.structure_view_open() || self.settings.reference_links || self.lacks_page_labels())
            && self.document_ready
            && self.page_count > 0
    }

    /// The Structure view or the Outline view is on screen: both use the
    /// sections found in the text, so both need every page.
    fn structure_view_open(&self) -> bool {
        self.settings.show_sidebar
            && !self.settings.sidebar_collapsed
            && (self.settings.sidebar_mode == SidebarMode::Structure
                || (self.settings.sidebar_mode == SidebarMode::Outline
                    && self.details_loaded_mask & DETAILS_OUTLINE != 0))
    }

    /// The document's own table of contents, when its page numbers can be
    /// told: what each page shows is the number its entries name.
    pub(in crate::app) fn printed_contents(&self) -> Option<Vec<OutlineEntry>> {
        let path = self.document_path.as_ref()?;
        if !self.structure.has_contents(path) {
            return None;
        }
        if !self.pdf_names_pages && !self.printed_labels.iter().any(Option::is_some) {
            return None;
        }
        let labels: Vec<String> = (0..self.page_count)
            .map(|page| self.page_label(page))
            .collect();
        self.structure.document_contents(path, &labels)
    }

    /// The PDF names no pages, so what each page prints is read from the text
    /// (while idle, for the whole document).
    fn lacks_page_labels(&self) -> bool {
        self.document_ready && self.page_count > 0 && !self.pdf_names_pages
    }

    /// The number printed on each page of the open document, from the pages
    /// read so far.
    pub(in crate::app) fn refresh_printed_labels(&mut self) {
        self.printed_labels = match self.document_path.as_ref() {
            Some(path) if self.lacks_page_labels() => {
                self.structure.printed_labels(path, self.page_count)
            }
            _ => Vec::new(),
        };
    }

    /// How many pages each side of the reading position are read now: all of
    /// them for the Structure view, or while idle if the reader asked for that,
    /// else only the near ones.
    fn structure_reach(&self) -> usize {
        if self.structure_view_open()
            || ((self.settings.background_reading || self.lacks_page_labels())
                && self.structure.idle())
        {
            self.page_count
        } else {
            NEAR_PAGES
        }
    }

    /// Asks the worker to read pages near the reading position first.
    pub(in crate::app) fn drive_structure_analysis(&mut self, ctx: &egui::Context) {
        if !self.reading_structure() {
            return;
        }
        if ctx.input(|input| !input.events.is_empty() || input.smooth_scroll_delta != Vec2::ZERO) {
            self.structure.last_activity = Some(Instant::now());
            if self.settings.background_reading || self.lacks_page_labels() {
                // Wake up again when the reader has been still long enough.
                ctx.request_repaint_after(IDLE_AFTER);
            }
        }
        if self.printed_labels.len() != self.page_count && self.lacks_page_labels() {
            self.refresh_printed_labels();
        }
        let reach = self.structure_reach();
        let (Some(path), Some(worker)) = (self.document_path.clone(), self.worker.as_ref()) else {
            return;
        };
        let page_count = self.page_count;
        let current = self.page_index.min(page_count - 1);
        let generation = self.generation;
        let document = self.structure.documents.entry(path.clone()).or_default();
        if !document.restored {
            document.restored = true;
            document.corrections = structure_store::load_corrections(&path);
            if let Some((stored, references)) = structure_store::load_index(&path, page_count) {
                document.references = references;
                // The numbers printed on the pages were stored with them.
                self.printed_labels.clear();
                document.pages = stored
                    .into_iter()
                    .map(|page| match page {
                        StoredPage::Items(items) => PageStructure::Items(items),
                        StoredPage::Unreadable => PageStructure::Unreadable,
                        StoredPage::Unknown => PageStructure::Unknown,
                    })
                    .collect();
            }
        }
        if document.pages.len() != page_count {
            document.pages.resize(page_count, PageStructure::Unknown);
        }
        document
            .references
            .resize(page_count, PageReferences::default());
        if document.unsaved
            && document
                .saved_at
                .is_none_or(|at| at.elapsed() >= SAVE_EVERY)
        {
            document.flush(&path);
        }
        let outstanding = document
            .pages
            .iter()
            .filter(|page| **page == PageStructure::Requested)
            .count();
        let mut budget = PAGES_PER_FRAME.min(MAX_OUTSTANDING.saturating_sub(outstanding));
        // Outwards from the reading position: the page, the next, the previous, ...
        for distance in 0..=reach.min(page_count) {
            if budget == 0 {
                break;
            }
            for page in [current + distance, current.wrapping_sub(distance)] {
                if budget == 0 || page >= page_count || (distance == 0 && page != current) {
                    continue;
                }
                if document.pages[page] != PageStructure::Unknown {
                    continue;
                }
                if worker.extract_structure(generation, page).is_err() {
                    // The background queue is full; try again next frame.
                    return;
                }
                document.pages[page] = PageStructure::Requested;
                budget -= 1;
            }
        }
        if !document.pending_within(current, reach) {
            document.flush(&path);
        }
    }

    /// True while pages remain to be read (keeps the UI repainting).
    pub(in crate::app) fn structure_in_progress(&self) -> bool {
        self.reading_structure()
            && self
                .document_path
                .as_ref()
                .and_then(|path| self.structure.documents.get(path))
                .is_none_or(|document| {
                    document.pending_within(self.page_index, self.structure_reach())
                })
    }

    pub(in crate::app) fn record_structure(
        &mut self,
        page_index: usize,
        items: Option<Vec<MathItem>>,
        references: PageReferences,
    ) {
        if let Some(path) = self.document_path.clone() {
            self.structure.record(&path, page_index, items, references);
            self.refresh_printed_labels();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::structure::Method;

    fn item(kind: Kind, page: u32, y: f32, confidence: Confidence) -> MathItem {
        MathItem {
            kind,
            label: format!("{} {page}", kind.label()),
            number: Some(page.to_string()),
            title: None,
            page,
            bounds: [0.1, y, 0.9, y + 0.05],
            confidence,
            method: Method::ExplicitLabel,
            evidence: String::new(),
            depth: 0,
        }
    }

    fn state_with(path: &Path, pages: Vec<PageStructure>) -> StructureState {
        let mut state = StructureState::default();
        state.documents.insert(
            path.to_path_buf(),
            DocumentStructure {
                pages,
                ..DocumentStructure::default()
            },
        );
        state
    }

    #[test]
    fn a_link_that_lands_in_a_table_names_the_whole_table() {
        use crate::math::structure::{Caption, Target};
        let path = Path::new("paper.pdf");
        let mut state = state_with(path, vec![PageStructure::Items(Vec::new()); 2]);
        let table = [0.13, 0.24, 0.87, 0.39];
        state.documents.get_mut(path).expect("document").references = vec![
            PageReferences::default(),
            PageReferences {
                captions: vec![Caption {
                    target: Target::Table,
                    number: "3".to_owned(),
                    page: 1,
                    bounds: table,
                    text: String::new(),
                    above: table,
                    below: table,
                    object_below: false,
                    weak: false,
                    sure: false,
                }],
                ..PageReferences::default()
            },
        ];
        // At the caption, in the rows and a little above the table.
        for top in [0.37, 0.3, 0.22] {
            assert_eq!(state.spot_at(path, 1, top), Some(table), "{top}");
        }
        assert_eq!(state.spot_at(path, 1, 0.6), None);
        assert_eq!(state.spot_at(path, 0, 0.3), None);
    }

    #[test]
    fn the_contents_the_document_prints_are_placed_by_the_numbers_pages_show() {
        use crate::math::structure::ContentsEntry;
        let path = Path::new("book.pdf");
        let entry = |number: &str, title: &str, printed: &str, depth: u8| ContentsEntry {
            number: number.to_owned(),
            title: title.to_owned(),
            printed: printed.to_owned(),
            depth,
            top: 0.0,
        };
        let mut state = state_with(path, vec![PageStructure::Unreadable; 8]);
        assert!(!state.has_contents(path));
        // Page 2 (index 1) is the contents; page 3 shows "1".
        state.documents.get_mut(path).expect("document").references = (0..8)
            .map(|page| PageReferences {
                contents: if page == 1 {
                    vec![
                        entry("", "Preface", "i", 1),
                        entry("1", "Rings", "1", 1),
                        entry("1.1", "Ideals", "2", 2),
                        entry("2", "Modules", "4", 1),
                        entry("3", "Fields", "6", 1),
                    ]
                } else {
                    PageReferences::default().contents
                },
                ..PageReferences::default()
            })
            .collect();
        assert!(state.has_contents(path));
        let labels: Vec<String> = ["", "ii", "1", "2", "3", "4", "5", "6"]
            .iter()
            .map(|label| (*label).to_owned())
            .collect();
        let found = state.document_contents(path, &labels).expect("a table");
        let shown: Vec<(&str, Option<usize>, usize)> = found
            .iter()
            .map(|entry| (entry.title.as_str(), entry.page_index, entry.depth))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("Preface", None, 1),
                ("1 Rings", Some(2), 1),
                ("1.1 Ideals", Some(3), 2),
                ("2 Modules", Some(5), 1),
                ("3 Fields", Some(7), 1),
            ]
        );
    }

    #[test]
    fn contents_are_the_sound_sections_in_reading_order() {
        let path = Path::new("book.pdf");
        let mut deep = item(Kind::Section, 2, 0.3, Confidence::Medium);
        deep.depth = 2;
        deep.number = Some("2.3".to_owned());
        let state = state_with(
            path,
            vec![
                PageStructure::Items(vec![
                    item(Kind::Section, 0, 0.1, Confidence::High),
                    item(Kind::Theorem, 0, 0.4, Confidence::High),
                ]),
                // A guess at a heading is not listed; nor is a page not read.
                PageStructure::Items(vec![item(Kind::Section, 1, 0.1, Confidence::Low)]),
                PageStructure::Items(vec![deep]),
                PageStructure::Unknown,
            ],
        );
        let entries = state.contents(path);
        let pages: Vec<Option<usize>> = entries.iter().map(|entry| entry.page_index).collect();
        // Section 2.3 stands under chapter 2, which no heading gave: it is
        // added at the section, with the same page.
        assert_eq!(pages, vec![Some(0), Some(2), Some(2)]);
        assert_eq!(entries[0].title, "Section 0");
        assert_eq!(entries[1].title, "Chapter 2");
        assert_eq!(
            (entries[0].depth, entries[1].depth, entries[2].depth),
            (0, 1, 2)
        );
        assert!(state.contents(Path::new("other.pdf")).is_empty());
    }

    #[test]
    fn a_chapter_that_has_its_own_heading_is_not_added_again() {
        let path = Path::new("book.pdf");
        let mut chapter = item(Kind::Section, 0, 0.1, Confidence::High);
        chapter.number = Some("2".to_owned());
        chapter.label = "2 Groups".to_owned();
        chapter.depth = 1;
        let mut section = item(Kind::Section, 0, 0.5, Confidence::High);
        section.number = Some("2.1".to_owned());
        section.depth = 2;
        let state = state_with(path, vec![PageStructure::Items(vec![chapter, section])]);
        let titles: Vec<String> = state
            .contents(path)
            .into_iter()
            .map(|entry| entry.title)
            .collect();
        assert_eq!(titles, ["2 Groups", "Section 0"]);
    }

    #[test]
    fn bookmarks_get_numbers_and_long_gaps_get_sections_from_the_text() {
        let path = Path::new("book.pdf");
        let mut section = item(Kind::Section, 1, 0.2, Confidence::High);
        section.label = "1.2. Foo bar".to_owned();
        section.number = Some("1.2".to_owned());
        section.depth = 2;
        let mut chapter = item(Kind::Section, 70, 0.2, Confidence::High);
        chapter.label = "2 Groups".to_owned();
        chapter.number = Some("2".to_owned());
        chapter.depth = 1;
        let mut pages = vec![PageStructure::Unreadable; 100];
        pages[1] = PageStructure::Items(vec![section]);
        pages[70] = PageStructure::Items(vec![chapter]);
        let state = state_with(path, pages);
        let bookmark = |title: &str, page: usize| OutlineEntry {
            title: title.to_owned(),
            page_index: Some(page),
            depth: 0,
        };
        let outline = [bookmark("Foo bar", 0), bookmark("Index", 99)];
        let titles: Vec<String> = state
            .fuller_outline(path, &outline)
            .into_iter()
            .map(|entry| entry.title)
            .collect();
        // The bookmark is numbered (its heading is on the next page); a section
        // beside it is not added again, but the chapter far from any bookmark is.
        assert_eq!(titles, ["1.2. Foo bar", "2 Groups", "Index"]);
    }

    #[test]
    fn only_pages_within_reach_count_as_pending() {
        let mut pages = vec![PageStructure::Unreadable; 30];
        pages[25] = PageStructure::Unknown;
        let document = DocumentStructure {
            pages,
            ..DocumentStructure::default()
        };
        assert!(!document.pending_within(5, 12));
        assert!(document.pending_within(14, 12));
        assert!(document.pending_within(5, 30));
        // A reading position past the end does not panic.
        assert!(!document.pending_within(99, 3));
    }

    #[test]
    fn the_filter_selects_by_kind_and_hides_weak_matches() {
        let path = Path::new("book.pdf");
        let mut state = state_with(
            path,
            vec![
                PageStructure::Items(vec![
                    item(Kind::Theorem, 0, 0.1, Confidence::High),
                    item(Kind::Proof, 0, 0.4, Confidence::Low),
                ]),
                PageStructure::Unknown,
                PageStructure::Unreadable,
                PageStructure::Items(vec![item(Kind::Lemma, 3, 0.2, Confidence::Medium)]),
            ],
        );
        assert_eq!(state.visible(path).len(), 3);
        state.filter.candidates = false;
        assert_eq!(state.visible(path).len(), 2);
        state.filter.kind = Some(Kind::Lemma);
        assert_eq!(state.visible(path), vec![ItemRef { page: 3, index: 0 }]);
        assert_eq!(state.progress(path), (3, 4));
        assert_eq!(state.unreadable_pages(path), 1);
    }

    #[test]
    fn corrections_change_what_is_listed_and_a_confirmed_item_is_no_candidate() {
        let path = Path::new("book.pdf");
        let weak = item(Kind::Proof, 0, 0.4, Confidence::Low);
        let mut state = state_with(
            path,
            vec![PageStructure::Items(vec![
                item(Kind::Theorem, 0, 0.1, Confidence::High),
                weak.clone(),
            ])],
        );
        // Corrections are stored beside the document; keep the test off the disk.
        state
            .documents
            .get_mut(path)
            .expect("document")
            .corrections
            .insert(
                weak.id(),
                Correction {
                    kind: Some(Kind::Remark),
                    hidden: false,
                    confirmed: true,
                },
            );
        state.filter.candidates = false;
        // Confirmed, so it stays although its confidence is low, now as a remark.
        state.filter.kind = Some(Kind::Remark);
        assert_eq!(state.visible(path), vec![ItemRef { page: 0, index: 1 }]);
        state.filter.kind = Some(Kind::Proof);
        assert!(state.visible(path).is_empty());
        // Hidden items are listed only when asked for.
        state.filter.kind = None;
        state
            .documents
            .get_mut(path)
            .expect("document")
            .corrections
            .get_mut(&weak.id())
            .expect("correction")
            .hidden = true;
        assert_eq!(state.visible(path).len(), 1);
        state.filter.hidden = true;
        assert_eq!(state.visible(path).len(), 2);
    }

    #[test]
    fn sections_are_not_listed_in_the_structure_view_but_are_in_the_contents() {
        let path = Path::new("book.pdf");
        let head = |page| item(Kind::Section, page, 0.02, Confidence::High);
        let mut pages: Vec<PageStructure> = (0..4)
            .map(|page| {
                PageStructure::Items(vec![MathItem {
                    label: "CHAPTER 1".to_owned(),
                    number: None,
                    ..head(page)
                }])
            })
            .collect();
        pages.push(PageStructure::Items(vec![MathItem {
            label: "2.1 Groups".to_owned(),
            number: None,
            ..head(4)
        }]));
        let state = state_with(path, pages);
        assert!(state.visible(path).is_empty());
        // In the contents the repeats of a running head go.
        let pages: Vec<Option<usize>> = state
            .contents(path)
            .iter()
            .map(|entry| entry.page_index)
            .collect();
        assert_eq!(pages, vec![Some(0), Some(4)]);
    }

    #[test]
    fn results_are_recorded_per_page_and_unanswered_requests_are_forgotten() {
        let path = Path::new("book.pdf");
        let mut state = state_with(
            path,
            vec![PageStructure::Requested, PageStructure::Requested],
        );
        state.record(
            path,
            1,
            Some(vec![item(Kind::Section, 1, 0.1, Confidence::High)]),
            PageReferences::default(),
        );
        state.record(path, 0, None, PageReferences::default());
        assert_eq!(state.progress(path), (2, 2));
        // A result for a page outside the document is ignored.
        state.record(path, 9, None, PageReferences::default());
        state.documents.get_mut(path).expect("document").pages[0] = PageStructure::Requested;
        state.forget_outstanding(path);
        assert_eq!(state.documents[path].pages[0], PageStructure::Unknown);
    }

    #[test]
    fn the_numbers_printed_on_the_pages_read_name_all_the_pages() {
        use crate::math::structure::{NumberKind, PrintedNumber};
        let path = Path::new("book.pdf");
        let mut state = state_with(path, vec![PageStructure::Unknown; 10]);
        state
            .documents
            .get_mut(path)
            .expect("document")
            .references
            .resize(10, PageReferences::default());
        // Pages 3, 4, 5 and 7 print 1, 2, 3 and 5; the rest were not read.
        for (page, value) in [(2, 1), (3, 2), (4, 3), (6, 5)] {
            state.record(
                path,
                page,
                Some(Vec::new()),
                PageReferences {
                    numbers: vec![PrintedNumber {
                        kind: NumberKind::Arabic,
                        value,
                    }],
                    ..PageReferences::default()
                },
            );
        }
        let labels = state.printed_labels(path, 10);
        assert_eq!(labels[2].as_deref(), Some("1"));
        // A page not read is named by the numbering around it.
        assert_eq!(labels[5].as_deref(), Some("4"));
        assert_eq!(labels[9].as_deref(), Some("8"));
        // The pages before the first number would be 0 and below: unnamed.
        assert_eq!(labels[0], None);
    }

    #[test]
    fn sections_numbered_one_two_three_under_each_chapter_heading_do_not_hide_the_chapters() {
        use crate::math::structure::{Confidence, MathItem, Method};
        let path = Path::new("book.pdf");
        let heading = |label: &str, number: &str, depth: u8, page: u32| MathItem {
            kind: Kind::Section,
            label: label.to_owned(),
            number: Some(number.to_owned()),
            title: None,
            page,
            bounds: [0.1, 0.1, 0.9, 0.15],
            confidence: Confidence::Medium,
            method: Method::NumberedHeading,
            evidence: String::new(),
            depth,
        };
        let pages = vec![
            PageStructure::Items(vec![
                heading("Chapter 1", "1", 0, 0),
                heading("1. Deformations", "1", 1, 0),
            ]),
            PageStructure::Items(vec![heading("2. Computations", "2", 1, 1)]),
            PageStructure::Items(vec![
                heading("3. Subgroups", "3", 1, 2),
                heading("Chapter 2", "2", 0, 2),
                heading("1. Gorenstein", "1", 1, 2),
            ]),
            PageStructure::Items(vec![
                heading("2. Congruences", "2", 1, 3),
                heading("Chapter 3", "3", 0, 3),
                heading("Chapter 4", "4", 0, 3),
                heading("1. Ordinary", "1", 1, 3),
            ]),
        ];
        let state = state_with(path, pages);
        let titles: Vec<(String, usize)> = state
            .contents(path)
            .into_iter()
            .map(|entry| (entry.title, entry.depth))
            .collect();
        let chapters: Vec<&str> = titles
            .iter()
            .filter(|(_, depth)| *depth <= 1)
            .map(|(title, _)| title.as_str())
            .collect();
        assert_eq!(
            chapters,
            ["Chapter 1", "Chapter 2", "Chapter 3", "Chapter 4"]
        );
        assert_eq!(titles.len(), 10, "{titles:?}");
    }
}
