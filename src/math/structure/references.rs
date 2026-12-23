//! References a text makes to its own numbered objects: "Theorem 2.3",
//! "Section 4", "Equation (2.7)", and the labels of display equations they
//! point at. Only what is written is taken: a mention is a keyword and a
//! number, nothing is guessed from the sense of the sentence.

use super::detector::parse_number;
use super::labels::{
    fold_with_origin, keyword_at_start, keyword_words, plural_keyword_at_start, HEADING_WORDS,
};
use super::{Kind, MathItem};
use crate::math::{ExtractedPage, TextLine};
use serde::{Deserialize, Serialize};

/// What a mention points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// A labelled statement of this kind.
    Statement(Kind),
    Section,
    Chapter,
    Equation,
    /// An entry of the list of references: "[12]".
    Citation,
    /// A table, found by its caption: "Table 2", "Tab. 2".
    Table,
    /// A figure, found by its caption: "Figure 3", "Fig. 3".
    Figure,
}

/// One mention of a numbered object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    pub target: Target,
    /// As written: "2.3".
    pub number: String,
    pub page: u32,
    /// `[left, top, right, bottom]` as fractions of the page.
    pub bounds: [f32; 4],
    /// The mention as written: "Theorem 2.3".
    pub text: String,
    /// The words around it.
    pub context: String,
    /// Names its object by where it stands ("the previous lemma"), not by a
    /// number; `number` is empty then.
    #[serde(default)]
    pub relative: Option<Relative>,
}

/// Which way from the mention the object it names lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relative {
    /// "the previous lemma", "the lemma above".
    Previous,
    /// "the next lemma", "the following lemma".
    Next,
}

/// The number printed at the end of a display equation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EquationLabel {
    pub number: String,
    pub page: u32,
    pub bounds: [f32; 4],
    /// The equation as extracted, shortened.
    pub text: String,
    /// A plain number ("(36)") at the left margin. Lists restart such numbers
    /// over and over, so one that repeats in a document is not an equation's.
    #[serde(default)]
    pub plain_left: bool,
}

/// The caption of a figure or a table ("Figure 3. Plot of ..."), with the
/// picture or the table it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    /// `Target::Figure` or `Target::Table`.
    pub target: Target,
    pub number: String,
    pub page: u32,
    /// The caption and the picture or table, as fractions of the page.
    pub bounds: [f32; 4],
    /// The start of the caption as extracted.
    pub text: String,
    /// The caption with the object when it is above it, and when below it.
    #[serde(default)]
    pub above: [f32; 4],
    #[serde(default)]
    pub below: [f32; 4],
    /// Whether `bounds` is the one below.
    #[serde(default)]
    pub object_below: bool,
    /// Taken for a caption from where it stands, with no mark after its
    /// number: a sentence "Table 3 shows ..." may be taken for one too, so it
    /// counts only when nothing else carries the number.
    #[serde(default)]
    pub weak: bool,
    /// The text itself says which side (the rows of a table touch the
    /// caption on one side only), and not the usual place of such captions.
    #[serde(default)]
    pub sure: bool,
}

impl Caption {
    pub fn label(&self) -> String {
        let word = if self.target == Target::Table {
            "Table"
        } else {
            "Figure"
        };
        format!("{word} {}", self.number)
    }

    /// The caption of the second part of a table that runs over a page:
    /// "Table 3 (continued)".
    pub fn continued(&self) -> bool {
        let text = self.text.to_lowercase();
        text.contains("continued") || text.contains("(cont")
    }
}

/// An entry of a list of references: "[12] A. Author, Title, 2010."
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BibEntry {
    pub number: String,
    pub page: u32,
    /// The whole entry, as fractions of the page.
    pub bounds: [f32; 4],
    /// The start of the entry as extracted.
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PageReferences {
    pub mentions: Vec<Reference>,
    pub equations: Vec<EquationLabel>,
    #[serde(default)]
    pub entries: Vec<BibEntry>,
    /// The numbers the page prints at its head and foot.
    #[serde(default)]
    pub numbers: Vec<super::PrintedNumber>,
    /// The lines of a table of contents, when the page is one.
    #[serde(default)]
    pub contents: Vec<super::ContentsEntry>,
    /// The captions of the figures and tables of the page.
    #[serde(default)]
    pub captions: Vec<Caption>,
    /// The symbols the page uses, with what the text says they are.
    #[serde(default)]
    pub symbols: Vec<super::SymbolNote>,
    /// The first paragraph of the page, when the page does not begin with a
    /// label or a heading: where a statement of the page before goes on.
    #[serde(default)]
    pub head: Option<[f32; 4]>,
}

/// Words that introduce a section or a chapter, besides the headings' own.
const SECTION_WORDS: [&str; 8] = [
    "section", "sections", "sect.", "sec.", "secs.", "muc", "§§", "§",
];
const CHAPTER_WORDS: [&str; 3] = ["chapter", "chapters", "chuong"];
/// Words that introduce a figure or a table.
const FIGURE_WORDS: [&str; 4] = ["figure", "figures", "fig.", "figs."];
const TABLE_WORDS: [&str; 4] = ["table", "tables", "tab.", "tabs."];
/// Words that introduce an equation.
const EQUATION_WORDS: [&str; 9] = [
    "equation",
    "equations",
    "eqs.",
    "eqns.",
    "eq.",
    "eqn.",
    "formula",
    "cong thuc",
    "phuong trinh",
];
const EQUATION_RIGHT_EDGE: f32 = 0.62;
/// A line starting this far in from the left edge is a display, not prose.
const DISPLAY_INDENT: f32 = 0.2;
/// A number at the left margin starts within this share of the column.
const LEFT_LABEL_EDGE: f32 = 0.12;
const CONTEXT_CHARS: usize = 36;
const TEXT_CHARS: usize = 60;
/// Headers and footers are not text that cites.
pub(super) const RUNNING_EDGE: f32 = 0.06;
/// Text may run lower than that at the foot: the last lines of a column.
pub(super) const FOOT_EDGE: f32 = 0.03;

/// Where the columns of a page are. A numbered equation of a two-column page
/// has its number at the right edge of its column, which for the left column is
/// the middle of the page.
struct Columns {
    /// The gap between two columns and the extent of each, as shares of the page.
    split: Option<(f32, [f32; 2], [f32; 2])>,
}

/// A column holds at least this many lines before the page is taken as two.
const COLUMN_LINES: usize = 8;
/// ... this many of them at least this wide (a share of the page).
const COLUMN_LINE_WIDTH: f32 = 0.2;

impl Columns {
    fn of(page: &ExtractedPage, lines: &[&TextLine]) -> Self {
        let boxes: Vec<[f32; 4]> = lines
            .iter()
            .map(|line| normalise(line.bounds, page))
            .filter(|b| b[1] >= RUNNING_EDGE && b[3] <= 1.0 - RUNNING_EDGE)
            .collect();
        let mut best: Option<(usize, f32)> = None;
        for step in 0..=40 {
            let at = 0.4 + 0.005 * step as f32;
            let left = boxes.iter().filter(|b| b[2] <= at).count();
            let right = boxes.iter().filter(|b| b[0] >= at).count();
            let across = boxes.len() - left - right;
            // A few wide lines (title, abstract, wide equations) cross the gap.
            if left < COLUMN_LINES || right < COLUMN_LINES || across * 6 > boxes.len() {
                continue;
            }
            // The pieces of formulas and their numbers are many and short; a
            // column has lines of text.
            let text = |keep: &dyn Fn(&[f32; 4]) -> bool| {
                boxes
                    .iter()
                    .filter(|b| keep(b) && b[2] - b[0] >= COLUMN_LINE_WIDTH)
                    .count()
            };
            if text(&|b| b[2] <= at) < COLUMN_LINES || text(&|b| b[0] >= at) < COLUMN_LINES {
                continue;
            }
            if best.is_none_or(|(least, _)| across < least) {
                best = Some((across, at));
            }
        }
        let split = best.map(|(_, at)| {
            let extent = |keep: &dyn Fn(&[f32; 4]) -> bool| {
                let side: Vec<&[f32; 4]> = boxes.iter().filter(|b| keep(b)).collect();
                [
                    side.iter().map(|b| b[0]).fold(1.0, f32::min),
                    side.iter().map(|b| b[2]).fold(0.0, f32::max),
                ]
            };
            (at, extent(&|b| b[2] <= at), extent(&|b| b[0] >= at))
        });
        Self { split }
    }

    /// The left and right edge of the column `line` stands in.
    fn around(&self, page: &ExtractedPage, line: &TextLine) -> [f32; 2] {
        let [left, _, right, _] = normalise(line.bounds, page);
        match self.split {
            Some((at, first, _)) if right <= at => first,
            Some((at, _, second)) if left >= at => second,
            _ => [0.0, 1.0],
        }
    }

    /// The extent of the column a box (as shares of the page) stands in.
    fn around_box(&self, bounds: [f32; 4]) -> [f32; 2] {
        match self.split {
            Some((at, first, _)) if bounds[2] <= at => first,
            Some((at, _, second)) if bounds[0] >= at => second,
            _ => [0.0, 1.0],
        }
    }

    /// `x` (a share of the page) as a share of the width of `column`.
    fn within(column: [f32; 2], x: f32) -> f32 {
        (x - column[0]) / (column[1] - column[0]).max(0.05)
    }
}

pub fn find_references(page: &ExtractedPage, items: &[MathItem]) -> PageReferences {
    let mut found = PageReferences::default();
    let all_lines: Vec<&TextLine> = page.blocks.iter().flat_map(|block| &block.lines).collect();
    found.entries = bibliography_entries(page, &all_lines);
    found.numbers = super::printed_numbers(page);
    found.contents = super::contents::contents_entries(page, &all_lines);
    let columns = Columns::of(page, &all_lines);
    // Where the text of a column ends, found once for each column.
    let mut right_edges: Vec<([f32; 2], f32)> = Vec::new();
    for block in &page.blocks {
        let texts: Vec<String> = block.lines.iter().map(TextLine::text).collect();
        for (at, line) in block.lines.iter().enumerate() {
            let [_, top, _, bottom] = normalise(line.bounds, page);
            if top < RUNNING_EDGE || bottom > 1.0 - FOOT_EDGE {
                continue;
            }
            let text = texts[at].clone();
            let labels = found.equations.len();
            // "Fig. 2. The ..." under "as shown in" goes on a sentence: the
            // line before it is a line of prose that runs to the right margin
            // and does not end a sentence.
            let open_sentence = at > 0 && {
                let previous_text = &texts[at - 1];
                prose_words(previous_text) >= 6
                    && !previous_text
                        .trim_end()
                        .ends_with(['.', ':', ';', '?', '!', ')', '"', '”'])
                    && {
                        let column = columns.around(page, line);
                        let right = match right_edges.iter().find(|(known, _)| *known == column) {
                            Some((_, right)) => *right,
                            None => {
                                let right = text_right(page, column, &all_lines);
                                right_edges.push((column, right));
                                right
                            }
                        };
                        normalise(block.lines[at - 1].bounds, page)[2] >= right - 0.03
                    }
            };
            // A caption starts its block, which is short.
            let short_block = at == 0 && block.lines.len() <= SHORT_BLOCK;
            // "k = 0, 1, 2, . . . , (1.17)" has dots like a contents line but
            // ends in a number in brackets, which a contents line does not.
            if has_leader_dots(&text) {
                // "Table 2: Values for k = 1, 2, . . . , 7" is a caption all the
                // same; a contents line has a long run of dots.
                if text.matches('.').count() < LEADER_DOTS {
                    mentions(
                        page,
                        line,
                        &text,
                        items,
                        Placement {
                            open_sentence,
                            short_block,
                        },
                        &mut Vec::new(),
                        &mut found.captions,
                    );
                }
                if text.trim_end().ends_with(')') || text.trim_start().starts_with('(') {
                    equation_label(
                        page,
                        &columns,
                        &all_lines,
                        line,
                        &text,
                        &mut found.equations,
                    );
                }
                continue;
            }
            equation_label(
                page,
                &columns,
                &all_lines,
                line,
                &text,
                &mut found.equations,
            );
            let before = found.mentions.len();
            mentions(
                page,
                line,
                &text,
                items,
                Placement {
                    open_sentence,
                    short_block,
                },
                &mut found.mentions,
                &mut found.captions,
            );
            // The number that ends an equation's line is its label, not a mention.
            if found.equations.len() > labels {
                let label = &found.equations[labels];
                let own = label.number.clone();
                let inside = label.bounds;
                let mut index = before;
                while index < found.mentions.len() {
                    let mention = &found.mentions[index];
                    if mention.target == Target::Equation
                        && mention.number == own
                        && mention.bounds[0] >= inside[0]
                        && mention.bounds[2] <= inside[2] + 1e-4
                    {
                        found.mentions.remove(index);
                    } else {
                        index += 1;
                    }
                }
            }
            citations(page, line, &text, &found.entries, &mut found.mentions);
        }
    }
    let captions: Vec<[f32; 4]> = found
        .captions
        .iter()
        .map(|caption| caption.bounds)
        .collect();
    for (caption, own) in found.captions.iter_mut().zip(&captions) {
        let others: Vec<[f32; 4]> = captions.iter().copied().filter(|b| b != own).collect();
        let placed = whole_caption(
            page,
            &columns,
            &all_lines,
            caption.target,
            caption.bounds,
            &others,
        );
        caption.above = placed.above;
        caption.below = placed.below;
        caption.object_below = placed.object_below;
        caption.sure = placed.sure;
        caption.bounds = if placed.object_below {
            placed.below
        } else {
            placed.above
        };
    }
    let labelled: Vec<[f32; 4]> = found.equations.iter().map(|label| label.bounds).collect();
    for (label, own) in found.equations.iter_mut().zip(&labelled) {
        let others: Vec<[f32; 4]> = labelled.iter().copied().filter(|b| b != own).collect();
        label.bounds = whole_display(page, &columns, &all_lines, label.bounds, &others);
    }
    found.symbols = super::symbols::find_symbols(page);
    found.head = super::detector::page_head(page, items);
    found
}

/// Lines closer than this (a share of the page) to a display belong to it.
const DISPLAY_GAP: f32 = 0.016;
/// A line of a display starts at least this far in (a share of the column).
const DISPLAY_LINE_INDENT: f32 = 0.06;
/// A display takes in at most this many lines besides its own.
const DISPLAY_MAX_LINES: usize = 8;
/// A display is never taller than this share of the page.
const DISPLAY_MAX_HEIGHT: f32 = 0.3;

/// The box of a numbered equation grown to take in the lines that belong to
/// it: the rows of a matrix, the numerator and the denominator, the limits of
/// a sum. They are indented like the equation and close to it; the lines of
/// the text start at the margin, and another equation's lines are not taken.
fn whole_display(
    page: &ExtractedPage,
    columns: &Columns,
    all_lines: &[&TextLine],
    bounds: [f32; 4],
    others: &[[f32; 4]],
) -> [f32; 4] {
    let column = columns.around_box(bounds);
    let width = (column[1] - column[0]).max(0.05);
    let margin = text_margin(page, column, all_lines);
    let mut grown = bounds;
    let mut boxes: Vec<[f32; 4]> = all_lines
        .iter()
        .map(|line| normalise(line.bounds, page))
        .filter(|b| {
            b[0] >= margin + DISPLAY_LINE_INDENT * width
                && b[2] <= column[1] + 0.01
                && b[1] >= RUNNING_EDGE
                && b[3] <= 1.0 - FOOT_EDGE
                && !overlaps(*b, bounds)
                && !others.iter().any(|other| overlaps(*b, *other))
        })
        .collect();
    for _ in 0..DISPLAY_MAX_LINES {
        let next = boxes.iter().position(|b| {
            b[1] <= grown[3] + DISPLAY_GAP
                && b[3] >= grown[1] - DISPLAY_GAP
                && b[3].max(grown[3]) - b[1].min(grown[1]) <= DISPLAY_MAX_HEIGHT
        });
        let Some(next) = next else {
            return grown;
        };
        let b = boxes.swap_remove(next);
        grown = [
            grown[0].min(b[0]),
            grown[1].min(b[1]),
            grown[2].max(b[2]),
            grown[3].max(b[3]),
        ];
    }
    grown
}

/// A caption goes on for at most this many lines.
const CAPTION_MAX_LINES: usize = 6;
/// Lines of a caption are this close (a share of the page).
const CAPTION_LINE_GAP: f32 = 0.008;
/// A picture or a table this close to its caption is on that side of it.
const CAPTION_NEAR: f32 = 0.04;
/// Text this close to a caption (not prose) belongs to its figure or table.
const CAPTION_TOUCH: f32 = 0.03;
/// A picture or a table is never taller than this share of the page.
const CAPTION_MAX_HEIGHT: f32 = 0.7;

/// How many words of letters a line has: prose has many, a table row, the
/// labels of a plot and a formula few.
pub(super) fn prose_words(text: &str) -> usize {
    letter_words(text).count()
}

/// `prose_words` for telling a formula from a line of text: a Greek letter
/// makes a name of variables ("βα", "ιL", "πN"), not a word.
pub(super) fn display_words(text: &str) -> usize {
    letter_words(text)
        .filter(|word| !word.chars().any(is_greek))
        .count()
}

fn letter_words(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace().filter(|word| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        word.chars().count() >= 2 && word.chars().all(char::is_alphabetic)
    })
}

