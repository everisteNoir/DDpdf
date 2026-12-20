//! Recognising mathematical structure in extracted pages: sections and the
//! labelled statements of a text (definitions, theorems, proofs ...).
//!
//! Every item keeps where it was found, why it was taken for what it is, and
//! how sure that is. A guess is never presented as a fact: weak matches are
//! `Candidate`s that the reader can confirm, correct or hide.

mod contents;
mod detector;
mod graph;
mod labels;
mod pagination;
mod references;
mod spot;
mod symbols;

pub use self::contents::{place, ContentsEntry};
pub use self::detector::{detect_page, has_text};
pub use self::graph::{Basis, Citation, Graph, Loc, PageView, Resolution, Spot};
pub use self::labels::fold_with_origin;
#[cfg(test)]
pub use self::pagination::NumberKind;
pub use self::pagination::{infer_labels, printed_numbers, PrintedNumber};
pub use self::references::{
    find_references, is_chapter_label, settle_captions, PageReferences, Reference, Target,
};
pub use self::spot::{more_after, spot_at};
pub use self::symbols::SymbolNote;

#[cfg(test)]
pub use self::references::{Caption, EquationLabel};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Section,
    Definition,
    Axiom,
    Theorem,
    Lemma,
    Proposition,
    Corollary,
    Proof,
    Example,
    Remark,
    Exercise,
}

impl Kind {
    pub const ALL: [Self; 11] = [
        Self::Section,
        Self::Definition,
        Self::Axiom,
        Self::Theorem,
        Self::Lemma,
        Self::Proposition,
        Self::Corollary,
        Self::Proof,
        Self::Example,
        Self::Remark,
        Self::Exercise,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Section => "Section",
            Self::Definition => "Definition",
            Self::Axiom => "Axiom",
            Self::Theorem => "Theorem",
            Self::Lemma => "Lemma",
            Self::Proposition => "Proposition",
            Self::Corollary => "Corollary",
            Self::Proof => "Proof",
            Self::Example => "Example",
            Self::Remark => "Remark",
            Self::Exercise => "Exercise",
        }
    }
}

/// How sure the recognition is. The order is the strength.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// A heuristic guess that needs review.
    Low,
    /// Several signals agree but the label is incomplete.
    Medium,
    /// An explicit label and number where a statement starts.
    High,
}

/// How an item was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// A label such as "Theorem 2.1." at the start of a line.
    ExplicitLabel,
    /// A numbered heading in a larger type size.
    NumberedHeading,
    /// A numbered title in the running head of a page.
    RunningHead,
}

/// One recognised object of a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MathItem {
    pub kind: Kind,
    /// As printed: "Theorem 2.1", "Proof", "2.3 Groups".
    pub label: String,
    /// The number alone ("2.1"), when there is one.
    pub number: Option<String>,
    /// A parenthesised name after the number ("Lagrange").
    pub title: Option<String>,
    pub page: u32,
    /// `[left, top, right, bottom]` as fractions of the page.
    pub bounds: [f32; 4],
    pub confidence: Confidence,
    pub method: Method,
    /// The text the decision rests on.
    pub evidence: String,
    /// Nesting of a section (0 for a chapter, 1 for "2.", 2 for "2.3").
    pub depth: u8,
    /// The statement reaches the foot of the page with its sentence unfinished:
    /// it goes on at the head of the next page.
    #[serde(default)]
    pub open_end: bool,
}

impl MathItem {
    /// A name that stays the same when the page is analysed again: the same
    /// object at the same place has the same id, so corrections find it.
    pub fn id(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.label,
            self.page,
            (self.bounds[1] * 200.0).round() as i32,
            (self.bounds[0] * 50.0).round() as i32
        )
    }
}
