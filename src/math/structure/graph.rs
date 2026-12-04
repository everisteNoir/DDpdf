//! The relations between the objects of a document: what each mention refers
//! to, which proof belongs to which statement, which section holds what.
//!
//! A mention is resolved only when exactly one object fits; when several do it
//! is `Ambiguous` and when none does, `Unresolved`. A proof is tied to its
//! statement when the proof names it ("Proof of Theorem 2.3") and, failing
//! that, when it directly follows a statement that can have a proof; the two
//! are told apart by `Basis` so that a guess never looks like a written fact.

use super::references::{is_chapter_label, PageReferences, Relative, Target};
use super::{Confidence, Kind, MathItem};
use std::collections::HashMap;

/// An item: its page and its place in that page's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Loc {
    pub page: usize,
    pub index: usize,
}

/// What a mention can point at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Item(Loc),
    /// The `index`-th equation label of a page.
    Equation {
        page: usize,
        index: usize,
    },
    /// The `index`-th entry of the list of references on a page.
    Entry {
        page: usize,
        index: usize,
    },
    /// The `index`-th caption of a figure or a table on a page.
    Caption {
        page: usize,
        index: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Resolved(Spot),
    /// Several objects carry this number (numbering that restarts, say).
    Ambiguous(Vec<Spot>),
    /// Nothing carries it, or the page of it was not read.
    Unresolved,
}

/// One mention, with where it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    pub page: usize,
    /// Index in the page's mentions.
    pub mention: usize,
    /// The nearest object above it on its page, when there is one.
    pub source: Option<Loc>,
    pub resolution: Resolution,
    /// Several objects carry the number mentioned and this is the only one in
    /// the same section (or chapter) as the mention: a choice made from the
    /// position, not from the text.
    pub by_context: bool,
    /// The mention names its object by where it stands ("the previous
    /// lemma"): the nearest of that kind before or after it.
    pub relative: bool,
}

/// How a link was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// The text says so.
    Written,
    /// Position only.
    Inferred,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofLink {
    pub proof: Loc,
    pub statement: Loc,
    pub basis: Basis,
    pub evidence: String,
}

/// Everything known about one item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relations {
    pub section: Option<Loc>,
    /// The statement this proof is of.
    pub proves: Option<ProofLink>,
    pub proved_by: Vec<ProofLink>,
    /// Indices into `Graph::citations`: mentions made from this item.
    pub cites: Vec<usize>,
    /// Mentions that resolve to this item.
    pub cited_by: Vec<usize>,
}

/// One page as the graph reads it.
pub struct PageView<'a> {
    pub items: &'a [MathItem],
    pub references: &'a PageReferences,
}

#[derive(Debug, Default)]
pub struct Graph {
    pub citations: Vec<Citation>,
    /// Where each page's citations start in `citations`, and one past the last.
    page_starts: Vec<usize>,
    proofs: Vec<ProofLink>,
    sections: HashMap<Loc, Loc>,
    cites: HashMap<Loc, Vec<usize>>,
    cited_by: HashMap<Loc, Vec<usize>>,
}

/// Statements that a proof can follow.
fn has_proof(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Theorem | Kind::Lemma | Kind::Proposition | Kind::Corollary
    )
}

/// "The previous lemma" is at most this many pages from the mention.
const NEAR_RELATIVE: usize = 2;

/// An equation chosen by position is at most this many pages from the mention.
const NEAR_EQUATION: usize = 10;

/// The same line, within a hair.
const SAME_LINE: f32 = 0.012;