fn is_greek(c: char) -> bool {
    matches!(c, '\u{370}'..='\u{3FF}' | '\u{1F00}'..='\u{1FFF}')
}

/// Where the object of a caption is.
struct Placed {
    above: [f32; 4],
    below: [f32; 4],
    object_below: bool,
    sure: bool,
}

/// Captions of a kind that the text itself placed fix the habit of the
/// document: where the rest of them have their object (a table's rows touch
/// its caption on one side only; a picture without text says nothing).
pub fn settle_captions(pages: &mut [PageReferences]) {
    for target in [Target::Figure, Target::Table] {
        let side = |caption: &&mut Caption| caption.target == target && caption.sure;
        let mut below = 0_usize;
        let mut above = 0_usize;
        for caption in pages
            .iter_mut()
            .flat_map(|page| page.captions.iter_mut())
            .filter(side)
        {
            if caption.object_below {
                below += 1;
            } else {
                above += 1;
            }
        }
        if below == above {
            continue;
        }
        let object_below = below > above;
        for caption in pages
            .iter_mut()
            .flat_map(|page| page.captions.iter_mut())
            .filter(|caption| caption.target == target && !caption.sure)
        {
            caption.object_below = object_below;
            caption.bounds = if object_below {
                caption.below
            } else {
                caption.above
            };
        }
    }
}

/// A caption box grown over the lines that continue its text: a few words,
/// right under it, begun at the same place.
fn caption_text(
    lines: &[([f32; 4], bool, bool)],
    caption: [f32; 4],
    others: &[[f32; 4]],
) -> [f32; 4] {
    let mut grown = caption;
    let mut used = Vec::new();
    for _ in 0..CAPTION_MAX_LINES {
        let next = lines.iter().enumerate().position(|(index, (b, _, soft))| {
            *soft
                && !used.contains(&index)
                && b[1] >= grown[3] - 0.002
                && b[1] - grown[3] <= CAPTION_LINE_GAP
                && (b[0] - caption[0]).abs() <= 0.04
                && !others.iter().any(|other| overlaps(*b, *other))
        });
        let Some(next) = next else {
            break;
        };
        used.push(next);
        let b = lines[next].0;
        grown = [
            grown[0].min(b[0]),
            grown[1],
            grown[2].max(b[2]),
            grown[3].max(b[3]),
        ];
    }
    grown
}

/// The box of a caption grown to take in the rest of its text and the figure
/// or the table it belongs to. Text that is not prose touching the caption on
/// one side only is the object (the rows of a table, the labels of a plot);
/// failing that a figure is above its caption and a table below it, unless
/// the caption sits against the text on that side. The object reaches to the
/// text (or the caption of another object) on its side.
fn whole_caption(
    page: &ExtractedPage,
    columns: &Columns,
    all_lines: &[&TextLine],
    target: Target,
    caption: [f32; 4],
    others: &[[f32; 4]],
) -> Placed {
    let column = columns.around_box(caption);
    let width = (column[1] - column[0]).max(0.05);
    // Every other line of the column: its box, whether it is prose, and
    // whether it has a few words at least.
    let mut lines: Vec<([f32; 4], bool, bool)> = all_lines
        .iter()
        .filter_map(|line| {
            let b = normalise(line.bounds, page);
            let inside = b[0] >= column[0] - 0.01
                && b[2] <= column[1] + 0.01
                && b[1] >= RUNNING_EDGE
                && b[3] <= 1.0 - FOOT_EDGE;
            if !inside || overlaps(b, caption) {
                return None;
            }
            let words = prose_words(&line.text());
            let across = (b[2] - b[0]) / width;
            // A line that fills the column with a few words is text too.
            let prose = (words >= 6 && across >= 0.4) || (words >= 4 && across >= 0.6);
            Some((b, prose, words >= 3))
        })
        .collect();
    // What the other captions say reaches to their last line, and those lines
    // are theirs: not text that stops this object, not the rows of its own.
    let others: Vec<[f32; 4]> = others
        .iter()
        .map(|other| caption_text(&lines, *other, &[]))
        .collect();
    lines.retain(|(b, ..)| !others.iter().any(|other| overlaps(*b, *other)));
    let grown = caption_text(&lines, caption, &others);
    lines.retain(|(b, ..)| !overlaps(*b, grown));
    let others = others.as_slice();
    let (top, bottom) = (grown[1], grown[3]);
    // The nearest text (or caption of another object) on each side.
    let above = lines
        .iter()
        .filter(|(b, prose, _)| *prose && b[3] <= top + 0.002)
        .map(|(b, ..)| b[3])
        .chain(
            others
                .iter()
                .map(|b| b[3])
                .filter(|end| *end <= top + 0.002),
        )
        .fold(RUNNING_EDGE, f32::max);
    let below = lines
        .iter()
        .filter(|(b, prose, _)| *prose && b[1] >= bottom - 0.002)
        .map(|(b, ..)| b[1])
        .chain(
            others
                .iter()
                .map(|b| b[1])
                .filter(|start| *start >= bottom - 0.002),
        )
        .fold(1.0 - FOOT_EDGE, f32::min);
    let (up_gap, down_gap) = (top - above, below - bottom);
    // The nearest line on each side, when it is close and not prose: on one
    // side only is the object of the caption.
    let touches_above = lines
        .iter()
        .filter(|(b, ..)| b[3] <= top + 0.002)
        .max_by(|(a, ..), (b, ..)| a[3].total_cmp(&b[3]))
        .is_some_and(|(b, prose, _)| !*prose && top - b[3] <= CAPTION_TOUCH);
    let touches_below = lines
        .iter()
        .filter(|(b, ..)| b[1] >= bottom - 0.002)
        .min_by(|(a, ..), (b, ..)| a[1].total_cmp(&b[1]))
        .is_some_and(|(b, prose, _)| !*prose && b[1] - bottom <= CAPTION_TOUCH);
    let sure = touches_above != touches_below;
    let object_below = if sure {
        touches_below
    } else if target == Target::Table {
        !(down_gap < CAPTION_NEAR && up_gap > down_gap + 0.02)
    } else {
        up_gap < CAPTION_NEAR && down_gap > up_gap + 0.02
    };
    // Across the width of what is there, not of the whole column.
    let margin = text_margin(page, column, all_lines);
    let region = |from: f32, to: f32| {
        let (left, right) = lines
            .iter()
            .filter(|(b, ..)| b[1] >= from && b[3] <= to)
            .fold((grown[0], grown[2]), |(left, right), (b, ..)| {
                (left.min(b[0]), right.max(b[2]))
            });
        [
            left.min(margin).max(column[0]),
            from,
            right.max(grown[2]),
            to,
        ]
    };
    // With no text to stop at (the foot of the page, the head), the object
    // ends where its last line does; a picture with no lines goes on.
    let reach_down = lines
        .iter()
        .filter(|(b, ..)| b[1] >= bottom - 0.002 && b[3] <= below)
        .map(|(b, ..)| b[3])
        .fold(None, |end: Option<f32>, b| {
            Some(end.map_or(b, |end| end.max(b)))
        });
    let reach_up = lines
        .iter()
        .filter(|(b, ..)| b[3] <= top + 0.002 && b[1] >= above)
        .map(|(b, ..)| b[1])
        .fold(None, |start: Option<f32>, b| {
            Some(start.map_or(b, |start| start.min(b)))
        });
    let open_below = below >= 1.0 - FOOT_EDGE - 1e-4;
    let open_above = above <= RUNNING_EDGE + 1e-4;
    let to = match reach_down {
        Some(end) if open_below => (end + CAPTION_TOUCH).min(below),
        _ => below,
    };
    let from = match reach_up {
        Some(start) if open_above => (start - CAPTION_TOUCH).max(above),
        _ => above,
    };
    Placed {
        above: region(from.max(top - CAPTION_MAX_HEIGHT), bottom),
        below: region(top, to.min(bottom + CAPTION_MAX_HEIGHT)),
        object_below,
        sure,
    }
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Words that head a list of references.
const BIBLIOGRAPHY_HEADINGS: [&str; 5] = [
    "references",
    "bibliography",
    "tai lieu tham khao",
    "tai lieu tham khao.",
    "literature",
];
/// Entries of a list begin at the same distance from the edge, within this
/// share of the page's width.
const ENTRY_LEFT_TOLERANCE: f32 = 0.015;
const ENTRY_TEXT_CHARS: usize = 160;

/// How an entry of a list of references is numbered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Numbering {
    /// "[12] Author ..."
    Bracket,
    /// "12. Author ..." (also a line of just "12.", the text being elsewhere).
    Dotted,
}

