//! Engine-independent text matching. Backends supply each page's characters
//! and a way to look up a character's box; matching and hit shaping live here
//! so every engine produces identical search results for identical text.

use super::SearchHit;
use crate::math::formula;

pub(super) const MAX_SEARCH_HITS: usize = 2_000;

/// What a search looks through.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchScope {
    /// All the text, matched as typed.
    #[default]
    All,
    /// Prose: matches that are not part of a formula.
    Text,
    /// Formulas: matched on their symbols, whatever the spelling (`ϵ`, `ε`
    /// and `\varepsilon`; `x²` and `x^2`), spaces ignored.
    Formulas,
}

pub(super) struct SearchQuery {
    chars: Vec<char>,
    match_case: bool,
    whole_word: bool,
    scope: SearchScope,
}

impl SearchQuery {
    /// Returns `None` for a blank query, which matches nothing.
    pub(super) fn new(
        query: &str,
        match_case: bool,
        whole_word: bool,
        scope: SearchScope,
    ) -> Option<Self> {
        let query = query.trim();
        if query.is_empty() {
            return None;
        }
        let chars = if scope == SearchScope::Formulas {
            formula::query(query, match_case)
        } else if match_case {
            query.chars().collect()
        } else {
            query.to_lowercase().chars().collect()
        };
        if chars.is_empty() {
            return None;
        }
        Some(Self {
            chars,
            match_case,
            whole_word,
            scope,
        })
    }

    /// The matches in a page's characters, as ranges of `original_chars`.
    fn matches(&self, original_chars: &[char]) -> Vec<(usize, usize)> {
        let (haystack, origin) = if self.scope == SearchScope::Formulas {
            formula::fold_with_origin(original_chars, self.match_case)
        } else {
            // Keep a one-to-one character map for ordinary case folding.
            // Characters whose lowercase expands to several codepoints are kept
            // as they are; this keeps the geometry-to-text index mapping intact.
            let folded = original_chars
                .iter()
                .map(|character| {
                    if self.match_case {
                        *character
                    } else {
                        let mut lower = character.to_lowercase();
                        let first = lower.next().unwrap_or(*character);
                        if lower.next().is_some() {
                            *character
                        } else {
                            first
                        }
                    }
                })
                .collect();
            (folded, (0..original_chars.len()).collect())
        };
        let query = &self.chars;
        let mut found = Vec::new();
        if query.len() > haystack.len() {
            return found;
        }
        for offset in 0..=haystack.len() - query.len() {
            if haystack[offset..offset + query.len()] != query[..] {
                continue;
            }
            let end = offset + query.len();
            // Whole words make no sense for symbols, which have no spaces.
            if self.whole_word && self.scope != SearchScope::Formulas {
                let before_is_word = offset > 0 && is_word_character(haystack[offset - 1]);
                let after_is_word = end < haystack.len() && is_word_character(haystack[end]);
                if before_is_word || after_is_word {
                    continue;
                }
            }
            found.push((origin[offset], origin[end - 1] + 1));
        }
        found
    }

    /// Appends this page's matches to `hits`. `glyph_bounds` receives an index
    /// into `original_chars` and is called only for matched characters, so a
    /// backend can fetch glyph boxes lazily. Returns `true` once the global hit
    /// limit is reached and the search should stop.
    pub(super) fn search_page(
        &self,
        page_index: usize,
        original_chars: &[char],
        glyph_bounds: impl Fn(usize) -> Option<[f32; 4]>,
        hits: &mut Vec<SearchHit>,
    ) -> bool {
        let matches = self.matches(original_chars);
        if matches.is_empty() {
            return false;
        }
        let math_lines = (self.scope != SearchScope::All).then(|| math_line_mask(original_chars));
        for (match_offset, match_end) in matches {
            if let Some(mask) = &math_lines {
                let region = &original_chars[match_offset..match_end];
                let in_formula =
                    mask[match_offset] || region.iter().any(|c| formula::is_math_symbol(*c));
                if in_formula != (self.scope == SearchScope::Formulas) {
                    continue;
                }
            }
            let preview_start = match_offset.saturating_sub(45);
            let preview_end = (match_end + 75).min(original_chars.len());
            let preview: String = original_chars[preview_start..preview_end]
                .iter()
                .copied()
                .collect();
            let matched_glyphs: Vec<Option<[f32; 4]>> =
                (match_offset..match_end).map(&glyph_bounds).collect();
            let bounds = merge_glyph_bounds(&matched_glyphs);
            hits.push(SearchHit {
                page_index,
                preview: preview.split_whitespace().collect::<Vec<_>>().join(" "),
                bounds,
            });
            if hits.len() >= MAX_SEARCH_HITS {
                return true;
            }
        }
        false
    }
}

