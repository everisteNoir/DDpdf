//! Owned data produced by extraction. Coordinates are page points with the
//! origin at the top left, like the rest of the page geometry.

/// What was found on a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractionStatus {
    /// The page has a text layer and all of it was read.
    Complete,
    /// The page shows no text: blank, or an image such as a scan.
    NoText,
    /// The page has more glyphs than a page of text can have; the first ones
    /// were kept.
    Truncated,
}

/// A font used on a page, as far as the engine tells.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontInfo {
    /// PostScript name, for example `CMBX10`.
    pub name: Option<String>,
    /// 100 to 900; 400 is regular and 700 bold.
    pub weight: Option<u16>,
    pub italic: bool,
}

/// The Unicode text of one glyph. Nearly every glyph is one character, which
/// is kept inline: a page has tens of thousands of glyphs and a heap string
/// for each cost time to make and memory to keep.
#[derive(Debug, Clone, PartialEq)]
pub enum GlyphText {
    Char(char),
    Text(Box<str>),
}

impl GlyphText {
    /// `None` for empty text, which has no glyph to show.
    pub fn new(text: String) -> Option<Self> {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (None, _) => None,
            (Some(only), None) => Some(Self::Char(only)),
            _ => Some(Self::Text(text.into_boxed_str())),
        }
    }

    pub fn chars(&self) -> GlyphChars<'_> {
        match self {
            Self::Char(character) => GlyphChars::One(Some(*character)),
            Self::Text(text) => GlyphChars::Many(text.chars()),
        }
    }

    pub fn starts_with_whitespace(&self) -> bool {
        self.chars().next().is_some_and(char::is_whitespace)
    }

    pub fn is_blank(&self) -> bool {
        self.chars().all(char::is_whitespace)
    }
}

impl From<&str> for GlyphText {
    fn from(text: &str) -> Self {
        Self::new(text.to_owned()).unwrap_or(Self::Char(' '))
    }
}

pub enum GlyphChars<'a> {
    One(Option<char>),
    Many(std::str::Chars<'a>),
}

impl Iterator for GlyphChars<'_> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        match self {
            Self::One(character) => character.take(),
            Self::Many(chars) => chars.next(),
        }
    }
}

/// One glyph as the engine reports it, in content-stream order.
#[derive(Debug, Clone, PartialEq)]
pub struct RawGlyph {
    pub text: GlyphText,
    /// `[left, top, right, bottom]`.
    pub bounds: [f32; 4],
    /// Font size in points.
    pub size: f32,
    /// Index into the page's fonts, when the engine knows the font.
    pub font: Option<u16>,
}

/// Consecutive characters of one line in one font and size.
#[derive(Debug, Clone, PartialEq)]
pub struct TextSpan {
    pub text: String,
    pub bounds: [f32; 4],
    pub font_size: f32,
    pub font: Option<u16>,
    /// Where each character of `text` starts and ends, left to right.
    pub edges: Vec<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub line_id: u32,
    pub bounds: [f32; 4],
    pub spans: Vec<TextSpan>,
}

impl TextLine {
    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }
}

/// A run of lines that belong together (a paragraph, a heading, a display).
#[derive(Debug, Clone, PartialEq)]
pub struct TextBlock {
    pub block_id: u32,
    pub bounds: [f32; 4],
    pub lines: Vec<TextLine>,
    /// Position in the page's reading order, from 0.
    pub reading_order: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedPage {
    pub page_index: u32,
    pub page_width: f32,
    pub page_height: f32,
    /// In reading order.
    pub blocks: Vec<TextBlock>,
    pub fonts: Vec<FontInfo>,
    pub status: ExtractionStatus,
}
