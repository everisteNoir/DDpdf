//! Mathematical document analysis, built on text and geometry the PDF
//! backend hands over as owned data. Nothing here holds an engine handle.
//!
//! This first stage only extracts: glyphs become spans, lines and blocks in
//! reading order (see `extract`). It is not tied to any view of the document.

mod extract;
pub mod formula;
mod model;
pub mod structure;

pub use self::extract::build_page;
pub use self::model::{
    ExtractedPage, ExtractionStatus, FontInfo, GlyphText, RawGlyph, TextBlock, TextLine,
};
