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

/// Logical actions whose keyboard shortcuts can be changed by the user.
/// The enum is serialized by name so settings remain readable and migratable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutAction {
    Open,
    NewTab,
    NewWindow,
    CloseTab,
    QuickCloseTab,
    Quit,
    SaveAs,
    Print,
    Find,
    GoToPage,
    ToggleFavorite,
    CopyText,
    SelectAll,
    Reload,
    NextPage,
    PreviousPage,
    FirstPage,
    LastPage,
    FindNext,
    FindPrevious,
    Fullscreen,
    Presentation,
    ToggleSidebar,
    ShowOutline,
    FitPage,
    ActualSize,
    FitWidth,
    FitContent,
    FitHeight,
    Properties,
    SingleView,
    FacingView,
    BookView,
    ToggleContinuous,
    CycleZoom,
    CommandPalette,
    ToggleHandTool,
    QuickFullscreen,
    HistoryBack,
    HistoryForward,
    NextTab,
    PreviousTab,
}

impl ShortcutAction {
    pub const ALL: [Self; 42] = [
        Self::Open,
        Self::NewTab,
        Self::NewWindow,
        Self::CloseTab,
        Self::QuickCloseTab,
        Self::Quit,
        Self::SaveAs,
        Self::Print,
        Self::Find,
        Self::GoToPage,
        Self::ToggleFavorite,
        Self::CopyText,
        Self::SelectAll,
        Self::Reload,
        Self::NextPage,
        Self::PreviousPage,
        Self::FirstPage,
        Self::LastPage,
        Self::FindNext,
        Self::FindPrevious,
        Self::Fullscreen,
        Self::Presentation,
        Self::ToggleSidebar,
        Self::ShowOutline,
        Self::FitPage,
        Self::ActualSize,
        Self::FitWidth,
        Self::FitContent,
        Self::FitHeight,
        Self::Properties,
        Self::SingleView,
        Self::FacingView,
        Self::BookView,
        Self::ToggleContinuous,
        Self::CycleZoom,
        Self::CommandPalette,
        Self::ToggleHandTool,
        Self::QuickFullscreen,
        Self::HistoryBack,
        Self::HistoryForward,
        Self::NextTab,
        Self::PreviousTab,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open document",
            Self::NewTab => "Open document in new tab",
            Self::NewWindow => "New window",
            Self::CloseTab => "Close current tab",
            Self::QuickCloseTab => "Quick close tab",
            Self::Quit => "Quit application",
            Self::SaveAs => "Save a copy",
            Self::Print => "Print document",
            Self::Find => "Find text",
            Self::GoToPage => "Go to page",
            Self::ToggleFavorite => "Toggle page favorite",
            Self::CopyText => "Copy page / selected text",
            Self::SelectAll => "Select whole page area",
            Self::Reload => "Reload document",
            Self::NextPage => "Next page",
            Self::PreviousPage => "Previous page",
            Self::FirstPage => "First page",
            Self::LastPage => "Last page",
            Self::FindNext => "Next search result",
            Self::FindPrevious => "Previous search result",
            Self::Fullscreen => "Toggle fullscreen",
            Self::Presentation => "Presentation mode",
            Self::ToggleSidebar => "Toggle sidebar",
            Self::ShowOutline => "Show document outline",
            Self::FitPage => "Fit page",
            Self::ActualSize => "Actual size",
            Self::FitWidth => "Fit width",
            Self::FitContent => "Fit content",
            Self::FitHeight => "Fit height",
            Self::Properties => "Document properties",
            Self::SingleView => "Single-page view",
            Self::FacingView => "Facing-page view",
            Self::BookView => "Book view",
            Self::ToggleContinuous => "Toggle continuous scrolling",
            Self::CycleZoom => "Cycle zoom preset",
            Self::CommandPalette => "Command palette",
            Self::ToggleHandTool => "Toggle hand tool",
            Self::QuickFullscreen => "Quick fullscreen",
            Self::HistoryBack => "Back in page history",
            Self::HistoryForward => "Forward in page history",
            Self::NextTab => "Next tab",
            Self::PreviousTab => "Previous tab",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutKey {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    F3,
    F4,
    F5,
    F11,
    F12,
    PageDown,
    PageUp,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    Escape,
    Space,
    Tab,
}

impl ShortcutKey {
    pub const ALL: [Self; 48] = [
        Self::A,
        Self::B,
        Self::C,
        Self::D,
        Self::E,
        Self::F,
        Self::G,
        Self::H,
        Self::I,
        Self::J,
        Self::K,
        Self::L,
        Self::M,
        Self::N,
        Self::O,
        Self::P,
        Self::Q,
        Self::R,
        Self::S,
        Self::T,
        Self::U,
        Self::V,
        Self::W,
        Self::X,
        Self::Y,
        Self::Z,
        Self::Num0,
        Self::Num1,
        Self::Num2,
        Self::Num3,
        Self::Num4,
        Self::Num5,
        Self::Num6,
        Self::Num7,
        Self::Num8,
        Self::Num9,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F11,
        Self::F12,
        Self::PageDown,
        Self::PageUp,
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::Home,
        Self::End,
        Self::Tab,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::M => "M",
            Self::N => "N",
            Self::O => "O",
            Self::P => "P",
            Self::Q => "Q",
            Self::R => "R",
            Self::S => "S",
            Self::T => "T",
            Self::U => "U",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Num0 => "0",
            Self::Num1 => "1",
            Self::Num2 => "2",
            Self::Num3 => "3",
            Self::Num4 => "4",
            Self::Num5 => "5",
            Self::Num6 => "6",
            Self::Num7 => "7",
            Self::Num8 => "8",
            Self::Num9 => "9",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::PageDown => "PageDown",
            Self::PageUp => "PageUp",
            Self::ArrowLeft => "Left",
            Self::ArrowRight => "Right",
            Self::Home => "Home",
            Self::End => "End",
            Self::Escape => "Esc",
            Self::Space => "Space",
            Self::Tab => "Tab",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutBinding {
    pub action: ShortcutAction,
    pub key: ShortcutKey,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl ShortcutBinding {
    pub const fn new(
        action: ShortcutAction,
        key: ShortcutKey,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> Self {
        Self {
            action,
            key,
            ctrl,
            shift,
            alt,
        }
    }

    pub fn defaults() -> Vec<Self> {
        use ShortcutAction as A;
        use ShortcutKey as K;
        vec![
            Self::new(A::Open, K::O, true, false, false),
            Self::new(A::NewTab, K::T, true, false, false),
            Self::new(A::NewWindow, K::N, true, false, false),
            Self::new(A::CloseTab, K::W, true, false, false),
            Self::new(A::QuickCloseTab, K::Q, false, false, false),
            Self::new(A::Quit, K::Q, true, false, false),
            Self::new(A::SaveAs, K::S, true, false, false),
            Self::new(A::Print, K::P, true, false, false),
            Self::new(A::Find, K::F, true, false, false),
            Self::new(A::GoToPage, K::G, true, false, false),
            Self::new(A::ToggleFavorite, K::B, true, false, false),
            Self::new(A::CopyText, K::C, true, false, false),
            Self::new(A::SelectAll, K::A, true, false, false),
            Self::new(A::Reload, K::R, false, false, false),
            Self::new(A::NextPage, K::PageDown, false, false, false),
            Self::new(A::PreviousPage, K::PageUp, false, false, false),
            Self::new(A::FirstPage, K::Home, false, false, false),
            Self::new(A::LastPage, K::End, false, false, false),
            Self::new(A::FindNext, K::F3, false, false, false),
            Self::new(A::FindPrevious, K::F3, false, true, false),
            Self::new(A::Fullscreen, K::F11, false, false, false),
            Self::new(A::Presentation, K::F5, false, false, false),
            Self::new(A::ToggleSidebar, K::F12, false, false, false),
            Self::new(A::ShowOutline, K::F12, false, true, false),
            Self::new(A::FitPage, K::Num0, true, false, false),
            Self::new(A::ActualSize, K::Num1, true, false, false),
            Self::new(A::FitWidth, K::Num2, true, false, false),
            Self::new(A::FitContent, K::Num3, true, false, false),
            Self::new(A::FitHeight, K::Num4, true, false, false),
            Self::new(A::Properties, K::D, true, false, false),
            Self::new(A::SingleView, K::Num6, true, false, false),
            Self::new(A::FacingView, K::Num7, true, false, false),
            Self::new(A::BookView, K::Num8, true, false, false),
            Self::new(A::ToggleContinuous, K::C, false, false, false),
            Self::new(A::CycleZoom, K::Z, false, false, false),
            Self::new(A::CommandPalette, K::K, true, false, false),
            Self::new(A::ToggleHandTool, K::H, false, false, false),
            Self::new(A::QuickFullscreen, K::F, false, false, false),
            Self::new(A::HistoryBack, K::ArrowLeft, false, false, true),
            Self::new(A::HistoryForward, K::ArrowRight, false, false, true),
            Self::new(A::NextTab, K::Tab, true, false, false),
            Self::new(A::PreviousTab, K::Tab, true, true, false),
        ]
    }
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
    // Application preferences added with serde defaults for old settings.json files.
    pub app_icon_path: Option<String>,
    pub app_icon_variant: AppIconVariant,
    pub use_system_filename_font: bool,
    pub ui_scale: f32,
    pub interface_theme: UiTheme,
    pub restore_last_session: bool,
    pub shortcuts: Vec<ShortcutBinding>,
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
            app_icon_path: None,
            app_icon_variant: AppIconVariant::default(),
            use_system_filename_font: true,
            ui_scale: 1.0,
            interface_theme: UiTheme::Dark,
            restore_last_session: true,
            shortcuts: ShortcutBinding::defaults(),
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

fn settings_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "DarkDragon", "DDpdf")
        .map(|directories| directories.config_dir().join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::{AppIconVariant, AppSettings, DocumentPageState, ShortcutAction, ShortcutBinding};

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
}
