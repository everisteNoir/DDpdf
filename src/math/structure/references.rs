//! References a text makes to its own numbered objects: "Theorem 2.3",
//! "Section 4", "Equation (2.7)", and the labels of display equations they
//! point at. Only what is written is taken: a mention is a keyword and a
//! number, nothing is guessed from the sense of the sentence.

use super::detector::parse_number;
use super::labels::{fold_with_origin, keyword_at_start, HEADING_WORDS};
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
}

/// The number printed at the end of a display equation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EquationLabel {
    pub number: String,
    pub page: u32,
    pub bounds: [f32; 4],
    /// The equation as extracted, shortened.
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PageReferences {
    pub mentions: Vec<Reference>,
    pub equations: Vec<EquationLabel>,
}

/// Words that introduce a section or a chapter, besides the headings' own.
const SECTION_WORDS: [&str; 4] = ["section", "sec.", "muc", "§"];
const CHAPTER_WORDS: [&str; 2] = ["chapter", "chuong"];
/// Words that introduce an equation.
const EQUATION_WORDS: [&str; 6] = [
    "equation",
    "eq.",
    "eqn.",
    "formula",
    "cong thuc",
    "phuong trinh",
];
const EQUATION_RIGHT_EDGE: f32 = 0.62;
const CONTEXT_CHARS: usize = 36;
const TEXT_CHARS: usize = 60;
/// Headers and footers are not text that cites.
const RUNNING_EDGE: f32 = 0.06;

pub fn find_references(page: &ExtractedPage, items: &[MathItem]) -> PageReferences {
    let mut found = PageReferences::default();
    let all_lines: Vec<&TextLine> = page.blocks.iter().flat_map(|block| &block.lines).collect();
    for block in &page.blocks {
        for line in &block.lines {
            let [_, top, _, bottom] = normalise(line.bounds, page);
            if top < RUNNING_EDGE || bottom > 1.0 - RUNNING_EDGE {
                continue;
            }
            let text = line.text();
            if has_leader_dots(&text) {
                continue;
            }
            equation_label(page, &all_lines, line, &text, &mut found.equations);
            mentions(page, line, &text, items, &mut found.mentions);
        }
    }
    found
}

fn has_leader_dots(text: &str) -> bool {
    text.contains(". .") || text.contains("...") || text.contains('…')
}

fn normalise(bounds: [f32; 4], page: &ExtractedPage) -> [f32; 4] {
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
            let x0 = span.bounds[0] + width * (start - offset) as f32 / length as f32;
            let x1 = span.bounds[0] + width * (end - offset) as f32 / length as f32;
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

fn skip_spaces(chars: &[char], mut at: usize) -> usize {
    while chars.get(at).is_some_and(|c| c.is_whitespace()) {
        at += 1;
    }
    at
}

/// What a keyword at `folded[at..]` introduces.
fn keyword_target(folded: &[char], at: usize) -> Option<(Target, usize)> {
    let head: String = folded[at..].iter().take(16).collect();
    if let Some((kind, length)) = keyword_at_start(&head) {
        return (kind != Kind::Proof).then_some((Target::Statement(kind), length));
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
    starts(&EQUATION_WORDS).map(|length| (Target::Equation, length))
}

fn mentions(
    page: &ExtractedPage,
    line: &TextLine,
    text: &str,
    items: &[MathItem],
    out: &mut Vec<Reference>,
) {
    let chars: Vec<char> = text.chars().collect();
    let (folded, origin) = fold_with_origin(text);
    let folded: Vec<char> = folded.chars().collect();
    let line_box = normalise(line.bounds, page);
    let first_visible = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
    let mut index = 0;
    while index < folded.len() {
        let word_start = index == 0 || !folded[index - 1].is_alphanumeric();
        let Some((target, length)) = word_start.then(|| keyword_target(&folded, index)).flatten()
        else {
            index += 1;
            continue;
        };
        let begin = origin[index];
        // The number follows, perhaps in brackets: "Theorem 2.3", "Equation (5)".
        let after = origin.get(index + length).copied().unwrap_or(chars.len());
        let mut at = skip_spaces(&chars, after);
        let bracketed = chars.get(at) == Some(&'(');
        if bracketed {
            at += 1;
        }
        let Some((number, used)) = reference_number(&chars[at.min(chars.len())..]) else {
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
        let mut numbers = vec![(number, begin, end)];
        // "Lemma 1.4 and 1.5", "Theorems 2.1, 2.2": more numbers of the same kind.
        let mut tail = end;
        while let Some((next_number, next_end)) = another_number(&chars, tail) {
            numbers.push((next_number, tail, next_end));
            tail = next_end;
        }
        if !is_label && !heading_like {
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
                });
            }
        }
        index += length.max(1);
    }
}

/// ", 2.2", " and 2.2", " & 2.2": a further number after one.
fn another_number(chars: &[char], at: usize) -> Option<(String, usize)> {
    let mut cursor = skip_spaces(chars, at);
    let separator = match chars.get(cursor)? {
        ',' | '&' => 1,
        'a' if chars[cursor..].starts_with(&['a', 'n', 'd']) => 3,
        _ => return None,
    };
    cursor = skip_spaces(chars, cursor + separator);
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
    all_lines: &[&TextLine],
    line: &TextLine,
    text: &str,
    out: &mut Vec<EquationLabel>,
) {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.first() != Some(&'(') || chars.last() != Some(&')') {
        return;
    }
    let inner = &chars[1..chars.len() - 1];
    let Some((number, used)) = reference_number(inner) else {
        return;
    };
    if used != inner.len() || normalise(line.bounds, page)[0] < EQUATION_RIGHT_EDGE {
        return;
    }
    // The equation: the nearest line to its left on the same baseline.
    let height = (line.bounds[3] - line.bounds[1]).max(1.0);
    let Some(equation) = all_lines
        .iter()
        .filter(|other| {
            other.bounds[2] <= line.bounds[0] + 1.0
                && (other.bounds[1] - line.bounds[1]).abs() < 0.5 * height
                && other.text().chars().any(|c| !c.is_whitespace())
        })
        .max_by(|a, b| a.bounds[2].total_cmp(&b.bounds[2]))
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
        // "Lemmas" (plural) is not recognised; the rest are.
        assert_eq!(
            pairs,
            vec![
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
}