/// The label at the start of `text`: its number, how it is written and how
/// many characters it took.
fn entry_label(text: &str) -> Option<(String, Numbering, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let start = skip_spaces(&chars, 0);
    let bracket = chars.get(start) == Some(&'[');
    let from = start + usize::from(bracket);
    // "[Ri2]", "[Ray 1]": a list named by letters and not by numbers.
    if bracket {
        if let Some((name, end)) = named_label(&chars, from) {
            return Some((name, Numbering::Bracket, end + 1));
        }
    }
    let digits: String = chars[from..]
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let end = from + digits.len();
    if digits.is_empty() || digits.len() > 4 {
        return None;
    }
    if bracket {
        return (chars.get(end) == Some(&']')).then(|| (digits, Numbering::Bracket, end + 1));
    }
    // "12." followed by a space or nothing: not "1.5" nor "2.3.1".
    (chars.get(end) == Some(&'.')
        && chars
            .get(end + 1)
            .is_none_or(|character| character.is_whitespace()))
    .then(|| (digits, Numbering::Dotted, end + 1))
}

/// Words that open a locator, not a name: "[Dia, Prop. 6.1]", "[Section 5]".
const LOCATOR_WORDS: [&str; 22] = [
    "theorem",
    "thm",
    "lemma",
    "lem",
    "proposition",
    "prop",
    "corollary",
    "cor",
    "section",
    "sect",
    "sec",
    "chapter",
    "chap",
    "remark",
    "definition",
    "example",
    "equation",
    "eq",
    "figure",
    "fig",
    "table",
    "page",
];

/// A name that labels a work, at `from`: a capital letter, then letters and
/// digits, perhaps a space and digits ("Ray 1"); spaces are dropped. Where
/// the bracket closes is returned with it.
fn named_label(chars: &[char], from: usize) -> Option<(String, usize)> {
    let end = (from..chars.len().min(from + 14)).find(|index| chars[*index] == ']')?;
    let name = label_name(&chars[from..end])?;
    Some((name, end))
}

/// "Ri2", "Ray 1", "BCDT": one name, not a word of a sentence or a locator.
fn label_name(chars: &[char]) -> Option<String> {
    let text: String = chars.iter().collect();
    let text = text.trim();
    let first = text.chars().next()?;
    let letters = text.chars().take_while(|c| c.is_ascii_alphabetic()).count();
    let tail = &text[letters..];
    let tail = tail.strip_prefix(' ').unwrap_or(tail);
    let valid = first.is_ascii_uppercase()
        && (1..=8).contains(&letters)
        && tail.len() <= 3
        && tail.chars().all(|c| c.is_ascii_digit())
        && !LOCATOR_WORDS.contains(&text[..letters].to_ascii_lowercase().as_str());
    valid.then(|| text.chars().filter(|c| !c.is_whitespace()).collect())
}

/// Whether `text` has a year in it: four digits from 1500 to 2100 standing alone.
fn has_year(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.windows(4).enumerate().any(|(at, window)| {
        window.iter().all(char::is_ascii_digit)
            && (at == 0 || !chars[at - 1].is_ascii_digit())
            && chars.get(at + 4).is_none_or(|next| !next.is_ascii_digit())
            && window
                .iter()
                .collect::<String>()
                .parse::<u32>()
                .is_ok_and(|year| (1500..=2100).contains(&year))
    })
}

fn is_bibliography_heading(text: &str) -> bool {
    let (folded, _) = fold_with_origin(text);
    let folded = folded
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c.is_whitespace())
        .trim_end();
    BIBLIOGRAPHY_HEADINGS.contains(&folded)
}

/// The entries of a list of references on a page: lines that begin "[12]"
/// together with the lines that go on from them. A page is taken for a list
/// when two such lines share their left edge, or one does under a heading
/// ("References"); a line that happens to start with a bracketed number
/// in running text is not an entry.
fn bibliography_entries(page: &ExtractedPage, lines: &[&TextLine]) -> Vec<BibEntry> {
    let width = page.page_width.max(1.0);
    let tolerance = ENTRY_LEFT_TOLERANCE * width;
    let in_body = |line: &TextLine| {
        let [_, top, _, bottom] = normalise(line.bounds, page);
        top >= RUNNING_EDGE && bottom <= 1.0 - RUNNING_EDGE
    };
    // Line, number, how numbered, and whether the label is a line of its own.
    let starts: Vec<(usize, String, Numbering, bool)> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| in_body(line))
        .filter_map(|(at, line)| {
            let text = line.text();
            // A line of dots and a page number is an entry of the contents.
            if has_leader_dots(&text) {
                return None;
            }
            let (number, numbering, used) = entry_label(&text)?;
            // Text follows a label: a name, not "[1], also" or "[2] = 3".
            let first_after = text.chars().skip(used).find(|c| !c.is_whitespace());
            if first_after.is_some_and(|c| !c.is_alphabetic()) {
                return None;
            }
            let rest = text
                .chars()
                .skip(used)
                .filter(|c| !c.is_whitespace())
                .count();
            let fits = match numbering {
                Numbering::Bracket | Numbering::Dotted => rest >= 4 || rest == 0,
            };
            fits.then_some((at, number, numbering, rest == 0))
        })
        .collect();
    if starts.is_empty() {
        return Vec::new();
    }
    let heading = lines
        .iter()
        .any(|line| is_bibliography_heading(&line.text()));
    let kept: Vec<&(usize, String, Numbering, bool)> = starts
        .iter()
        .filter(|(at, _, numbering, _)| {
            let shares_edge = starts.iter().any(|(other, ..)| {
                other != at && (lines[*other].bounds[0] - lines[*at].bounds[0]).abs() < tolerance
            });
            // "[1]" under a heading needs no neighbour; "1." always does.
            shares_edge || (heading && *numbering == Numbering::Bracket)
        })
        .collect();
    let is_start = |line: &TextLine| {
        kept.iter()
            .any(|(other, ..)| std::ptr::eq(lines[*other], line))
    };
    let mut entries: Vec<BibEntry> = Vec::new();
    let mut dated = 0;
    for (at, number, _, alone) in &kept {
        let label = lines[*at];
        // Where the text starts: the label's line, or the line beside a label
        // that stands alone.
        let first_index = if *alone {
            let height = (label.bounds[3] - label.bounds[1]).max(1.0);
            let beside = lines
                .iter()
                .enumerate()
                .filter(|(_, other)| {
                    !is_start(other)
                        && in_body(other)
                        && other.bounds[0] >= label.bounds[2] - 1.0
                        && (other.bounds[1] - label.bounds[1]).abs() < 0.6 * height
                })
                .min_by(|a, b| a.1.bounds[0].total_cmp(&b.1.bounds[0]));
            match beside {
                Some((index, _)) => index,
                None => continue,
            }
        } else {
            *at
        };
        let first = lines[first_index];
        let mut bounds = [
            first.bounds[0].min(label.bounds[0]),
            first.bounds[1].min(label.bounds[1]),
            first.bounds[2].max(label.bounds[2]),
            first.bounds[3].max(label.bounds[3]),
        ];
        let mut text = first
            .text()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut previous = first;
        // The next entry starts at its label: when the labels stand in a column
        // of their own, the lines below this entry's text may be that entry's.
        let next_label = kept
            .iter()
            .map(|(other, ..)| lines[*other].bounds[1])
            .filter(|top| *top > label.bounds[1] + 0.5 * (label.bounds[3] - label.bounds[1]))
            .fold(f32::MAX, f32::min);
        for next in lines[first_index + 1..].iter().copied() {
            let height = (previous.bounds[3] - previous.bounds[1]).max(1.0);
            if next.bounds[1] >= next_label - 0.5 * height {
                break;
            }
            let gap = next.bounds[1] - previous.bounds[3];
            // The text goes on at the same edge, or further in.
            let off_edge = if *alone {
                (next.bounds[0] - first.bounds[0]).abs() > tolerance
            } else {
                next.bounds[0] < first.bounds[0] - tolerance
            };
            if is_start(next)
                || !in_body(next)
                || off_edge
                || gap > 2.0 * height
                || next.bounds[1] < previous.bounds[1] - 0.5 * height
            {
                break;
            }
            bounds = [
                bounds[0].min(next.bounds[0]),
                bounds[1].min(next.bounds[1]),
                bounds[2].max(next.bounds[2]),
                bounds[3].max(next.bounds[3]),
            ];
            text.push(' ');
            text.push_str(&next.text().split_whitespace().collect::<Vec<_>>().join(" "));
            previous = next;
        }
        dated += usize::from(has_year(&text));
        entries.push(BibEntry {
            number: number.clone(),
            page: page.page_index,
            bounds: normalise(bounds, page),
            text: text.chars().take(ENTRY_TEXT_CHARS).collect(),
        });
    }
    // A numbered list is a list of references when it is under a heading or
    // its entries have years in them; exercises and steps of a proof do not.
    if !heading && dated * 2 < entries.len() {
        entries.clear();
    }
    entries
}

/// Words after which "[1, 2]" is an interval ("on the interval [1, 2]").
const INTERVAL_WORDS: [&str; 5] = ["over", "interval", "intervals", "into", "onto"];

/// The last word ending before `at`, lower case, and where it starts.
fn word_before(chars: &[char], at: usize) -> Option<(String, usize)> {
    let end = chars[..at]
        .iter()
        .rposition(|c| !c.is_whitespace())
        .map(|index| index + 1)?;
    let start = chars[..end]
        .iter()
        .rposition(|c| !c.is_alphabetic())
        .map_or(0, |index| index + 1);
    (start < end).then(|| {
        (
            chars[start..end].iter().collect::<String>().to_lowercase(),
            start,
        )
    })
}

/// Whether what stands before `at` says that a bracket there is an interval or
/// an expression: a sign, one of the words above, or a variable and "in" ("t in").
fn reads_as_interval(chars: &[char], at: usize) -> bool {
    let Some(last) = chars[..at].iter().rev().find(|c| !c.is_whitespace()) else {
        return false;
    };
    if !last.is_alphabetic() {
        return !matches!(last, ',' | ';' | '.' | ')' | ':');
    }
    match word_before(chars, at) {
        Some((word, start)) if word == "in" => {
            word_before(chars, start).is_some_and(|(variable, _)| variable.chars().count() == 1)
        }
        Some((word, _)) => INTERVAL_WORDS.contains(&word.as_str()),
        None => false,
    }
}

/// Signs after which a bracket is part of a formula, not a citation: "A =
/// [1]", "x ∈ [3]", "a ⊗ [2]".
const OPERATORS: &str = "=≠≈≡≜∆≤≥<>∈∉⊂⊆⊃⊇∪∩∧∨+−×·⊗⊕∗*/^~→←↔↦|";

/// Whether the bracket at `begin..=close` is an element of a formula (an
/// element of an algebra written "[1]"): a sign stands before it, or a
/// superscript, subscript or power follows it.
fn reads_as_element(chars: &[char], begin: usize, close: usize) -> bool {
    let sign_before = chars[..begin]
        .iter()
        .rev()
        .find(|c| !c.is_whitespace())
        .is_some_and(|c| OPERATORS.contains(*c));
    let math_after = chars
        .get(close + 1)
        .is_some_and(|c| c.is_alphanumeric() || matches!(c, '^' | '_' | '⊗' | '∗'));
    sign_before || math_after
}

/// The names of a bracket's content: "Ri2", "Ray 1, Thm 3.1", "Wi1, Wi2". The
/// first part must be a name; the parts after it are names or locators, and
/// only the names are taken. Each is a name, where it starts and where it ends.
#[allow(clippy::type_complexity)]
fn citation_names(
    chars: &[char],
    from: usize,
    to: usize,
) -> Option<(Vec<(String, usize, usize)>, bool)> {
    let mut names = Vec::new();
    let mut start = from;
    for (position, part) in chars[from..to]
        .split(|c| matches!(c, ',' | ';'))
        .enumerate()
    {
        let end = start + part.len();
        match label_name(part) {
            Some(name) => names.push((name, start, end)),
            // A first part that is no name makes the bracket no citation.
            None if position == 0 => return None,
            None => {}
        }
        start = end + 1;
    }
    (!names.is_empty()).then_some((names, false))
}

/// The numbers of a bracket's content: "12", "3, 5, 7", "4-6", and whether it
/// is a list of exactly two numbers ("[1, 2]": an interval as often as two
/// citations). Each is a number, where it starts and where it ends in `chars`.
#[allow(clippy::type_complexity)]
fn citation_numbers(
    chars: &[char],
    from: usize,
    to: usize,
) -> Option<(Vec<(String, usize, usize)>, bool)> {
    let mut numbers = Vec::new();
    let mut items = 0;
    let mut ranges = 0;
    let mut at = from;
    while at < to {
        at = skip_spaces(chars, at).min(to);
        let digits_end = (at..to)
            .find(|index| !chars[*index].is_ascii_digit())
            .unwrap_or(to);
        let digits: String = chars[at..digits_end].iter().collect();
        if digits.is_empty() || digits.len() > 4 || digits.starts_with('0') {
            return None;
        }
        numbers.push((digits, at, digits_end));
        items += 1;
        at = skip_spaces(chars, digits_end).min(to);
        match chars.get(at) {
            _ if at >= to => break,
            Some(',' | ';') => at += 1,
            Some('-' | '–' | '—') => {
                ranges += 1;
                at = skip_spaces(chars, at + 1);
                let end = (at..to)
                    .find(|index| !chars[*index].is_ascii_digit())
                    .unwrap_or(to);
                let digits: String = chars[at..end].iter().collect();
                if digits.is_empty() || digits.len() > 4 || digits.starts_with('0') {
                    return None;
                }
                numbers.push((digits, at, end));
                at = skip_spaces(chars, end).min(to);
                if at < to {
                    match chars.get(at) {
                        Some(',' | ';') => at += 1,
                        _ => return None,
                    }
                }
            }
            _ => return None,
        }
    }
    Some((numbers, items == 2 && ranges == 0))
}

