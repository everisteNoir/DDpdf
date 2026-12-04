//! Bookmarks that lost letters in the PDF itself.
//!
//! Some generators write a bookmark in PDFDocEncoding, which has none of the
//! letters Vietnamese needs, and drop them: "Lời nói đầu" is stored as "Li nói
//! u" and "Định lý" as "Ðinh lý". The text of the pages has the right words, so
//! a bookmark that is a poor copy of a title the document prints at the same
//! place (its table of contents, the headings found) gets that title back.

use crate::app::*;
use crate::math::structure::fold_with_origin;

/// A bookmark is taken for a copy of a title that has at least this share of
/// its letters.
const MIN_SHARE: f32 = 0.6;

/// Letters of PDFDocEncoding that stand for a Vietnamese one.
fn plain_letters(text: &str) -> Vec<char> {
    fold_with_origin(text)
        .0
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'ð' => 'd',
            'ı' => 'i',
            other => other,
        })
        .collect()
}

/// Whether `part` is `whole` with letters dropped.
fn is_subsequence(part: &[char], whole: &[char]) -> bool {
    let mut rest = whole.iter();
    part.iter().all(|c| rest.any(|other| other == c))
}

/// The title without the number that heads it ("1.2 Định lý" → "Định lý").
fn without_number(title: &str) -> &str {
    match title.split_once(char::is_whitespace) {
        Some((first, rest))
            if first.chars().any(|c| c.is_ascii_digit())
                && first.chars().all(|c| c.is_ascii_digit() || c == '.') =>
        {
            rest.trim_start()
        }
        _ => title,
    }
}

/// A letter that PDFDocEncoding does not have.
fn needs_unicode(c: char) -> bool {
    c.is_alphabetic() && u32::from(c) > 0xFF && c != 'ı'
}

/// The title among `candidates` that `bookmark` is a copy of, with letters
/// missing.
pub(super) fn repaired_title(bookmark: &str, candidates: &[&str]) -> Option<String> {
    if bookmark.chars().any(needs_unicode) {
        return None;
    }
    let short = plain_letters(bookmark);
    if short.len() < 3 {
        return None;
    }
    candidates.iter().find_map(|candidate| {
        let title = without_number(candidate).trim();
        let long = plain_letters(title);
        (title.chars().any(needs_unicode)
            && short.len() as f32 >= MIN_SHARE * long.len() as f32
            && short.len() <= long.len()
            && is_subsequence(&short, &long))
        .then(|| title.to_owned())
    })
}

impl DdPdfApp {
    /// `outline` with the titles that lost letters in the PDF put right from
    /// the text of the pages.
    pub(in crate::app) fn repair_lossy_bookmarks(
        &self,
        outline: Vec<OutlineEntry>,
    ) -> Vec<OutlineEntry> {
        // Only a document whose bookmarks show the loss ("Ðinh", "nghıa") is
        // looked at; the others keep their titles.
        if !outline
            .iter()
            .any(|entry| entry.title.chars().any(|c| matches!(c, 'Ð' | 'ð' | 'ı')))
        {
            return outline;
        }
        let Some(path) = self.document_path.as_ref() else {
            return outline;
        };
        let mut known = self.printed_contents().unwrap_or_default();
        known.extend(self.structure.contents(path));
        outline
            .into_iter()
            .map(|mut entry| {
                if let Some(page) = entry.page_index {
                    let near: Vec<&str> = known
                        .iter()
                        .filter(|other| {
                            other
                                .page_index
                                .is_some_and(|other| other.abs_diff(page) <= 1)
                        })
                        .map(|other| other.title.as_str())
                        .collect();
                    if let Some(title) = repaired_title(&entry.title, &near) {
                        entry.title = title;
                    }
                }
                entry
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_that_lost_its_vietnamese_letters_gets_them_back() {
        let candidates = [
            "1.1 Định lý Menelaus",
            "1.2 Mở rộng định lý Menelaus theo diện tích",
        ];
        assert_eq!(
            repaired_title("Ðinh lý Menelaus", &candidates).as_deref(),
            Some("Định lý Menelaus")
        );
        assert_eq!(
            repaired_title("M rng inh lý Menelaus theo din tích", &candidates).as_deref(),
            Some("Mở rộng định lý Menelaus theo diện tích")
        );
    }

    #[test]
    fn a_title_that_is_right_or_is_another_one_is_left_alone() {
        let candidates = ["1.1 Định lý Menelaus"];
        // Already has its letters.
        assert_eq!(repaired_title("Định lý Menelaus", &candidates), None);
        // Another title.
        assert_eq!(repaired_title("Ðinh lý Céva", &candidates), None);
        // Too little of it is left to say.
        assert_eq!(repaired_title("Mn", &candidates), None);
    }
}
