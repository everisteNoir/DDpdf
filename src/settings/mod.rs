//! User preferences and per-window session state, stored as JSON in the
//! platform configuration directory.

mod options;
mod session;
mod shortcuts;

use crate::color::ColorMode;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use self::options::{
    AnalysisWorkload, AppIconVariant, PageLayout, SidebarMode, SmartMarginMode, UiStyle, UiTheme,
};
pub use self::session::{
    any_session_window_in_use, claim_session_window, load_session_window, load_session_windows,
    new_session_window_id, post_open_request, remove_session_window, save_session_window,
    take_open_requests, withdraw_open_request, SessionClaim, SessionTabState, SessionWindowState,
    SESSION_WINDOW_ARGUMENT,
};
pub use self::shortcuts::{ShortcutAction, ShortcutBinding, ShortcutKey};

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
    // Application preferences added with serde defaults for old settings.json files.
    pub app_icon_path: Option<String>,
    pub app_icon_variant: AppIconVariant,
    pub use_system_filename_font: bool,
    pub ui_scale: f32,
    pub interface_style: UiStyle,
    pub interface_theme: UiTheme,
    pub restore_last_session: bool,
    pub shortcuts: Vec<ShortcutBinding>,
    /// 0-100: how readily cached page bitmaps are released as system memory
    /// fills up (0 = only the fixed cache limits, 100 = keep as little as possible).
    pub memory_saving: u8,
    /// The reading dock was collapsed to page navigation by the user.
    pub dock_collapsed: bool,
    /// The sidebar was collapsed to its icon rail by the user.
    pub sidebar_collapsed: bool,
    /// The collapsed dock was moved into the sidebar rail.
    pub dock_in_sidebar: bool,
    /// Width of the Settings panel's content, set by dragging its edge.
    pub settings_panel_width: f32,
    /// Width of the sidebar's text panels (contents, search, ...), set by dragging its edge.
    pub sidebar_panel_width: f32,
    /// Smart Margin: how each page's margins are trimmed (display only).
    pub smart_margin: SmartMarginMode,
    /// Space kept around trimmed content, as a share of the content's width.
    pub content_padding: f32,
    /// Fit-to-width uses the trimmed content; off trims only top and bottom.
    pub fit_content_width: bool,
    /// One margin box for the whole document, with per-page growth.
    pub document_wide_margin: bool,
    /// Keep headers, footers and page numbers inside the trimmed page.
    pub preserve_header_footer: bool,
    /// Manual margins to remove as shares of the page: left, top, right, bottom.
    pub manual_margins: [f32; 4],
    /// Extra raster resolution at low zoom so hairlines survive being scaled down.
    pub fine_stroke_preservation: bool,
    /// Render again at full quality once zooming stops.
    pub high_quality_zoom: bool,
    /// Render the rows next to the reading position ahead of time.
    pub smart_prefetch: bool,
    /// Vertical space between page rows, in points; `None` uses the default.
    pub page_spacing: Option<f32>,
    /// Horizontal space between the pages of a spread, in points; `None` uses the default.
    pub gutter_spacing: Option<f32>,
    /// Reads the columns of a two-column page as pages of their own (5L, 5R).
    pub split_columns: bool,
    /// Mentions such as "Theorem 2.3" are links to what they name, with a
    /// preview; the pages are read in the background to find them.
    pub reference_links: bool,
    /// On a narrow window the toolbar slides away while reading down and comes
    /// back when scrolling up.
    pub auto_hide_bars: bool,
    /// The colour of the box around a link to the list of references, and of
    /// the box around any other link; and whether a link that has a colour of
    /// its own in the PDF keeps it.
    pub link_color_citation: [u8; 3],
    pub link_color_other: [u8; 3],
    pub link_use_pdf_colors: bool,
    /// The magnifier lens: its width in points, how much it enlarges, and
    /// whether it is round or a rectangle.
    pub magnifier_size: f32,
    pub magnifier_zoom: f32,
    pub magnifier_round: bool,
    /// While nothing is being done, the whole document is read in the
    /// background; otherwise only the pages near the reading position are.
    pub background_reading: bool,
    /// Nothing is read until the reader asks for it (the Analyse button of
    /// the Structure view).
    pub analysis_manual: bool,
    /// How much of the machine the reading of pages may use.
    pub analysis_workload: AnalysisWorkload,
    /// How fast the mouse wheel and the touchpad scroll the document (1 = the usual speed).
    pub scroll_speed: f32,
    /// Appearance and margin choices that belong to single documents.
    pub document_profiles: Vec<DocumentProfile>,
    /// The global appearance while a document's own profile is applied, so a
    /// restart restores it instead of keeping the document's choices.
    pub base_profile: Option<ViewProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoritePage {
    pub path: String,
    pub page_index: usize,
    pub label: String,
}

/// The appearance choices a document can keep for itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewProfile {
    pub color_mode: ColorMode,
    pub smart_margin: SmartMarginMode,
    pub manual_margins: [f32; 4],
    pub split_columns: bool,
    pub zoom: f32,
    pub fit_width: bool,
    pub fit_page: bool,
    pub fit_height: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentProfile {
    pub path: String,
    pub profile: ViewProfile,
}