/// "[12]", "[3, 5, 7]" and "[4-6]" in running text: each number is a mention
/// of the entry of that number. A bracket right after a letter ("x[1]") or the
/// label of an entry is not one.
fn citations(
    page: &ExtractedPage,
    line: &TextLine,
    text: &str,
    entries: &[BibEntry],
    out: &mut Vec<Reference>,
) {
    let chars: Vec<char> = text.chars().collect();
    let first_visible = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
    let line_top = normalise(line.bounds, page)[1];
    let mut at = 0;
    while at < chars.len() {
        if chars[at] != '[' || (at > 0 && chars[at - 1].is_alphanumeric()) {
            at += 1;
            continue;
        }
        let Some(close) = (at + 1..chars.len().min(at + 32)).find(|index| chars[*index] == ']')
        else {
            at += 1;
            continue;
        };
        let begin = at;
        at = close + 1;
        let Some((numbers, pair)) = citation_numbers(&chars, begin + 1, close)
            .or_else(|| citation_names(&chars, begin + 1, close))
        else {
            continue;
        };
        if (pair && reads_as_interval(&chars, begin)) || reads_as_element(&chars, begin, close) {
            continue;
        }
        let single = numbers.len() == 1;
        let is_label = begin == first_visible
            && entries.iter().any(|entry| {
                (entry.bounds[1] - line_top).abs() < 0.004
                    && Some(&entry.number) == numbers.first().map(|n| &n.0)
            });
        if is_label {
            continue;
        }
        for (number, from, to) in numbers {
            let (from, to) = if single {
                (begin, close + 1)
            } else {
                (from, to)
            };
            out.push(Reference {
                target: Target::Citation,
                number,
                page: page.page_index,
                bounds: normalise(chars_box(line, from, to), page),
                text: chars[begin..=close].iter().collect(),
                context: context_of(&chars, begin, close + 1),
                relative: None,
            });
        }
    }
}

pub(super) fn has_leader_dots(text: &str) -> bool {
    text.contains(". .") || text.contains("...") || text.contains('…')
}

pub(super) fn normalise(bounds: [f32; 4], page: &ExtractedPage) -> [f32; 4] {
    let (width, height) = (page.page_width.max(1.0), page.page_height.max(1.0));
    [
        (bounds[0] / width).clamp(0.0, 1.0),
        (bounds[1] / height).clamp(0.0, 1.0),
        (bounds[2] / width).clamp(0.0, 1.0),
        (bounds[3] / height).clamp(0.0, 1.0),
    ]
}

/// The box of characters `from..to` of a line, from the boxes of its spans
/// (a character takes its share of the span it is in).
fn chars_box(line: &TextLine, from: usize, to: usize) -> [f32; 4] {
    let mut result = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut offset = 0;
    for span in &line.spans {
        let length = span.text.chars().count();
        let (start, end) = (from.max(offset), to.min(offset + length));
        if start < end && length > 0 {
            let width = span.bounds[2] - span.bounds[0];
            let (x0, x1) = if span.edges.len() == length {
                (
                    span.edges[start - offset][0],
                    span.edges[end - offset - 1][1],
                )
            } else {
                (
                    span.bounds[0] + width * (start - offset) as f32 / length as f32,
                    span.bounds[0] + width * (end - offset) as f32 / length as f32,
                )
            };
            result = [
                result[0].min(x0),
                result[1].min(span.bounds[1]),
                result[2].max(x1),
                result[3].max(span.bounds[3]),
            ];
        }
        offset += length;
    }
    if result[0] > result[2] {
        line.bounds
    } else {
        result
    }
}

/// A number as written in references: digits with dots, maybe one letter.
fn reference_number(chars: &[char]) -> Option<(String, usize)> {
    let (number, length) = parse_number(chars)?;
    let trailing = number
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    let valid = trailing <= 1 && number.chars().next().is_some_and(|c| c.is_ascii_digit());
    valid.then_some((number, length))
}

/// "IV", or "IV-B" (the subsection B of section IV), at the start of `chars`:
/// a Roman number of up to four letters, not the start of a longer word.
fn roman_section(chars: &[char]) -> Option<(String, usize)> {
    let roman = chars
        .iter()
        .take_while(|c| matches!(c, 'I' | 'V' | 'X' | 'L'))
        .count();
    if roman == 0 || roman > 4 {
        return None;
    }
    let mut end = roman;
    // "IV-B": a hyphen or dash and one capital letter.
    if matches!(chars.get(end), Some('-' | '–' | '‐'))
        && chars.get(end + 1).is_some_and(char::is_ascii_uppercase)
        && !chars.get(end + 2).is_some_and(|c| c.is_alphanumeric())
    {
        end += 2;
    }
    if chars.get(end).is_some_and(|c| c.is_alphanumeric()) {
        return None;
    }
    let number: String = chars[..end]
        .iter()
        .map(|c| if matches!(c, '–' | '‐') { '-' } else { *c })
        .collect();
    Some((number, end))
}

fn skip_spaces(chars: &[char], mut at: usize) -> usize {
    while chars.get(at).is_some_and(|c| c.is_whitespace()) {
        at += 1;
    }
    at
}

/// What a keyword at `folded[at..]` introduces.
fn keyword_target(head: &str) -> Option<(Target, usize)> {
    if !could_start_keyword(head) {
        return None;
    }
    if let Some((kind, length)) = keyword_at_start(head) {
        return (kind != Kind::Proof).then_some((Target::Statement(kind), length));
    }
    if let Some((kind, length)) = plural_keyword_at_start(head) {
        return Some((Target::Statement(kind), length));
    }
    let starts = |words: &[&str]| {
        words.iter().find_map(|word| {
            let rest = head.strip_prefix(word)?;
            let ends_word = !word.chars().last().is_some_and(char::is_alphanumeric)
                || rest
                    .chars()
                    .next()
                    .is_none_or(|next| !next.is_alphanumeric());
            ends_word.then(|| word.chars().count())
        })
    };
    if let Some(length) = starts(&CHAPTER_WORDS) {
        return Some((Target::Chapter, length));
    }
    if let Some(length) = starts(&SECTION_WORDS) {
        return Some((Target::Section, length));
    }
    if let Some(length) = starts(&FIGURE_WORDS) {
        return Some((Target::Figure, length));
    }
    if let Some(length) = starts(&TABLE_WORDS) {
        return Some((Target::Table, length));
    }
    starts(&EQUATION_WORDS).map(|length| (Target::Equation, length))
}

/// Whether `head` begins with the first two letters of some keyword: a quick
/// no for the words of a line that name nothing, which are nearly all of them.
fn could_start_keyword(head: &str) -> bool {
    static PAIRS: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    let pairs = PAIRS.get_or_init(|| {
        let mut pairs = vec![false; 128 * 128];
        let words = keyword_words()
            .chain(CHAPTER_WORDS)
            .chain(SECTION_WORDS)
            .chain(FIGURE_WORDS)
            .chain(TABLE_WORDS)
            .chain(EQUATION_WORDS);
        for word in words {
            if let [first, second, ..] = word.as_bytes() {
                if first.is_ascii() && second.is_ascii() {
                    pairs[usize::from(*first) * 128 + usize::from(*second)] = true;
                }
            }
        }
        pairs
    });
    match head.as_bytes() {
        [first, second, ..] if first.is_ascii() && second.is_ascii() => {
            pairs[usize::from(*first) * 128 + usize::from(*second)]
        }
        _ => true,
    }
}

/// Whether the text before a mention ends in the start of a citation:
/// "[4, " or "([4], ".
fn follows_a_citation(before: &[char]) -> bool {
    let before: String = before.iter().collect();
    let Some(before) = before.trim_end().strip_suffix(',') else {
        return false;
    };
    let Some(open) = before.rfind('[') else {
        return false;
    };
    let inside = &before[open + 1..];
    let inside = inside.strip_suffix(']').unwrap_or(inside);
    !inside.is_empty()
        && inside
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ',' | ' ' | '-' | '–'))
        && inside.split(',').next().is_some_and(|first| {
            let first: Vec<char> = first.chars().collect();
            first
                .iter()
                .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '–'))
                || label_name(&first).is_some()
        })
}

fn mentions(
    page: &ExtractedPage,
    line: &TextLine,
    text: &str,
    items: &[MathItem],
    placement: Placement,
    out: &mut Vec<Reference>,
    captions: &mut Vec<Caption>,
) {
    let chars: Vec<char> = text.chars().collect();
    let (folded_text, origin) = fold_with_origin(text);
    let folded: Vec<char> = folded_text.chars().collect();
    // Plain text is cut by bytes; the head of a word is not copied then.
    let ascii = folded_text.is_ascii();
    let line_box = normalise(line.bounds, page);
    let first_visible = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
    let mut covered: Vec<(usize, usize)> = Vec::new();
    let mut index = 0;
    while index < folded.len() {
        let word_start = index == 0 || !folded[index - 1].is_alphanumeric();
        // "the previous lemma": an object named by where it stands.
        if word_start && matches!(folded[index], 'p' | 'a' | 'n' | 'f') {
            let head: String = folded[index..].iter().take(RELATIVE_HEAD).collect();
            if let Some((relative, kind, length)) = relative_head(&head) {
                let begin = origin[index];
                let end = origin.get(index + length).copied().unwrap_or(chars.len());
                if preceded_by_the(&chars[..begin]) {
                    out.push(relative_mention(
                        page,
                        line,
                        &chars,
                        (begin, end),
                        Target::Statement(kind),
                        relative,
                    ));
                    covered.push((begin, end));
                    index += length;
                    continue;
                }
            }
        }
        let Some((target, length)) = word_start
            .then(|| {
                if ascii {
                    keyword_target(&folded_text[index..(index + 16).min(folded_text.len())])
                } else {
                    keyword_target(&folded[index..].iter().take(16).collect::<String>())
                }
            })
            .flatten()
        else {
            index += 1;
            continue;
        };
        let begin = origin[index];
        // "[4, Theorem 2.3]" is a theorem of the work cited, not of this text.
        if follows_a_citation(&chars[..begin]) {
            index += length.max(1);
            continue;
        }
        // The number follows, perhaps in brackets: "Theorem 2.3", "Equation (5)".
        let after = origin.get(index + length).copied().unwrap_or(chars.len());
        let mut at = skip_spaces(&chars, after);
        let bracketed = chars.get(at) == Some(&'(');
        if bracketed {
            at += 1;
        }
        let rest = &chars[at.min(chars.len())..];
        let numbered = reference_number(rest).or_else(|| {
            // "Sect. IV", "Section IV-B", "TABLE II": Roman numbers.
            (matches!(target, Target::Section | Target::Table) && !bracketed)
                .then(|| roman_section(rest))
                .flatten()
        });
        let Some((number, used)) = numbered else {
            // "the lemma above": the object is the nearest before.
            if let (Target::Statement(_), false) = (target, bracketed) {
                let word: String = chars[at.min(chars.len())..]
                    .iter()
                    .take_while(|c| c.is_alphabetic())
                    .collect::<String>()
                    .to_lowercase();
                let way = match word.as_str() {
                    "above" => Some(Relative::Previous),
                    "below" => Some(Relative::Next),
                    _ => None,
                };
                if let (Some(way), true) = (way, preceded_by_the(&chars[..begin])) {
                    let end = at + word.chars().count();
                    out.push(relative_mention(
                        page,
                        line,
                        &chars,
                        (begin, end),
                        target,
                        way,
                    ));
                    covered.push((begin, end));
                    index += length.max(1);
                    continue;
                }
            }
            index += length.max(1);
            continue;
        };
        let mut end = at + used;
        if bracketed {
            if chars.get(end) != Some(&')') {
                index += length.max(1);
                continue;
            }
            end += 1;
        } else if target == Target::Equation {
            // An equation is cited by its bracketed number.
            index += length.max(1);
            continue;
        }
        // "Theorem 2.1" at the start of a line that begins that very statement
        // is its label, not a reference to it.
        let is_label = begin == first_visible
            && items.iter().any(|item| {
                (item.bounds[1] - line_box[1]).abs() < 0.004
                    && item.number.as_deref() == Some(number.as_str())
                    && matches!((target, item.kind),
                        (Target::Statement(wanted), kind) if wanted == kind)
            });
        // A line that begins "Chapter 3" or "Section 2.1" is a heading or an
        // entry of the contents far more often than a sentence.
        let heading_like =
            begin == first_visible && matches!(target, Target::Chapter | Target::Section);
        // "Figure 3. Plot of ..." at the start of a line is a caption: the
        // figure or table itself, which "Figure 3 shows" is not.
        let looks_like = matches!(target, Target::Figure | Target::Table)
            && begin == first_visible
            && !placement.open_sentence;
        let strong = looks_like && caption_follows(&chars, end);
        // "Table 10.1 g(p) is the smallest ...": a caption with no mark after
        // the number, at the head of a block of a line or two, whose first word
        // is not a verb of a sentence about the table.
        let weak =
            looks_like && !strong && placement.short_block && !starts_a_sentence(&chars, end);
        let caption = strong || weak;
        if caption {
            captions.push(Caption {
                target,
                number: number.clone(),
                page: page.page_index,
                bounds: line_box,
                text: chars[begin..]
                    .iter()
                    .collect::<String>()
                    .chars()
                    .take(TEXT_CHARS)
                    .collect(),
                above: line_box,
                below: line_box,
                object_below: false,
                sure: false,
                weak,
            });
        }
        let mut numbers = vec![(number, begin, end)];
        // "Lemma 1.4 and 1.5", "Theorems 2.1, 2.2": more numbers of the same kind.
        let mut tail = end;
        while let Some((next_number, next_end)) = another_number(&chars, tail, bracketed) {
            numbers.push((next_number, tail, next_end));
            tail = next_end;
        }
        covered.push((begin, tail));
        // "Theorem 2.1.4 of [Wi1]" is a theorem of the work cited.
        let external = names_a_work_after(&chars, tail);
        if !is_label && !heading_like && !caption && !external {
            for (number, from, to) in numbers {
                let shown = if from == begin {
                    begin
                } else {
                    skip_spaces(&chars, from)
                };
                let bounds = normalise(chars_box(line, shown, to), page);
                out.push(Reference {
                    target,
                    number,
                    page: page.page_index,
                    bounds,
                    text: chars[begin.min(shown)..to]
                        .iter()
                        .collect::<String>()
                        .chars()
                        .take(TEXT_CHARS)
                        .collect(),
                    context: context_of(&chars, begin, to),
                    relative: None,
                });
            }
        }
        index += length.max(1);
    }
    bare_equations(page, line, &chars, &covered, out);
}

