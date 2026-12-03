//! The page numbers printed on the pages: "iii", "12", "– 12 –", "Page 12 of
//! 40". A PDF without page labels shows 1, 2, 3 for them, which is not what
//! the reader sees on the page (a book starts its numbering after the preface,
//! the preface has Roman numbers). Each page offers the numbers it prints at
//! its head or foot; together they give the number of every page, also of the
//! pages that print none (the first page of a chapter, a blank page).

use super::references::normalise;
use crate::math::{ExtractedPage, TextLine};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Head and foot: a line this near the edge of a page may be a number alone
/// (books keep wide margins) ...
const BAND: f32 = 0.15;
/// ... and one this near may carry it at the end of a running head.
const NARROW_BAND: f32 = 0.1;
/// A page number has at most this many digits.
const MAX_DIGITS: usize = 4;
/// The largest Roman number taken for a page.
const MAX_ROMAN: u32 = 400;
/// A numbering is believed when this many pages print it ...
const MIN_SUPPORT: usize = 3;
/// ... and this share of the pages between its first and its last.
const MIN_DENSITY: f32 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NumberKind {
    Arabic,
    RomanLower,
    RomanUpper,
}

/// A number printed at the head or foot of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintedNumber {
    pub kind: NumberKind,
    pub value: u32,
}

impl PrintedNumber {
    fn text(self) -> String {
        match self.kind {
            NumberKind::Arabic => self.value.to_string(),
            NumberKind::RomanLower => roman_text(self.value).to_lowercase(),
            NumberKind::RomanUpper => roman_text(self.value),
        }
    }
}

fn roman_text(mut value: u32) -> String {
    const PARTS: [(u32, &str); 13] = [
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
    let mut text = String::new();
    for (size, part) in PARTS {
        while value >= size {
            text.push_str(part);
            value -= size;
        }
    }
    text
}

/// The value of a Roman number written the usual way ("xiv"), in either case.
fn roman_value(token: &str) -> Option<(NumberKind, u32)> {
    let kind = if token.chars().all(|c| "ivxlc".contains(c)) {
        NumberKind::RomanLower
    } else if token.chars().all(|c| "IVXLC".contains(c)) {
        NumberKind::RomanUpper
    } else {
        return None;
    };
    let digit = |c: char| match c.to_ascii_uppercase() {
        'I' => 1,
        'V' => 5,
        'X' => 10,
        'L' => 50,
        _ => 100,
    };
    let values: Vec<u32> = token.chars().map(digit).collect();
    let mut total = 0;
    for (index, value) in values.iter().enumerate() {
        if values.get(index + 1).is_some_and(|next| next > value) {
            total -= *value as i32;
        } else {
            total += *value as i32;
        }
    }
    let total = u32::try_from(total)
        .ok()
        .filter(|t| (1..=MAX_ROMAN).contains(t))?;
    // Only the usual spelling: "iiii" and "vx" are not page numbers.
    (roman_text(total).to_lowercase() == token.to_lowercase()).then_some((kind, total))
}

/// A number standing alone: "12", "iv".
fn number_token(token: &str, roman: bool) -> Option<PrintedNumber> {
    if !token.is_empty()
        && token.len() <= MAX_DIGITS
        && token.chars().all(|c| c.is_ascii_digit())
        && !token.starts_with('0')
    {
        return Some(PrintedNumber {
            kind: NumberKind::Arabic,
            value: token.parse().ok()?,
        });
    }
    if roman {
        let (kind, value) = roman_value(token)?;
        return Some(PrintedNumber { kind, value });
    }
    None
}

/// The characters that dress a number: "– 12 –", "· 12 ·", "[12]".
fn undress(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '-' | '–' | '—' | '·' | '•' | '|' | '[' | ']' | '(' | ')')
    })
}

