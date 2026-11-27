use crate::color::ColorMode;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub color_mode: ColorMode,
    pub preserve_color_pixels: bool,
    pub custom_text_rgb: [u8; 3],
    pub custom_background_rgb: [u8; 3],
    pub zoom: f32,
    pub fit_width: bool,
    pub fit_page: bool,
    pub layout: PageLayout,
    pub continuous: bool,
    pub facing_step_one: bool,
    pub manga_mode: bool,
    pub fit_height: bool,
    pub rotation_quarters: u8,
    pub auto_rotate_wide_pages: bool,
    pub mirror_pages: bool,
    pub show_sidebar: bool,
    pub sidebar_mode: SidebarMode,
    pub recent_files: Vec<String>,
    pub favorites: Vec<FavoritePage>,
    pub session_files: Vec<String>,
    pub active_session_file: Option<String>,
    pub page_states: Vec<DocumentPageState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoritePage {
    pub path: String,
    pub page_index: usize,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentPageState {
    pub path: String,
    pub page_index: usize,
    /// Last ScrollArea offset in logical points. Added with a default so older
    /// settings.json files remain backwards-compatible.
    #[serde(default)]
    pub scroll_offset: [f32; 2],
    /// Normalized vertical position within the top visible continuous row.
    /// This survives viewport and zoom changes better than a raw point offset.
    #[serde(default)]
    pub continuous_row_fraction: Option<f32>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            color_mode: ColorMode::Original,
            preserve_color_pixels: true,
            custom_text_rgb: [35, 38, 44],
            custom_background_rgb: [245, 240, 226],
            zoom: 1.0,
            fit_width: true,
            fit_page: false,
            layout: PageLayout::Single,
            continuous: false,
            facing_step_one: false,
            manga_mode: false,
            fit_height: false,
            rotation_quarters: 0,
            auto_rotate_wide_pages: false,
            mirror_pages: false,
            show_sidebar: true,
            sidebar_mode: SidebarMode::Thumbnails,
            recent_files: Vec::new(),
            favorites: Vec::new(),
            session_files: Vec::new(),
            active_session_file: None,
            page_states: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        settings_path()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = settings_path() else {
            return Err("Could not determine an application config directory".to_owned());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create settings directory: {error}"))?;
        }
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|error| format!("Could not serialize settings: {error}"))?;
        fs::write(path, bytes).map_err(|error| format!("Could not save settings: {error}"))
    }
}

fn settings_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "DarkDragon", "DDpdf")
        .map(|directories| directories.config_dir().join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::DocumentPageState;

    #[test]
    fn legacy_page_state_without_scroll_offset_remains_readable() {
        let state: DocumentPageState =
            serde_json::from_str(r#"{"path":"C:/docs/legacy.pdf","page_index":17}"#)
                .expect("legacy document page state should deserialize");

        assert_eq!(state.page_index, 17);
        assert_eq!(state.scroll_offset, [0.0, 0.0]);
        assert_eq!(state.continuous_row_fraction, None);
    }

    #[test]
    fn document_page_state_round_trips_scroll_position() {
        let state = DocumentPageState {
            path: "C:/docs/current.pdf".to_owned(),
            page_index: 23,
            scroll_offset: [12.5, 840.25],
            continuous_row_fraction: Some(0.375),
        };
        let encoded = serde_json::to_string(&state).expect("state should serialize");
        let decoded: DocumentPageState =
            serde_json::from_str(&encoded).expect("state should deserialize");

        assert_eq!(decoded.page_index, state.page_index);
        assert_eq!(decoded.scroll_offset, state.scroll_offset);
        assert_eq!(
            decoded.continuous_row_fraction,
            state.continuous_row_fraction
        );
    }
}