/// The words that put an object before or after the mention, and the statement
/// words after them, as far as `relative_head` needs to look.
const RELATIVE_HEAD: usize = 30;

/// "previous lemma", "next theorem": the way, the kind and how many folded
/// characters it takes.
fn relative_head(head: &str) -> Option<(Relative, Kind, usize)> {
    const WORDS: [(&str, Relative); 5] = [
        ("previous", Relative::Previous),
        ("preceding", Relative::Previous),
        ("above", Relative::Previous),
        ("following", Relative::Next),
        ("next", Relative::Next),
    ];
    WORDS.iter().find_map(|(word, way)| {
        let rest = head.strip_prefix(word)?.strip_prefix(' ')?;
        let (kind, length) = keyword_at_start(rest)?;
        (kind != Kind::Proof).then_some((*way, kind, word.len() + 1 + length))
    })
}

/// Whether the text before ends in the word "the".
fn preceded_by_the(before: &[char]) -> bool {
    let mut at = before.len();
    while at > 0 && before[at - 1].is_whitespace() {
        at -= 1;
    }
    at >= 3
        && before[at - 3..at]
            .iter()
            .collect::<String>()
            .eq_ignore_ascii_case("the")
        && (at == 3 || !before[at - 4].is_alphanumeric())
        // Some space stands between "the" and what follows.
        && at < before.len()
}

fn relative_mention(
    page: &ExtractedPage,
    line: &TextLine,
    chars: &[char],
    (begin, end): (usize, usize),
    target: Target,
    way: Relative,
) -> Reference {
    Reference {
        target,
        number: String::new(),
        page: page.page_index,
        bounds: normalise(chars_box(line, begin, end), page),
        text: chars[begin..end].iter().collect(),
        context: context_of(chars, begin, end),
        relative: Some(way),
    }
}

/// Whether the words after a mention are "of [12]", "in [Ri2]": the thing is in
/// another work.
fn names_a_work_after(chars: &[char], at: usize) -> bool {
    let at = skip_spaces(chars, at);
    let word: String = chars[at.min(chars.len())..]
        .iter()
        .take_while(|c| c.is_alphabetic())
        .collect();
    matches!(word.as_str(), "of" | "in" | "from")
        && chars.get(skip_spaces(chars, at + word.len())) == Some(&'[')
}

/// What a line is told besides its text: where it stands.
#[derive(Clone, Copy)]
struct Placement {
    /// The line before goes on to this one.
    open_sentence: bool,
    /// The line starts a block of a few lines.
    short_block: bool,
}

/// A block of at most this many lines may be a caption.
const SHORT_BLOCK: usize = 2;
/// A line with this many dots has a leader, as a contents line does.
const LEADER_DOTS: usize = 8;

/// Whether the word after the number of "Table 3" is the verb of a sentence
/// about it ("Table 3 shows", "Figure 2 and ...") and not the words of a title.
fn starts_a_sentence(chars: &[char], end: usize) -> bool {
    let at = skip_spaces(chars, end);
    let word: String = chars[at.min(chars.len())..]
        .iter()
        .take_while(|c| c.is_alphabetic())
        .collect();
    // Anything that is not a plain lower-case word ("g(p)", "(a)") is no verb.
    word.is_empty()
        || !word.chars().all(char::is_lowercase)
        || SENTENCE_WORDS.contains(&word.as_str())
}

const SENTENCE_WORDS: [&str; 34] = [
    "shows",
    "show",
    "lists",
    "list",
    "gives",
    "give",
    "presents",
    "present",
    "summarizes",
    "summarises",
    "displays",
    "contains",
    "compares",
    "illustrates",
    "provides",
    "reports",
    "indicates",
    "is",
    "are",
    "was",
    "were",
    "has",
    "have",
    "and",
    "or",
    "to",
    "in",
    "for",
    "of",
    "can",
    "will",
    "we",
    "also",
    "the",
];

/// Whether what follows the number of "Figure 3" starts a caption: a stop, a
/// colon, a dash or a capital, not a verb ("Figure 3 shows").
fn caption_follows(chars: &[char], end: usize) -> bool {
    let at = skip_spaces(chars, end);
    match chars.get(at) {
        None => true,
        Some(c) => matches!(c, '.' | ':' | '|' | '—' | '–' | '-') || c.is_uppercase(),
    }
}

/// "(12.45)" and "(1)" in running text, with no word before: a number in
/// brackets that names a numbered equation, if the document has one (a number
/// that names nothing is not shown).
fn bare_equations(
    page: &ExtractedPage,
    line: &TextLine,
    chars: &[char],
    covered: &[(usize, usize)],
    out: &mut Vec<Reference>,
) {
    let first_visible = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
    for open in 0..chars.len() {
        if chars[open] != '(' || open == first_visible {
            continue;
        }
        // "f(1)", "x(2)": a call or an index, not a citation.
        if open > 0 && (chars[open - 1].is_alphanumeric() || chars[open - 1] == ')') {
            continue;
        }
        let Some((number, used)) = reference_number(&chars[open + 1..]) else {
            continue;
        };
        let close = open + 1 + used;
        // Three digits at most: "(2019)" is a year.
        if chars.get(close) != Some(&')')
            || (!number.contains('.') && number.chars().filter(char::is_ascii_digit).count() > 3)
            || chars
                .get(close + 1)
                .is_some_and(|next| next.is_alphanumeric())
            || covered.iter().any(|(from, to)| open >= *from && open < *to)
        {
            continue;
        }
        out.push(Reference {
            target: Target::Equation,
            number,
            page: page.page_index,
            bounds: normalise(chars_box(line, open, close + 1), page),
            text: chars[open..=close].iter().collect(),
            context: context_of(chars, open, close + 1),
            relative: None,
        });
    }
}

/// ", 2.2", " and 2.2", " & 2.2": a further number after one.
fn another_number(chars: &[char], at: usize, bracketed: bool) -> Option<(String, usize)> {
    let mut cursor = skip_spaces(chars, at);
    let separator = match chars.get(cursor)? {
        ',' | '&' => 1,
        'a' if chars[cursor..].starts_with(&['a', 'n', 'd']) => 3,
        _ => return None,
    };
    cursor = skip_spaces(chars, cursor + separator);
    // "Equations (1) and (2)": the numbers are in brackets as the first was.
    if bracketed {
        if chars.get(cursor) != Some(&'(') {
            return None;
        }
        let (number, used) = reference_number(&chars[cursor + 1..])?;
        let close = cursor + 1 + used;
        return (chars.get(close) == Some(&')')).then_some((number, close + 1));
    }
    let (number, used) = reference_number(&chars[cursor..])?;
    Some((number, cursor + used))
}

fn context_of(chars: &[char], from: usize, to: usize) -> String {
    let start = from.saturating_sub(CONTEXT_CHARS);
    let end = (to + CONTEXT_CHARS).min(chars.len());
    chars[start..end]
        .iter()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A display equation numbered at its right edge. The number is usually a
/// line of its own, set apart by the width of the page: "(2.7)" with the
/// equation to its left on the same baseline.
fn equation_label(
    page: &ExtractedPage,
    columns: &Columns,
    all_lines: &[&TextLine],
    line: &TextLine,
    text: &str,
    out: &mut Vec<EquationLabel>,
) {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.last() == Some(&')') && chars.first() != Some(&'(') {
        trailing_equation_label(page, columns, line, text, out);
        return;
    }
    if chars.first() == Some(&'(')
        && leading_equation_label(
            page,
            columns.around(page, line),
            all_lines,
            line,
            &chars,
            out,
        )
    {
        return;
    }
    if chars.first() != Some(&'(') || chars.last() != Some(&')') {
        return;
    }
    let inner = &chars[1..chars.len() - 1];
    let Some((number, used)) = reference_number(inner) else {
        return;
    };
    let column = columns.around(page, line);
    if used != inner.len() {
        return;
    }
    if Columns::within(column, normalise(line.bounds, page)[0]) < EQUATION_RIGHT_EDGE {
        left_equation_label(page, column, all_lines, line, number, out);
        return;
    }
    // The equation: the nearest line to its left on the same baseline, or,
    // when the equation is too wide to share it, the display just above.
    let height = (line.bounds[3] - line.bounds[1]).max(1.0);
    let middle = 0.5 * (line.bounds[1] + line.bounds[3]);
    let Some(equation) = all_lines
        .iter()
        .filter(|other| {
            other.bounds[2] <= line.bounds[0] + 1.0
                // The label is level with it (an equation with limits or
                // fractions is taller than its number) and in the same column.
                && other.bounds[1] - 0.2 * height <= middle
                && middle <= other.bounds[3] + 0.2 * height
                && normalise(other.bounds, page)[0] >= column[0] - 0.01
                && other.text().chars().any(|c| !c.is_whitespace())
        })
        .max_by(|a, b| a.bounds[2].total_cmp(&b.bounds[2]))
        .or_else(|| {
            all_lines.iter().find(|other| {
                let gap = line.bounds[1] - other.bounds[3];
                let text = other.text();
                (0.0..2.0 * height).contains(&gap)
                    && normalise(other.bounds, page)[0] >= column[0] - 0.01
                    && other.bounds[0] < line.bounds[0]
                    && text.contains('=')
                    && !reads_like_a_sentence(&text)
            })
        })
    else {
        return;
    };
    let bounds = [
        equation.bounds[0].min(line.bounds[0]),
        equation.bounds[1].min(line.bounds[1]),
        equation.bounds[2].max(line.bounds[2]),
        equation.bounds[3].max(line.bounds[3]),
    ];
    out.push(EquationLabel {
        number,
        page: page.page_index,
        bounds: normalise(bounds, page),
        text: equation.text().trim().chars().take(TEXT_CHARS).collect(),
        plain_left: false,
    });
}

/// Where the long lines of `column` end: the right edge of the text.
fn text_right(page: &ExtractedPage, column: [f32; 2], all_lines: &[&TextLine]) -> f32 {
    let width = (column[1] - column[0]).max(0.05);
    all_lines
        .iter()
        .map(|other| normalise(other.bounds, page))
        .filter(|[l, _, r, _]| {
            r - l > 0.3 * width && *l >= column[0] - 0.01 && *r <= column[1] + 0.01
        })
        .map(|b| b[2])
        .fold(0.0, f32::max)
}

/// Where the long lines of `column` start: the left edge of the text.
fn text_margin(page: &ExtractedPage, column: [f32; 2], all_lines: &[&TextLine]) -> f32 {
    let width = (column[1] - column[0]).max(0.05);
    let margin = all_lines
        .iter()
        .map(|other| normalise(other.bounds, page))
        .filter(|[l, _, r, _]| {
            r - l > 0.3 * width && *l >= column[0] - 0.01 && *r <= column[1] + 0.01
        })
        .map(|b| b[0])
        .fold(f32::MAX, f32::min)
        .min(column[1]);
    if margin == column[1] {
        column[0]
    } else {
        margin
    }
}

/// Whether `line` starts where the long lines of its column start.
fn at_left_margin(
    page: &ExtractedPage,
    column: [f32; 2],
    all_lines: &[&TextLine],
    line: &TextLine,
) -> bool {
    let left = normalise(line.bounds, page)[0];
    let width = (column[1] - column[0]).max(0.05);
    (left - text_margin(page, column, all_lines)) / width <= LEFT_LABEL_EDGE
}

/// "(1.11) H1(Qp, Vr) = ...": the number at the left margin and the equation
/// on the same line. Prose would have a word after a number like that
/// ("(2.1) holds for ..."), a display has only symbols and short names.
fn leading_equation_label(
    page: &ExtractedPage,
    column: [f32; 2],
    all_lines: &[&TextLine],
    line: &TextLine,
    chars: &[char],
    out: &mut Vec<EquationLabel>,
) -> bool {
    let Some(close) = chars.iter().position(|c| *c == ')') else {
        return false;
    };
    let Some((number, used)) = reference_number(&chars[1..close]) else {
        return false;
    };
    let rest: String = chars[close + 1..].iter().collect();
    let rest = rest.trim();
    // A plain "(36)" is a list item unless what follows is a formula.
    let formula = looks_like_formula(rest);
    if used != close - 1
        || !(number.contains('.') || formula)
        || rest.is_empty()
        || !chars.get(close + 1).is_some_and(|c| c.is_whitespace())
        || reads_like_a_sentence(rest)
        || prose_length(rest)
        || (has_long_word(rest) && !has_math_sign(rest))
        || !at_left_margin(page, column, all_lines, line)
    {
        return false;
    }
    let plain_left = !number.contains('.');
    out.push(EquationLabel {
        number,
        page: page.page_index,
        bounds: normalise(line.bounds, page),
        text: rest.chars().take(TEXT_CHARS).collect(),
        plain_left,
    });
    true
}

/// An equals sign or a symbol outside ASCII that is not a letter.
fn has_math_sign(text: &str) -> bool {
    text.chars()
        .any(|c| c == '=' || (!c.is_ascii() && !c.is_alphabetic()))
}

/// Two of the little words of a sentence ("and", "that", "we", "have"): a
/// formula has hardly any.
fn reads_like_a_sentence(text: &str) -> bool {
    const SENTENCE_WORDS: [&str; 14] = [
        "and", "the", "that", "we", "have", "has", "is", "are", "then", "which", "this", "with",
        "can", "be",
    ];
    text.split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| SENTENCE_WORDS.contains(&word.to_ascii_lowercase().as_str()))
        .take(2)
        .count()
        >= 2
}

