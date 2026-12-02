//! Engine-independent text matching. Backends supply each page's characters
//! and a way to look up a character's box; matching and hit shaping live here
//! so every engine produces identical search results for identical text.

use super::SearchHit;

pub(super) const MAX_SEARCH_HITS: usize = 2_000;

pub(super) struct SearchQuery {
    chars: Vec<char>,
    match_case: bool,
    whole_word: bool,
}

impl SearchQuery {
    /// Returns `None` for a blank query, which matches nothing.
    pub(super) fn new(query: &str, match_case: bool, whole_word: bool) -> Option<Self> {
        let query = query.trim();
        if query.is_empty() {
            return None;
        }
        let normalized = if match_case {
            query.to_owned()
        } else {
            query.to_lowercase()
        };
        Some(Self {
            chars: normalized.chars().collect(),
            match_case,
            whole_word,
        })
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
        // Keep a one-to-one character map for ordinary case folding. Characters whose
        // lowercase representation expands to multiple codepoints are retained as-is;
        // this avoids corrupting the geometry-to-text index mapping.
        let normalized_chars: Vec<char> = original_chars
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

        let query_chars = &self.chars;
        if query_chars.len() > normalized_chars.len() {
            return false;
        }

        for match_offset in 0..=normalized_chars.len() - query_chars.len() {
            if normalized_chars[match_offset..match_offset + query_chars.len()] != query_chars[..] {
                continue;
            }
            let match_end = match_offset + query_chars.len();
            if self.whole_word {
                let before_is_word =
                    match_offset > 0 && is_word_character(normalized_chars[match_offset - 1]);
                let after_is_word = match_end < normalized_chars.len()
                    && is_word_character(normalized_chars[match_end]);
                if before_is_word || after_is_word {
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
        let query = SearchQuery::new(query, match_case, whole_word).expect("non-blank query");
        let mut hits = Vec::new();
        query.search_page(
            3,
            &chars,
            |index| Some([index as f32 * 0.01, 0.1, index as f32 * 0.01 + 0.01, 0.12]),
            &mut hits,
        );
        hits
    }

    #[test]
    fn blank_query_matches_nothing() {
        assert!(SearchQuery::new("   ", false, false).is_none());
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