/// The numbers a line may be printing as a page number.
fn from_line(text: &str, narrow: bool, out: &mut Vec<PrintedNumber>) {
    let plain = undress(text);
    // The line is the number: "12", "– iv –".
    if let Some(number) = number_token(plain, true) {
        out.push(number);
        return;
    }
    let tokens: Vec<&str> = text.split_whitespace().collect();
    // "Page 3 of 14", "p. 12": the word and the number after it.
    for (index, token) in tokens.iter().enumerate() {
        let word = token.trim_end_matches('.').to_lowercase();
        if matches!(word.as_str(), "page" | "p" | "pag" | "trang") {
            if let Some(number) = tokens
                .get(index + 1)
                .and_then(|next| number_token(undress(next), true))
            {
                out.push(number);
                return;
            }
        }
    }
    // "3 of 7", "3 / 85", "3/85": the page and the count of pages.
    for (index, token) in tokens.iter().enumerate() {
        let of_count = match tokens.get(index + 1) {
            Some(&("of" | "/")) => tokens.get(index + 2).copied(),
            _ => None,
        };
        let (page, count) = match (token.split_once('/'), of_count) {
            (Some((page, count)), _) => (page, Some(count)),
            (None, count) => (*token, count),
        };
        if let (Some(page), Some(count)) = (
            number_token(page, false),
            count.and_then(|count| number_token(count, false)),
        ) {
            if page.value <= count.value {
                out.push(page);
                return;
            }
        }
    }
    // A running head: the number at one end, words at the other ("19 Round-off
    // errors", "Round-off errors 17"). Only digits: a letter at the end of a
    // line is too often something else.
    if narrow && tokens.len() >= 2 {
        for token in [tokens[0], tokens[tokens.len() - 1]] {
            let rest_has_words = tokens.iter().any(|other| {
                *other != token && other.chars().filter(|c| c.is_alphabetic()).count() >= 3
            });
            if let Some(number) = number_token(undress(token), false) {
                if rest_has_words {
                    out.push(number);
                }
            }
        }
    }
}

/// The numbers printed in the head and the foot of a page.
pub fn printed_numbers(page: &ExtractedPage) -> Vec<PrintedNumber> {
    let mut found = Vec::new();
    for block in &page.blocks {
        for line in &block.lines {
            if let Some(narrow) = band_of(page, line) {
                from_line(&line.text(), narrow, &mut found);
            }
        }
    }
    found.dedup();
    let mut unique = Vec::new();
    for number in found {
        if !unique.contains(&number) {
            unique.push(number);
        }
    }
    unique
}

/// Whether the line is in the head or the foot, and if so whether it is in the
/// narrow part.
fn band_of(page: &ExtractedPage, line: &TextLine) -> Option<bool> {
    let [_, top, _, bottom] = normalise(line.bounds, page);
    if bottom <= NARROW_BAND || top >= 1.0 - NARROW_BAND {
        Some(true)
    } else if bottom <= BAND || top >= 1.0 - BAND {
        Some(false)
    } else {
        None
    }
}

