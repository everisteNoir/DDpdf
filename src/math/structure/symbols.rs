//! The symbols a page uses: single letters that stand for something ("Let G be
//! a finite group", "where n is the order of G"), with how often the page uses
//! each and the sentence that says what it is, where there is one.
//!
//! Only the sentence patterns of mathematical writing are used, so a symbol is
//! given a meaning only when the text states it; the others are listed with
//! their uses alone.

use super::references::{normalise, FOOT_EDGE, RUNNING_EDGE};
use crate::math::{ExtractedPage, TextLine};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::Entry;
use std::collections::HashMap;

/// Symbols kept for one page: the ones used most, and every one with a meaning.
const MAX_PER_PAGE: usize = 40;
/// A meaning is cut at this many words.
const MAX_MEANING_WORDS: usize = 12;
/// A meaning is cut at this many characters.
const MAX_MEANING_CHARS: usize = 90;

/// One symbol on one page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolNote {
    pub symbol: String,
    /// How many times the page writes it.
    pub uses: u32,
    /// What the text says it is ("a finite group"), when it says.
    pub meaning: Option<String>,
    /// The line of the meaning, or of the first use, as fractions of the page.
    pub bounds: [f32; 4],
}

/// Words before a symbol that introduce its meaning.
const INTRODUCERS: [&str; 8] = [
    "let", "where", "suppose", "assume", "fix", "denote", "write", "call",
];
/// Words after a symbol that give its meaning.
const COPULAS: [&str; 6] = ["is", "are", "be", "denotes", "denote", "represents"];

/// A letter that stands alone as a symbol, not as an English word.
fn is_symbol_letter(c: char) -> bool {
    match c {
        // "a" and "I" are words as often as symbols.
        'a' | 'A' | 'I' => false,
        c if c.is_ascii_alphabetic() => true,
        // Greek letters.
        '\u{391}'..='\u{3C9}' => true,
        // Mathematical alphanumeric letters and double-struck capitals.
        '\u{1D400}'..='\u{1D7FF}'
        | '\u{2102}'
        | '\u{210D}'
        | '\u{2115}'
        | '\u{2119}'
        | '\u{211A}'
        | '\u{211D}'
        | '\u{2124}' => true,
        _ => false,
    }
}

