//! Full-document text search.

use super::*;

pub(super) fn search_document(
    document: &PdfDocument<'_>,
    query: &str,
    match_case: bool,
    whole_word: bool,
) -> Vec<SearchHit> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }

    let normalized_query = if match_case {
        query.to_owned()
    } else {
        query.to_lowercase()
    };
    let query_chars: Vec<char> = normalized_query.chars().collect();
    let mut hits: Vec<SearchHit> = Vec::new();

    for page_index in 0..usize::from(document.pages().len()) {
        let Ok(page_number) = u16::try_from(page_index) else {
            break;
        };
        let Ok(page) = document.pages().get(page_number) else {
            continue;
        };
        let Ok(page_text) = page.text() else {
            continue;
        };

        let page_width = page.width().value.max(1.0);
        let page_height = page.height().value.max(1.0);
        // Glyph boxes cost a PDFium call each, so collect only the text and each
        // character's PDFium index here; boxes are fetched for matches only.
        let chars = page_text.chars();
        let mut original_chars = Vec::new();
        let mut char_indices = Vec::new();
        for character in chars.iter() {
            let Some(value) = character.unicode_char() else {
                continue;
            };
            original_chars.push(value);
            char_indices.push(character.index());
        }
        let glyph_bounds = |index: PdfPageTextCharIndex| -> Option<[f32; 4]> {
            let character = chars.get(index).ok()?;
            let rect = character
                .tight_bounds()
                .or_else(|_| character.loose_bounds())
                .ok()?;
            Some([
                (rect.left().value / page_width).clamp(0.0, 1.0),
                (1.0 - rect.top().value / page_height).clamp(0.0, 1.0),
                (rect.right().value / page_width).clamp(0.0, 1.0),
                (1.0 - rect.bottom().value / page_height).clamp(0.0, 1.0),
            ])
        };

        // Keep a one-to-one character map for ordinary case folding. Characters whose
        // lowercase representation expands to multiple codepoints are retained as-is;
        // this avoids corrupting the geometry-to-text index mapping.
        let normalized_chars: Vec<char> = original_chars
            .iter()
            .map(|character| {
                if match_case {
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

        if query_chars.len() > normalized_chars.len() {
            continue;
        }

        for match_offset in 0..=normalized_chars.len() - query_chars.len() {
            if normalized_chars[match_offset..match_offset + query_chars.len()] != query_chars {
                continue;
            }
            let match_end = match_offset + query_chars.len();
            if whole_word {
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
            let matched_glyphs: Vec<Option<[f32; 4]>> = char_indices[match_offset..match_end]
                .iter()
                .map(|index| glyph_bounds(*index))
                .collect();
            let bounds = merge_glyph_bounds(&matched_glyphs);
            hits.push(SearchHit {
                page_index,
                preview: preview.split_whitespace().collect::<Vec<_>>().join(" "),
                bounds,
            });
            if hits.len() >= 2_000 {
                return hits;
            }
        }
    }
    hits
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
