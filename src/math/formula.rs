//! Mathematical text for search: the many spellings of one symbol folded
//! into one, TeX names for the symbols a reader types, and a guess at which
//! lines of a page are formulas.
//!
//! Folding is surface normalisation, nothing more: it makes `ϵ`, `ε` and
//! `\varepsilon` the same token, and `x²`, `x^2` and `x2` the same text (a PDF
//! draws a superscript as a raised glyph, so the extracted text has no
//! `^`). It never claims two different formulas are equal.

/// The folded form of a character, or `None` when it is only spacing.
pub fn fold(c: char) -> Option<char> {
    let folded = match c {
        c if c.is_whitespace() => return None,
        '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{00AD}' | '\u{FEFF}' => return None,
        // Dashes and minus signs.
        '\u{2212}' | '\u{2010}'..='\u{2015}' | '\u{FE63}' | '\u{FF0D}' => '-',
        '\u{2217}' | '\u{204E}' => '*',
        '\u{2022}' | '\u{2219}' | '\u{22C5}' | '\u{00B7}' => '·',
        '\u{2215}' | '\u{2044}' => '/',
        '\u{2A7D}' => '\u{2264}',
        '\u{2A7E}' => '\u{2265}',
        '\u{2032}' | '\'' | '\u{2019}' => '\u{2032}',
        // Variant Greek letters.
        '\u{03F5}' => 'ε',
        '\u{03D1}' => 'θ',
        '\u{03D5}' => 'φ',
        '\u{03F1}' => 'ρ',
        '\u{03D6}' => 'π',
        '\u{03F0}' => 'κ',
        '\u{03C2}' => 'σ',
        // Superscript and subscript digits are the digits.
        '\u{00B2}' => '2',
        '\u{00B3}' => '3',
        '\u{00B9}' => '1',
        '\u{2070}' => '0',
        '\u{2074}'..='\u{2079}' => digit(c as u32 - 0x2074 + 4),
        '\u{2080}'..='\u{2089}' => digit(c as u32 - 0x2080),
        '\u{207A}' | '\u{208A}' => '+',
        '\u{207B}' | '\u{208B}' => '-',
        '\u{2071}' => 'i',
        '\u{207F}' => 'n',
        '\u{210E}' => 'h',
        c if (0x1D400..=0x1D7FF).contains(&(c as u32)) => alphanumeric(c)?,
        c => c,
    };
    Some(folded)
}

fn digit(value: u32) -> char {
    char::from_digit(value, 10).unwrap_or('0')
}

/// A mathematical alphanumeric (italic x, bold A, double-struck N, italic
/// Greek ...) as the plain letter or digit it stands for.
fn alphanumeric(c: char) -> Option<char> {
    let offset = c as u32 - 0x1D400;
    Some(match offset {
        // Latin: styles of 52 letters each, up to the Greek block.
        0..=0x2A3 => {
            let index = offset % 52;
            char::from_u32(if index < 26 {
                'A' as u32 + index
            } else {
                'a' as u32 + index - 26
            })?
        }
        0x2A4 => 'ı',
        0x2A5 => 'ȷ',
        // Greek: styles of 58 characters each, from U+1D6A8.
        0x2A8..=0x3CB => {
            let index = (offset - 0x2A8) % 58;
            match index {
                0..=16 => char::from_u32(0x391 + index)?,
                17 => 'Θ',
                18..=24 => char::from_u32(0x3A3 + index - 18)?,
                25 => '∇',
                26..=50 => char::from_u32(0x3B1 + index - 26)?,
                51 => '∂',
                52 => 'ε',
                53 => 'θ',
                54 => 'κ',
                55 => 'φ',
                56 => 'ρ',
                _ => 'π',
            }
        }
        // Digits: styles of ten.
        0x3CE..=0x3FF => digit((offset - 0x3CE) % 10),
        _ => return None,
    })
}