/// Four words or more in small letters: a sentence, whatever signs it holds
/// ("gives x ∈ R under quite mild extra assumptions").
fn prose_length(text: &str) -> bool {
    text.split_whitespace()
        .map(|word| word.trim_end_matches(['.', ',', ';', ':']))
        .filter(|word| word.len() >= 4 && word.chars().all(|c| c.is_ascii_lowercase()))
        .count()
        >= 4
}

/// What a display looks like, as opposed to prose: a sign of mathematics and
/// at most one word the length of "arctan".
fn looks_like_formula(text: &str) -> bool {
    if reads_like_a_sentence(text) {
        return false;
    }
    let words = text
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| word.len() >= 4)
        .count();
    has_math_sign(text) && words <= 1
}

/// A run of four letters or more: a word of prose, not a name in a formula.
fn has_long_word(text: &str) -> bool {
    let mut run = 0;
    for c in text.chars() {
        run = if c.is_ascii_alphabetic() { run + 1 } else { 0 };
        if run >= 4 {
            return true;
        }
    }
    false
}

/// An equation numbered at the left margin: "(2.27)" on a line of its own at
/// the left edge of the column, level with an equation set well to its right.
/// A list item "(1) For ..." has its text close by, and is not one.
fn left_equation_label(
    page: &ExtractedPage,
    column: [f32; 2],
    all_lines: &[&TextLine],
    line: &TextLine,
    number: String,
    out: &mut Vec<EquationLabel>,
) {
    let [_, _, right, _] = normalise(line.bounds, page);
    let width = (column[1] - column[0]).max(0.05);
    if !at_left_margin(page, column, all_lines, line) {
        return;
    }
    let room = 0.012;
    let height = (line.bounds[3] - line.bounds[1]).max(1.0);
    let middle = 0.5 * (line.bounds[1] + line.bounds[3]);
    // A plain "(3)" with text beside it is a list item far more often than an
    // equation number; "(2.27)" is not. A plain number standing alone, with a
    // display near it, is a label.
    let plain = !number.contains('.');
    if plain {
        let beside: String = all_lines
            .iter()
            .filter(|other| {
                other.bounds[0] >= line.bounds[2] - 1.0
                    && other.bounds[1] - 0.2 * height <= middle
                    && middle <= other.bounds[3] + 0.2 * height
            })
            .map(|other| other.text())
            .collect::<Vec<_>>()
            .join(" ");
        if beside.trim().chars().any(|c| !c.is_whitespace()) && !looks_like_formula(&beside) {
            return;
        }
    }
    let Some(equation) = all_lines
        .iter()
        .filter(|other| {
            let [other_left, _, other_right, _] = normalise(other.bounds, page);
            other.bounds[1] - 0.2 * height <= middle
                && middle <= other.bounds[3] + 0.2 * height
                && other_left >= right + room * width
                && other_right <= column[1] + 0.01
                && other.text().chars().any(|c| !c.is_whitespace())
        })
        .min_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]))
        .or_else(|| {
            // A display of several lines has its number beside the middle of
            // it, not on a baseline of its own: take the nearest indented line.
            let centre = |other: &&&TextLine| 0.5 * (other.bounds[1] + other.bounds[3]);
            all_lines
                .iter()
                .filter(|other| {
                    let [other_left, _, other_right, _] = normalise(other.bounds, page);
                    (centre(other) - middle).abs() <= 3.0 * height
                        && other_left >= right + room * width
                        && (other_left - column[0]) / width >= DISPLAY_INDENT
                        && other_right <= column[1] + 0.01
                        && other.text().chars().any(|c| !c.is_whitespace())
                })
                .min_by(|a, b| {
                    (centre(a) - middle)
                        .abs()
                        .total_cmp(&(centre(b) - middle).abs())
                })
        })
    else {
        return;
    };
    let bounds = [
        line.bounds[0],
        equation.bounds[1].min(line.bounds[1]),
        equation.bounds[2].max(line.bounds[2]),
        equation.bounds[3].max(line.bounds[3]),
    ];
    let plain_left = !number.contains('.');
    out.push(EquationLabel {
        number,
        page: page.page_index,
        bounds: normalise(bounds, page),
        text: equation.text().trim().chars().take(TEXT_CHARS).collect(),
        plain_left,
    });
}

/// "k0(ε) ≤ + 1 , (1.9)": the equation and its number come as one line when
/// the number is set apart from the equation by a wide space and stands at the
/// right edge (a "(1.5)" that ends a line of prose has no such space).
fn trailing_equation_label(
    page: &ExtractedPage,
    columns: &Columns,
    line: &TextLine,
    text: &str,
    out: &mut Vec<EquationLabel>,
) {
    let chars: Vec<char> = text.chars().collect();
    let Some(open) = chars.iter().rposition(|c| *c == '(') else {
        return;
    };
    let inner = &chars[open + 1..chars.len() - 1];
    let Some((number, used)) = reference_number(inner) else {
        return;
    };
    let Some(before) = chars[..open].iter().rposition(|c| !c.is_whitespace()) else {
        return;
    };
    if used != inner.len() || open == 0 || !chars[open - 1].is_whitespace() {
        return;
    }
    let label = chars_box(line, open, chars.len());
    let previous = chars_box(line, before, before + 1);
    let height = (line.bounds[3] - line.bounds[1]).max(1.0);
    // A line of prose reaches the right edge from the left margin; a display
    // equation is set in from it, so a narrow gap is enough there.
    let column = columns.around(page, line);
    let set_in = Columns::within(column, normalise(line.bounds, page)[0]) >= DISPLAY_INDENT;
    let wanted = if set_in { 0.5 } else { 2.0 };
    let right = Columns::within(column, normalise(label, page)[2]);
    if right < 0.75 {
        return;
    }
    // Lines with limits and fractions are tall, so a gap is measured against
    // the number itself. Short of a wide gap, the number must be flush with
    // the edge and follow something that is not a word ("relations (6)").
    let digit = (label[3] - label[1]).max(1.0);
    let spaced = label[0] - previous[2] >= wanted * height || label[0] - previous[2] >= 1.5 * digit;
    // The last token: "relations" and "Eq." are words; "x,", "2)" and
    // "W(y|u)," are the end of an expression.
    let token: String = chars[..=before]
        .iter()
        .rev()
        .take_while(|c| !c.is_whitespace())
        .collect();
    let spelled = token.trim_start_matches('.');
    let word = spelled.chars().count() >= 2 && spelled.chars().all(char::is_alphabetic);
    if !spaced && (right < 0.97 || word) {
        return;
    }
    out.push(EquationLabel {
        number,
        page: page.page_index,
        bounds: normalise(line.bounds, page),
        text: chars[..=before]
            .iter()
            .collect::<String>()
            .trim()
            .chars()
            .take(TEXT_CHARS)
            .collect(),
        plain_left: false,
    });
}