/// A word with the punctuation around it cut off: "G," → "G".
fn trimmed(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

/// The symbol a word is, when it is one.
fn symbol_of(word: &str) -> Option<char> {
    let mut chars = trimmed(word).chars();
    let first = chars.next()?;
    (chars.next().is_none() && is_symbol_letter(first)).then_some(first)
}

/// What a sentence says the symbol at word `at` is, as words.
fn meaning_after(words: &[&str], at: usize) -> Option<String> {
    let lower = |at: usize| words.get(at).map(|word| trimmed(word).to_lowercase());
    let before = at.checked_sub(1).and_then(lower);
    let after = lower(at + 1);
    let introduced = before
        .as_deref()
        .is_some_and(|word| INTRODUCERS.contains(&word));
    let given = after.as_deref().is_some_and(|word| COPULAS.contains(&word));
    // "G denotes ..." needs no introducer; "G is ..." does.
    let strong = matches!(after.as_deref(), Some("denotes" | "denote" | "represents"));
    // "denote by G the ..." has the article, not a verb, after the symbol.
    let by_article = before.as_deref() == Some("by")
        && matches!(after.as_deref(), Some("the" | "a" | "an"))
        && at
            .checked_sub(2)
            .and_then(lower)
            .is_some_and(|word| word.starts_with("denote") || word == "write" || word == "call");
    let start = if given && (introduced || strong) {
        at + 2
    } else if by_article {
        at + 1
    } else {
        return None;
    };
    // "is called" and "is said to be" lead into the name.
    let mut start = start;
    while words
        .get(start)
        .is_some_and(|word| matches!(trimmed(word).to_lowercase().as_str(), "called" | "named"))
    {
        start += 1;
    }
    let mut meaning = Vec::new();
    let mut depth = 0_i32;
    for (offset, word) in words.iter().skip(start).take(MAX_MEANING_WORDS).enumerate() {
        // "a finite group and let H be ..." is two statements.
        if offset > 0
            && trimmed(words[start + offset - 1]).eq_ignore_ascii_case("and")
            && INTRODUCERS.contains(&trimmed(word).to_lowercase().as_str())
        {
            meaning.pop();
            break;
        }
        meaning.push(*word);
        depth += word.matches('(').count() as i32 - word.matches(')').count() as i32;
        // A comma inside brackets, as in "(0, 1)", does not end the meaning.
        if depth <= 0 && word.ends_with(['.', ';', ',', ':']) {
            break;
        }
    }
    let mut text = meaning
        .join(" ")
        .trim_end_matches(['.', ';', ',', ':'])
        .to_owned();
    // A bracket left open at the cut is dropped with what is in it.
    if text.matches('(').count() > text.matches(')').count() {
        if let Some(open) = text.rfind('(') {
            text.truncate(open);
            text = text.trim_end().to_owned();
        }
    }
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    if letters < 3 || text.chars().count() > MAX_MEANING_CHARS {
        return None;
    }
    // A condition is not a meaning: "where n = 3".
    if text.starts_with(['=', '<', '>', '≤', '≥']) {
        return None;
    }
    Some(text)
}

/// The symbols of a page.
pub fn find_symbols(page: &ExtractedPage) -> Vec<SymbolNote> {
    let mut uses: HashMap<char, (u32, [f32; 4])> = HashMap::new();
    let mut meanings: HashMap<char, (String, [f32; 4])> = HashMap::new();
    for block in &page.blocks {
        let lines: Vec<&TextLine> = block
            .lines
            .iter()
            .filter(|line| {
                let [_, top, _, bottom] = normalise(line.bounds, page);
                top >= RUNNING_EDGE && bottom <= 1.0 - FOOT_EDGE
            })
            .collect();
        // The block as words, each word knowing the line it came from.
        let mut words: Vec<&str> = Vec::new();
        let mut word_line: Vec<usize> = Vec::new();
        let texts: Vec<String> = lines.iter().map(|line| line.text()).collect();
        for (at, text) in texts.iter().enumerate() {
            for word in text.split_whitespace() {
                words.push(word);
                word_line.push(at);
            }
        }
        for (at, word) in words.iter().enumerate() {
            let Some(symbol) = symbol_of(word) else {
                continue;
            };
            let line = normalise(lines[word_line[at]].bounds, page);
            let entry = uses.entry(symbol).or_insert((0, line));
            entry.0 += 1;
            if let Entry::Vacant(slot) = meanings.entry(symbol) {
                if let Some(meaning) = meaning_after(&words, at) {
                    slot.insert((meaning, line));
                }
            }
        }
    }
    let mut notes: Vec<SymbolNote> = uses
        .into_iter()
        .map(|(symbol, (count, first))| {
            let meaning = meanings.remove(&symbol);
            SymbolNote {
                symbol: symbol.to_string(),
                uses: count,
                bounds: meaning.as_ref().map_or(first, |(_, line)| *line),
                meaning: meaning.map(|(text, _)| text),
            }
        })
        .collect();
    // The most used first, the defined ones kept whatever their use.
    notes.sort_by(|a, b| {
        b.meaning
            .is_some()
            .cmp(&a.meaning.is_some())
            .then(b.uses.cmp(&a.uses))
            .then(a.symbol.cmp(&b.symbol))
    });
    notes.truncate(MAX_PER_PAGE);
    notes.sort_by(|a, b| {
        a.bounds[1]
            .total_cmp(&b.bounds[1])
            .then(a.symbol.cmp(&b.symbol))
    });
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::model::TextSpan;
    use crate::math::{ExtractionStatus, TextBlock};

    fn page(lines: &[&str]) -> ExtractedPage {
        let lines = lines
            .iter()
            .enumerate()
            .map(|(at, text)| {
                let top = 100.0 + at as f32 * 14.0;
                let bounds = [60.0, top, 500.0, top + 11.0];
                TextLine {
                    line_id: at as u32,
                    bounds,
                    spans: vec![TextSpan {
                        text: (*text).to_owned(),
                        bounds,
                        font_size: 10.0,
                        font: None,
                        edges: Vec::new(),
                    }],
                }
            })
            .collect();
        ExtractedPage {
            page_index: 0,
            page_width: 600.0,
            page_height: 800.0,
            blocks: vec![TextBlock {
                block_id: 0,
                bounds: [60.0, 100.0, 500.0, 300.0],
                lines,
                reading_order: 0,
            }],
            fonts: Vec::new(),
            status: ExtractionStatus::Complete,
        }
    }

    fn note<'a>(notes: &'a [SymbolNote], symbol: &str) -> Option<&'a SymbolNote> {
        notes.iter().find(|note| note.symbol == symbol)
    }

    #[test]
    fn let_and_where_sentences_give_a_symbol_its_meaning() {
        let notes = find_symbols(&page(&[
            "Let G be a finite group and let H be a subgroup of G.",
            "Then |H| divides |G|, where n is the order of G.",
        ]));
        let meaning = |symbol: &str| note(&notes, symbol).and_then(|n| n.meaning.clone());
        assert_eq!(meaning("G").as_deref(), Some("a finite group"));
        assert_eq!(meaning("H").as_deref(), Some("a subgroup of G"));
        assert_eq!(meaning("n").as_deref(), Some("the order of G"));
        assert_eq!(note(&notes, "G").map(|n| n.uses), Some(4));
    }

    #[test]
    fn a_symbol_with_no_sentence_is_listed_with_its_uses_only() {
        let notes = find_symbols(&page(&["Take x and y with x less than y."]));
        let x = note(&notes, "x").expect("x");
        assert_eq!((x.uses, x.meaning.as_deref()), (2, None));
        // "a" is a word here, not a symbol.
        assert!(note(&notes, "a").is_none());
    }

    #[test]
    fn a_condition_and_a_plain_statement_are_not_meanings() {
        let notes = find_symbols(&page(&["Here, where k is = 3, we see that m is large."]));
        assert_eq!(note(&notes, "k").and_then(|n| n.meaning.as_deref()), None);
        // Without "let" or "where", "m is large" is a statement, not a definition.
        assert_eq!(note(&notes, "m").and_then(|n| n.meaning.as_deref()), None);
    }

    #[test]
    fn a_long_meaning_is_cut_and_one_of_very_long_words_is_dropped() {
        let long = "word ".repeat(30);
        let notes = find_symbols(&page(&[&format!("Let q be {long}")]));
        let meaning = note(&notes, "q").and_then(|n| n.meaning.as_deref());
        assert_eq!(
            meaning.map(|text| text.split(' ').count()),
            Some(MAX_MEANING_WORDS)
        );
        let huge = "extraordinarily ".repeat(12);
        let notes = find_symbols(&page(&[&format!("Let q be {huge}")]));
        assert_eq!(note(&notes, "q").and_then(|n| n.meaning.as_deref()), None);
    }

    #[test]
    fn a_comma_inside_brackets_does_not_end_a_meaning() {
        let notes = find_symbols(&page(&["Let J be the open interval (0, 1), as before."]));
        assert_eq!(
            note(&notes, "J").and_then(|n| n.meaning.as_deref()),
            Some("the open interval (0, 1)")
        );
        // A bracket left open by the cut goes with what is in it.
        let notes = find_symbols(&page(&[
            "Let K be a subset of the metric space (X and more words here today",
        ]));
        assert_eq!(
            note(&notes, "K").and_then(|n| n.meaning.as_deref()),
            Some("a subset of the metric space")
        );
    }

    #[test]
    fn denote_by_takes_the_noun_after_the_article() {
        let notes = find_symbols(&page(&["We denote by S the set of solutions."]));
        assert_eq!(
            note(&notes, "S").and_then(|n| n.meaning.as_deref()),
            Some("the set of solutions")
        );
    }
}
