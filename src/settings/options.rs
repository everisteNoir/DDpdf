//! Reading layout, sidebar, theme and icon choices.

use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageLayout {
    #[default]
    Single,
    Facing,
    Book,
}

impl PageLayout {
    pub const ALL: [Self; 3] = [Self::Single, Self::Facing, Self::Book];

    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "Single page",
            Self::Facing => "Facing",
            Self::Book => "Book view",
        }
    }
}

/// How the margins of each page are trimmed for reading.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartMarginMode {
    /// Show the whole page.
    Off,
    /// Trim blank margins, keeping some padding around the content.
    #[default]
    Auto,
    /// Like Auto with less padding.
    Tight,
    /// Trim the margins the reader sets.
    Manual,
}

impl SmartMarginMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Auto, Self::Tight, Self::Manual];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Auto => "Auto",
            Self::Tight => "Tight",
            Self::Manual => "Manual",
        }
    }
}

/// Shows one column of two-column pages, filling the width.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnFocus {
    #[default]
    Off,
    Left,
    Right,
}

impl ColumnFocus {
    pub const ALL: [Self; 3] = [Self::Off, Self::Left, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Whole page",
            Self::Left => "Left column",
            Self::Right => "Right column",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarMode {
    #[default]
    Thumbnails,
    Outline,
    Favorites,
    Search,
    Attachments,
    Signatures,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTheme {
    #[default]
    Dark,
    Light,
}

impl UiTheme {
    pub const ALL: [Self; 2] = [Self::Dark, Self::Light];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

/// Visual layout style, independent from the Dark / Light colour mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiStyle {
    #[default]
    Modern,
    #[serde(rename = "classic_respect", alias = "classic_2010")]
    ClassicRespect,
}

impl UiStyle {
    pub const ALL: [Self; 2] = [Self::Modern, Self::ClassicRespect];

    pub fn label(self) -> &'static str {
        match self {
            Self::Modern => "Modern",
            Self::ClassicRespect => "Classic Respect",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppIconVariant {
    /// The primary crimson-and-black DDpdf dragon with an amber eye.
    #[default]
    Crimson,
    Obsidian,
    Ivory,
    Frost,
    Ember,
    Christmas,
}

impl AppIconVariant {
    pub const ALL: [Self; 6] = [
        Self::Crimson,
        Self::Obsidian,
        Self::Ivory,
        Self::Frost,
        Self::Ember,
        Self::Christmas,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Crimson => "Crimson (default)",
            Self::Obsidian => "Obsidian",
            Self::Ivory => "Ivory",
            Self::Frost => "Frost",
            Self::Ember => "Ember",
            Self::Christmas => "Christmas",
        }
    }
}