/// The label of every page from the numbers each prints; `None` for a page
/// whose number cannot be told. A numbering counts when enough pages print it
/// in step (page 40 prints 12, page 41 prints 13 ...); it then also names the
/// pages in between that print nothing, and runs on past its last page until
/// another numbering begins.
pub fn infer_labels(pages: &[&[PrintedNumber]]) -> Vec<Option<String>> {
    let count = pages.len();
    // The pages that print a number, by what numbering that makes them part of.
    let mut by_numbering: HashMap<(NumberKind, i64), Vec<usize>> = HashMap::new();
    for (page, numbers) in pages.iter().enumerate() {
        for number in *numbers {
            by_numbering
                .entry((number.kind, i64::from(number.value) - page as i64))
                .or_default()
                .push(page);
        }
    }
    let needed = MIN_SUPPORT.min(count.max(1));
    let mut sound: Vec<((NumberKind, i64), Vec<usize>)> = by_numbering
        .into_iter()
        .filter(|(_, printing)| {
            let span = printing[printing.len() - 1] - printing[0] + 1;
            printing.len() >= needed && printing.len() as f32 >= MIN_DENSITY * span as f32
        })
        .collect();
    // The best supported numbering decides a page that two numberings claim.
    sound.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.1[0].cmp(&b.1[0])));
    let mut taken: Vec<Option<(NumberKind, i64)>> = vec![None; count];
    for (numbering, printing) in &sound {
        for page in printing {
            taken[*page].get_or_insert(*numbering);
        }
    }
    // Pages that print nothing: the numbering of the page before, as long as it
    // still gives a number, else the one of the page after.
    let named = |numbering: (NumberKind, i64), page: usize| -> Option<String> {
        let value = u32::try_from(numbering.1 + page as i64).ok()?;
        (1..=if numbering.0 == NumberKind::Arabic {
            9999
        } else {
            MAX_ROMAN
        })
            .contains(&value)
            .then(|| {
                PrintedNumber {
                    kind: numbering.0,
                    value,
                }
                .text()
            })
    };
    let mut labels: Vec<Option<String>> = vec![None; count];
    let mut before: Option<(NumberKind, i64)> = None;
    for page in 0..count {
        if let Some(numbering) = taken[page] {
            before = Some(numbering);
        }
        labels[page] = taken[page]
            .or(before)
            .and_then(|numbering| named(numbering, page));
    }
    let mut after: Option<(NumberKind, i64)> = None;
    for page in (0..count).rev() {
        if let Some(numbering) = taken[page] {
            after = Some(numbering);
        }
        if labels[page].is_none() {
            labels[page] = after.and_then(|numbering| named(numbering, page));
        }
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{build_page, GlyphText, RawGlyph};

    fn number(kind: NumberKind, value: u32) -> PrintedNumber {
        PrintedNumber { kind, value }
    }

    fn arabic(value: u32) -> PrintedNumber {
        number(NumberKind::Arabic, value)
    }

    fn roman(value: u32) -> PrintedNumber {
        number(NumberKind::RomanLower, value)
    }

    fn page_with(lines: &[(&str, f32, f32)]) -> ExtractedPage {
        let mut glyphs = Vec::new();
        for (text, x, y) in lines {
            let mut at = *x;
            for character in text.chars() {
                if character != ' ' {
                    glyphs.push(RawGlyph {
                        text: GlyphText::Char(character),
                        bounds: [at, *y, at + 5.0, *y + 10.0],
                        size: 10.0,
                        font: None,
                    });
                }
                at += 5.0;
            }
        }
        build_page(4, 600.0, 800.0, glyphs, Vec::new())
    }

    #[test]
    fn roman_numbers_are_read_and_odd_spellings_are_not() {
        assert_eq!(roman_value("xiv"), Some((NumberKind::RomanLower, 14)));
        assert_eq!(roman_value("IX"), Some((NumberKind::RomanUpper, 9)));
        assert_eq!(roman_value("iiii"), None);
        assert_eq!(roman_value("vx"), None);
        assert_eq!(roman_value("mix"), None);
    }

    #[test]
    fn the_number_at_the_head_or_foot_of_a_page_is_found() {
        // A number alone at the foot, dressed with dashes.
        let page = page_with(&[
            ("body text of the page that goes on", 50.0, 300.0),
            ("- 12 -", 280.0, 760.0),
        ]);
        assert_eq!(printed_numbers(&page), vec![arabic(12)]);
        // Roman, at the head.
        let page = page_with(&[("xiv", 280.0, 20.0), ("body text of the page", 50.0, 300.0)]);
        assert_eq!(printed_numbers(&page), vec![roman(14)]);
        // A running head with the number at one end.
        let page = page_with(&[("19 Relaxation and Newton method", 50.0, 20.0)]);
        assert_eq!(printed_numbers(&page), vec![arabic(19)]);
        let page = page_with(&[("Round-off errors 17", 50.0, 20.0)]);
        assert_eq!(printed_numbers(&page), vec![arabic(17)]);
        // "Page 3 of 14" names page 3.
        let page = page_with(&[("Journal Page 3 of 14", 50.0, 20.0)]);
        assert_eq!(printed_numbers(&page), vec![arabic(3)]);
        // "3 of 7" and "3 / 85" name page 3.
        let page = page_with(&[("Mathematics 2018, 6, 194      3 of 7", 50.0, 20.0)]);
        assert!(printed_numbers(&page).contains(&arabic(3)));
        let page = page_with(&[("Group 4 Equations   21 / 85", 50.0, 770.0)]);
        assert_eq!(printed_numbers(&page), vec![arabic(21)]);
        // A number in the middle of the text is not a page number.
        let page = page_with(&[("there are 12 cases to check in all", 50.0, 300.0)]);
        assert!(printed_numbers(&page).is_empty());
    }

    #[test]
    fn a_book_numbers_its_preface_in_roman_and_its_chapters_in_arabic() {
        // 4 pages of cover and title, roman i..iii on pages 5-7, then 1... on
        // page 8; the first page of the chapter (page 12) prints no number.
        let mut printed: Vec<Vec<PrintedNumber>> = vec![Vec::new(); 20];
        for (page, value) in (4..7).zip(1..) {
            printed[page].push(roman(value));
        }
        for (page, slot) in printed.iter_mut().enumerate().skip(7) {
            if page != 11 {
                slot.push(arabic(page as u32 - 6));
            }
        }
        let views: Vec<&[PrintedNumber]> = printed.iter().map(Vec::as_slice).collect();
        let labels = infer_labels(&views);
        assert_eq!(labels[4].as_deref(), Some("i"));
        assert_eq!(labels[6].as_deref(), Some("iii"));
        assert_eq!(labels[7].as_deref(), Some("1"));
        // The page that prints nothing is named by the numbering around it.
        assert_eq!(labels[11].as_deref(), Some("5"));
        assert_eq!(labels[19].as_deref(), Some("13"));
        // The cover cannot be numbered: its place would be before "i".
        assert_eq!(labels[0], None);
    }

    #[test]
    fn a_number_that_does_not_keep_step_is_no_numbering() {
        // The same chapter number at the head of every page, and a stray number.
        let mut printed: Vec<Vec<PrintedNumber>> = vec![vec![arabic(2)]; 12];
        printed[5].push(arabic(99));
        let views: Vec<&[PrintedNumber]> = printed.iter().map(Vec::as_slice).collect();
        assert!(infer_labels(&views).iter().all(Option::is_none));
    }

    #[test]
    fn a_paper_numbered_from_a_later_page_is_named_throughout() {
        // A journal article of 10 pages that begins at page 154.
        let printed: Vec<Vec<PrintedNumber>> =
            (0..10).map(|page| vec![arabic(154 + page)]).collect();
        let views: Vec<&[PrintedNumber]> = printed.iter().map(Vec::as_slice).collect();
        let labels = infer_labels(&views);
        assert_eq!(labels[0].as_deref(), Some("154"));
        assert_eq!(labels[9].as_deref(), Some("163"));
    }

    #[test]
    fn numbering_breaks_in_the_middle_are_followed() {
        // 1..6, then a plate section of two unnumbered pages, then 11 onwards:
        // the numbering simply skips.
        let mut printed: Vec<Vec<PrintedNumber>> = vec![Vec::new(); 14];
        for (page, slot) in printed.iter_mut().enumerate().take(6) {
            slot.push(arabic(page as u32 + 1));
        }
        for (page, slot) in printed.iter_mut().enumerate().skip(8) {
            slot.push(arabic(page as u32 + 3));
        }
        let views: Vec<&[PrintedNumber]> = printed.iter().map(Vec::as_slice).collect();
        let labels = infer_labels(&views);
        assert_eq!(labels[5].as_deref(), Some("6"));
        assert_eq!(labels[8].as_deref(), Some("11"));
        assert_eq!(labels[13].as_deref(), Some("16"));
    }
}