/// Whether a section number names a chapter heading ("Chapter 3" and the
/// like) rather than a numbered section.
pub fn is_chapter_label(label: &str) -> bool {
    let (folded, _) = fold_with_origin(label);
    HEADING_WORDS.iter().any(|word| {
        folded
            .strip_prefix(word)
            .is_some_and(|rest| rest.starts_with(' '))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::structure::detect_page;
    use crate::math::{build_page, GlyphText, RawGlyph};

    fn line(text: &str, x: f32, y: f32, size: f32) -> Vec<RawGlyph> {
        let mut glyphs = Vec::new();
        let mut at = x;
        for character in text.chars() {
            let right = at + size * 0.5;
            if character != ' ' {
                glyphs.push(RawGlyph {
                    text: GlyphText::Char(character),
                    bounds: [at, y, right, y + size],
                    size,
                    font: None,
                });
            }
            at = right;
        }
        glyphs
    }

    fn page_of(lines: &[(&str, f32, f32)]) -> ExtractedPage {
        let mut glyphs = Vec::new();
        for (text, x, y) in lines {
            glyphs.extend(line(text, *x, *y, 10.0));
        }
        build_page(2, 600.0, 800.0, glyphs, Vec::new())
    }

    fn found(lines: &[(&str, f32, f32)]) -> PageReferences {
        let page = page_of(lines);
        let items = detect_page(&page);
        find_references(&page, &items)
    }

    #[test]
    fn a_keyword_and_a_number_is_a_mention() {
        let refs = found(&[(
            "By Theorem 2.3 and Lemma 1.4(a) the group is cyclic.",
            50.0,
            200.0,
        )]);
        let pairs: Vec<(Target, &str)> = refs
            .mentions
            .iter()
            .map(|m| (m.target, m.number.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                (Target::Statement(Kind::Theorem), "2.3"),
                (Target::Statement(Kind::Lemma), "1.4"),
            ]
        );
        assert_eq!(refs.mentions[0].text, "Theorem 2.3");
        assert!(refs.mentions[0].context.contains("By Theorem 2.3"));
        // The box covers the mention, on the page.
        let [x0, _, x1, _] = refs.mentions[0].bounds;
        assert!(x0 > 0.1 && x1 > x0 && x1 < 0.5, "{x0} {x1}");
    }

    #[test]
    fn entries_whose_labels_stand_in_a_column_do_not_swallow_the_next_ones() {
        let refs = found(&[
            ("References", 50.0, 100.0),
            ("1.", 50.0, 130.0),
            ("2.", 50.0, 150.0),
            ("3.", 50.0, 170.0),
            (
                "Author A. Title of one, J. Math. 2001, 5, 1-10.",
                90.0,
                130.0,
            ),
            (
                "Author B. Title of two, J. Math. 2002, 6, 1-10.",
                90.0,
                150.0,
            ),
            (
                "Author C. Title of three, J. Math. 2003, 7, 1-10.",
                90.0,
                170.0,
            ),
        ]);
        assert_eq!(refs.entries.len(), 3);
        // Each entry is one line high, not down to the end of the list.
        assert!(refs
            .entries
            .iter()
            .all(|e| e.bounds[3] - e.bounds[1] < 0.03));
    }

    #[test]
    fn a_bracketed_number_with_no_word_before_it_is_an_equation_mention() {
        let refs = found(&[(
            "we obtain (12.45) and by (1) and (2) in 2019 (2019) with f(3) done",
            50.0,
            200.0,
        )]);
        let numbers: Vec<&str> = refs
            .mentions
            .iter()
            .filter(|m| m.target == Target::Equation)
            .map(|m| m.number.as_str())
            .collect();
        // Not a year, not a call, and "Equation (5)" is counted once.
        assert_eq!(numbers, ["12.45", "1", "2"]);
        let once = found(&[("see Equation (5) here", 50.0, 200.0)]);
        assert_eq!(once.mentions.len(), 1);
    }

    #[test]
    fn lists_sections_and_equations_are_mentions_too() {
        let refs = found(&[(
            "See Lemmas 1.4 and 1.5, Section 3.2, Chapter 4 and Equation (2.7).",
            50.0,
            200.0,
        )]);
        let pairs: Vec<(Target, &str)> = refs
            .mentions
            .iter()
            .map(|m| (m.target, m.number.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                (Target::Statement(Kind::Lemma), "1.4"),
                (Target::Statement(Kind::Lemma), "1.5"),
                (Target::Section, "3.2"),
                (Target::Chapter, "4"),
                (Target::Equation, "2.7"),
            ]
        );
        let refs = found(&[("By Lemma 1.4, 1.5 and 1.6 we conclude.", 50.0, 200.0)]);
        let numbers: Vec<&str> = refs.mentions.iter().map(|m| m.number.as_str()).collect();
        assert_eq!(numbers, vec!["1.4", "1.5", "1.6"]);
    }

    #[test]
    fn plural_keywords_name_every_number_after_them() {
        let refs = found(&[(
            "Theorems 2.1, 2.2 and 2.3 hold, as do Propositions 4 & 5 and Equations (1) and (2).",
            50.0,
            200.0,
        )]);
        let pairs: Vec<(Target, &str)> = refs
            .mentions
            .iter()
            .map(|m| (m.target, m.number.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                (Target::Statement(Kind::Theorem), "2.1"),
                (Target::Statement(Kind::Theorem), "2.2"),
                (Target::Statement(Kind::Theorem), "2.3"),
                (Target::Statement(Kind::Proposition), "4"),
                (Target::Statement(Kind::Proposition), "5"),
                (Target::Equation, "1"),
                (Target::Equation, "2"),
            ]
        );
        // A plural with no number is only a word; "Exercises 3.1" heads a set.
        let none = found(&[("These theorems follow. Exercises 3.1", 50.0, 200.0)]);
        assert!(none.mentions.is_empty());
    }

    #[test]
    fn the_previous_lemma_and_the_lemma_above_are_mentions_by_position() {
        use super::Relative;
        let way = |text: &str| -> Vec<(Target, Option<Relative>, String)> {
            found(&[(text, 50.0, 200.0)])
                .mentions
                .iter()
                .map(|m| (m.target, m.relative, m.text.clone()))
                .collect()
        };
        let lemma = Target::Statement(Kind::Lemma);
        assert_eq!(
            way("This follows by the previous lemma and the next theorem."),
            vec![
                (lemma, Some(Relative::Previous), "previous lemma".to_owned()),
                (
                    Target::Statement(Kind::Theorem),
                    Some(Relative::Next),
                    "next theorem".to_owned()
                ),
            ]
        );
        assert_eq!(
            way("So, by the lemma above, x is zero."),
            vec![(lemma, Some(Relative::Previous), "lemma above".to_owned())]
        );
        // Without "the" it is not told from other uses of the words.
        assert!(way("Fermat's last theorem and previous lemma here.").is_empty());
        assert!(way("See above lemma for details.").is_empty());
    }

    #[test]
    fn vietnamese_mentions() {
        let refs = found(&[("Theo Định lý 2.1 và Bổ đề 1.2 ta có kết quả.", 50.0, 200.0)]);
        let pairs: Vec<(Target, &str)> = refs
            .mentions
            .iter()
            .map(|m| (m.target, m.number.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                (Target::Statement(Kind::Theorem), "2.1"),
                (Target::Statement(Kind::Lemma), "1.2"),
            ]
        );
    }

    #[test]
    fn the_label_of_a_statement_is_not_a_mention_of_it() {
        let refs = found(&[
            ("body text of the page here", 50.0, 100.0),
            (
                "Theorem 2.1. Every group of prime order is cyclic, by Lemma 1.4.",
                50.0,
                160.0,
            ),
        ]);
        let numbers: Vec<&str> = refs.mentions.iter().map(|m| m.number.as_str()).collect();
        assert_eq!(numbers, vec!["1.4"]);
    }

    #[test]
    fn toc_lines_headers_and_non_numbers_are_not_mentions() {
        let refs = found(&[
            ("Theorem 2.3 . . . . . . . . . . . . 45", 50.0, 200.0),
            ("Running head Lemma 1.2", 50.0, 10.0),
            ("the theorem of the 4th kind and Section A", 50.0, 300.0),
            ("Theorem 4th", 50.0, 400.0),
            // Headings and entries of the contents, not sentences.
            ("Chapter 3 Linear maps", 50.0, 450.0),
            ("Section 2.1 Groups", 50.0, 500.0),
        ]);
        assert!(refs.mentions.is_empty(), "{:?}", refs.mentions);
    }

    fn citation_numbers_of(text: &str) -> Vec<String> {
        found(&[(text, 50.0, 300.0)])
            .mentions
            .iter()
            .filter(|m| m.target == Target::Citation)
            .map(|m| m.number.clone())
            .collect()
    }

    #[test]
    fn bracketed_numbers_are_citations_but_intervals_and_indices_are_not() {
        assert_eq!(
            citation_numbers_of("as shown in [12] the claim holds"),
            ["12"]
        );
        assert_eq!(
            citation_numbers_of("see [3, 5, 7] for details"),
            ["3", "5", "7"]
        );
        assert_eq!(citation_numbers_of("see [4-6] and [9]"), ["4", "6", "9"]);
        // Two numbers: citations unless what stands before says "interval".
        assert_eq!(citation_numbers_of("see [3, 5] for details"), ["3", "5"]);
        assert_eq!(citation_numbers_of("as shown in [1,2] it is"), ["1", "2"]);
        assert_eq!(citation_numbers_of("based on [1, 2] we prove"), ["1", "2"]);
        assert!(citation_numbers_of("on the interval [1, 2] we have").is_empty());
        assert!(citation_numbers_of("for t in [1, 2] we have").is_empty());
        assert!(citation_numbers_of("so f(x) = [1, 2] there").is_empty());
        assert!(citation_numbers_of("for t in [0, 1] and [0]").is_empty());
        // Right after a letter: an index; with letters inside: not numbers.
        assert!(citation_numbers_of("the entry x[1] and [a, b] and [1a]").is_empty());
    }

    #[test]
    fn a_single_citation_is_boxed_with_its_brackets_and_a_list_one_number_at_a_time() {
        let page = page_of(&[("in [12] and [3, 5, 7] here", 50.0, 300.0)]);
        let refs = find_references(&page, &detect_page(&page));
        let [one, three, five, _] = &refs.mentions[..] else {
            panic!("{:?}", refs.mentions);
        };
        assert_eq!(one.text, "[12]");
        assert!(three.bounds[0] < five.bounds[0]);
        // "3" alone is narrower than "[12]".
        assert!(three.bounds[2] - three.bounds[0] < one.bounds[2] - one.bounds[0]);
    }

    #[test]
    fn a_list_of_references_gives_entries_with_their_continuation_lines() {
        let page = page_of(&[
            ("References", 50.0, 100.0),
            (
                "[1] A. Author, A long title of a paper, Journal 1 (2001)",
                50.0,
                150.0,
            ),
            ("12-34.", 62.0, 162.0),
            ("[2] B. Writer, Another book, Publisher, 1999.", 50.0, 190.0),
            ("In [1] it is shown that the claim holds.", 50.0, 400.0),
        ]);
        let refs = find_references(&page, &detect_page(&page));
        let numbers: Vec<&str> = refs.entries.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, ["1", "2"]);
        // The entry takes in the line that goes on, not the next entry.
        let first = &refs.entries[0];
        assert!(first.bounds[3] > 162.0 / 800.0 && first.bounds[3] < 190.0 / 800.0);
        assert!(first.text.contains("12-34"));
        // The labels are not citations, the "[1]" in running text is.
        let cited: Vec<&str> = refs.mentions.iter().map(|m| m.number.as_str()).collect();
        assert_eq!(cited, ["1"]);
    }

    #[test]
    fn numbered_entries_need_years_to_be_references_and_may_have_the_label_apart() {
        // "118. Author: Title. Journal (1966)": a list of references.
        let page = page_of(&[
            (
                "118. Wong, J.: Generalizations of the converse. Pacific J. 17 (1966)",
                60.0,
                100.0,
            ),
            ("1095-1104", 80.0, 112.0),
            (
                "119. Zabreiko, P.: K-metric spaces. Collect. Math. 1997",
                60.0,
                140.0,
            ),
        ]);
        let refs = find_references(&page, &detect_page(&page));
        let numbers: Vec<&str> = refs.entries.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, ["118", "119"]);
        assert!(refs.entries[0].text.contains("1095"));
        // Exercises are numbered the same way and have no years.
        let page = page_of(&[
            (
                "1. Prove that every group of prime order is cyclic.",
                60.0,
                100.0,
            ),
            (
                "2. Show that the sum of two even numbers is even.",
                60.0,
                140.0,
            ),
        ]);
        assert!(find_references(&page, &detect_page(&page))
            .entries
            .is_empty());
        // The numbers in a column of their own, the entries beside them.
        let page = page_of(&[
            ("5.", 60.0, 100.0),
            ("6.", 60.0, 150.0),
            (
                "Mlaiki, N. Fixed points in spaces. J. Math. 2017, 8, 40.",
                100.0,
                100.0,
            ),
            ("mapping in metric spaces. 2013, 19.", 100.0, 112.0),
            (
                "Abdeljawad, T. Common points. Appl. 2013, 260.",
                100.0,
                150.0,
            ),
            ("Licensee MDPI, Basel, 2018", 200.0, 190.0),
        ]);
        let refs = find_references(&page, &detect_page(&page));
        let numbers: Vec<&str> = refs.entries.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, ["5", "6"]);
        let first = &refs.entries[0];
        assert!(first.text.starts_with("Mlaiki") && first.text.contains("mapping"));
        // The note below is not part of the last entry.
        assert!(refs.entries[1].bounds[3] < 180.0 / 800.0);
        // "1.5" and "2.3.1" are numbers of sections, not labels.
        assert_eq!(entry_label("1.5 Groups"), None);
        assert_eq!(entry_label("2.3.1 Cosets"), None);
    }

    #[test]
    fn an_entry_may_go_on_after_a_taller_first_line() {
        // The first line's box reaches higher than the line spacing says.
        let page = page_of(&[
            (
                "22. Wang, H.: The solution for a class of sum operator equations and",
                120.0,
                70.0,
            ),
            (
                "equation boundary value problems. Bound. Value Probl. 2015, 203 (2015)",
                132.0,
                100.0,
            ),
            (
                "23. Graef, J.R.: On a fractional boundary value problem of order",
                120.0,
                112.0,
            ),
            ("Anal. Comput. 7, 57-66 (2017)", 132.0, 124.0),
        ]);
        let refs = find_references(&page, &detect_page(&page));
        assert_eq!(refs.entries.len(), 2, "{:?}", refs.entries);
        assert!(refs.entries[0].text.contains("2015"));
    }

    #[test]
    fn a_line_that_merely_starts_with_a_bracketed_number_is_no_entry() {
        let page = page_of(&[
            (
                "[3] shows that the group is cyclic, as we use below.",
                50.0,
                300.0,
            ),
            ("Another ordinary line of the page.", 50.0, 400.0),
        ]);
        let refs = find_references(&page, &detect_page(&page));
        assert!(refs.entries.is_empty());
        // Without a list to resolve to it is still a mention (left unresolved).
        assert_eq!(refs.mentions.len(), 1);
    }

    #[test]
    fn a_display_equation_number_at_the_right_edge_is_a_label() {
        let refs = found(&[
            ("f(x) = x2 + 1", 150.0, 200.0),
            ("(2.7)", 520.0, 200.0),
            ("(1)", 50.0, 300.0),
            ("(3)", 520.0, 500.0),
        ]);
        // A number at the left, or with nothing beside it, is not a label.
        assert_eq!(refs.equations.len(), 1);
        assert_eq!(refs.equations[0].number, "2.7");
        assert!(refs.equations[0].text.starts_with("f(x)"));
    }

    #[test]
    fn sections_numbered_in_roman_and_the_sect_abbreviation_are_mentions() {
        let refs = found(&[(
            "This is proved in Sect. IV, and in Sect. VII-B we use it; Sect. Ito is not.",
            50.0,
            200.0,
        )]);
        let numbers: Vec<(Target, &str)> = refs
            .mentions
            .iter()
            .map(|m| (m.target, m.number.as_str()))
            .collect();
        assert_eq!(
            numbers,
            vec![(Target::Section, "IV"), (Target::Section, "VII-B")]
        );
    }

    #[test]
    fn a_line_of_prose_that_ends_in_a_number_is_not_a_label() {
        // Flush with the right edge, but a word stands before the number.
        let refs = found(&[
            (
                "probability of the channel. The recursive relations (6)",
                50.0,
                200.0,
            ),
            ("Z(W)=2 W,(7)", 300.0, 300.0),
        ]);
        assert!(
            refs.equations.iter().all(|label| label.number != "6"),
            "{:?}",
            refs.equations
        );
    }

    #[test]
    fn a_bracket_in_a_formula_is_an_element_not_a_citation() {
        let cites = |text: &str| -> Vec<String> {
            let page = page_of(&[(text, 50.0, 200.0)]);
            let mut out = Vec::new();
            citations(&page, &page.blocks[0].lines[0], text, &[], &mut out);
            out.into_iter().map(|c| c.number).collect()
        };
        // After a sign: the algebra element [1].
        assert!(cites("with the convention that A⊗0 =∆ [1].").is_empty());
        assert!(cites("then x ∈ [3] and so on").is_empty());
        // Followed by a power or an index.
        assert!(cites("the element [1]2 of the algebra").is_empty());
        // Still citations.
        assert_eq!(cites("as shown in [1]. Explicit"), vec!["1"]);
        assert_eq!(cites("see [3], [4]. Indeed"), vec!["3", "4"]);
        assert_eq!(cites("results ([12])."), vec!["12"]);
    }

    #[test]
    fn an_equation_number_at_the_left_margin_is_a_label_but_a_list_item_is_not() {
        let refs = found(&[
            ("(2.27)", 50.0, 300.0),
            ("T(M) -> prod O", 200.0, 300.0),
            // A list item: its text starts right after the number.
            ("(3)", 50.0, 400.0),
            ("For a ring R we have", 80.0, 400.0),
            ("(4)", 50.0, 500.0),
            ("Let R be a ring and", 85.0, 500.0),
        ]);
        let numbers: Vec<&str> = refs.equations.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, vec!["2.27"]);
    }

    #[test]
    fn a_list_of_references_named_by_letters_has_entries_and_the_text_cites_them() {
        let refs = found(&[
            ("References", 200.0, 100.0),
            ("[AK]", 50.0, 150.0),
            (
                "A. Altman and S. Kleiman, An Introduction, 1970.",
                120.0,
                150.0,
            ),
            ("[Ri2]", 50.0, 200.0),
            (
                "K. Ribet, On p-adic families, Comp. Math. 59 (1986).",
                120.0,
                200.0,
            ),
            ("[Ray 1]", 50.0, 250.0),
            ("M. Raynaud, Schemas en groupes, 1974.", 120.0, 250.0),
        ]);
        let names: Vec<&str> = refs.entries.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(names, vec!["AK", "Ri2", "Ray1"]);
        let cites = found(&[(
            "as in [Ri2, Prop. 3], [Ray 1] and [AK; Thm 2], not [Theorem 4.7] or [G:H].",
            50.0,
            300.0,
        )]);
        let named: Vec<&str> = cites
            .mentions
            .iter()
            .filter(|m| m.target == Target::Citation)
            .map(|m| m.number.as_str())
            .collect();
        assert_eq!(named, vec!["Ri2", "Ray1", "AK"]);
    }

    #[test]
    fn a_number_and_its_equation_on_one_line_at_the_left_margin_is_a_label() {
        let refs = found(&[
            // Long lines fix where the text starts.
            (
                "These groups have the property that for s and r, and then we get",
                50.0,
                250.0,
            ),
            ("(1.11) H(Qp, Vr) = HF(Qp, Vr)", 50.0, 300.0),
            ("(2.30) ordq (level g) = ordq N", 50.0, 400.0),
            // Prose after a number is a reference at the start of a line.
            ("(2.1) holds for every ring that we met", 50.0, 500.0),
        ]);
        let numbers: Vec<&str> = refs.equations.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, vec!["1.11", "2.30"]);
    }

    #[test]
    fn a_plain_number_is_a_label_when_a_formula_follows_it_and_a_list_item_when_prose_does() {
        let refs = found(&[
            (
                "Let g be a function of one variable such that the following hold",
                50.0,
                250.0,
            ),
            ("(36) N(r) := 1 - G(r) n, r in N,", 50.0, 300.0),
            (
                "(2) (unit). To see this, consider a modified pairing",
                50.0,
                400.0,
            ),
            ("(3) 31 (1975), 79-98.", 50.0, 500.0),
        ]);
        let numbers: Vec<&str> = refs.equations.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, vec!["36"]);
    }

    #[test]
    fn a_theorem_of_a_work_cited_is_not_a_mention_of_this_text() {
        let refs = found(&[(
            "as proved in [4, Theorem 2.3] and ([5], Lemma 1.2), but by Theorem 3.1 we get",
            50.0,
            200.0,
        )]);
        let texts: Vec<&str> = refs
            .mentions
            .iter()
            .filter(|m| m.target != Target::Citation)
            .map(|m| m.text.as_str())
            .collect();
        assert_eq!(texts, vec!["Theorem 3.1"]);
    }

    #[test]
    fn a_number_beside_the_middle_of_an_indented_display_is_its_label() {
        let refs = found(&[
            (
                "which is given by the formula below in the case that the map is flat",
                50.0,
                250.0,
            ),
            ("(3.3)", 50.0, 300.0),
            ("T = TD if the group scheme is flat or not", 200.0, 316.0),
        ]);
        let numbers: Vec<&str> = refs.equations.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, vec!["3.3"]);
    }

    #[test]
    fn a_label_after_dots_in_the_equation_is_still_a_label() {
        // Dots like a contents line, but the line ends in a bracketed number.
        let refs = found(&[(
            "xk+1 = ln(xk + 2) , k = 0, 1, 2, . . . , (1.17)",
            300.0,
            200.0,
        )]);
        assert!(refs.equations.iter().any(|label| label.number == "1.17"));
    }

    const PROSE: &str = "the growth of the curve is given in the plot below and in the text";

    #[test]
    fn a_figure_caption_takes_in_the_plot_above_it_and_a_mention_is_not_a_caption() {
        let refs = found(&[
            (PROSE, 50.0, 100.0),
            ("0 0.5 1", 200.0, 285.0),
            ("Figure 2. Plot of the curve", 200.0, 300.0),
            (
                "Figure 2 shows the growth of the curve in time",
                50.0,
                360.0,
            ),
        ]);
        assert_eq!(refs.captions.len(), 1);
        let caption = &refs.captions[0];
        assert_eq!(
            (caption.target, caption.number.as_str()),
            (Target::Figure, "2")
        );
        assert_eq!(caption.label(), "Figure 2");
        // From under the text above to the foot of the caption.
        assert!(
            caption.bounds[1] >= 109.0 / 800.0 && caption.bounds[1] < 130.0 / 800.0,
            "{caption:?}"
        );
        assert!(caption.bounds[3] >= 309.0 / 800.0 && caption.bounds[3] < 330.0 / 800.0);
        let mentions: Vec<(Target, &str)> = refs
            .mentions
            .iter()
            .map(|m| (m.target, m.number.as_str()))
            .collect();
        assert_eq!(mentions, vec![(Target::Figure, "2")]);
    }

    #[test]
    fn a_table_caption_takes_in_the_rows_below_it() {
        let refs = found(&[
            ("TABLE II. Values of the radius", 200.0, 100.0),
            ("k 1 2 3", 200.0, 116.0),
            ("x 0.5 0.7 0.9", 200.0, 130.0),
            (PROSE, 50.0, 300.0),
        ]);
        assert_eq!(refs.captions.len(), 1);
        let caption = &refs.captions[0];
        assert_eq!(
            (caption.target, caption.number.as_str()),
            (Target::Table, "II")
        );
        assert!(caption.sure && caption.object_below);
        assert!(
            caption.bounds[3] > 140.0 / 800.0 && caption.bounds[3] <= 300.0 / 800.0,
            "{caption:?}"
        );
    }

    #[test]
    fn a_table_does_not_take_in_the_second_line_of_the_caption_before_it() {
        let refs = found(&[
            ("k 1 2 3", 50.0, 100.0),
            ("x 0.5 0.7 0.9", 50.0, 114.0),
            (
                "Table 2. Allowed combinations of the coefficients in",
                50.0,
                130.0,
            ),
            ("inserted in pairs.", 50.0, 142.0),
            ("k 1 2 3", 50.0, 170.0),
            ("x 4 5 6", 50.0, 184.0),
            (
                "Table 3. Allowed combinations of single values",
                50.0,
                200.0,
            ),
        ]);
        let third = refs
            .captions
            .iter()
            .find(|caption| caption.number == "3")
            .expect("Table 3");
        assert!(!third.object_below);
        assert!(third.bounds[1] >= 152.0 / 800.0 - 1e-3, "{third:?}");
    }

    #[test]
    fn a_line_that_goes_on_a_sentence_is_a_mention_not_a_caption() {
        let refs = found(&[
            (
                "the result is given in the table below and can also be seen in",
                50.0,
                200.0,
            ),
            (
                "Fig. 2. The rest of the sentence follows here.",
                50.0,
                214.0,
            ),
        ]);
        assert!(refs.captions.is_empty());
        assert_eq!(
            refs.mentions
                .iter()
                .map(|m| (m.target, m.number.as_str()))
                .collect::<Vec<_>>(),
            vec![(Target::Figure, "2")]
        );
    }

    #[test]
    fn a_caption_may_have_dots_in_it_but_a_contents_line_may_not() {
        let refs = found(&[
            (
                "Table 3: Values of G for k = 5, 6, . . . , 43",
                200.0,
                100.0,
            ),
            (
                "Figure 1.2 The curve . . . . . . . . . . . . . . . . 14",
                50.0,
                300.0,
            ),
        ]);
        let numbers: Vec<&str> = refs.captions.iter().map(|c| c.number.as_str()).collect();
        assert_eq!(numbers, vec!["3"]);
    }

    #[test]
    fn a_caption_of_words_alone_is_weak_and_a_sentence_about_the_table_is_none() {
        let refs = found(&[
            (
                "Table 10.1 g(p) is the smallest primitive root",
                100.0,
                100.0,
            ),
            (
                "Table 10.2 lists g(p) for the odd primes up to 1000.",
                100.0,
                300.0,
            ),
        ]);
        assert_eq!(refs.captions.len(), 1);
        assert!(refs.captions[0].weak);
        assert_eq!(refs.captions[0].number, "10.1");
    }

    #[test]
    fn figures_and_tables_are_cited_by_their_abbreviations_too() {
        let refs = found(&[(
            "see Fig. 3b, Tab. 2 and Figs. 4 for the results of the runs",
            50.0,
            200.0,
        )]);
        let pairs: Vec<(Target, &str)> = refs
            .mentions
            .iter()
            .map(|m| (m.target, m.number.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                (Target::Figure, "3b"),
                (Target::Table, "2"),
                (Target::Figure, "4"),
            ]
        );
    }

    #[test]
    fn captions_the_text_could_not_place_follow_the_ones_it_could() {
        let placed = |sure: bool, below: bool| Caption {
            target: Target::Table,
            number: "1".to_owned(),
            page: 0,
            bounds: if below { [0.0; 4] } else { [1.0; 4] },
            text: String::new(),
            above: [1.0; 4],
            below: [0.0; 4],
            object_below: below,
            weak: false,
            sure,
        };
        let mut pages = vec![
            PageReferences {
                captions: vec![placed(true, false), placed(true, false)],
                ..PageReferences::default()
            },
            PageReferences {
                // Guessed below, as tables are by habit.
                captions: vec![placed(false, true)],
                ..PageReferences::default()
            },
        ];
        settle_captions(&mut pages);
        let guessed = &pages[1].captions[0];
        assert!(!guessed.object_below);
        assert_eq!(guessed.bounds, [1.0; 4]);
        // Placed by the text, it stays.
        assert!(!pages[0].captions[0].object_below);
    }

    #[test]
    fn a_statement_of_a_work_cited_is_not_a_mention() {
        let refs = found(&[(
            "By Theorem 2.1.4 of [Wi1] and Lemma 3 in [4], but Lemma 5 of this paper",
            50.0,
            200.0,
        )]);
        let texts: Vec<&str> = refs
            .mentions
            .iter()
            .filter(|m| m.target != Target::Citation)
            .map(|m| m.text.as_str())
            .collect();
        assert_eq!(texts, vec!["Lemma 5"]);
    }

    #[test]
    fn the_number_of_a_wide_equation_may_stand_below_it() {
        let refs = found(&[
            (
                "A = b1 + b2 + b3 + b4 + b5 + b6 + b7 + b8 + b9 + c,",
                80.0,
                200.0,
            ),
            ("(4.2)", 500.0, 215.0),
        ]);
        let numbers: Vec<&str> = refs.equations.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, vec!["4.2"]);
    }

    #[test]
    fn a_sentence_that_begins_with_a_number_does_not_label_an_equation() {
        let refs = found(&[(
            "(5.1) gives x ∈ R under quite mild extra assumptions.",
            50.0,
            200.0,
        )]);
        assert!(refs.equations.is_empty());
    }
}