impl Graph {
    pub fn new(pages: &[PageView<'_>]) -> Self {
        let mut graph = Self::default();
        let index = Index::new(pages);
        graph.link_sections(pages);
        for (page, view) in pages.iter().enumerate() {
            graph.page_starts.push(graph.citations.len());
            for (mention, reference) in view.references.mentions.iter().enumerate() {
                let mut resolution = match reference.relative {
                    Some(way) => index.relative(reference.target, way, page, reference.bounds[1]),
                    None => index.resolve(reference.target, &reference.number),
                };
                let mut by_context = false;
                if let Resolution::Ambiguous(spots) = &resolution {
                    // An equation number that starts over is cited from near the
                    // equation: one far off is more likely a label not found.
                    if let Some(spot) = index
                        .by_context(&graph.sections, spots, page, reference.bounds[1])
                        .filter(|spot| match spot {
                            Spot::Equation { page: at, .. } => at.abs_diff(page) <= NEAR_EQUATION,
                            _ => true,
                        })
                    {
                        resolution = Resolution::Resolved(spot);
                        by_context = true;
                    }
                }
                let source = index.source_above(page, reference.bounds[1]);
                let at = graph.citations.len();
                if let Some(source) = source {
                    graph.cites.entry(source).or_default().push(at);
                }
                if let Resolution::Resolved(Spot::Item(target)) = &resolution {
                    graph.cited_by.entry(*target).or_default().push(at);
                }
                graph.citations.push(Citation {
                    page,
                    mention,
                    source,
                    resolution,
                    by_context,
                    relative: reference.relative.is_some(),
                });
            }
        }
        graph.page_starts.push(graph.citations.len());
        graph.link_proofs(pages, &index);
        graph
    }

    /// The citations made on a page, in the order of the page's mentions.
    pub fn citations_on(&self, page: usize) -> &[Citation] {
        match (self.page_starts.get(page), self.page_starts.get(page + 1)) {
            (Some(from), Some(to)) => &self.citations[*from..*to],
            _ => &[],
        }
    }

    fn link_sections(&mut self, pages: &[PageView<'_>]) {
        let mut current: Option<Loc> = None;
        for (page, view) in pages.iter().enumerate() {
            for (index, item) in view.items.iter().enumerate() {
                let here = Loc { page, index };
                if item.kind == Kind::Section {
                    current = Some(here);
                } else if let Some(section) = current {
                    self.sections.insert(here, section);
                }
            }
        }
    }

    fn link_proofs(&mut self, pages: &[PageView<'_>], index: &Index<'_>) {
        let mut previous: Option<Loc> = None;
        for (page, view) in pages.iter().enumerate() {
            for (at, item) in view.items.iter().enumerate() {
                let here = Loc { page, index: at };
                if item.kind == Kind::Proof {
                    if let Some(link) = self.written_proof(pages, index, here) {
                        self.proofs.push(link);
                    } else if let Some(statement) = previous.filter(|statement| {
                        has_proof(pages[statement.page].items[statement.index].kind)
                    }) {
                        let target = &pages[statement.page].items[statement.index];
                        self.proofs.push(ProofLink {
                            proof: here,
                            statement,
                            basis: Basis::Inferred,
                            evidence: format!("follows {} with nothing in between", target.label),
                        });
                    }
                }
                previous = Some(here);
            }
        }
    }

    /// "Proof of Theorem 2.3": a statement named on the line of the proof.
    fn written_proof(
        &self,
        pages: &[PageView<'_>],
        index: &Index<'_>,
        proof: Loc,
    ) -> Option<ProofLink> {
        let item = &pages[proof.page].items[proof.index];
        pages[proof.page]
            .references
            .mentions
            .iter()
            .filter(|mention| {
                matches!(mention.target, Target::Statement(kind) if kind != Kind::Proof)
                    && (mention.bounds[1] - item.bounds[1]).abs() < SAME_LINE
                    && mention.bounds[0] >= item.bounds[0]
            })
            .find_map(
                |mention| match index.resolve(mention.target, &mention.number) {
                    Resolution::Resolved(Spot::Item(statement)) if statement != proof => {
                        Some(ProofLink {
                            proof,
                            statement,
                            basis: Basis::Written,
                            evidence: format!("the proof says \"{}\"", mention.text),
                        })
                    }
                    _ => None,
                },
            )
    }

    pub fn relations(&self, item: Loc) -> Relations {
        Relations {
            section: self.sections.get(&item).copied(),
            proves: self.proofs.iter().find(|link| link.proof == item).cloned(),
            proved_by: self
                .proofs
                .iter()
                .filter(|link| link.statement == item)
                .cloned()
                .collect(),
            cites: self.cites.get(&item).cloned().unwrap_or_default(),
            cited_by: self.cited_by.get(&item).cloned().unwrap_or_default(),
        }
    }
}

/// The numbered objects of the document, by what they are called.
struct Index<'a> {
    pages: &'a [PageView<'a>],
    by_kind: HashMap<(Kind, &'a str), Vec<Loc>>,
    chapters: HashMap<&'a str, Vec<Loc>>,
    equations: HashMap<&'a str, Vec<Spot>>,
    entries: HashMap<&'a str, Vec<Spot>>,
    /// Figures and tables, by what they are and their number.
    captions: HashMap<(Target, &'a str), Vec<Spot>>,
    /// Sections numbered "4.1" by the chapter they stand in and their own
    /// number ("1.") under the heading "Chapter 4".
    by_chapter: HashMap<String, Vec<Loc>>,
    /// The chapter each heading is in (its number), where it is known.
    chapter_of: HashMap<Loc, &'a str>,
}

impl<'a> Index<'a> {
    /// The statement of `target`'s kind nearest before (or after) a mention at
    /// `top` of `page`, when it lies within a couple of pages and does not
    /// contain the mention: "by the previous lemma" said inside a lemma is
    /// about the one before it.
    fn relative(&self, target: Target, way: Relative, page: usize, top: f32) -> Resolution {
        let Target::Statement(kind) = target else {
            return Resolution::Unresolved;
        };
        let fits = |item: &MathItem| item.kind == kind && item.confidence >= Confidence::Medium;
        let found = match way {
            Relative::Previous => (page.saturating_sub(NEAR_RELATIVE)..=page)
                .rev()
                .filter_map(|at| self.pages.get(at).map(|view| (at, view)))
                .find_map(|(at, view)| {
                    view.items
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, item)| fits(item) && (at < page || item.bounds[3] < top))
                        .map(|(index, _)| Loc { page: at, index })
                }),
            Relative::Next => (page..=page + NEAR_RELATIVE)
                .filter_map(|at| self.pages.get(at).map(|view| (at, view)))
                .find_map(|(at, view)| {
                    view.items
                        .iter()
                        .enumerate()
                        .find(|(_, item)| fits(item) && (at > page || item.bounds[1] > top))
                        .map(|(index, _)| Loc { page: at, index })
                }),
        };
        found.map_or(Resolution::Unresolved, |loc| {
            Resolution::Resolved(Spot::Item(loc))
        })
    }

    fn new(pages: &'a [PageView<'a>]) -> Self {
        let mut index = Self {
            pages,
            by_kind: HashMap::new(),
            chapters: HashMap::new(),
            equations: HashMap::new(),
            entries: HashMap::new(),
            captions: HashMap::new(),
            by_chapter: HashMap::new(),
            chapter_of: HashMap::new(),
        };
        // A plain number at the left margin that stands more than once is a
        // list's, which starts over at every section: not an equation's.
        // The same goes for one that a label of another kind already has.
        let mut weak: HashMap<(Target, &str), Vec<Spot>> = HashMap::new();
        let mut plain: HashMap<&str, usize> = HashMap::new();
        for label in pages.iter().flat_map(|view| &view.references.equations) {
            *plain.entry(label.number.as_str()).or_default() += 1;
        }
        for (page, view) in pages.iter().enumerate() {
            for (at, item) in view.items.iter().enumerate() {
                let Some(number) = item.number.as_deref() else {
                    continue;
                };
                let here = Loc { page, index: at };
                index
                    .by_kind
                    .entry((item.kind, number))
                    .or_default()
                    .push(here);
                // "Chapter 4", or a heading numbered "4" alone, is a chapter.
                if item.kind == Kind::Section
                    && (is_chapter_label(&item.label)
                        || (item.depth == 1
                            && !number.contains('.')
                            && (item.confidence == Confidence::High
                                || item.method == crate::math::structure::Method::RunningHead)))
                {
                    index.chapters.entry(number).or_default().push(here);
                }
            }
            for (at, label) in view.references.equations.iter().enumerate() {
                if label.plain_left && plain.get(label.number.as_str()).copied() > Some(1) {
                    continue;
                }
                index
                    .equations
                    .entry(label.number.as_str())
                    .or_default()
                    .push(Spot::Equation { page, index: at });
            }
            for (at, entry) in view.references.entries.iter().enumerate() {
                index
                    .entries
                    .entry(entry.number.as_str())
                    .or_default()
                    .push(Spot::Entry { page, index: at });
            }
            for (at, caption) in view.references.captions.iter().enumerate() {
                // The rest of a table is a part of that table, not another one.
                if caption.continued() {
                    continue;
                }
                let key = (caption.target, caption.number.as_str());
                let spot = Spot::Caption { page, index: at };
                if caption.weak {
                    weak.entry(key).or_default().push(spot);
                } else {
                    index.captions.entry(key).or_default().push(spot);
                }
            }
        }
        // A caption taken from where it stands counts when no other has the number.
        for (key, spots) in weak {
            index.captions.entry(key).or_insert(spots);
        }
        index.keep_the_one_in_sequence();
        index.number_sections_by_chapter();
        index
    }

    /// Numbers like "2.15" run on through a chapter: statements 2.14, 2.15,
    /// 2.16 follow each other, and the next chapter starts at 3.1. A line that
    /// starts "Proposition 2.15." far from there is a mention that happens to
    /// begin a line, not a second statement. Of the objects with one number,
    /// the one whose neighbours (the statements before and after it) are of
    /// its chapter is the real one; the first of equals.
    fn keep_the_one_in_sequence(&mut self) {
        let chapter_of = |number: &str| -> Option<u32> {
            let (chapter, rest) = number.split_once('.')?;
            let second = rest.split('.').next()?;
            second.parse::<u32>().ok()?;
            chapter.parse().ok()
        };
        // Every statement with a number of that kind, in reading order.
        let mut numbered: Vec<(Loc, u32, &'a str)> = Vec::new();
        for (page, view) in self.pages.iter().enumerate() {
            for (at, item) in view.items.iter().enumerate() {
                if matches!(item.kind, Kind::Section | Kind::Proof) {
                    continue;
                }
                if let Some(number) = item.number.as_deref() {
                    if let Some(chapter) = chapter_of(number) {
                        numbered.push((Loc { page, index: at }, chapter, number));
                    }
                }
            }
        }
        let keys: Vec<(Kind, &'a str)> = self
            .by_kind
            .iter()
            .filter(|(key, found)| found.len() > 1 && chapter_of(key.1).is_some())
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            let Some(found) = self.by_kind.get(&key).cloned() else {
                continue;
            };
            let Some(chapter) = chapter_of(key.1) else {
                continue;
            };
            let score = |loc: Loc| {
                let at = numbered.iter().position(|(other, ..)| *other == loc);
                let Some(at) = at else {
                    return 0;
                };
                let same_chapter = |entry: Option<&(Loc, u32, &str)>| {
                    usize::from(entry.is_some_and(|(_, other, _)| *other == chapter))
                };
                let neighbour = |range: &mut dyn Iterator<Item = usize>| {
                    range
                        .map(|position| &numbered[position])
                        .find(|(other, ..)| !found.contains(other))
                };
                same_chapter(neighbour(&mut (0..at).rev()))
                    + same_chapter(neighbour(&mut (at + 1..numbered.len())))
            };
            let scored: Vec<(usize, Loc)> = found.iter().map(|loc| (score(*loc), *loc)).collect();
            let best = scored.iter().map(|(score, _)| *score).max().unwrap_or(0);
            // A line that repeats the number of the statement just before it,
            // with no other numbered statement between, is a mention.
            let repeats = |loc: Loc| {
                numbered
                    .iter()
                    .position(|(other, ..)| *other == loc)
                    .and_then(|at| at.checked_sub(1))
                    .is_some_and(|before| numbered[before].2 == key.1)
            };
            let kept: Vec<Loc> = scored
                .iter()
                .filter(|(score, loc)| *score == best && !repeats(*loc))
                .map(|(_, loc)| *loc)
                .collect();
            if !kept.is_empty() {
                self.by_kind.insert(key, kept);
            }
        }
    }

    /// Sections numbered "1.", "2." inside a chapter whose heading says
    /// "Chapter 4" are the sections 4.1, 4.2 of the text's references.
    fn number_sections_by_chapter(&mut self) {
        let mut chapter: Option<&'a str> = None;
        for (page, view) in self.pages.iter().enumerate() {
            for (at, item) in view.items.iter().enumerate() {
                if item.kind != Kind::Section {
                    continue;
                }
                let Some(number) = item.number.as_deref() else {
                    continue;
                };
                let here = Loc { page, index: at };
                if is_chapter_label(&item.label) {
                    chapter = Some(number);
                    self.chapter_of.insert(here, number);
                } else if let (Some(chapter), true) = (chapter, !number.contains('.')) {
                    self.chapter_of.insert(here, chapter);
                    if number.chars().all(|c| c.is_ascii_digit()) {
                        self.by_chapter
                            .entry(format!("{chapter}.{number}"))
                            .or_default()
                            .push(here);
                    }
                }
            }
        }
    }

    fn resolve(&self, target: Target, number: &str) -> Resolution {
        let items = |found: Option<&Vec<Loc>>| -> Vec<Spot> {
            let found = found.map_or(&[][..], Vec::as_slice);
            let mut spots: Vec<Loc> = found.to_vec();
            // Weak matches count only when nothing better carries the number.
            if spots
                .iter()
                .any(|at| self.item(*at).confidence > Confidence::Low)
            {
                spots.retain(|at| self.item(*at).confidence > Confidence::Low);
            }
            // A heading printed at the top of many pages is one section.
            if matches!(target, Target::Section | Target::Chapter) {
                let mut labels = Vec::new();
                spots.retain(|at| {
                    let label = self.item(*at).label.as_str();
                    let new = !labels.contains(&label);
                    labels.push(label);
                    new
                });
            }
            spots.into_iter().map(Spot::Item).collect()
        };
        let spots = match target {
            Target::Statement(kind) => items(self.by_kind.get(&(kind, number))),
            // "IV-B": the subsection B of section IV, or section IV when the
            // text has no heading for B.
            Target::Section if number.contains('-') => {
                let (parent, child) = number.split_once('-').unwrap_or((number, ""));
                let parents = items(self.by_kind.get(&(Kind::Section, parent)));
                match parents.as_slice() {
                    [Spot::Item(from)] => {
                        let inside = self.inside_section(*from, child);
                        if inside.is_empty() {
                            parents
                        } else {
                            items(Some(&inside))
                        }
                    }
                    _ => parents,
                }
            }
            Target::Section => {
                let found = self.by_kind.get(&(Kind::Section, number));
                let mut spots = match (found, self.by_chapter.get(number)) {
                    (None, by_chapter) => items(by_chapter),
                    (Some(found), None) => items(Some(found)),
                    (Some(found), Some(by_chapter)) => {
                        let mut all = found.clone();
                        all.extend(by_chapter);
                        items(Some(&all))
                    }
                };
                // "Section 4" is not the heading "Chapter 4", unless that is
                // all there is.
                let chapter = |spot: &Spot| matches!(spot, Spot::Item(at) if is_chapter_label(&self.item(*at).label));
                if spots.iter().any(|spot| !chapter(spot)) {
                    spots.retain(|spot| !chapter(spot));
                }
                spots
            }
            Target::Chapter => items(self.chapters.get(number)),
            Target::Equation => self.equations.get(number).cloned().unwrap_or_default(),
            Target::Citation => self.entries.get(number).cloned().unwrap_or_default(),
            Target::Figure | Target::Table => {
                let found = |number: &str| {
                    self.captions
                        .get(&(target, number))
                        .cloned()
                        .unwrap_or_default()
                };
                let mut spots = found(number);
                // "Fig. 2b" is the figure 2 when only that has a caption.
                let whole = number.trim_end_matches(|c: char| c.is_ascii_alphabetic());
                if spots.is_empty() && !whole.is_empty() && whole != number {
                    spots = found(whole);
                }
                spots
            }
        };
        match spots.as_slice() {
            [] => Resolution::Unresolved,
            [only] => Resolution::Resolved(*only),
            _ => Resolution::Ambiguous(spots),
        }
    }

    /// The headings numbered `number` between the section at `from` and the
    /// next section of its level.
    fn inside_section(&self, from: Loc, number: &str) -> Vec<Loc> {
        let depth = self.item(from).depth;
        let after = |at: &Loc| (at.page, at.index) > (from.page, from.index);
        let end = (from.page..self.pages.len())
            .flat_map(|page| {
                (0..self.pages[page].items.len()).map(move |index| Loc { page, index })
            })
            .filter(after)
            .find(|at| {
                let item = self.item(*at);
                item.kind == Kind::Section && item.depth <= depth
            });
        self.by_kind
            .get(&(Kind::Section, number))
            .map_or(Vec::new(), |found| {
                found
                    .iter()
                    .filter(|at| {
                        after(at)
                            && end.is_none_or(|end| (at.page, at.index) < (end.page, end.index))
                    })
                    .copied()
                    .collect()
            })
    }

    fn item(&self, at: Loc) -> &MathItem {
        &self.pages[at.page].items[at.index]
    }

    /// The section a place on a page is in: the last heading above it.
    fn section_at(&self, page: usize, top: f32) -> Option<Loc> {
        (0..=page).rev().find_map(|at| {
            self.pages[at]
                .items
                .iter()
                .rposition(|item| {
                    item.kind == Kind::Section && (at < page || item.bounds[1] <= top)
                })
                .map(|index| Loc { page: at, index })
        })
    }

    /// Among objects that carry the same number, the only one in the section
    /// of the mention, or failing that in its chapter (the first number of the
    /// section's: "2" for "2.3").
    fn by_context(
        &self,
        sections: &HashMap<Loc, Loc>,
        spots: &[Spot],
        page: usize,
        top: f32,
    ) -> Option<Spot> {
        // Several lists of references (one for each chapter): the next one
        // after the mention, or failing that the last before it.
        if spots.iter().all(|spot| matches!(spot, Spot::Entry { .. })) {
            let page_of = |spot: &Spot| match spot {
                Spot::Entry { page, .. } => *page,
                _ => 0,
            };
            return spots
                .iter()
                .find(|spot| page_of(spot) >= page)
                .or(spots.last())
                .copied();
        }
        // Figures of several chapters that start their numbers again: the one
        // nearest in pages.
        if spots
            .iter()
            .all(|spot| matches!(spot, Spot::Caption { .. }))
        {
            let distance = |spot: &Spot| match spot {
                Spot::Caption { page: at, .. } => at.abs_diff(page),
                _ => usize::MAX,
            };
            let nearest = spots.iter().map(distance).min()?;
            let mut best = spots.iter().filter(|spot| distance(spot) == nearest);
            return match (best.next(), best.next()) {
                (Some(only), None) => Some(*only),
                _ => None,
            };
        }
        let here = self.section_at(page, top)?;
        let section_of = |spot: &Spot| match spot {
            Spot::Item(loc) if self.item(*loc).kind == Kind::Section => Some(*loc),
            Spot::Item(loc) => sections.get(loc).copied(),
            // An equation is in the section above it.
            Spot::Equation { page, index } => self.section_at(
                *page,
                self.pages[*page].references.equations[*index].bounds[1],
            ),
            Spot::Entry { .. } | Spot::Caption { .. } => None,
        };
        let same: Vec<&Spot> = spots
            .iter()
            .filter(|spot| section_of(spot) == Some(here))
            .collect();
        match same.len() {
            1 => return Some(*same[0]),
            0 => {}
            _ => return None,
        }
        let chapter = |section: Loc| {
            self.chapter_of.get(&section).copied().or_else(|| {
                self.item(section)
                    .number
                    .as_deref()
                    .and_then(|number| number.split('.').next())
            })
        };
        let key = chapter(here)?;
        let same: Vec<&Spot> = spots
            .iter()
            .filter(|spot| section_of(spot).and_then(chapter) == Some(key))
            .collect();
        (same.len() == 1).then(|| *same[0])
    }

    /// The last item on `page` that starts at or above `top`.
    fn source_above(&self, page: usize, top: f32) -> Option<Loc> {
        self.pages[page]
            .items
            .iter()
            .rposition(|item| item.bounds[1] <= top + SAME_LINE / 3.0)
            .map(|index| Loc { page, index })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::structure::references::{EquationLabel, Reference};
    use crate::math::structure::Method;

    fn item(kind: Kind, number: &str, page: u32, top: f32) -> MathItem {
        MathItem {
            kind,
            label: if kind == Kind::Proof {
                "Proof".to_owned()
            } else {
                format!("{} {number}", kind.label())
            },
            number: (kind != Kind::Proof).then(|| number.to_owned()),
            title: None,
            page,
            bounds: [0.1, top, 0.9, top + 0.03],
            confidence: Confidence::High,
            method: Method::ExplicitLabel,
            evidence: String::new(),
            depth: 0,
            open_end: false,
        }
    }

    fn mention(target: Target, number: &str, page: u32, top: f32, left: f32) -> Reference {
        Reference {
            target,
            number: number.to_owned(),
            page,
            bounds: [left, top, left + 0.1, top + 0.02],
            text: format!("{target:?} {number}"),
            context: String::new(),
            relative: None,
        }
    }

    fn page<'a>(items: &'a [MathItem], references: &'a PageReferences) -> PageView<'a> {
        PageView { items, references }
    }

    #[test]
    fn the_previous_and_next_lemma_are_the_nearest_not_the_one_around_the_mention() {
        let none = PageReferences::default();
        let lemma = Target::Statement(Kind::Lemma);
        let by_place = |top: f32, way: Relative| {
            let mut found = mention(lemma, "", 1, top, 0.3);
            found.relative = Some(way);
            found
        };
        let first = vec![
            item(Kind::Lemma, "1", 0, 0.1),
            item(Kind::Theorem, "2", 0, 0.5),
        ];
        let second = vec![
            item(Kind::Lemma, "3", 1, 0.2),
            item(Kind::Lemma, "4", 1, 0.6),
        ];
        let cites = PageReferences {
            mentions: vec![
                // Below lemma 3 and above lemma 4.
                by_place(0.4, Relative::Previous),
                by_place(0.4, Relative::Next),
                // Inside lemma 4 (it spans 0.6 to 0.63): the one before it.
                by_place(0.61, Relative::Previous),
                // Above every lemma of the page, so lemma 1 of the page before.
                by_place(0.05, Relative::Previous),
                // Nothing of the kind after the last one.
                by_place(0.9, Relative::Next),
            ],
            ..PageReferences::default()
        };
        let pages = [page(&first, &none), page(&second, &cites)];
        let graph = Graph::new(&pages);
        let at = |page: usize, index: usize| Resolution::Resolved(Spot::Item(Loc { page, index }));
        let found: Vec<(&Resolution, bool)> = graph
            .citations_on(1)
            .iter()
            .map(|citation| (&citation.resolution, citation.relative))
            .collect();
        assert_eq!(
            found,
            vec![
                (&at(1, 0), true),
                (&at(1, 1), true),
                (&at(1, 0), true),
                (&at(0, 0), true),
                (&Resolution::Unresolved, true),
            ]
        );
    }

    #[test]
    fn a_mention_resolves_only_when_one_object_fits() {
        let none = PageReferences::default();
        let first = vec![
            item(Kind::Theorem, "1.1", 0, 0.1),
            item(Kind::Lemma, "1.2", 0, 0.5),
        ];
        let second = vec![item(Kind::Theorem, "1.1", 1, 0.1)];
        let cites = PageReferences {
            mentions: vec![
                mention(Target::Statement(Kind::Lemma), "1.2", 2, 0.3, 0.3),
                mention(Target::Statement(Kind::Theorem), "1.1", 2, 0.4, 0.3),
                mention(Target::Statement(Kind::Theorem), "9.9", 2, 0.5, 0.3),
            ],
            equations: Vec::new(),
            entries: Vec::new(),
            numbers: Vec::new(),
            contents: Vec::new(),
            captions: Vec::new(),
            symbols: Vec::new(),
            head: None,
        };
        let third = vec![item(Kind::Remark, "3", 2, 0.05)];
        let pages = [
            page(&first, &none),
            page(&second, &none),
            page(&third, &cites),
        ];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Item(Loc { page: 0, index: 1 }))
        );
        // Two theorems carry the number 1.1.
        assert!(matches!(
            graph.citations[1].resolution,
            Resolution::Ambiguous(ref spots) if spots.len() == 2
        ));
        assert_eq!(graph.citations[2].resolution, Resolution::Unresolved);
        // The mentions were made in the remark above them.
        assert_eq!(graph.citations[0].source, Some(Loc { page: 2, index: 0 }));
        let lemma = graph.relations(Loc { page: 0, index: 1 });
        assert_eq!(lemma.cited_by, vec![0]);
        let remark = graph.relations(Loc { page: 2, index: 0 });
        assert_eq!(remark.cites, vec![0, 1, 2]);
        assert_eq!(graph.citations_on(2).len(), 3);
        assert!(graph.citations_on(0).is_empty() && graph.citations_on(9).is_empty());
        // An ambiguous mention is nobody's citation.
        assert!(graph
            .relations(Loc { page: 0, index: 0 })
            .cited_by
            .is_empty());
    }

    #[test]
    fn a_number_that_restarts_is_resolved_by_the_section_of_the_mention() {
        let section = |number: &str, page: u32, top: f32| {
            let mut item = item(Kind::Section, number, page, top);
            item.label = format!("{number} Title");
            item
        };
        // Chapter 1 and chapter 2 each have an "Example 3"; section 2.2 has two.
        let first = vec![
            section("1.1", 0, 0.05),
            item(Kind::Example, "3", 0, 0.3),
            section("2.1", 0, 0.5),
            item(Kind::Example, "3", 0, 0.6),
        ];
        let second = vec![
            section("2.2", 1, 0.05),
            item(Kind::Example, "5", 1, 0.2),
            item(Kind::Example, "5", 1, 0.3),
            item(Kind::Remark, "1", 1, 0.5),
        ];
        let cites = PageReferences {
            mentions: vec![
                // In 2.2: the example 3 of chapter 2 (section 2.1).
                mention(Target::Statement(Kind::Example), "3", 1, 0.6, 0.3),
                // Two candidates in the same section stay ambiguous.
                mention(Target::Statement(Kind::Example), "5", 1, 0.7, 0.3),
            ],
            equations: Vec::new(),
            entries: Vec::new(),
            numbers: Vec::new(),
            contents: Vec::new(),
            captions: Vec::new(),
            symbols: Vec::new(),
            head: None,
        };
        let none = PageReferences::default();
        let third = vec![item(Kind::Remark, "9", 2, 0.1)];
        let pages = [
            page(&first, &none),
            page(&second, &cites),
            page(&third, &none),
        ];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Item(Loc { page: 0, index: 3 }))
        );
        assert!(graph.citations[0].by_context);
        assert!(matches!(
            graph.citations[1].resolution,
            Resolution::Ambiguous(_)
        ));
        assert!(!graph.citations[1].by_context);
    }

    #[test]
    fn a_line_that_repeats_a_statement_number_far_from_its_place_is_not_a_statement() {
        let none = PageReferences::default();
        // Chapter 2 runs 2.14, 2.15, 2.17; later lines start "Proposition 2.15."
        // right after it, and in chapter 3.
        let first = [
            item(Kind::Theorem, "2.14", 0, 0.1),
            item(Kind::Proposition, "2.15", 0, 0.4),
            item(Kind::Proposition, "2.15", 1, 0.2),
            item(Kind::Theorem, "2.17", 1, 0.6),
            item(Kind::Theorem, "3.1", 2, 0.1),
            item(Kind::Proposition, "2.15", 2, 0.5),
            item(Kind::Theorem, "3.2", 2, 0.8),
        ];
        let cites = PageReferences {
            mentions: vec![mention(
                Target::Statement(Kind::Proposition),
                "2.15",
                3,
                0.3,
                0.3,
            )],
            ..PageReferences::default()
        };
        let pages = [
            page(&first[..2], &none),
            page(&first[2..4], &none),
            page(&first[4..], &none),
            page(&[], &cites),
        ];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Item(Loc { page: 0, index: 1 }))
        );
    }

    #[test]
    fn sections_numbered_inside_a_chapter_are_found_by_chapter_and_number() {
        let heading = |label: &str, number: &str, page: u32, top: f32| {
            let mut heading = item(Kind::Section, number, page, top);
            heading.label = label.to_owned();
            heading
        };
        let items = [
            heading("Chapter 4", "4", 0, 0.1),
            heading("1. The ordinary CM case", "1", 0, 0.2),
            heading("2. Calculation", "2", 0, 0.6),
            heading("Chapter 5", "5", 1, 0.1),
            heading("1. Elliptic curves", "1", 1, 0.2),
        ];
        let cites = PageReferences {
            mentions: vec![
                mention(Target::Section, "4.2", 2, 0.3, 0.3),
                mention(Target::Section, "5.1", 2, 0.4, 0.3),
                mention(Target::Chapter, "5", 2, 0.5, 0.3),
            ],
            ..PageReferences::default()
        };
        let none = PageReferences::default();
        let pages = [
            page(&items[..3], &none),
            page(&items[3..], &none),
            page(&[], &cites),
        ];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Item(Loc { page: 0, index: 2 }))
        );
        assert_eq!(
            graph.citations[1].resolution,
            Resolution::Resolved(Spot::Item(Loc { page: 1, index: 1 }))
        );
        assert_eq!(
            graph.citations[2].resolution,
            Resolution::Resolved(Spot::Item(Loc { page: 1, index: 0 }))
        );
    }

    #[test]
    fn sections_and_chapters_are_found_by_number() {
        let mut chapter = item(Kind::Section, "2", 0, 0.05);
        chapter.label = "CHAPTER 2".to_owned();
        let mut section = item(Kind::Section, "2", 0, 0.4);
        section.label = "2. Groups".to_owned();
        let items = vec![chapter, section, item(Kind::Theorem, "2.1", 0, 0.6)];
        let cites = PageReferences {
            mentions: vec![
                mention(Target::Chapter, "2", 0, 0.8, 0.3),
                mention(Target::Section, "2", 0, 0.85, 0.3),
            ],
            equations: Vec::new(),
            entries: Vec::new(),
            numbers: Vec::new(),
            contents: Vec::new(),
            captions: Vec::new(),
            symbols: Vec::new(),
            head: None,
        };
        let pages = [PageView {
            items: &items,
            references: &cites,
        }];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Item(Loc { page: 0, index: 0 }))
        );
        // "Section 2" is the section, not the heading "CHAPTER 2".
        assert_eq!(
            graph.citations[1].resolution,
            Resolution::Resolved(Spot::Item(Loc { page: 0, index: 1 }))
        );
        // The theorem belongs to the section above it.
        assert_eq!(
            graph.relations(Loc { page: 0, index: 2 }).section,
            Some(Loc { page: 0, index: 1 })
        );
    }

    #[test]
    fn a_subsection_of_a_roman_numbered_section_is_found_inside_it() {
        let section = |number: &str, depth: u8, page: u32, top: f32| {
            let mut item = item(Kind::Section, number, page, top);
            item.label = format!("{number}. Title");
            item.depth = depth;
            item
        };
        // "B" is a subsection of III and of IV; "IV-B" is the one inside IV.
        let items = vec![
            section("III", 1, 0, 0.1),
            section("B", 2, 0, 0.3),
            section("IV", 1, 0, 0.5),
            section("A", 2, 0, 0.6),
            section("B", 2, 0, 0.8),
        ];
        let cites = PageReferences {
            mentions: vec![
                mention(Target::Section, "IV-B", 0, 0.9, 0.3),
                mention(Target::Section, "IV", 0, 0.9, 0.5),
                // No heading for IV-C: the section it is in.
                mention(Target::Section, "IV-C", 0, 0.9, 0.7),
            ],
            equations: Vec::new(),
            entries: Vec::new(),
            numbers: Vec::new(),
            contents: Vec::new(),
            captions: Vec::new(),
            symbols: Vec::new(),
            head: None,
        };
        let pages = [PageView {
            items: &items,
            references: &cites,
        }];
        let graph = Graph::new(&pages);
        let at = |index| Resolution::Resolved(Spot::Item(Loc { page: 0, index }));
        assert_eq!(graph.citations[0].resolution, at(4));
        assert_eq!(graph.citations[1].resolution, at(2));
        assert_eq!(graph.citations[2].resolution, at(2));
    }

    #[test]
    fn equations_resolve_by_their_number() {
        let label = |number: &str, page: u32| EquationLabel {
            number: number.to_owned(),
            page,
            bounds: [0.1, 0.5, 0.9, 0.52],
            text: String::new(),
            plain_left: false,
        };
        let equations = PageReferences {
            mentions: Vec::new(),
            equations: vec![label("2.7", 0), label("2.8", 0)],
            entries: Vec::new(),
            numbers: Vec::new(),
            contents: Vec::new(),
            captions: Vec::new(),
            symbols: Vec::new(),
            head: None,
        };
        let cites = PageReferences {
            mentions: vec![mention(Target::Equation, "2.8", 1, 0.2, 0.3)],
            equations: Vec::new(),
            entries: Vec::new(),
            numbers: Vec::new(),
            contents: Vec::new(),
            captions: Vec::new(),
            symbols: Vec::new(),
            head: None,
        };
        let no_items: Vec<MathItem> = Vec::new();
        let pages = [page(&no_items, &equations), page(&no_items, &cites)];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Equation { page: 0, index: 1 })
        );
        assert_eq!(graph.citations[0].source, None);
    }

    #[test]
    fn a_plain_left_number_that_repeats_is_a_list_and_one_that_does_not_is_an_equation() {
        let label = |number: &str, page: u32, plain_left: bool| EquationLabel {
            number: number.to_owned(),
            page,
            bounds: [0.1, 0.5, 0.9, 0.52],
            text: String::new(),
            plain_left,
        };
        let no_items: Vec<MathItem> = Vec::new();
        // "(1)" starts a list on two pages; "(36)" is numbered once.
        let equations = PageReferences {
            equations: vec![label("1", 0, true), label("36", 0, true)],
            ..PageReferences::default()
        };
        let again = PageReferences {
            equations: vec![label("1", 1, true)],
            ..PageReferences::default()
        };
        let cites = PageReferences {
            mentions: vec![
                mention(Target::Equation, "1", 2, 0.2, 0.3),
                mention(Target::Equation, "36", 2, 0.4, 0.5),
            ],
            ..PageReferences::default()
        };
        let pages = [
            page(&no_items, &equations),
            page(&no_items, &again),
            page(&no_items, &cites),
        ];
        let graph = Graph::new(&pages);
        assert_eq!(graph.citations[0].resolution, Resolution::Unresolved);
        assert!(matches!(
            graph.citations[1].resolution,
            Resolution::Resolved(_)
        ));
    }

    #[test]
    fn a_plain_left_number_gives_way_to_a_label_of_another_kind() {
        let label = |number: &str, page: u32, plain_left: bool| EquationLabel {
            number: number.to_owned(),
            page,
            bounds: [0.1, 0.5, 0.9, 0.52],
            text: String::new(),
            plain_left,
        };
        let no_items: Vec<MathItem> = Vec::new();
        let left = PageReferences {
            equations: vec![label("3", 0, true)],
            ..PageReferences::default()
        };
        let right = PageReferences {
            equations: vec![label("3", 1, false)],
            ..PageReferences::default()
        };
        let cites = PageReferences {
            mentions: vec![mention(Target::Equation, "3", 2, 0.2, 0.3)],
            ..PageReferences::default()
        };
        let pages = [
            page(&no_items, &left),
            page(&no_items, &right),
            page(&no_items, &cites),
        ];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Equation { page: 1, index: 0 })
        );
    }

    #[test]
    fn a_bracketed_number_resolves_to_the_entry_of_the_list_of_references() {
        use crate::math::structure::references::BibEntry;
        let entry = |number: &str, page: u32| BibEntry {
            number: number.to_owned(),
            page,
            bounds: [0.1, 0.2, 0.9, 0.25],
            text: String::new(),
        };
        let no_items: Vec<MathItem> = Vec::new();
        let cites = PageReferences {
            mentions: vec![
                mention(Target::Citation, "2", 0, 0.3, 0.3),
                mention(Target::Citation, "7", 0, 0.4, 0.3),
            ],
            ..PageReferences::default()
        };
        let list = PageReferences {
            entries: vec![entry("1", 1), entry("2", 1)],
            ..PageReferences::default()
        };
        let pages = [page(&no_items, &cites), page(&no_items, &list)];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Entry { page: 1, index: 1 })
        );
        assert!(!graph.citations[0].by_context);
        // No entry 7: a bracketed number that is no citation.
        assert_eq!(graph.citations[1].resolution, Resolution::Unresolved);

        // One list of references for each chapter: the next one after the mention.
        let late = PageReferences {
            mentions: vec![mention(Target::Citation, "2", 2, 0.3, 0.3)],
            ..PageReferences::default()
        };
        let again = PageReferences {
            entries: vec![entry("2", 3)],
            ..PageReferences::default()
        };
        let pages = [
            page(&no_items, &cites),
            page(&no_items, &list),
            page(&no_items, &late),
            page(&no_items, &again),
        ];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Entry { page: 1, index: 1 })
        );
        assert_eq!(
            graph.citations[2].resolution,
            Resolution::Resolved(Spot::Entry { page: 3, index: 0 })
        );
        assert!(graph.citations[2].by_context);
    }

    #[test]
    fn a_proof_is_tied_to_its_statement_by_the_text_or_by_position() {
        let none = PageReferences::default();
        let items = vec![
            item(Kind::Theorem, "2.3", 0, 0.1),
            item(Kind::Lemma, "2.4", 0, 0.3),
            // Names the theorem although the lemma stands just above.
            item(Kind::Proof, "", 0, 0.5),
            item(Kind::Remark, "1", 0, 0.7),
            // Follows a remark: nothing to tie it to.
            item(Kind::Proof, "", 0, 0.8),
        ];
        let written = PageReferences {
            mentions: vec![mention(
                Target::Statement(Kind::Theorem),
                "2.3",
                0,
                0.5,
                0.3,
            )],
            equations: Vec::new(),
            entries: Vec::new(),
            numbers: Vec::new(),
            contents: Vec::new(),
            captions: Vec::new(),
            symbols: Vec::new(),
            head: None,
        };
        let pages = [PageView {
            items: &items,
            references: &written,
        }];
        let graph = Graph::new(&pages);
        let proof = graph
            .relations(Loc { page: 0, index: 2 })
            .proves
            .expect("link");
        assert_eq!(proof.statement, Loc { page: 0, index: 0 });
        assert_eq!(proof.basis, Basis::Written);
        assert_eq!(graph.relations(Loc { page: 0, index: 4 }).proves, None);
        assert_eq!(
            graph.relations(Loc { page: 0, index: 0 }).proved_by.len(),
            1
        );

        // Without a mention the proof follows the statement above it.
        let pages = [PageView {
            items: &items,
            references: &none,
        }];
        let graph = Graph::new(&pages);
        let proof = graph
            .relations(Loc { page: 0, index: 2 })
            .proves
            .expect("link");
        assert_eq!(proof.statement, Loc { page: 0, index: 1 });
        assert_eq!(proof.basis, Basis::Inferred);
        assert!(proof.evidence.contains("Lemma 2.4"));
    }

    fn caption(
        target: Target,
        number: &str,
        page: u32,
        weak: bool,
    ) -> crate::math::structure::references::Caption {
        crate::math::structure::references::Caption {
            target,
            number: number.to_owned(),
            page,
            bounds: [0.1, 0.2, 0.9, 0.5],
            text: String::new(),
            above: [0.1, 0.2, 0.9, 0.5],
            below: [0.1, 0.2, 0.9, 0.7],
            object_below: false,
            weak,
            sure: false,
        }
    }

    #[test]
    fn the_continued_part_of_a_table_is_not_another_table() {
        let mut again = caption(Target::Table, "2", 1, false);
        again.text = "Table 2 (continued)".to_owned();
        let first = PageReferences {
            captions: vec![caption(Target::Table, "2", 0, false)],
            ..PageReferences::default()
        };
        let second = PageReferences {
            captions: vec![again],
            ..PageReferences::default()
        };
        let cites = PageReferences {
            mentions: vec![mention(Target::Table, "2", 2, 0.3, 0.3)],
            ..PageReferences::default()
        };
        let none: Vec<MathItem> = Vec::new();
        let pages = [
            page(&none, &first),
            page(&none, &second),
            page(&none, &cites),
        ];
        let graph = Graph::new(&pages);
        assert_eq!(
            graph.citations[0].resolution,
            Resolution::Resolved(Spot::Caption { page: 0, index: 0 })
        );
    }

    #[test]
    fn figures_and_tables_resolve_to_their_captions() {
        let figures = PageReferences {
            captions: vec![
                caption(Target::Figure, "2", 0, false),
                caption(Target::Table, "2", 0, false),
                caption(Target::Figure, "3", 0, true),
            ],
            ..PageReferences::default()
        };
        let cites = PageReferences {
            mentions: vec![
                mention(Target::Figure, "2", 1, 0.3, 0.3),
                mention(Target::Table, "2", 1, 0.4, 0.3),
                // "Fig. 2b" is a part of figure 2.
                mention(Target::Figure, "2b", 1, 0.5, 0.3),
                // A caption that is only a guess serves when it is the only one.
                mention(Target::Figure, "3", 1, 0.6, 0.3),
                mention(Target::Figure, "9", 1, 0.7, 0.3),
            ],
            ..PageReferences::default()
        };
        let graph = Graph::new(&[page(&[], &figures), page(&[], &cites)]);
        let found: Vec<Resolution> = graph
            .citations_on(1)
            .iter()
            .map(|c| c.resolution.clone())
            .collect();
        assert_eq!(
            found,
            vec![
                Resolution::Resolved(Spot::Caption { page: 0, index: 0 }),
                Resolution::Resolved(Spot::Caption { page: 0, index: 1 }),
                Resolution::Resolved(Spot::Caption { page: 0, index: 0 }),
                Resolution::Resolved(Spot::Caption { page: 0, index: 2 }),
                Resolution::Unresolved,
            ]
        );
    }

    #[test]
    fn a_guessed_caption_gives_way_to_a_written_one_and_the_nearest_of_equals_is_taken() {
        let early = PageReferences {
            captions: vec![caption(Target::Figure, "1", 0, false)],
            ..PageReferences::default()
        };
        let guessed = PageReferences {
            captions: vec![caption(Target::Figure, "1", 2, true)],
            ..PageReferences::default()
        };
        let late = PageReferences {
            captions: vec![caption(Target::Figure, "1", 4, false)],
            mentions: vec![mention(Target::Figure, "1", 4, 0.8, 0.3)],
            ..PageReferences::default()
        };
        let cites = PageReferences {
            mentions: vec![mention(Target::Figure, "1", 1, 0.3, 0.3)],
            ..PageReferences::default()
        };
        let none = PageReferences::default();
        let graph = Graph::new(&[
            page(&[], &early),
            page(&[], &cites),
            page(&[], &guessed),
            page(&[], &none),
            page(&[], &late),
        ]);
        // Figure 1 is on pages 0 and 4 (the guess on page 2 is dropped): the
        // mention on page 1 is nearer to the first, the one on page 4 to the
        // second.
        assert_eq!(
            graph.citations_on(1)[0].resolution,
            Resolution::Resolved(Spot::Caption { page: 0, index: 0 })
        );
        assert_eq!(
            graph.citations_on(4)[0].resolution,
            Resolution::Resolved(Spot::Caption { page: 4, index: 0 })
        );
    }

    fn label(number: &str, page: u32, top: f32) -> EquationLabel {
        EquationLabel {
            number: number.to_owned(),
            page,
            bounds: [0.1, top, 0.9, top + 0.03],
            text: String::new(),
            plain_left: false,
        }
    }

    #[test]
    fn an_equation_number_that_starts_over_is_found_in_the_section_of_the_mention() {
        let items = [
            item(Kind::Section, "1", 0, 0.05),
            item(Kind::Section, "2", 1, 0.05),
        ];
        let first = PageReferences {
            equations: vec![label("3", 0, 0.4)],
            ..PageReferences::default()
        };
        let second = PageReferences {
            equations: vec![label("3", 1, 0.4)],
            mentions: vec![mention(Target::Equation, "3", 1, 0.8, 0.3)],
            ..PageReferences::default()
        };
        let graph = Graph::new(&[page(&items[..1], &first), page(&items[1..], &second)]);
        let citation = &graph.citations_on(1)[0];
        assert_eq!(
            citation.resolution,
            Resolution::Resolved(Spot::Equation { page: 1, index: 0 })
        );
        assert!(citation.by_context);
    }

    #[test]
    fn an_equation_far_from_its_mention_is_not_chosen_by_position() {
        let items = [
            item(Kind::Section, "1", 0, 0.05),
            item(Kind::Section, "2", 1, 0.05),
        ];
        let early = PageReferences {
            equations: vec![label("3", 0, 0.4)],
            ..PageReferences::default()
        };
        let second = PageReferences {
            equations: vec![label("3", 1, 0.4)],
            ..PageReferences::default()
        };
        let none = PageReferences::default();
        let cites = PageReferences {
            mentions: vec![mention(Target::Equation, "3", 30, 0.8, 0.3)],
            ..PageReferences::default()
        };
        let mut pages = vec![page(&items[..1], &early), page(&items[1..], &second)];
        pages.extend((2..30).map(|_| page(&[], &none)));
        pages.push(page(&[], &cites));
        let graph = Graph::new(&pages);
        assert!(matches!(
            graph.citations_on(30)[0].resolution,
            Resolution::Ambiguous(_)
        ));
    }
}