impl AppSettings {
    pub fn view_profile(&self) -> ViewProfile {
        ViewProfile {
            color_mode: self.color_mode,
            smart_margin: self.smart_margin,
            manual_margins: self.manual_margins,
            split_columns: self.split_columns,
            zoom: self.zoom,
            fit_width: self.fit_width,
            fit_page: self.fit_page,
            fit_height: self.fit_height,
        }
    }

    pub fn apply_profile(&mut self, profile: &ViewProfile) {
        self.color_mode = profile.color_mode;
        self.smart_margin = profile.smart_margin;
        self.manual_margins = profile.manual_margins;
        self.split_columns = profile.split_columns;
        self.zoom = profile.zoom;
        self.fit_width = profile.fit_width;
        self.fit_page = profile.fit_page;
        self.fit_height = profile.fit_height;
    }

    /// Makes `path`'s own profile current, or brings back the global one.
    /// Returns whether anything changed.
    pub fn switch_document_profile(&mut self, path: &str) -> bool {
        let wanted = self
            .document_profiles
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.profile.clone());
        let before = self.view_profile();
        match wanted {
            Some(profile) => {
                if self.base_profile.is_none() {
                    self.base_profile = Some(before.clone());
                }
                self.apply_profile(&profile);
            }
            None => {
                if let Some(base) = self.base_profile.take() {
                    self.apply_profile(&base);
                }
            }
        }
        self.view_profile() != before
    }

    /// Keeps the live choices in the profile of `path`, if it has one.
    pub fn sync_document_profile(&mut self, path: &str) {
        let live = self.view_profile();
        if let Some(entry) = self
            .document_profiles
            .iter_mut()
            .find(|entry| entry.path == path)
        {
            entry.profile = live;
        }
    }

    pub fn has_document_profile(&self, path: &str) -> bool {
        self.document_profiles
            .iter()
            .any(|entry| entry.path == path)
    }

    /// Gives `path` its own profile (starting from the live choices), or takes it back to the global one.
    pub fn set_document_profile(&mut self, path: &str, own: bool) {
        if own && !self.has_document_profile(path) {
            if self.base_profile.is_none() {
                self.base_profile = Some(self.view_profile());
            }
            self.document_profiles.push(DocumentProfile {
                path: path.to_owned(),
                profile: self.view_profile(),
            });
        } else if !own {
            self.document_profiles.retain(|entry| entry.path != path);
            if let Some(base) = self.base_profile.take() {
                self.apply_profile(&base);
            }
        }
    }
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
            app_icon_path: None,
            app_icon_variant: AppIconVariant::default(),
            use_system_filename_font: true,
            ui_scale: 1.0,
            interface_style: UiStyle::Modern,
            interface_theme: UiTheme::Dark,
            restore_last_session: true,
            shortcuts: ShortcutBinding::defaults(),
            // SumatraPDF's default saving level.
            memory_saving: 50,
            dock_collapsed: false,
            sidebar_collapsed: false,
            dock_in_sidebar: false,
            settings_panel_width: 400.0,
            sidebar_panel_width: 232.0,
            smart_margin: SmartMarginMode::Auto,
            content_padding: 0.02,
            fit_content_width: true,
            document_wide_margin: true,
            preserve_header_footer: true,
            manual_margins: [0.0; 4],
            fine_stroke_preservation: true,
            high_quality_zoom: true,
            smart_prefetch: true,
            page_spacing: None,
            gutter_spacing: None,
            split_columns: false,
            reference_links: true,
            auto_hide_bars: false,
            link_color_citation: [235, 185, 30],
            link_color_other: [225, 60, 50],
            link_use_pdf_colors: false,
            magnifier_size: 260.0,
            magnifier_zoom: 3.0,
            magnifier_round: true,
            background_reading: false,
            analysis_manual: false,
            analysis_workload: AnalysisWorkload::Normal,
            scroll_speed: 1.0,
            document_profiles: Vec::new(),
            base_profile: None,
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let mut settings: Self = settings_path()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        settings.ensure_shortcuts_complete();
        // The file may have been saved while a document's own choices were live.
        if let Some(base) = settings.base_profile.take() {
            settings.apply_profile(&base);
        }
        settings
    }

    /// Preserve shortcuts saved by earlier versions while adding defaults for
    /// newly supported actions. This keeps settings.json forward-compatible.
    fn ensure_shortcuts_complete(&mut self) {
        for default_binding in ShortcutBinding::defaults() {
            if !self
                .shortcuts
                .iter()
                .any(|binding| binding.action == default_binding.action)
            {
                self.shortcuts.push(default_binding);
            }
        }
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

/// Where settings, sessions and the custom icon live. `DDPDF_CONFIG_DIR`
/// overrides the platform default, so benchmarks and tests can run without
/// touching a user's real configuration.
pub(crate) fn config_directory() -> Option<PathBuf> {
    if let Some(directory) = std::env::var_os("DDPDF_CONFIG_DIR") {
        return Some(PathBuf::from(directory));
    }
    ProjectDirs::from("com", "DarkDragon", "DDpdf")
        .map(|directories| directories.config_dir().to_path_buf())
}

fn settings_path() -> Option<PathBuf> {
    config_directory().map(|directory| directory.join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::{
        AppIconVariant, AppSettings, DocumentPageState, ShortcutAction, ShortcutBinding, UiStyle,
        UiTheme,
    };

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

    #[test]
    fn legacy_app_settings_receive_new_preferences_and_default_shortcuts() {
        let settings: AppSettings = serde_json::from_str(
            r#"{"color_mode":"original","recent_files":[],"favorites":[],"session_files":[],"page_states":[]}"#,
        )
        .expect("legacy settings should deserialize with new defaults");

        assert!(settings.use_system_filename_font);
        assert!(settings.restore_last_session);
        assert_eq!(settings.shortcuts.len(), ShortcutAction::ALL.len());
        assert!(settings.app_icon_path.is_none());
        assert_eq!(settings.app_icon_variant, AppIconVariant::Crimson);
    }

    #[test]
    fn app_icon_variant_round_trips_and_defaults_to_crimson() {
        let settings = AppSettings::default();
        assert_eq!(settings.app_icon_variant, AppIconVariant::Crimson);

        let encoded = serde_json::to_string(&AppIconVariant::Christmas)
            .expect("icon variant should serialize");
        let decoded: AppIconVariant =
            serde_json::from_str(&encoded).expect("icon variant should deserialize");
        assert_eq!(decoded, AppIconVariant::Christmas);
    }

    #[test]
    fn default_shortcuts_cover_each_customizable_action_once() {
        let shortcuts = ShortcutBinding::defaults();
        assert_eq!(shortcuts.len(), ShortcutAction::ALL.len());
        for action in ShortcutAction::ALL {
            assert_eq!(
                shortcuts
                    .iter()
                    .filter(|item| item.action == action)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn partial_shortcut_settings_are_migrated_with_new_defaults() {
        let mut settings = AppSettings::default();
        settings
            .shortcuts
            .retain(|binding| binding.action == ShortcutAction::Open);
        settings.ensure_shortcuts_complete();

        assert_eq!(settings.shortcuts.len(), ShortcutAction::ALL.len());
        for action in ShortcutAction::ALL {
            assert_eq!(
                settings
                    .shortcuts
                    .iter()
                    .filter(|item| item.action == action)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn interface_style_and_colour_mode_round_trip_independently() {
        let settings = AppSettings {
            interface_style: UiStyle::ClassicRespect,
            interface_theme: UiTheme::Light,
            ..AppSettings::default()
        };

        let encoded = serde_json::to_string(&settings).expect("settings should serialize");
        let decoded: AppSettings =
            serde_json::from_str(&encoded).expect("settings should deserialize");

        assert_eq!(decoded.interface_style, UiStyle::ClassicRespect);
        assert_eq!(decoded.interface_theme, UiTheme::Light);
        assert_eq!(UiStyle::ALL.len(), 2);
        assert_eq!(UiTheme::ALL.len(), 2);
    }

    #[test]
    fn classic_2010_setting_name_migrates_to_classic_respect() {
        let old_style: UiStyle = serde_json::from_str("\"classic_2010\"")
            .expect("previous Classic 2010 setting should remain readable");
        assert_eq!(old_style, UiStyle::ClassicRespect);

        let new_name =
            serde_json::to_string(&old_style).expect("Classic Respect setting should serialize");
        assert_eq!(new_name, "\"classic_respect\"");
    }

    #[test]
    fn legacy_settings_without_interface_style_still_default_to_modern_dark() {
        let settings: AppSettings = serde_json::from_str(r#"{"interface_theme":"light"}"#)
            .expect("legacy settings should retain the saved colour mode");
        assert_eq!(settings.interface_style, UiStyle::Modern);
        assert_eq!(settings.interface_theme, UiTheme::Light);
    }

    #[test]
    fn a_document_profile_is_applied_and_the_global_one_comes_back() {
        use crate::color::ColorMode;
        let mut settings = AppSettings::default();
        assert_eq!(settings.color_mode, ColorMode::Original);
        settings.set_document_profile("a.pdf", true);
        settings.color_mode = ColorMode::SmartDark;
        settings.sync_document_profile("a.pdf");
        // Another document without a profile gets the global appearance back.
        assert!(settings.switch_document_profile("b.pdf"));
        assert_eq!(settings.color_mode, ColorMode::Original);
        assert!(settings.switch_document_profile("a.pdf"));
        assert_eq!(settings.color_mode, ColorMode::SmartDark);
        // Giving the profile up restores the global appearance too.
        settings.set_document_profile("a.pdf", false);
        assert_eq!(settings.color_mode, ColorMode::Original);
        assert!(settings.document_profiles.is_empty());
    }
}