/// For every character, whether it is on a line that is a formula.
fn math_line_mask(chars: &[char]) -> Vec<bool> {
    let mut mask = vec![false; chars.len()];
    let mut start = 0;
    while start < chars.len() {
        let end = chars[start..]
            .iter()
            .position(|c| *c == '\n')
            .map_or(chars.len(), |length| start + length);
        if formula::is_math_line(&chars[start..end]) {
            mask[start..end].fill(true);
        }
        start = end + 1;
    }
    mask
}

pub(super) fn merge_glyph_bounds(glyphs: &[Option<[f32; 4]>]) -> Vec<[f32; 4]> {
    let mut lines: Vec<[f32; 4]> = Vec::new();
    for bounds in glyphs.iter().flatten().copied() {
        if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
            continue;
        }
        let center_y = (bounds[1] + bounds[3]) * 0.5;
        if let Some(line) = lines.iter_mut().find(|line| {
            let line_center_y = (line[1] + line[3]) * 0.5;
            (center_y - line_center_y).abs() <= 0.012
        }) {
            line[0] = line[0].min(bounds[0]);
            line[1] = line[1].min(bounds[1]);
            line[2] = line[2].max(bounds[2]);
            line[3] = line[3].max(bounds[3]);
        } else {
            lines.push(bounds);
        }
    }
    lines
}

pub(super) fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, query: &str, match_case: bool, whole_word: bool) -> Vec<SearchHit> {
        let chars: Vec<char> = text.chars().collect();
        let query = SearchQuery::new(query, match_case, whole_word, SearchScope::All)
            .expect("non-blank query");
        let mut hits = Vec::new();
        query.search_page(
            3,
            &chars,
            |index| Some([index as f32 * 0.01, 0.1, index as f32 * 0.01 + 0.01, 0.12]),
            &mut hits,
        );
        hits
    }

    fn run_in(text: &str, query: &str, scope: SearchScope) -> Vec<SearchHit> {
        let chars: Vec<char> = text.chars().collect();
        let query = SearchQuery::new(query, false, false, scope).expect("non-blank query");
        let mut hits = Vec::new();
        query.search_page(
            1,
            &chars,
            |index| Some([index as f32 * 0.01, 0.1, index as f32 * 0.01 + 0.01, 0.12]),
            &mut hits,
        );
        hits
    }

    #[test]
    fn formulas_match_on_symbols_whatever_the_spelling() {
        let text = "Take ϵ > 0 and note that x² + y² = 1 holds.";
        assert_eq!(
            run_in(text, r"\varepsilon>0", SearchScope::Formulas).len(),
            1
        );
        let hits = run_in(text, "x^2 + y^2", SearchScope::Formulas);
        assert_eq!(hits.len(), 1);
        // The box covers the matched characters only: from "x" to the second "²".
        let [x0, _, x1, _] = hits[0].bounds[0];
        assert!(
            (x0 - 0.25).abs() < 1e-6 && (x1 - 0.32).abs() < 1e-6,
            "{x0} {x1}"
        );
        // The preview shows the text as it is in the document.
        assert!(hits[0].preview.contains("x² + y²"));
        // Ordinary search does not fold the spellings.
        assert!(run_in(text, "x^2", SearchScope::All).is_empty());
    }

    #[test]
    fn scopes_split_formulas_from_prose() {
        let text = "x = 1
The point x is where the sequence starts.";
        assert_eq!(run_in(text, "x", SearchScope::All).len(), 2);
        let formulas = run_in(text, "x", SearchScope::Formulas);
        assert_eq!(formulas.len(), 1);
        assert!(formulas[0].preview.starts_with("x = 1"));
        let prose = run_in(text, "x", SearchScope::Text);
        assert_eq!(prose.len(), 1);
        // A symbol inside a sentence is a formula, whatever the line is.
        let sentence = "Choose ε > 0 small enough for the argument to work.";
        assert_eq!(run_in(sentence, "ε", SearchScope::Formulas).len(), 1);
        assert!(run_in(sentence, "ε", SearchScope::Text).is_empty());
    }

    #[test]
    fn blank_query_matches_nothing() {
        assert!(SearchQuery::new("   ", false, false, SearchScope::All).is_none());
    }

    #[test]
    fn case_insensitive_match_reports_page_and_merged_line_box() {
        let hits = run("Hello dragon world", "DRAGON", false, false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 3);
        assert_eq!(hits[0].bounds.len(), 1);
        let [x0, _, x1, _] = hits[0].bounds[0];
        assert!((x0 - 0.06).abs() < 1e-6 && (x1 - 0.12).abs() < 1e-6);
    }

    #[test]
    fn match_case_and_whole_word_filter_hits() {
        assert!(run("Dragon", "dragon", true, false).is_empty());
        assert!(run("dragons", "dragon", false, true).is_empty());
        assert_eq!(run("a dragon.", "dragon", false, true).len(), 1);
    }
}