/// Text for the interface, whose font lacks mathematical alphanumerics and
/// double-struck letters: they become the plain letters they stand for.
pub fn readable(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'ℂ' => 'C',
            'ℕ' => 'N',
            'ℙ' => 'P',
            'ℚ' => 'Q',
            'ℝ' => 'R',
            'ℤ' => 'Z',
            'ℎ' => 'h',
            c if (0x1D400..=0x1D7FF).contains(&(c as u32)) => alphanumeric(c).unwrap_or(c),
            c => c,
        })
        .collect()
}

/// The characters of `text` folded, and for each one the index in `text`
/// it came from.
pub fn fold_with_origin(text: &[char], match_case: bool) -> (Vec<char>, Vec<usize>) {
    let mut folded = Vec::with_capacity(text.len());
    let mut origin = Vec::with_capacity(text.len());
    for (index, c) in text.iter().enumerate() {
        let Some(c) = fold(*c) else { continue };
        folded.push(if match_case { c } else { lower(c) });
        origin.push(index);
    }
    (folded, origin)
}

fn lower(c: char) -> char {
    let mut lowered = c.to_lowercase();
    match (lowered.next(), lowered.next()) {
        (Some(first), None) => first,
        _ => c,
    }
}

/// A query as a reader types it, folded like the text: TeX commands become
/// their symbols, braces and the `^` and `_` of TeX disappear.
pub fn query(text: &str, match_case: bool) -> Vec<char> {
    let mut symbols = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '\\' {
            symbols.push(chars[index]);
            index += 1;
            continue;
        }
        let start = index + 1;
        let mut end = start;
        while end < chars.len() && chars[end].is_ascii_alphabetic() {
            end += 1;
        }
        let name: String = chars[start..end].iter().collect();
        index = end.max(start + usize::from(end == start));
        if name == "mathbb" {
            // \mathbb{R}: the double-struck letter.
            if let Some(letter) = chars.get(end + 1).filter(|_| chars.get(end) == Some(&'{')) {
                symbols.push(blackboard(*letter));
                index = end + 2;
            }
            continue;
        }
        if name.is_empty() {
            // "\\" or "\," : spacing.
            continue;
        }
        if let Some(symbol) = command(&name) {
            symbols.push_str(symbol);
        } else if !FORMATTING.contains(&name.as_str()) {
            // An unknown command stays as its letters: "\foo" finds "foo".
            symbols.push_str(&name);
        }
    }
    let kept: Vec<char> = symbols
        .chars()
        .filter(|c| !matches!(c, '{' | '}' | '^' | '_'))
        .collect();
    fold_with_origin(&kept, match_case).0
}

/// Commands that only style what follows.
const FORMATTING: [&str; 7] = [
    "mathrm",
    "mathit",
    "mathbf",
    "left",
    "right",
    "text",
    "operatorname",
];

fn blackboard(letter: char) -> char {
    match letter {
        'R' => 'ℝ',
        'C' => 'ℂ',
        'N' => 'ℕ',
        'Z' => 'ℤ',
        'Q' => 'ℚ',
        'P' => 'ℙ',
        'H' => 'ℍ',
        other => other,
    }
}

fn command(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" | "varkappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" | "varpi" => "π",
        "rho" | "varrho" => "ρ",
        "sigma" | "varsigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "le" | "leq" | "leqslant" => "≤",
        "ge" | "geq" | "geqslant" => "≥",
        "ne" | "neq" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "∼",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "supset" => "⊃",
        "supseteq" => "⊇",
        "cup" => "∪",
        "cap" => "∩",
        "emptyset" | "varnothing" => "∅",
        "infty" => "∞",
        "to" | "rightarrow" => "→",
        "leftarrow" | "gets" => "←",
        "mapsto" => "↦",
        "Rightarrow" | "implies" => "⇒",
        "Leftrightarrow" | "iff" => "⇔",
        "partial" => "∂",
        "nabla" => "∇",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "oint" => "∮",
        "sqrt" => "√",
        "pm" => "±",
        "mp" => "∓",
        "times" => "×",
        "cdot" => "·",
        "forall" => "∀",
        "exists" => "∃",
        "neg" | "lnot" => "¬",
        "wedge" | "land" => "∧",
        "vee" | "lor" => "∨",
        "ell" => "ℓ",
        "hbar" => "ℏ",
        "angle" => "∠",
        "perp" => "⊥",
        "mid" => "∣",
        "circ" => "∘",
        "ldots" | "dots" | "cdots" => "…",
        _ => return None,
    })
}

