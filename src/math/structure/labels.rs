//! The words that introduce a statement, in English and Vietnamese.

use super::Kind;

/// Lower-case text with the accents of Vietnamese removed and runs of white
/// space made one space, so a label is found however the PDF encodes its
/// letters (a precomposed "ị" or "i" with a combining dot) and even when an
/// accent was lost. `origin[i]` is the index, in characters of `text`, that
/// folded character `i` came from.
pub fn fold_with_origin(text: &str) -> (String, Vec<usize>) {
    let mut folded = String::new();
    let mut origin = Vec::new();
    for (index, character) in text.chars().enumerate() {
        let Some(base) = fold_char(character) else {
            continue;
        };
        if base.is_whitespace() {
            if folded.ends_with(' ') || folded.is_empty() {
                continue;
            }
            folded.push(' ');
        } else {
            folded.push(base);
        }
        origin.push(index);
    }
    (folded, origin)
}

fn fold_char(character: char) -> Option<char> {
    // Combining diacritical marks.
    if ('\u{0300}'..='\u{036F}').contains(&character) {
        return None;
    }
    if character.is_ascii() {
        return Some(character.to_ascii_lowercase());
    }
    const GROUPS: [(&str, char); 7] = [
        ("àáạảãâầấậẩẫăằắặẳẵ", 'a'),
        ("èéẹẻẽêềếệểễ", 'e'),
        ("ìíịỉĩ", 'i'),
        ("òóọỏõôồốộổỗơờớợởỡ", 'o'),
        ("ùúụủũưừứựửữ", 'u'),
        ("ỳýỵỷỹ", 'y'),
        ("đ", 'd'),
    ];
    let lower = character.to_lowercase().next().unwrap_or(character);
    for (group, base) in GROUPS {
        if group.contains(lower) {
            return Some(base);
        }
    }
    Some(lower)
}

/// Folded keywords of each kind.
const KEYWORDS: [(Kind, &[&str]); 10] = [
    (Kind::Definition, &["definition", "dinh nghia", "def."]),
    (Kind::Axiom, &["axiom", "tien de"]),
    (Kind::Theorem, &["theorem", "dinh ly", "thm."]),
    (Kind::Lemma, &["lemma", "bo de"]),
    (Kind::Proposition, &["proposition", "menh de", "prop."]),
    (Kind::Corollary, &["corollary", "he qua", "cor."]),
    (Kind::Proof, &["proof", "chung minh"]),
    (Kind::Example, &["example", "vi du"]),
    (Kind::Remark, &["remark", "nhan xet", "chu y"]),
    (Kind::Exercise, &["exercise", "bai tap"]),
];

/// The kind introduced by the folded text, and how many folded characters the
/// keyword takes. The keyword must end the word.
pub fn keyword_at_start(folded: &str) -> Option<(Kind, usize)> {
    for (kind, words) in KEYWORDS {
        for word in words {
            if let Some(rest) = folded.strip_prefix(word) {
                let ends_word = word.ends_with('.')
                    || rest
                        .chars()
                        .next()
                        .is_none_or(|next| !next.is_alphanumeric());
                if ends_word {
                    return Some((kind, word.chars().count()));
                }
            }
        }
    }
    None
}

/// Folded plural keywords: "Lemmas 1.4 and 1.5". Exercises and examples are
/// left out: "Exercises 3.1" is the heading of a set of them.
const PLURAL_KEYWORDS: [(Kind, &[&str]); 6] = [
    (Kind::Definition, &["definitions", "defs."]),
    (Kind::Axiom, &["axioms"]),
    (Kind::Theorem, &["theorems", "thms."]),
    (Kind::Lemma, &["lemmas", "lemmata"]),
    (Kind::Proposition, &["propositions", "props."]),
    (Kind::Corollary, &["corollaries", "cors."]),
];

/// The kind a plural keyword at the start of the folded text names, and how
/// many characters it takes.
pub fn plural_keyword_at_start(folded: &str) -> Option<(Kind, usize)> {
    for (kind, words) in PLURAL_KEYWORDS {
        for word in words {
            if let Some(rest) = folded.strip_prefix(word) {
                let ends_word = word.ends_with('.')
                    || rest
                        .chars()
                        .next()
                        .is_none_or(|next| !next.is_alphanumeric());
                if ends_word {
                    return Some((kind, word.chars().count()));
                }
            }
        }
    }
    None
}

/// Every folded keyword of every kind.
pub fn keyword_words() -> impl Iterator<Item = &'static str> {
    KEYWORDS.iter().flat_map(|(_, words)| words.iter().copied())
}

/// Words that start a heading rather than a statement (folded).
pub const HEADING_WORDS: [&str; 4] = ["chapter", "chuong", "appendix", "phu luc"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_are_removed_in_every_encoding() {
        let fold = |text: &str| fold_with_origin(text).0;
        assert_eq!(fold("Định lý"), "dinh ly");
        // "i" + combining dot below, "y" + combining acute.
        assert_eq!(fold("Đi\u{0323}nh ly\u{0301}"), "dinh ly");
        assert_eq!(fold("Chứng  minh"), "chung minh");
        assert_eq!(fold("Bổ đề"), "bo de");
    }

    #[test]
    fn folded_characters_point_back_to_the_text() {
        let (folded, origin) = fold_with_origin("Đi\u{0323}nh ly");
        assert_eq!(folded, "dinh ly");
        // The combining dot (index 2) was dropped, so "n" came from index 3.
        assert_eq!(origin[2], 3);
    }

    #[test]
    fn plural_keywords_name_the_kind() {
        assert_eq!(
            plural_keyword_at_start("lemmas 1 and 2"),
            Some((Kind::Lemma, 6))
        );
        assert_eq!(
            plural_keyword_at_start("corollaries 2"),
            Some((Kind::Corollary, 11))
        );
        assert_eq!(plural_keyword_at_start("thms. 1"), Some((Kind::Theorem, 5)));
        assert_eq!(plural_keyword_at_start("lemma 1"), None);
        assert_eq!(plural_keyword_at_start("exercises 3.1"), None);
        assert_eq!(plural_keyword_at_start("lemmasx"), None);
    }

    #[test]
    fn a_keyword_must_end_the_word() {
        assert_eq!(keyword_at_start("theorem 2.1"), Some((Kind::Theorem, 7)));
        assert_eq!(keyword_at_start("theorems follow"), None);
        assert_eq!(keyword_at_start("proof."), Some((Kind::Proof, 5)));
        assert_eq!(keyword_at_start("proofreading"), None);
        assert_eq!(keyword_at_start("thm. 3"), Some((Kind::Theorem, 4)));
        assert_eq!(keyword_at_start("dinh ly 1"), Some((Kind::Theorem, 7)));
    }
}