/// A character that is mathematics rather than prose: operators, relations,
/// arrows, Greek and mathematical alphanumerics, sub- and superscripts, and
/// the few ASCII signs that only formulas use.
pub fn is_math_symbol(c: char) -> bool {
    matches!(
        c,
        '=' | '<' | '>' | '+' | '±' | '×' | '÷' | '¬' | '√' | '∑' | '∏' | '∫'
    ) || matches!(c as u32,
            0x0370..=0x03FF       // Greek
            | 0x2070..=0x209F     // super- and subscripts
            | 0x2100..=0x214F     // letterlike: ℝ ℂ ℓ ℏ
            | 0x2190..=0x21FF     // arrows
            | 0x2200..=0x22FF     // mathematical operators
            | 0x27C0..=0x27EF
            | 0x2980..=0x2AFF
            | 0x1D400..=0x1D7FF)
}

/// Whether a line of text is a display formula or close to one: a line made
/// of symbols, not of words. Inline formulas inside sentences are found by
/// their own symbols instead.
pub fn is_math_line(line: &[char]) -> bool {
    let (mut visible, mut symbols) = (0_usize, 0_usize);
    for c in line.iter().filter(|c| !c.is_whitespace()) {
        visible += 1;
        symbols += usize::from(is_math_symbol(*c));
    }
    (symbols >= 2 && symbols * 4 >= visible) || (symbols >= 1 && visible <= 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folded(text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        fold_with_origin(&chars, true).0.into_iter().collect()
    }

    #[test]
    fn spellings_of_one_symbol_fold_together() {
        assert_eq!(folded("ϵ > 0"), folded("ε>0"));
        assert_eq!(folded("a − b"), "a-b");
        assert_eq!(folded("x²"), "x2");
        assert_eq!(folded("𝑥 + 𝑦"), "x+y");
        assert_eq!(folded("𝜀"), "ε");
        assert_eq!(folded("𝛼"), "α");
        assert_eq!(folded("𝟐"), "2");
        assert_eq!(folded("f′"), folded("f'"));
    }

    #[test]
    fn a_query_in_tex_matches_the_symbols() {
        let text = |q: &str| query(q, true).into_iter().collect::<String>();
        assert_eq!(text(r"\varepsilon > 0"), "ε>0");
        assert_eq!(text("x^2 + y^2"), "x2+y2");
        assert_eq!(text(r"x \in \mathbb{R}"), "x∈ℝ");
        assert_eq!(text(r"a \leq b"), "a≤b");
        assert_eq!(text(r"\frac{1}{2}"), "frac12");
        assert_eq!(text(r"\left( x \right)"), "(x)");
    }

    #[test]
    fn display_text_uses_plain_letters() {
        assert_eq!(readable("𝑓(𝑥) ∈ ℝ, 𝟐"), "f(x) ∈ R, 2");
    }

    #[test]
    fn origins_point_back_to_the_text() {
        let chars: Vec<char> = "a  = b".chars().collect();
        let (folded, origin) = fold_with_origin(&chars, true);
        assert_eq!(folded, vec!['a', '=', 'b']);
        assert_eq!(origin, vec![0, 3, 5]);
    }

    #[test]
    fn lines_of_symbols_are_formulas_and_sentences_are_not() {
        let line = |s: &str| is_math_line(&s.chars().collect::<Vec<_>>());
        assert!(line("f(x) = ∑ aₙ xⁿ  ≤ 1"));
        assert!(line("x ∈ A"));
        assert!(!line("We say that the sequence converges when n is large"));
        assert!(!line(
            "Let x = 1 be the first point of the long sequence of reals"
        ));
    }
}
