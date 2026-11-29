use crate::color::{ColorMode, ColorOptions};
use crate::pdf::{
    AttachmentInfo, ColorOptionsKey, OutlineEntry, PdfEvent, PdfLinkArea, PdfLinkTarget,
    PdfRenderRequest, PdfTileSpec, PdfWorker, SearchHit, SignatureInfo,
};
use crate::settings::{
    any_session_window_in_use, claim_session_window, load_session_window, load_session_windows,
    new_session_window_id, remove_session_window, save_session_window, AppIconVariant, AppSettings,
    DocumentPageState, FavoritePage, PageLayout, SessionClaim, SessionTabState, SessionWindowState,
    ShortcutAction, ShortcutBinding, ShortcutKey, SidebarMode, UiTheme, SESSION_WINDOW_ARGUMENT,
};
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, Vec2};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TEXTURE_CACHE_LIMIT: usize = 8;
const TILE_TEXTURE_CACHE_LIMIT: usize = 48;
// Sidebar thumbnails live in their own cache. Sharing the 8-entry page cache let
// visible thumbnails and visible pages evict each other and re-render endlessly.
const THUMBNAIL_TARGET_WIDTH: i32 = 190;
const THUMBNAIL_CACHE_LIMIT: usize = 48;
const TEXTURE_CACHE_BUDGET_BYTES: usize = 96 * 1024 * 1024;
const TILE_RENDER_THRESHOLD: i32 = 1600;
const TILE_PREVIEW_WIDTH: i32 = 960;
const TILE_SIZE: i32 = 512;
const TILE_MAX_DIMENSION: i32 = 16_000;
const MAX_PENDING_TILES: usize = 16;
const BASE_DISPLAY_WIDTH: f32 = 900.0;
const PAGE_GAP: f32 = 12.0;
const ROW_GAP: f32 = 10.0;
const DETAILS_OUTLINE: u8 = 1 << 0;
const DETAILS_METADATA: u8 = 1 << 1;
const DETAILS_ATTACHMENTS: u8 = 1 << 2;
const DETAILS_SIGNATURES: u8 = 1 << 3;
const DETAILS_ALL: u8 =
    DETAILS_OUTLINE | DETAILS_METADATA | DETAILS_ATTACHMENTS | DETAILS_SIGNATURES;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TextureKey {
    // Document identity, not worker generation: this lets a small bounded cache
    // survive tab switches without reusing textures for a different PDF.
    document_path: PathBuf,
    page_index: usize,
    target_width: i32,
    color_mode: ColorMode,
    color_options: ColorOptionsKey,
    rotation_quarters: u8,
    mirror_pages: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TileTextureKey {
    document_path: PathBuf,
    page_index: usize,
    tile: PdfTileSpec,
    color_mode: ColorMode,
    color_options: ColorOptionsKey,
    rotation_quarters: u8,
    mirror_pages: bool,
}

#[derive(Debug, Clone)]
struct OpenTab {
    path: PathBuf,
    name: String,
    last_page: usize,
    page_count: usize,
    scroll_offset: [f32; 2],
    continuous_row_fraction: Option<f32>,
    // Keep resolved geometry with the tab so cached landscape-page textures
    // retain the correct Auto-Rotate key when the user switches documents.
    page_sizes: Vec<[f32; 2]>,
    page_sizes_known: Vec<bool>,
}

#[derive(Debug, Clone, Copy)]
struct TextSelection {
    page_index: usize,
    bounds: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
enum PaletteAction {
    Open,
    CloseTab,
    Find,
    PreviousPage,
    NextPage,
    FirstPage,
    LastPage,
    FitPage,
    FitWidth,
    FitHeight,
    SaveAs,
    ExportText,
    Print,
    Reload,
    NewWindow,
    ToggleContinuous,
    ToggleFullscreen,
    TogglePresentation,
    ToggleSidebar,
    ToggleFavorite,
    Properties,
    CopyText,
    Single,
    Facing,
    Book,
    Manga,
    ToggleAutoRotate,
    ToggleFacingStepOne,
    ToggleMirror,
    TogglePreserveColors,
    CycleColorMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsSection {
    General,
    Appearance,
    Reading,
    Shortcuts,
    Performance,
}

pub struct DdPdfApp {
    worker: Option<PdfWorker>,
    settings: AppSettings,
    // Each native window/process owns a separate durable session snapshot.
    session_window_id: String,
    // Held for the life of the window so no other DDpdf process can adopt and
    // overwrite this session. `None` means the session is not persisted.
    session_claim: Option<SessionClaim>,
    // What was last written, so idle checkpoints skip unchanged snapshots.
    last_saved_session: Option<(Vec<SessionTabState>, Option<String>)>,
    last_session_checkpoint: Instant,
    tabs: Vec<OpenTab>,
    active_tab: Option<usize>,
    document_path: Option<PathBuf>,
    document_name: String,
    page_count: usize,
    // True only after PDFium has opened this tab's document in the worker.
    // Cached textures may still be shown while a tab is being reactivated.
    document_ready: bool,
    page_sizes: Vec<[f32; 2]>,
    page_sizes_known: Vec<bool>,
    page_index: usize,
    page_pan_offset: Vec2,
    generation: u64,
    texture_cache: HashMap<TextureKey, TextureHandle>,
    texture_order: VecDeque<TextureKey>,
    tile_texture_cache: HashMap<TileTextureKey, TextureHandle>,
    tile_texture_order: VecDeque<TileTextureKey>,
    thumbnail_cache: HashMap<TextureKey, TextureHandle>,
    thumbnail_order: VecDeque<TextureKey>,
    tile_pending: HashSet<TileTextureKey>,
    // Pages with interactive form widgets retain their full-page preview at
    // high zoom; PDFium's partial matrix+clip path cannot draw form data.
    tile_unsupported_pages: HashSet<(PathBuf, usize)>,
    pending: HashSet<TextureKey>,
    background_pending: HashSet<TextureKey>,
    outline: Vec<OutlineEntry>,
    metadata: Vec<(String, String)>,
    attachments: Vec<AttachmentInfo>,
    signatures: Vec<SignatureInfo>,
    page_links: HashMap<PathBuf, HashMap<usize, Vec<PdfLinkArea>>>,
    details_requested_mask: u8,
    details_loaded_mask: u8,
    pending_scroll_to_page: Option<usize>,
    pending_tab_scroll_offset: Option<Vec2>,
    pending_tab_scroll_fraction: Option<f32>,
    last_target_width: i32,
    show_search: bool,
    search_query: String,
    last_search_query: String,
    search_match_case: bool,
    search_whole_word: bool,
    search_hits: Vec<SearchHit>,
    active_search_hit: Option<usize>,
    search_id: u64,
    search_pending: bool,
    show_goto_dialog: bool,
    goto_page_input: String,
    pending_copy: bool,
    pending_attachment_saves: usize,
    pending_text_export: bool,
    text_selection: Option<TextSelection>,
    text_selection_dragging: bool,
    hand_tool: bool,
    pan_dragging: bool,
    pan_last_pointer: Option<egui::Pos2>,
    space_pan_used: bool,
    // Keep the same document location anchored when continuous-page geometry changes on zoom.
    last_continuous_scroll_offset: Vec2,
    last_continuous_row_stride: f32,
    last_continuous_slot_width: f32,
    last_continuous_content_width: f32,
    // The non-continuous reader uses the same pointer-anchored zoom in its page spread.
    last_spread_scroll_offset: Vec2,
    last_spread_row_stride: f32,
    last_spread_slot_width: f32,
    last_spread_content_width: f32,
    zoom_anchor_pending: bool,
    zoom_anchor_pointer: Option<egui::Pos2>,
    scroll_area_epoch: u64,
    // Keep wheel input blocked until egui's smoothed scroll tail has drained after zoom.
    zoom_scroll_lock_active: bool,
    zoom_scroll_quiet_frames: u8,
    // Reuse the closest cached raster while the user is actively zooming; only
    // ask PDFium for the final resolution after a short quiet period.
    zoom_render_debounce_until: Option<Instant>,
    dragon_logo: TextureHandle,
    show_settings_window: bool,
    settings_section: SettingsSection,
    system_filename_font_available: bool,
    // Hand-tool movement is translated into ScrollArea offsets on the next frame.
    // This pans the virtualized document, not just the currently-painted page texture.
    pending_hand_pan_delta: Vec2,
    pending_favorite_page: Option<usize>,
    show_command_palette: bool,
    command_query: String,
    show_properties: bool,
    presentation_mode: bool,
    fullscreen_mode: bool,
    // Last fullscreen state sent to the window. Viewport commands request a
    // repaint, so sending one every frame would keep the UI redrawing forever.
    applied_fullscreen_mode: Option<bool>,
    // Handed to the PDF worker so finished work wakes the on-demand UI loop.
    egui_ctx: egui::Context,
    back_history: Vec<usize>,
    forward_history: Vec<usize>,
    last_error: Option<String>,
    status: String,
}

impl DdPdfApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        startup_files: Vec<PathBuf>,
        requested_session_id: Option<String>,
    ) -> Self {
        // Winit 0.29 does not forward the MK_CONTROL flag carried by Windows
        // Precision Touchpad WM_MOUSEWHEEL messages. Install a thread-local
        // message observer so pinch zoom is not mistaken for document scrolling.
        #[cfg(target_os = "windows")]
        let touchpad_hook_installed = crate::windows_touchpad::install();

        let settings = AppSettings::load();
        cc.egui_ctx.set_visuals(match settings.interface_theme {
            UiTheme::Dark => egui::Visuals::dark(),
            UiTheme::Light => egui::Visuals::light(),
        });
        cc.egui_ctx
            .set_zoom_factor(settings.ui_scale.clamp(0.80, 1.50));
        let system_filename_font_available = install_system_filename_font(&cc.egui_ctx);
        let startup_icon = settings
            .app_icon_path
            .as_deref()
            .and_then(load_icon_data_from_path)
            .or_else(|| load_embedded_icon(settings.app_icon_variant));
        if let Some(icon) = startup_icon {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon))));
        }
        let logo_image = image::load_from_memory(include_bytes!("../assets/dragon-head.png"))
            .expect("embedded DDpdf dragon logo must be a valid PNG")
            .into_rgba8();
        let logo_width = logo_image.width();
        let logo_height = logo_image.height();
        let dragon_logo = cc.egui_ctx.load_texture(
            "ddpdf-dragon-head",
            ColorImage::from_rgba_unmultiplied(
                [logo_width as usize, logo_height as usize],
                logo_image.as_raw(),
            ),
            TextureOptions::LINEAR,
        );
        let mut app = Self {
            worker: None,
            settings,
            session_window_id: String::new(),
            session_claim: None,
            last_saved_session: None,
            last_session_checkpoint: Instant::now(),
            tabs: Vec::new(),
            active_tab: None,
            document_path: None,
            document_name: "No document open".to_owned(),
            page_count: 0,
            document_ready: false,
            page_sizes: Vec::new(),
            page_sizes_known: Vec::new(),
            page_index: 0,
            page_pan_offset: Vec2::ZERO,
            generation: 0,
            texture_cache: HashMap::new(),
            texture_order: VecDeque::new(),
            tile_texture_cache: HashMap::new(),
            tile_texture_order: VecDeque::new(),
            thumbnail_cache: HashMap::new(),
            thumbnail_order: VecDeque::new(),
            tile_pending: HashSet::new(),
            tile_unsupported_pages: HashSet::new(),
            pending: HashSet::new(),
            background_pending: HashSet::new(),
            outline: Vec::new(),
            metadata: Vec::new(),
            attachments: Vec::new(),
            signatures: Vec::new(),
            page_links: HashMap::new(),
            details_requested_mask: 0,
            details_loaded_mask: 0,
            pending_scroll_to_page: None,
            pending_tab_scroll_offset: None,
            pending_tab_scroll_fraction: None,
            last_target_width: 1200,
            show_search: false,
            search_query: String::new(),
            last_search_query: String::new(),
            search_match_case: false,
            search_whole_word: false,
            search_hits: Vec::new(),
            active_search_hit: None,
            search_id: 0,
            search_pending: false,
            show_goto_dialog: false,
            goto_page_input: String::new(),
            pending_copy: false,
            pending_attachment_saves: 0,
            pending_text_export: false,
            text_selection: None,
            text_selection_dragging: false,
            hand_tool: false,
            pan_dragging: false,
            pan_last_pointer: None,
            space_pan_used: false,
            last_continuous_scroll_offset: Vec2::ZERO,
            last_continuous_row_stride: 0.0,
            last_continuous_slot_width: 0.0,
            last_continuous_content_width: 0.0,
            last_spread_scroll_offset: Vec2::ZERO,
            last_spread_row_stride: 0.0,
            last_spread_slot_width: 0.0,
            last_spread_content_width: 0.0,
            zoom_anchor_pending: false,
            zoom_anchor_pointer: None,
            scroll_area_epoch: 0,
            zoom_scroll_lock_active: false,
            zoom_scroll_quiet_frames: 0,
            zoom_render_debounce_until: None,
            dragon_logo,
            show_settings_window: false,
            settings_section: SettingsSection::General,
            system_filename_font_available,
            pending_hand_pan_delta: Vec2::ZERO,
            pending_favorite_page: None,
            show_command_palette: false,
            command_query: String::new(),
            show_properties: false,
            presentation_mode: false,
            fullscreen_mode: false,
            applied_fullscreen_mode: None,
            egui_ctx: cc.egui_ctx.clone(),
            back_history: Vec::new(),
            forward_history: Vec::new(),
            last_error: None,
            status: "Ready".to_owned(),
        };
        #[cfg(target_os = "windows")]
        if !touchpad_hook_installed {
            app.status = "Windows touchpad pinch detection could not be installed; standard wheel input remains available.".to_owned();
        }
        // A child launched with an internal session ID recreates exactly one
        // previously saved window. It must not recursively spawn every window.
        let mut windows_to_spawn = Vec::<String>::new();
        if let Some(session_id) = requested_session_id {
            // If another window already owns this session, start a fresh one
            // below instead of sharing (and overwriting) its snapshot.
            if let Some(claim) = claim_session_window(&session_id) {
                app.adopt_session_claim(claim);
                if app.settings.restore_last_session {
                    if let Some(snapshot) = load_session_window(&session_id) {
                        app.restore_window_session(snapshot);
                    }
                }
            }
        } else if app.settings.restore_last_session && !any_session_window_in_use() {
            // Restore only when no DDpdf window is running. While one is, its
            // tabs are live, so this launch (e.g. a PDF opened from Explorer)
            // is a new window rather than a second copy of the old session.
            let mut saved_windows = load_session_windows();
            if !saved_windows.is_empty() {
                // Reuse the newest saved window as the root process. Remaining
                // windows are recreated as isolated child processes below.
                let primary = saved_windows.remove(0);
                if let Some(claim) = claim_session_window(&primary.id) {
                    app.adopt_session_claim(claim);
                    app.restore_window_session(primary);
                }
                windows_to_spawn = saved_windows
                    .into_iter()
                    .map(|snapshot| snapshot.id)
                    .collect();
            } else if !app.settings.session_files.is_empty() {
                // One-time migration for settings.json created by older builds.
                app.restore_legacy_session();
            }
        }
        if app.session_claim.is_none() {
            let session_id = new_session_window_id();
            if let Some(claim) = claim_session_window(&session_id) {
                app.adopt_session_claim(claim);
            }
        }

        // Always append documents passed by Explorer/the command line after
        // restoring the previous session. Opening a new PDF must never replace
        // the restored tabs.
        let had_startup_files = !startup_files.is_empty();
        for path in startup_files {
            app.open_path(path);
        }

        // Preserve the old recent-file convenience only when no session or
        // explicit startup document produced an open tab.
        if app.tabs.is_empty() && !had_startup_files && app.settings.restore_last_session {
            if let Some(recent) = app.settings.recent_files.first().cloned() {
                let path = PathBuf::from(recent);
                if path.is_file() {
                    app.open_path(path);
                }
            }
        }

        for session_id in windows_to_spawn {
            app.spawn_restored_session_window(&session_id);
        }
        app.persist_session_snapshot();
        app
    }

    fn filename_text(&self, text: impl Into<String>, size: f32) -> egui::RichText {
        let text = egui::RichText::new(text);
        if self.settings.use_system_filename_font && self.system_filename_font_available {
            text.font(egui::FontId::new(
                size,
                egui::FontFamily::Name("ddpdf_system_filename".into()),
            ))
        } else {
            text
        }
    }

    fn open_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .pick_files()
        {
            for path in paths {
                self.open_path(path);
            }
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        let existing = self.tabs.iter().position(|tab| tab.path == path);
        let index = if let Some(index) = existing {
            index
        } else {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "PDF document".to_owned());
            let path_string = path.to_string_lossy().into_owned();
            let saved_state = self
                .settings
                .page_states
                .iter()
                .find(|state| state.path == path_string);
            let last_page = saved_state.map(|state| state.page_index).unwrap_or(0);
            let scroll_offset = saved_state
                .map(|state| state.scroll_offset)
                .unwrap_or([0.0, 0.0]);
            let continuous_row_fraction = saved_state.and_then(|state| {
                state
                    .continuous_row_fraction
                    .map(|fraction| fraction.clamp(0.0, 1.0))
            });
            self.tabs.push(OpenTab {
                path: path.clone(),
                name,
                last_page,
                page_count: 0,
                scroll_offset,
                continuous_row_fraction,
                page_sizes: Vec::new(),
                page_sizes_known: Vec::new(),
            });
            self.tabs.len() - 1
        };

        self.settings.recent_files.retain(|item| *item != path);
        self.settings
            .recent_files
            .insert(0, path.to_string_lossy().into_owned());
        self.settings.recent_files.truncate(12);
        self.activate_tab(index);
    }

    fn restore_window_session(&mut self, snapshot: SessionWindowState) {
        let active_path = snapshot.active_path.map(|path| {
            let path = PathBuf::from(path);
            path.canonicalize().unwrap_or(path)
        });

        for saved_tab in snapshot.tabs {
            let path = PathBuf::from(saved_tab.path);
            if !path.is_file() {
                continue;
            }
            let canonical = path.canonicalize().unwrap_or(path);
            if self.tabs.iter().any(|tab| tab.path == canonical) {
                continue;
            }

            let name = canonical
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "PDF document".to_owned());
            let scroll_offset = saved_tab.scroll_offset.map(|value| {
                if value.is_finite() {
                    value.max(0.0)
                } else {
                    0.0
                }
            });
            let continuous_row_fraction = saved_tab
                .continuous_row_fraction
                .filter(|fraction| fraction.is_finite())
                .map(|fraction| fraction.clamp(0.0, 1.0));

            self.tabs.push(OpenTab {
                path: canonical,
                name,
                last_page: saved_tab.page_index,
                page_count: 0,
                scroll_offset,
                continuous_row_fraction,
                page_sizes: Vec::new(),
                page_sizes_known: Vec::new(),
            });
        }

        if self.tabs.is_empty() {
            return;
        }
        let active = active_path
            .and_then(|path| self.tabs.iter().position(|tab| tab.path == path))
            .unwrap_or(0);
        self.activate_tab(active);
    }

    fn adopt_session_claim(&mut self, claim: SessionClaim) {
        self.session_window_id = claim.id().to_owned();
        self.last_saved_session = None;
        self.session_claim = Some(claim);
    }

    fn persist_session_snapshot(&mut self) {
        if !self.settings.restore_last_session || self.session_claim.is_none() {
            return;
        }
        if self.page_count > 0 {
            self.save_active_page();
        }

        let tabs = self
            .tabs
            .iter()
            .map(|tab| SessionTabState {
                path: tab.path.to_string_lossy().into_owned(),
                page_index: tab.last_page,
                scroll_offset: tab.scroll_offset.map(|value| {
                    if value.is_finite() {
                        value.max(0.0)
                    } else {
                        0.0
                    }
                }),
                continuous_row_fraction: tab
                    .continuous_row_fraction
                    .filter(|fraction| fraction.is_finite())
                    .map(|fraction| fraction.clamp(0.0, 1.0)),
            })
            .collect();
        let active_path = self
            .active_tab
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.path.to_string_lossy().into_owned());
        self.last_session_checkpoint = Instant::now();
        let state = (tabs, active_path);
        if self.last_saved_session.as_ref() == Some(&state) {
            return;
        }
        let mut snapshot = SessionWindowState {
            id: self.session_window_id.clone(),
            tabs: state.0.clone(),
            active_path: state.1.clone(),
            updated_at_unix_ms: 0,
        };
        match save_session_window(&mut snapshot) {
            Ok(()) => self.last_saved_session = Some(state),
            Err(error) => self.last_error = Some(error),
        }
    }

    fn spawn_restored_session_window(&mut self, session_id: &str) {
        let executable = match std::env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                self.last_error = Some(format!("Could not locate DDpdf executable: {error}"));
                return;
            }
        };
        match Command::new(executable)
            .arg(SESSION_WINDOW_ARGUMENT)
            .arg(session_id)
            .spawn()
        {
            Ok(_) => {}
            Err(error) => {
                self.last_error = Some(format!(
                    "Could not restore another DDpdf window ({session_id}): {error}"
                ));
            }
        }
    }

    fn restore_legacy_session(&mut self) {
        let active_path = self.settings.active_session_file.clone();
        for path in self.settings.session_files.clone() {
            let path = PathBuf::from(path);
            if !path.exists() {
                continue;
            }
            let canonical = path.canonicalize().unwrap_or(path);
            if self.tabs.iter().any(|tab| tab.path == canonical) {
                continue;
            }
            let name = canonical
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "PDF document".to_owned());
            let path_string = canonical.to_string_lossy().into_owned();
            let saved_state = self
                .settings
                .page_states
                .iter()
                .find(|state| state.path == path_string);
            let last_page = saved_state.map(|state| state.page_index).unwrap_or(0);
            let scroll_offset = saved_state
                .map(|state| state.scroll_offset)
                .unwrap_or([0.0, 0.0]);
            let continuous_row_fraction = saved_state.and_then(|state| {
                state
                    .continuous_row_fraction
                    .map(|fraction| fraction.clamp(0.0, 1.0))
            });
            self.tabs.push(OpenTab {
                path: canonical,
                name,
                last_page,
                page_count: 0,
                scroll_offset,
                continuous_row_fraction,
                page_sizes: Vec::new(),
                page_sizes_known: Vec::new(),
            });
        }
        if self.tabs.is_empty() {
            return;
        }
        let active = active_path
            .and_then(|path| {
                self.tabs
                    .iter()
                    .position(|tab| tab.path.to_string_lossy() == path)
            })
            .unwrap_or(0);
        self.activate_tab(active);
    }

    fn activate_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.active_tab == Some(index) && self.page_count > 0 {
            return;
        }
        // Persist the outgoing tab before changing active_tab; otherwise the old
        // page index and continuous scroll position are lost during a switch.
        if self.active_tab.is_some() && self.active_tab != Some(index) && self.page_count > 0 {
            self.save_active_page();
            let _ = self.settings.save();
        }
        let (
            tab_path,
            tab_name,
            tab_last_page,
            tab_page_count,
            tab_scroll_offset,
            tab_row_fraction,
        ) = {
            let tab = &self.tabs[index];
            (
                tab.path.clone(),
                tab.name.clone(),
                tab.last_page,
                tab.page_count,
                tab.scroll_offset,
                tab.continuous_row_fraction,
            )
        };
        self.active_tab = Some(index);
        self.document_path = Some(tab_path.clone());
        self.document_name = tab_name;
        self.page_index = tab_last_page;
        self.page_pan_offset = Vec2::ZERO;
        self.page_count = tab_page_count;
        self.document_ready = false;
        self.page_sizes = self.tabs[index].page_sizes.clone();
        self.page_sizes_known = self.tabs[index].page_sizes_known.clone();
        let restored_offset =
            Vec2::new(tab_scroll_offset[0].max(0.0), tab_scroll_offset[1].max(0.0));
        let row_fraction = tab_row_fraction.map(|fraction| fraction.clamp(0.0, 1.0));
        let needs_page_based_restore = self.settings.continuous
            && restored_offset == Vec2::ZERO
            && row_fraction.is_none()
            && tab_last_page > 0;
        self.pending_tab_scroll_offset = if needs_page_based_restore {
            None
        } else {
            Some(restored_offset)
        };
        self.pending_scroll_to_page = needs_page_based_restore.then_some(tab_last_page);
        self.pending_tab_scroll_fraction = if self.settings.continuous && !needs_page_based_restore
        {
            row_fraction
        } else {
            None
        };
        self.generation = self.generation.wrapping_add(1);
        self.outline.clear();
        self.metadata.clear();
        self.attachments.clear();
        self.signatures.clear();
        self.details_requested_mask = 0;
        self.details_loaded_mask = 0;
        self.search_hits.clear();
        self.active_search_hit = None;
        self.search_pending = false;
        self.text_selection = None;
        self.text_selection_dragging = false;
        self.pan_dragging = false;
        self.pan_last_pointer = None;
        self.space_pan_used = false;
        self.last_continuous_scroll_offset = restored_offset;
        self.last_continuous_row_stride = 0.0;
        self.last_continuous_slot_width = 0.0;
        self.last_continuous_content_width = 0.0;
        self.last_spread_scroll_offset = restored_offset;
        self.last_spread_row_stride = 0.0;
        self.last_spread_slot_width = 0.0;
        self.last_spread_content_width = 0.0;
        self.zoom_anchor_pending = false;
        self.zoom_anchor_pointer = None;
        self.scroll_area_epoch = self.scroll_area_epoch.wrapping_add(1);
        self.zoom_scroll_lock_active = false;
        self.zoom_scroll_quiet_frames = 0;
        self.pending_hand_pan_delta = Vec2::ZERO;
        self.pending_attachment_saves = 0;
        self.pending_text_export = false;
        // Keep the bounded texture cache across tabs. Texture keys include the
        // document path, so returning to a PDF can display already-rendered pages.
        self.pending.clear();
        self.background_pending.clear();
        self.tile_pending.clear();
        self.last_error = None;
        self.back_history.clear();
        self.forward_history.clear();
        self.status = format!("Opening {}…", self.document_name);

        if self.worker.is_none() {
            let ctx = self.egui_ctx.clone();
            self.worker = Some(PdfWorker::spawn(move || ctx.request_repaint()));
        }
        if let Some(worker) = self.worker.as_ref() {
            if let Err(error) = worker.open(self.generation, tab_path) {
                self.last_error = Some(error);
            }
        }
        self.persist_session_snapshot();
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.page_count > 0 {
            self.save_active_page();
            let _ = self.settings.save();
        }
        let closed_path = self.tabs[index].path.clone();
        self.tabs.remove(index);
        self.texture_cache
            .retain(|key, _| key.document_path != closed_path);
        self.texture_order
            .retain(|key| key.document_path != closed_path);
        self.tile_texture_cache
            .retain(|key, _| key.document_path != closed_path);
        self.tile_texture_order
            .retain(|key| key.document_path != closed_path);
        self.thumbnail_cache
            .retain(|key, _| key.document_path != closed_path);
        self.thumbnail_order
            .retain(|key| key.document_path != closed_path);
        self.tile_pending
            .retain(|key| key.document_path != closed_path);
        self.tile_unsupported_pages
            .retain(|(path, _)| path != &closed_path);
        self.background_pending
            .retain(|key| key.document_path != closed_path);
        self.pending.retain(|key| key.document_path != closed_path);
        self.page_links.remove(&closed_path);
        if self.tabs.is_empty() {
            self.active_tab = None;
            self.document_path = None;
            self.document_name = "No document open".to_owned();
            self.page_count = 0;
            self.document_ready = false;
            self.page_sizes.clear();
            self.page_sizes_known.clear();
            self.page_index = 0;
            self.page_pan_offset = Vec2::ZERO;
            self.pending_attachment_saves = 0;
            self.pending_text_export = false;
            self.outline.clear();
            self.metadata.clear();
            self.attachments.clear();
            self.signatures.clear();
            self.page_links.clear();
            self.pending_scroll_to_page = None;
            self.generation = self.generation.wrapping_add(1);
            if let Some(worker) = self.worker.as_ref() {
                let _ = worker.close(self.generation);
            }
            self.texture_cache.clear();
            self.texture_order.clear();
            self.tile_texture_cache.clear();
            self.tile_texture_order.clear();
            self.thumbnail_cache.clear();
            self.thumbnail_order.clear();
            self.tile_pending.clear();
            self.tile_unsupported_pages.clear();
            self.pending.clear();
            self.background_pending.clear();
            self.page_links.clear();
            self.status = "Ready".to_owned();
            self.persist_session_snapshot();
        } else {
            let next = match self.active_tab {
                Some(active) if active > index => active - 1,
                Some(active) if active == index => index.min(self.tabs.len() - 1),
                Some(active) => active,
                None => 0,
            };
            self.active_tab = None;
            self.activate_tab(next);
        }
    }

    fn sync_active_tab_page_geometry(&mut self, page_index: usize) {
        let Some(size) = self.page_sizes.get(page_index).copied() else {
            return;
        };
        let known = self
            .page_sizes_known
            .get(page_index)
            .copied()
            .unwrap_or(false);
        let page_count = self.page_sizes.len();
        let fallback = self.page_sizes.first().copied().unwrap_or([612.0, 792.0]);
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        if tab.page_sizes.len() != page_count {
            tab.page_sizes.resize(page_count, fallback);
        }
        if tab.page_sizes_known.len() != page_count {
            tab.page_sizes_known.resize(page_count, false);
        }
        tab.page_sizes[page_index] = size;
        tab.page_sizes_known[page_index] = known;
    }

    fn record_active_position(&mut self) {
        let scroll = if self.settings.continuous {
            self.last_continuous_scroll_offset
        } else {
            self.last_spread_scroll_offset
        };
        if let Some(index) = self.active_tab {
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.last_page = self.page_index;
                tab.page_count = self.page_count;
                tab.scroll_offset = [scroll.x.max(0.0), scroll.y.max(0.0)];
                if self.settings.continuous && self.last_continuous_row_stride > 0.0 {
                    let row_fraction = (scroll.y / self.last_continuous_row_stride)
                        .fract()
                        .clamp(0.0, 1.0);
                    tab.continuous_row_fraction = Some(row_fraction);
                }
            }
        }
    }

    fn save_active_page(&mut self) {
        self.record_active_position();
        let Some((path, page_index, scroll_offset, row_fraction)) = self
            .active_tab
            .and_then(|index| self.tabs.get(index))
            .map(|tab| {
                (
                    tab.path.to_string_lossy().into_owned(),
                    tab.last_page,
                    tab.scroll_offset,
                    tab.continuous_row_fraction,
                )
            })
        else {
            return;
        };

        if let Some(state) = self
            .settings
            .page_states
            .iter_mut()
            .find(|state| state.path == path)
        {
            state.page_index = page_index;
            state.scroll_offset = scroll_offset;
            state.continuous_row_fraction = row_fraction;
        } else {
            self.settings.page_states.push(DocumentPageState {
                path,
                page_index,
                scroll_offset,
                continuous_row_fraction: row_fraction,
            });
        }
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        // Bound UI-thread work per frame. A burst of rendered RGBA pages can be
        // large; draining it all at once increases peak memory and causes visible
        // frame stalls while textures are uploaded.
        const MAX_EVENTS_PER_FRAME: usize = 4;
        let mut processed = 0_usize;
        while processed < MAX_EVENTS_PER_FRAME {
            let Some(event) = self.worker.as_ref().and_then(PdfWorker::try_event) else {
                break;
            };
            processed += 1;
            match event {
                PdfEvent::DocumentOpened {
                    generation,
                    page_count,
                    first_page_size,
                } if generation == self.generation => {
                    self.page_count = page_count;
                    self.document_ready = true;
                    if let Some(index) = self.active_tab {
                        if let Some(tab) = self.tabs.get_mut(index) {
                            tab.page_count = page_count;
                        }
                    }
                    let mut page_sizes = vec![first_page_size; page_count];
                    let mut page_sizes_known = vec![false; page_count];
                    let previous_len = page_count
                        .min(self.page_sizes.len())
                        .min(self.page_sizes_known.len());
                    for index in 0..previous_len {
                        if self.page_sizes_known[index] {
                            page_sizes[index] = self.page_sizes[index];
                            page_sizes_known[index] = true;
                        }
                    }
                    self.page_sizes = page_sizes;
                    self.page_sizes_known = page_sizes_known;
                    if page_count > 0 {
                        self.page_sizes_known[0] = true;
                    }
                    self.page_index = self.page_index.min(page_count.saturating_sub(1));
                    self.outline.clear();
                    self.metadata.clear();
                    self.attachments.clear();
                    self.signatures.clear();
                    self.details_requested_mask = 0;
                    self.details_loaded_mask = 0;
                    self.save_active_page();
                    self.status = format!("{} pages · rendering…", page_count);
                    self.last_error = None;
                    ctx.request_repaint();
                }
                PdfEvent::OutlineLoaded {
                    generation,
                    outline,
                } if generation == self.generation => {
                    self.outline = outline;
                    self.details_loaded_mask |= DETAILS_OUTLINE;
                    ctx.request_repaint();
                }
                PdfEvent::MetadataLoaded {
                    generation,
                    metadata,
                } if generation == self.generation => {
                    self.metadata = metadata;
                    self.details_loaded_mask |= DETAILS_METADATA;
                    ctx.request_repaint();
                }
                PdfEvent::AttachmentsLoaded {
                    generation,
                    attachments,
                } if generation == self.generation => {
                    self.attachments = attachments;
                    self.details_loaded_mask |= DETAILS_ATTACHMENTS;
                    ctx.request_repaint();
                }
                PdfEvent::SignaturesLoaded {
                    generation,
                    signatures,
                } if generation == self.generation => {
                    self.signatures = signatures;
                    self.details_loaded_mask |= DETAILS_SIGNATURES;
                    ctx.request_repaint();
                }
                PdfEvent::DocumentOpenFailed {
                    generation,
                    message,
                } if generation == self.generation => {
                    self.document_ready = false;
                    self.page_count = 0;
                    if let Some(index) = self.active_tab {
                        if let Some(tab) = self.tabs.get_mut(index) {
                            tab.page_count = 0;
                        }
                    }
                    self.pending.clear();
                    self.background_pending.clear();
                    self.tile_pending.clear();
                    self.last_error = Some(message.clone());
                    self.status = "Could not open document".to_owned();
                }
                PdfEvent::PageRendered {
                    request,
                    image,
                    page_size,
                    links,
                } if request.generation == self.generation => {
                    // Clear de-duplication before any stale-variant checks so a render
                    // that discovers Auto-Rotate geometry cannot leave a request stuck.
                    if let Some(tile) = request.tile {
                        let key = TileTextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            tile,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                        };
                        self.tile_pending.remove(&key);
                    } else {
                        let key = TextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            target_width: request.target_width,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                        };
                        self.pending.remove(&key);
                        self.background_pending.remove(&key);
                    }
                    if let Some(size) = self.page_sizes.get_mut(request.page_index) {
                        *size = page_size;
                    }
                    if let Some(known) = self.page_sizes_known.get_mut(request.page_index) {
                        *known = true;
                    }
                    self.sync_active_tab_page_geometry(request.page_index);

                    let active_color_options: ColorOptionsKey = self.color_options().into();
                    if request.color_mode != self.settings.color_mode
                        || request.color_options != active_color_options
                        || request.rotation_quarters
                            != self.effective_rotation_for_page(request.page_index)
                        || request.mirror_pages != self.settings.mirror_pages
                    {
                        // Drop stale output from a superseded color/rotation variant.
                        ctx.request_repaint();
                        continue;
                    }
                    // The worker validated the bitmap and converted it already.
                    let texture = ctx.load_texture(
                        format!(
                            "page-{}-{}-{}",
                            request.page_index, request.target_width, self.generation
                        ),
                        image,
                        TextureOptions::LINEAR,
                    );

                    if let Some(tile) = request.tile {
                        let key = TileTextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            tile,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                        };
                        self.tile_pending.remove(&key);
                        if !self.tile_texture_cache.contains_key(&key) {
                            self.insert_tile_texture(key, texture);
                        }
                    } else {
                        let key = TextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            target_width: request.target_width,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                        };
                        self.pending.remove(&key);
                        self.background_pending.remove(&key);
                        if key.target_width == THUMBNAIL_TARGET_WIDTH {
                            if !self.thumbnail_cache.contains_key(&key) {
                                self.insert_thumbnail(key, texture);
                            }
                        } else if !self.texture_cache.contains_key(&key) {
                            self.insert_texture(key, texture);
                        }
                        if let Some(path) = self.document_path.clone() {
                            self.page_links
                                .entry(path)
                                .or_default()
                                .insert(request.page_index, links);
                        }
                    }
                    ctx.request_repaint();
                }
                PdfEvent::TileRenderingUnsupported {
                    generation,
                    page_index,
                } if generation == self.generation => {
                    if let Some(path) = self.document_path.clone() {
                        self.tile_unsupported_pages
                            .insert((path.clone(), page_index));
                        // The worker may already have several tile requests queued
                        // for this page. Remove their UI de-duplication records; the
                        // worker remembers the unsupported page and skips them.
                        self.tile_pending.retain(|key| {
                            key.document_path != path || key.page_index != page_index
                        });
                    }
                    ctx.request_repaint();
                }
                PdfEvent::PageRenderFailed { request, message }
                    if request.generation == self.generation =>
                {
                    if let Some(tile) = request.tile {
                        let key = TileTextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            tile,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                        };
                        self.tile_pending.remove(&key);
                    } else {
                        let key = TextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            target_width: request.target_width,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                        };
                        self.pending.remove(&key);
                        self.background_pending.remove(&key);
                    }
                    self.last_error = Some(message);
                }
                PdfEvent::SearchCompleted {
                    generation,
                    search_id,
                    hits,
                } if generation == self.generation && search_id == self.search_id => {
                    self.search_hits = hits;
                    self.search_pending = false;
                    self.active_search_hit = if self.search_hits.is_empty() {
                        None
                    } else {
                        Some(0)
                    };
                    self.status = format!("{} matches", self.search_hits.len());
                    if let Some(first_hit) = self.search_hits.first() {
                        self.go_to_page(first_hit.page_index);
                    }
                    ctx.request_repaint();
                }
                PdfEvent::TextExtracted {
                    generation,
                    page_index,
                    text,
                } if generation == self.generation && self.pending_copy => {
                    self.pending_copy = false;
                    self.text_selection = None;
                    self.text_selection_dragging = false;
                    if text.is_empty() {
                        self.status = "No extractable text on this page".to_owned();
                    } else {
                        ctx.copy_text(text);
                        self.status = format!("Copied text from page {}", page_index + 1);
                    }
                }
                PdfEvent::DocumentTextExported {
                    generation,
                    path,
                    page_count,
                } if generation == self.generation => {
                    self.pending_text_export = false;
                    self.status = format!(
                        "Exported text from {page_count} pages to {}",
                        path.display()
                    );
                    self.last_error = None;
                }
                PdfEvent::DocumentTextExportFailed {
                    generation,
                    message,
                } if generation == self.generation => {
                    self.pending_text_export = false;
                    self.last_error = Some(message);
                    self.status = "Could not export document text".to_owned();
                }
                PdfEvent::AttachmentSaved {
                    generation,
                    name,
                    path,
                } if generation == self.generation => {
                    self.pending_attachment_saves = self.pending_attachment_saves.saturating_sub(1);
                    self.status = format!("Saved attachment '{}' to {}", name, path.display());
                    self.last_error = None;
                }
                PdfEvent::AttachmentSaveFailed {
                    generation,
                    message,
                } if generation == self.generation => {
                    self.pending_attachment_saves = self.pending_attachment_saves.saturating_sub(1);
                    self.last_error = Some(message);
                    self.status = "Could not save attachment".to_owned();
                }
                PdfEvent::AttachmentsSaved {
                    generation,
                    saved_count,
                    failures,
                    directory,
                } if generation == self.generation => {
                    self.pending_attachment_saves = self.pending_attachment_saves.saturating_sub(1);
                    self.status = format!(
                        "Saved {saved_count} attachment(s) to {}",
                        directory.display()
                    );
                    if failures.is_empty() {
                        self.last_error = None;
                    } else {
                        self.last_error = Some(failures.join("\n"));
                    }
                }
                PdfEvent::WorkerFailed(message) => {
                    self.last_error = Some(message);
                    self.status = "PDF rendering worker failed".to_owned();
                }
                _ => {}
            }
        }
        if processed == MAX_EVENTS_PER_FRAME {
            ctx.request_repaint();
        }
    }

    fn insert_texture(&mut self, key: TextureKey, texture: TextureHandle) {
        self.texture_cache.insert(key.clone(), texture);
        self.texture_order.retain(|existing| existing != &key);
        self.texture_order.push_back(key);
        self.trim_render_caches();
    }

    fn insert_thumbnail(&mut self, key: TextureKey, texture: TextureHandle) {
        self.thumbnail_cache.insert(key.clone(), texture);
        self.thumbnail_order.retain(|existing| existing != &key);
        self.thumbnail_order.push_back(key);
        while self.thumbnail_cache.len() > THUMBNAIL_CACHE_LIMIT {
            let Some(oldest) = self.thumbnail_order.pop_front() else {
                break;
            };
            self.thumbnail_cache.remove(&oldest);
        }
    }

    /// Marks `key` as recently used in whichever cache holds it.
    /// Returns `false` when it is not cached.
    fn touch_cached_texture(&mut self, key: &TextureKey) -> bool {
        let (cache, order) = if key.target_width == THUMBNAIL_TARGET_WIDTH {
            (&self.thumbnail_cache, &mut self.thumbnail_order)
        } else {
            (&self.texture_cache, &mut self.texture_order)
        };
        if !cache.contains_key(key) {
            return false;
        }
        order.retain(|existing| existing != key);
        order.push_back(key.clone());
        true
    }

    fn insert_tile_texture(&mut self, key: TileTextureKey, texture: TextureHandle) {
        self.tile_texture_cache.insert(key.clone(), texture);
        self.tile_texture_order.retain(|existing| existing != &key);
        self.tile_texture_order.push_back(key);
        self.trim_render_caches();
    }

    fn trim_render_caches(&mut self) {
        // Enforce per-cache limits first, then the combined byte estimate. When
        // the byte budget is exceeded, discard high-resolution detail tiles before
        // page previews so every visible page retains a low-resolution fallback.
        while self.tile_texture_cache.len() > TILE_TEXTURE_CACHE_LIMIT {
            let Some(oldest) = self.tile_texture_order.pop_front() else {
                break;
            };
            self.tile_texture_cache.remove(&oldest);
        }
        while self.texture_cache.len() > TEXTURE_CACHE_LIMIT {
            let Some(oldest) = self.texture_order.pop_front() else {
                break;
            };
            self.texture_cache.remove(&oldest);
        }
        while self.estimated_texture_cache_bytes() > TEXTURE_CACHE_BUDGET_BYTES {
            if self.tile_texture_cache.len() > 1 {
                if let Some(oldest) = self.tile_texture_order.pop_front() {
                    self.tile_texture_cache.remove(&oldest);
                    continue;
                }
            }
            if self.texture_cache.len() > 1 {
                if let Some(oldest) = self.texture_order.pop_front() {
                    self.texture_cache.remove(&oldest);
                    continue;
                }
            }
            break;
        }
    }

    fn estimated_texture_cache_bytes(&self) -> usize {
        self.texture_cache
            .values()
            .chain(self.tile_texture_cache.values())
            .fold(0_usize, |total, texture| {
                let [width, height] = texture.size();
                total.saturating_add(width.saturating_mul(height).saturating_mul(4))
            })
    }

    fn invalidate_render_cache(&mut self) {
        self.texture_cache.clear();
        self.texture_order.clear();
        self.tile_texture_cache.clear();
        self.tile_texture_order.clear();
        self.thumbnail_cache.clear();
        self.thumbnail_order.clear();
        self.tile_pending.clear();
        self.pending.clear();
        self.background_pending.clear();
        self.zoom_render_debounce_until = None;
    }

    fn color_options(&self) -> ColorOptions {
        ColorOptions {
            preserve_color_pixels: self.settings.preserve_color_pixels,
            text_rgb: self.settings.custom_text_rgb,
            background_rgb: self.settings.custom_background_rgb,
        }
    }

    fn texture_key(&self, page_index: usize, target_width: i32) -> TextureKey {
        TextureKey {
            document_path: self.document_path.clone().unwrap_or_default(),
            page_index,
            target_width,
            color_mode: self.settings.color_mode,
            color_options: self.color_options().into(),
            rotation_quarters: self.effective_rotation_for_page(page_index),
            mirror_pages: self.settings.mirror_pages,
        }
    }

    fn tile_texture_key(&self, page_index: usize, tile: PdfTileSpec) -> TileTextureKey {
        TileTextureKey {
            document_path: self.document_path.clone().unwrap_or_default(),
            page_index,
            tile,
            color_mode: self.settings.color_mode,
            color_options: self.color_options().into(),
            rotation_quarters: self.effective_rotation_for_page(page_index),
            mirror_pages: self.settings.mirror_pages,
        }
    }

    fn cached_tile_texture(&mut self, key: &TileTextureKey) -> Option<TextureHandle> {
        let texture = self.tile_texture_cache.get(key).cloned()?;
        self.tile_texture_order.retain(|existing| existing != key);
        self.tile_texture_order.push_back(key.clone());
        Some(texture)
    }

    fn request_tile_texture(&mut self, key: &TileTextureKey) {
        if self.tile_texture_cache.contains_key(key) {
            self.tile_texture_order.retain(|existing| existing != key);
            self.tile_texture_order.push_back(key.clone());
            return;
        }
        if !self.document_ready
            || self.tile_pending.contains(key)
            || self.tile_pending.len() >= MAX_PENDING_TILES
            || self
                .zoom_render_debounce_until
                .is_some_and(|deadline| Instant::now() < deadline)
        {
            return;
        }
        let request = PdfRenderRequest {
            generation: self.generation,
            page_index: key.page_index,
            target_width: key.tile.full_width,
            color_mode: key.color_mode,
            color_options: key.color_options,
            rotation_quarters: key.rotation_quarters,
            mirror_pages: key.mirror_pages,
            tile: Some(key.tile),
        };
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        match worker.request_page(request) {
            Ok(()) => {
                self.tile_pending.insert(key.clone());
            }
            Err(message) if message.contains("full") || message.contains("queue is full") => {
                // The next visible frame retries this tile after the queue drains.
            }
            Err(message) => self.last_error = Some(message),
        }
    }

    fn draw_visible_tiles(
        &mut self,
        ui: &mut egui::Ui,
        page_index: usize,
        image_rect: Rect,
        full_width: i32,
        full_height: i32,
    ) {
        let specs = visible_tile_specs(
            image_rect,
            ui.clip_rect(),
            full_width,
            full_height,
            TILE_SIZE,
        );
        for tile in specs {
            let key = self.tile_texture_key(page_index, tile);
            self.request_tile_texture(&key);
            let Some(texture) = self.cached_tile_texture(&key) else {
                continue;
            };
            let left = image_rect.left() + image_rect.width() * tile.x as f32 / full_width as f32;
            let top = image_rect.top() + image_rect.height() * tile.y as f32 / full_height as f32;
            let right = image_rect.left()
                + image_rect.width() * (tile.x + tile.width) as f32 / full_width as f32;
            let bottom = image_rect.top()
                + image_rect.height() * (tile.y + tile.height) as f32 / full_height as f32;
            let tile_rect = Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom));
            ui.painter().image(
                texture.id(),
                tile_rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }

    fn best_cached_texture_key(&self, requested: &TextureKey) -> Option<TextureKey> {
        best_cached_resolution(requested, self.texture_cache.keys()).cloned()
    }

    fn has_cached_preview(&self, requested: &TextureKey) -> bool {
        self.texture_cache
            .keys()
            .chain(self.thumbnail_cache.keys())
            .any(|candidate| {
                same_render_variant(candidate, requested)
                    && candidate.target_width != requested.target_width
            })
    }

    fn cached_texture_for_display(&mut self, requested: &TextureKey) -> Option<TextureHandle> {
        let Some(key) = self.best_cached_texture_key(requested) else {
            // No page-sized bitmap yet: show the sidebar thumbnail as a blurry
            // placeholder until the real render arrives.
            let key = best_cached_resolution(requested, self.thumbnail_cache.keys())?;
            return self.thumbnail_cache.get(key).cloned();
        };
        self.texture_order.retain(|existing| existing != &key);
        self.texture_order.push_back(key.clone());
        self.texture_cache.get(&key).cloned()
    }

    fn paint_dragon_logo(&self, ui: &mut egui::Ui, size: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 7.0, Color32::from_rgb(239, 239, 234));
        ui.painter().image(
            self.dragon_logo.id(),
            rect.shrink(2.0),
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    fn prefetch_next_row(&mut self) {
        if !self.document_ready
            || self.page_count == 0
            || self.last_target_width < 320
            || self.pending.len() >= 4
            || self
                .zoom_render_debounce_until
                .is_some_and(|deadline| Instant::now() < deadline)
        {
            return;
        }
        let current_row = self.row_for_page(self.page_index);
        let next_row = current_row.saturating_add(1);
        if next_row >= self.page_row_count() {
            return;
        }
        // Visible rows have already requested their pages during document_area().
        // Queue only the immediately following row, so navigation is warm without
        // flooding the single PDFium worker or growing the memory cache.
        let prefetch_width = if self.last_target_width > TILE_RENDER_THRESHOLD {
            TILE_PREVIEW_WIDTH.min(self.last_target_width)
        } else {
            self.last_target_width
        };
        for page in self.pages_for_row(next_row) {
            let key = self.texture_key(page, prefetch_width);
            self.request_prefetch_texture(&key);
        }
    }

    fn request_document_details_if_needed(&mut self) {
        if !self.document_ready || self.page_count == 0 || self.details_loaded_mask == DETAILS_ALL {
            return;
        }
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        // Load expensive ancillary information only when the user opens the UI
        // that needs it. Normal reading does not pay for attachment/signature scans.
        let sidebar_visible = self.settings.show_sidebar;
        let want_outline = (sidebar_visible && self.settings.sidebar_mode == SidebarMode::Outline)
            || self.show_command_palette;
        let want_metadata = self.show_properties;
        let want_attachments =
            sidebar_visible && self.settings.sidebar_mode == SidebarMode::Attachments;
        let want_signatures =
            sidebar_visible && self.settings.sidebar_mode == SidebarMode::Signatures;
        let next = if want_outline
            && self.details_requested_mask & DETAILS_OUTLINE == 0
            && self.details_loaded_mask & DETAILS_OUTLINE == 0
        {
            Some((DETAILS_OUTLINE, worker.load_outline(self.generation)))
        } else if want_metadata
            && self.details_requested_mask & DETAILS_METADATA == 0
            && self.details_loaded_mask & DETAILS_METADATA == 0
        {
            Some((DETAILS_METADATA, worker.load_metadata(self.generation)))
        } else if want_attachments
            && self.details_requested_mask & DETAILS_ATTACHMENTS == 0
            && self.details_loaded_mask & DETAILS_ATTACHMENTS == 0
        {
            Some((
                DETAILS_ATTACHMENTS,
                worker.load_attachments(self.generation),
            ))
        } else if want_signatures
            && self.details_requested_mask & DETAILS_SIGNATURES == 0
            && self.details_loaded_mask & DETAILS_SIGNATURES == 0
        {
            Some((DETAILS_SIGNATURES, worker.load_signatures(self.generation)))
        } else {
            None
        };

        if let Some((bit, result)) = next {
            match result {
                Ok(()) => self.details_requested_mask |= bit,
                Err(message)
                    if message.contains("full") || message.contains("Background queue") => {}
                Err(message) => self.last_error = Some(message),
            }
            // Exactly one ancillary operation is queued per frame. Visible pages
            // can jump ahead between these smaller units of background work.
        }
    }

    fn request_texture(&mut self, key: &TextureKey) {
        self.request_texture_with_priority(key, false);
    }

    fn request_prefetch_texture(&mut self, key: &TextureKey) {
        self.request_texture_with_priority(key, true);
    }

    fn request_texture_with_priority(&mut self, key: &TextureKey, background: bool) {
        if self.touch_cached_texture(key) {
            return;
        }
        if self
            .zoom_render_debounce_until
            .is_some_and(|deadline| Instant::now() < deadline)
            && self.has_cached_preview(key)
        {
            // The closest cached resolution is already being painted. Avoid a burst
            // of PDFium renders for every intermediate wheel/pinch zoom step.
            return;
        }
        // During tab reactivation, paint any retained texture immediately but do not
        // send a cache-miss render until the worker confirms the matching document open.
        if !self.document_ready {
            return;
        }

        let promoted_background = if background {
            if self.pending.contains(key) || self.background_pending.contains(key) {
                return;
            }
            false
        } else {
            if self.pending.contains(key) {
                return;
            }
            // If the page was queued as speculative prefetch and has become
            // visible, enqueue a priority copy. A late background duplicate is
            // discarded when its result arrives if the visible render won first.
            self.background_pending.remove(key)
        };

        let request = PdfRenderRequest {
            generation: self.generation,
            page_index: key.page_index,
            target_width: key.target_width,
            color_mode: key.color_mode,
            color_options: key.color_options,
            rotation_quarters: key.rotation_quarters,
            mirror_pages: key.mirror_pages,
            tile: None,
        };
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        let result = if background {
            worker.prefetch_page(request)
        } else {
            worker.request_page(request)
        };
        match result {
            Ok(()) => {
                if background {
                    self.background_pending.insert(key.clone());
                } else {
                    self.pending.insert(key.clone());
                }
            }
            Err(message) if message.contains("full") || message.contains("Background queue") => {
                // The speculative job is still sitting in the background queue if
                // the priority queue rejected its promoted copy; keep de-duplication.
                if promoted_background {
                    self.background_pending.insert(key.clone());
                }
                if !background {
                    self.status = message;
                }
            }
            Err(message) => self.last_error = Some(message),
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        // Native Windows hook captures the MK_CONTROL flag before Winit drops it.
        // The accumulated delta is in WHEEL_DELTA units (120 per wheel detent).
        #[cfg(target_os = "windows")]
        let touchpad_zoom_wheel_delta = crate::windows_touchpad::take_zoom_wheel_delta();
        #[cfg(not(target_os = "windows"))]
        let touchpad_zoom_wheel_delta = 0_i32;

        let escape_pressed = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if escape_pressed {
            if self.text_selection.is_some() || self.text_selection_dragging {
                self.text_selection = None;
                self.text_selection_dragging = false;
                self.pan_dragging = false;
                self.pan_last_pointer = None;
                self.status = "Selection cleared".to_owned();
                return;
            }
            if self.show_search || !self.search_hits.is_empty() || !self.search_query.is_empty() {
                self.clear_search();
                self.show_search = false;
                return;
            }
        }

        // Handle pointer zoom before the keyboard-focus early return. A focused
        // Search/Go To text field must not cause a trackpad pinch over the PDF to
        // fall through to ScrollArea as an ordinary scroll gesture.
        let (
            zoom_delta,
            zoom_event,
            zoom_wheel_event,
            scroll_delta,
            smooth_scroll_delta,
            command,
            shift,
            secondary_down,
            pointer_position,
        ) = ctx.input(|input| {
            (
                input.zoom_delta(),
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Zoom(_))),
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::MouseWheel { modifiers, .. }
                            if modifiers.ctrl || modifiers.command || modifiers.mac_cmd
                    )
                }),
                input.raw_scroll_delta,
                input.smooth_scroll_delta,
                input.modifiers.command,
                input.modifiers.shift,
                input.pointer.button_down(egui::PointerButton::Secondary),
                input
                    .pointer
                    .hover_pos()
                    .or_else(|| input.pointer.interact_pos()),
            )
        });

        // egui 0.29.1 keeps an internal unprocessed scroll tail and emits it over
        // several later frames. It can also deliver a native Event::Zoom separately
        // from MouseWheel events. Treat either an explicit Zoom event or a changed
        // zoom factor as a pinch/zoom gesture and keep wheel scrolling locked until
        // the input stream has been quiet for a longer settling window.
        let zoom_gesture = zoom_event || zoom_wheel_event || (zoom_delta - 1.0).abs() > 0.0001;
        let native_windows_pinch = touchpad_zoom_wheel_delta != 0;
        let modified_wheel_zoom = !zoom_gesture
            && !native_windows_pinch
            && (command || secondary_down)
            && scroll_delta.y.abs() > 0.0;
        let zoom_input = zoom_gesture || native_windows_pinch || modified_wheel_zoom;
        if zoom_gesture {
            // egui already converted this event into its zoom factor.
            self.apply_zoom_factor(zoom_delta);
        } else if native_windows_pinch {
            // Winit 0.29 drops the synthetic MK_CONTROL flag, so use the original
            // native wheel delta captured by the Windows message observer.
            #[cfg(target_os = "windows")]
            self.apply_zoom_factor(crate::windows_touchpad::zoom_factor_from_delta(
                touchpad_zoom_wheel_delta,
            ));
        } else if modified_wheel_zoom {
            let factor = (-scroll_delta.y / 420.0).exp();
            self.apply_zoom_factor(factor);
        }

        if zoom_input {
            // Capture the cursor at the instant of the zoom gesture. The document
            // layout consumes this screen position after it knows the actual viewport.
            self.zoom_anchor_pointer = pointer_position;
            if !self.zoom_scroll_lock_active {
                // A fresh ScrollArea identity clears kinetic velocity from any earlier
                // scroll/fling. The offset is restored from the viewport anchor below.
                self.scroll_area_epoch = self.scroll_area_epoch.wrapping_add(1);
            }
            self.zoom_scroll_lock_active = true;
            self.zoom_scroll_quiet_frames = 0;
            self.zoom_anchor_pending = true;
        } else if self.zoom_scroll_lock_active {
            let has_scroll_tail =
                scroll_delta.length_sq() > 0.0001 || smooth_scroll_delta.length_sq() > 0.0001;
            if has_scroll_tail {
                self.zoom_scroll_quiet_frames = 0;
            } else {
                self.zoom_scroll_quiet_frames = self.zoom_scroll_quiet_frames.saturating_add(1);
            }
            if self.zoom_scroll_quiet_frames >= 15 {
                self.zoom_scroll_lock_active = false;
                self.zoom_scroll_quiet_frames = 0;
            }
        }

        if self.zoom_scroll_lock_active {
            // Clear both publicly exposed accumulators every locked frame. egui's
            // internal smoothing tail is allowed to decay, but ScrollArea cannot consume it.
            ctx.input_mut(|input| {
                input.raw_scroll_delta = Vec2::ZERO;
                input.smooth_scroll_delta = Vec2::ZERO;
            });
            ctx.request_repaint();
        }
        if shift && scroll_delta.y.abs() > 0.0 {
            ctx.request_repaint();
        }

        if ctx.wants_keyboard_input() {
            return;
        }

        let (
            open,
            find,
            go_to,
            favorite,
            copy,
            select_all,
            close_tab,
            save_as,
            print,
            new_window,
            reload,
            quit,
            close_shortcut,
            page_down,
            page_up,
            arrow_right,
            arrow_left,
            first_page,
            last_page,
            find_next,
            find_previous,
            fullscreen,
            presentation,
            toggle_sidebar,
            fit_page,
            actual_size,
            fit_width,
            fit_content,
            fit_height,
            properties,
            single_view,
            facing_view,
            book_view,
            continuous,
            zoom_cycle,
            command_palette,
            escape,
            space_pressed,
            space_released,
            history_back,
            history_forward,
            next_tab,
            previous_tab,
        ) = ctx.input(|input| {
            let pressed = |action| shortcut_pressed(input, &self.settings.shortcuts, action);
            (
                pressed(ShortcutAction::Open),
                pressed(ShortcutAction::Find),
                pressed(ShortcutAction::GoToPage),
                pressed(ShortcutAction::ToggleFavorite),
                pressed(ShortcutAction::CopyText),
                pressed(ShortcutAction::SelectAll),
                pressed(ShortcutAction::CloseTab)
                    || (input.key_pressed(egui::Key::F4) && input.modifiers.command),
                pressed(ShortcutAction::SaveAs),
                pressed(ShortcutAction::Print),
                pressed(ShortcutAction::NewWindow),
                pressed(ShortcutAction::Reload),
                pressed(ShortcutAction::Quit),
                pressed(ShortcutAction::QuickCloseTab),
                pressed(ShortcutAction::NextPage),
                pressed(ShortcutAction::PreviousPage),
                input.key_pressed(egui::Key::ArrowRight)
                    && !input.modifiers.alt
                    && !input.modifiers.command
                    && !self.settings.shortcuts.iter().any(|binding| {
                        binding.key == ShortcutKey::ArrowRight
                            && binding.ctrl == input.modifiers.command
                            && binding.shift == input.modifiers.shift
                            && binding.alt == input.modifiers.alt
                    }),
                input.key_pressed(egui::Key::ArrowLeft)
                    && !input.modifiers.alt
                    && !input.modifiers.command
                    && !self.settings.shortcuts.iter().any(|binding| {
                        binding.key == ShortcutKey::ArrowLeft
                            && binding.ctrl == input.modifiers.command
                            && binding.shift == input.modifiers.shift
                            && binding.alt == input.modifiers.alt
                    }),
                pressed(ShortcutAction::FirstPage),
                pressed(ShortcutAction::LastPage),
                pressed(ShortcutAction::FindNext),
                pressed(ShortcutAction::FindPrevious),
                pressed(ShortcutAction::Fullscreen),
                pressed(ShortcutAction::Presentation)
                    || (input.key_pressed(egui::Key::L) && input.modifiers.command),
                pressed(ShortcutAction::ToggleSidebar),
                pressed(ShortcutAction::FitPage),
                pressed(ShortcutAction::ActualSize),
                pressed(ShortcutAction::FitWidth),
                pressed(ShortcutAction::FitContent),
                pressed(ShortcutAction::FitHeight),
                pressed(ShortcutAction::Properties),
                pressed(ShortcutAction::SingleView),
                pressed(ShortcutAction::FacingView),
                pressed(ShortcutAction::BookView),
                pressed(ShortcutAction::ToggleContinuous),
                pressed(ShortcutAction::CycleZoom),
                pressed(ShortcutAction::CommandPalette),
                input.key_pressed(egui::Key::Escape),
                input.key_pressed(egui::Key::Space),
                input.key_released(egui::Key::Space),
                pressed(ShortcutAction::HistoryBack),
                pressed(ShortcutAction::HistoryForward),
                pressed(ShortcutAction::NextTab),
                pressed(ShortcutAction::PreviousTab),
            )
        });

        let open_new_tab = ctx.input(|input| {
            shortcut_pressed(input, &self.settings.shortcuts, ShortcutAction::NewTab)
        });
        let hand_tool_toggle = ctx.input(|input| {
            shortcut_pressed(
                input,
                &self.settings.shortcuts,
                ShortcutAction::ToggleHandTool,
            )
        });
        let quick_fullscreen = ctx.input(|input| {
            shortcut_pressed(
                input,
                &self.settings.shortcuts,
                ShortcutAction::QuickFullscreen,
            )
        });
        let show_outline_shortcut = ctx.input(|input| {
            shortcut_pressed(input, &self.settings.shortcuts, ShortcutAction::ShowOutline)
        });
        if open {
            self.open_dialog();
        }
        if open_new_tab {
            self.open_dialog();
        }
        if quick_fullscreen {
            self.toggle_fullscreen();
        }
        if hand_tool_toggle {
            self.hand_tool = !self.hand_tool;
            self.status = if self.hand_tool {
                "Hand tool enabled"
            } else {
                "Selection tool enabled"
            }
            .to_owned();
        }
        if find {
            self.show_search = !self.show_search;
        }
        if go_to {
            self.goto_page_input = if self.page_count > 0 {
                (self.page_index + 1).to_string()
            } else {
                String::new()
            };
            self.show_goto_dialog = true;
        }
        if favorite {
            self.toggle_favorite();
        }
        if select_all && self.page_count > 0 {
            self.text_selection = Some(TextSelection {
                page_index: self.page_index,
                bounds: [0.0, 0.0, 1.0, 1.0],
            });
            self.text_selection_dragging = false;
        }
        if copy {
            self.copy_page_text();
        }
        if close_tab {
            if let Some(index) = self.active_tab {
                self.close_tab(index);
            }
        }
        if save_as {
            self.save_as();
        }
        if print {
            self.print_current();
        }
        if new_window {
            self.open_new_window();
        }
        if reload {
            self.reload_active();
        }
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if close_shortcut {
            if let Some(index) = self.active_tab {
                self.close_tab(index);
            }
        }
        if page_down {
            self.next_page();
        }
        if page_up {
            self.previous_page();
        }
        if arrow_right {
            if self.settings.manga_mode {
                self.previous_page();
            } else {
                self.next_page();
            }
        }
        if arrow_left {
            if self.settings.manga_mode {
                self.next_page();
            } else {
                self.previous_page();
            }
        }
        if first_page {
            self.go_to_page(0);
        }
        if last_page && self.page_count > 0 {
            self.go_to_page(self.page_count - 1);
        }
        if find_next {
            self.next_search_hit();
        }
        if find_previous {
            self.previous_search_hit();
        }
        if fullscreen {
            self.toggle_fullscreen();
        }
        if presentation {
            self.toggle_presentation(ctx);
        }
        if toggle_sidebar {
            self.settings.show_sidebar = !self.settings.show_sidebar;
        }
        if show_outline_shortcut {
            self.settings.show_sidebar = true;
            self.settings.sidebar_mode = SidebarMode::Outline;
        }
        if fit_page {
            self.settings.fit_page = true;
            self.settings.fit_width = false;
            self.settings.fit_height = false;
        }
        if actual_size {
            self.settings.zoom = 1.0;
            self.settings.fit_page = false;
            self.settings.fit_width = false;
            self.settings.fit_height = false;
        }
        if fit_width {
            self.settings.fit_width = true;
            self.settings.fit_page = false;
            self.settings.fit_height = false;
        }
        if fit_content {
            self.settings.fit_page = true;
            self.settings.fit_width = false;
            self.settings.fit_height = false;
        }
        if fit_height {
            self.settings.fit_height = true;
            self.settings.fit_page = false;
            self.settings.fit_width = false;
        }
        if properties {
            self.show_properties = true;
        }
        if single_view {
            self.set_layout(PageLayout::Single);
        }
        if facing_view {
            self.set_layout(PageLayout::Facing);
        }
        if book_view {
            self.set_layout(PageLayout::Book);
        }
        if continuous {
            self.settings.continuous = !self.settings.continuous;
        }
        if zoom_cycle {
            self.settings.zoom = if self.settings.zoom < 1.2 {
                1.5
            } else if self.settings.zoom < 1.8 {
                2.0
            } else {
                1.0
            };
            self.settings.fit_width = false;
            self.settings.fit_page = false;
            self.settings.fit_height = false;
        }
        if command_palette {
            self.show_command_palette = !self.show_command_palette;
        }
        if escape && self.show_command_palette {
            self.show_command_palette = false;
            self.command_query.clear();
        } else if escape && self.presentation_mode {
            self.toggle_presentation(ctx);
        }
        if space_pressed {
            self.space_pan_used = false;
        }
        if space_released {
            // Releasing Space while the primary mouse button is still held is part
            // of a Space+drag gesture, even if the drag threshold was not crossed yet.
            let primary_still_down =
                ctx.input(|input| input.pointer.button_down(egui::PointerButton::Primary));
            let was_pan = self.space_pan_used || primary_still_down;
            // If Space is released before the mouse, keep temporary hand mode latched
            // until the drag ends rather than falling back to area selection mid-drag.
            self.space_pan_used = primary_still_down;
            if !was_pan {
                if self.presentation_mode || !shift {
                    self.next_page();
                } else {
                    self.previous_page();
                }
            }
        }
        if history_back {
            self.history_back();
        }
        if history_forward {
            self.history_forward();
        }
        if next_tab {
            self.switch_tab(1);
        }
        if previous_tab {
            self.switch_tab(-1);
        }
        let numbered_tab = ctx.input(|input| {
            if !input.modifiers.alt {
                return None;
            }
            let keys = [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
                egui::Key::Num7,
                egui::Key::Num8,
                egui::Key::Num9,
            ];
            keys.iter()
                .position(|key| input.key_pressed(*key))
                .map(|index| index + 1)
        });
        if let Some(number) = numbered_tab {
            let index = if number == 9 {
                self.tabs.len().saturating_sub(1)
            } else {
                number - 1
            };
            if index < self.tabs.len() {
                self.activate_tab(index);
            }
        }

        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        for path in dropped.into_iter().filter_map(|file| file.path) {
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            {
                self.open_path(path);
            }
        }
    }

    fn apply_zoom_factor(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.settings.zoom = (self.settings.zoom * factor).clamp(0.25, 8.0);
            self.settings.fit_width = false;
            self.settings.fit_page = false;
            self.settings.fit_height = false;
            self.status = format!("Zoom {:.0}%", self.settings.zoom * 100.0);
        }
    }

    fn switch_tab(&mut self, direction: isize) {
        if self.tabs.len() < 2 {
            return;
        }
        let current = self.active_tab.unwrap_or(0) as isize;
        let count = self.tabs.len() as isize;
        let next = (current + direction).rem_euclid(count) as usize;
        self.activate_tab(next);
    }

    fn set_page(&mut self, page_index: usize, remember: bool) {
        if self.page_count == 0 {
            return;
        }
        let target = self.normalize_page_start(page_index.min(self.page_count - 1));
        if target != self.page_index {
            if remember {
                self.back_history.push(self.page_index);
                if self.back_history.len() > 100 {
                    self.back_history.remove(0);
                }
                self.forward_history.clear();
            }
            self.page_index = target;
            if self
                .text_selection
                .is_some_and(|selection| selection.page_index != target)
            {
                self.text_selection = None;
                self.text_selection_dragging = false;
            }
            self.save_active_page();
        }
    }

    fn normalize_page_start(&self, page_index: usize) -> usize {
        match self.settings.layout {
            PageLayout::Single => page_index,
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => page_index,
            PageLayout::Facing => (page_index / 2) * 2,
            PageLayout::Book => {
                if page_index == 0 {
                    0
                } else {
                    1 + ((page_index - 1) / 2) * 2
                }
            }
        }
    }

    fn go_to_page(&mut self, page_index: usize) {
        self.set_page(page_index, true);
        if self.settings.continuous && self.page_count > 0 {
            self.pending_scroll_to_page = Some(self.page_index);
        }
    }

    fn next_page(&mut self) {
        if self.page_count == 0 {
            return;
        }
        let step = match self.settings.layout {
            PageLayout::Single => 1,
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => 1,
            PageLayout::Facing => 2,
            PageLayout::Book if self.page_index == 0 => 1,
            PageLayout::Book => 2,
        };
        self.go_to_page((self.page_index + step).min(self.page_count - 1));
    }

    fn previous_page(&mut self) {
        if self.page_count == 0 {
            return;
        }
        let target = match self.settings.layout {
            PageLayout::Single => self.page_index.saturating_sub(1),
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => {
                self.page_index.saturating_sub(1)
            }
            PageLayout::Facing => self.page_index.saturating_sub(2),
            PageLayout::Book if self.page_index <= 1 => 0,
            PageLayout::Book => self.page_index.saturating_sub(2),
        };
        self.go_to_page(target);
    }

    fn history_back(&mut self) {
        if let Some(target) = self.back_history.pop() {
            self.forward_history.push(self.page_index);
            self.set_page(target, false);
        }
    }

    fn history_forward(&mut self) {
        if let Some(target) = self.forward_history.pop() {
            self.back_history.push(self.page_index);
            self.set_page(target, false);
        }
    }

    fn set_layout(&mut self, layout: PageLayout) {
        if self.settings.layout != layout {
            self.settings.layout = layout;
            self.page_index = self.normalize_page_start(self.page_index);
            self.save_active_page();
            self.invalidate_render_cache();
        }
    }

    fn toggle_favorite(&mut self) {
        let Some(path) = self.document_path.as_ref() else {
            return;
        };
        let path_string = path.to_string_lossy().into_owned();
        if let Some(index) = self.settings.favorites.iter().position(|favorite| {
            favorite.path == path_string && favorite.page_index == self.page_index
        }) {
            self.settings.favorites.remove(index);
            self.status = "Favorite removed".to_owned();
        } else {
            self.settings.favorites.push(FavoritePage {
                path: path_string,
                page_index: self.page_index,
                label: format!("{} · page {}", self.document_name, self.page_index + 1),
            });
            self.status = "Page added to favorites".to_owned();
        }
    }

    fn export_document_text(&mut self) {
        let Some(path) = self.document_path.as_ref() else {
            self.status = "Open a PDF before exporting text".to_owned();
            return;
        };
        let suggested = path
            .file_stem()
            .map(|name| format!("{}.txt", name.to_string_lossy()))
            .unwrap_or_else(|| "document.txt".to_owned());
        let Some(destination) = rfd::FileDialog::new()
            .set_file_name(&suggested)
            .add_filter("Text file", &["txt"])
            .save_file()
        else {
            return;
        };
        if let Some(worker) = self.worker.as_ref() {
            match worker.export_text(self.generation, destination) {
                Ok(()) => {
                    self.pending_text_export = true;
                    self.status = "Extracting text from document…".to_owned();
                    self.last_error = None;
                }
                Err(message) => self.last_error = Some(message),
            }
        }
    }

    fn save_as(&mut self) {
        let Some(source) = self.document_path.clone() else {
            return;
        };
        let default_name = source
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let destination = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .set_file_name(default_name)
            .save_file();
        let Some(destination) = destination else {
            return;
        };
        let same_file = destination
            .canonicalize()
            .ok()
            .is_some_and(|path| path == source);
        if source == destination || same_file {
            self.status = "Choose a different file name for Save As".to_owned();
            return;
        }
        match std::fs::copy(&source, &destination) {
            Ok(_) => {
                self.status = format!("Saved a copy to {}", destination.display());
                self.settings
                    .recent_files
                    .retain(|item| *item != destination);
                self.settings
                    .recent_files
                    .insert(0, destination.to_string_lossy().into_owned());
                self.settings.recent_files.truncate(12);
            }
            Err(error) => self.last_error = Some(format!("Could not save PDF copy: {error}")),
        }
    }

    fn print_current(&mut self) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        #[cfg(target_os = "windows")]
        let result = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                "Start-Process -FilePath $env:DDPDF_PRINT_FILE -Verb Print",
            ])
            .env("DDPDF_PRINT_FILE", &path)
            .spawn();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let result = Command::new("lp").arg(&path).spawn();
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        let result: std::io::Result<std::process::Child> = Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Printing is not supported on this platform",
        ));

        match result {
            Ok(_) => self.status = "Sent the document to the system print handler".to_owned(),
            Err(error) => self.last_error = Some(format!("Could not start printing: {error}")),
        }
    }

    fn open_new_window(&mut self) {
        let executable = match std::env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                self.last_error = Some(format!("Could not locate DDpdf executable: {error}"));
                return;
            }
        };
        let new_session_id = new_session_window_id();
        let mut command = Command::new(executable);
        command.arg(SESSION_WINDOW_ARGUMENT).arg(new_session_id);
        if let Some(path) = &self.document_path {
            command.arg(path);
        }
        match command.spawn() {
            Ok(_) => self.status = "Opened a new DDpdf window".to_owned(),
            Err(error) => self.last_error = Some(format!("Could not open a new window: {error}")),
        }
    }

    fn reload_active(&mut self) {
        let Some(index) = self.active_tab else {
            return;
        };
        self.save_active_page();
        let path = self.tabs[index].path.clone();
        self.texture_cache
            .retain(|key, _| key.document_path != path);
        self.texture_order.retain(|key| key.document_path != path);
        self.tile_texture_cache
            .retain(|key, _| key.document_path != path);
        self.tile_texture_order
            .retain(|key| key.document_path != path);
        self.thumbnail_cache
            .retain(|key, _| key.document_path != path);
        self.thumbnail_order.retain(|key| key.document_path != path);
        self.tile_pending.retain(|key| key.document_path != path);
        self.tile_unsupported_pages
            .retain(|(cached_path, _)| cached_path != &path);
        self.pending.retain(|key| key.document_path != path);
        self.background_pending
            .retain(|key| key.document_path != path);
        self.page_links.remove(&path);
        self.tabs[index].page_sizes.clear();
        self.tabs[index].page_sizes_known.clear();
        self.active_tab = None;
        self.activate_tab(index);
    }

    fn copy_page_text(&mut self) {
        if self.page_count == 0 {
            return;
        }
        let selection = self.text_selection;
        let (page_index, rect) = selection
            .map(|selection| {
                (
                    selection.page_index,
                    Some(self.display_rect_to_pdf_rect(selection.page_index, selection.bounds)),
                )
            })
            .unwrap_or((self.page_index, None));
        if let Some(worker) = self.worker.as_ref() {
            match worker.extract_text(self.generation, page_index, rect) {
                Ok(()) => {
                    self.pending_copy = true;
                    self.status = "Extracting page text…".to_owned();
                }
                Err(error) => self.last_error = Some(error),
            }
        }
    }

    fn clear_search(&mut self) {
        // Invalidate any in-flight worker response so cleared highlights cannot reappear.
        self.search_id = self.search_id.wrapping_add(1);
        self.search_query.clear();
        self.last_search_query.clear();
        self.search_hits.clear();
        self.active_search_hit = None;
        self.search_pending = false;
        if self.settings.sidebar_mode == SidebarMode::Search {
            self.settings.sidebar_mode = SidebarMode::Thumbnails;
        }
        self.status = "Search cleared".to_owned();
    }

    fn run_search(&mut self) {
        let query = self.search_query.trim().to_owned();
        if query.is_empty() || self.page_count == 0 {
            return;
        }
        self.search_id = self.search_id.wrapping_add(1);
        self.search_pending = true;
        self.search_hits.clear();
        self.active_search_hit = None;
        self.last_search_query = query.clone();
        self.settings.sidebar_mode = SidebarMode::Search;
        self.settings.show_sidebar = true;
        self.status = "Searching document…".to_owned();
        if let Some(worker) = self.worker.as_ref() {
            if let Err(error) = worker.search(
                self.generation,
                self.search_id,
                query,
                self.search_match_case,
                self.search_whole_word,
            ) {
                self.search_pending = false;
                self.last_error = Some(error);
            }
        }
    }

    fn next_search_hit(&mut self) {
        if self.search_hits.is_empty() {
            if !self.search_query.trim().is_empty() {
                self.run_search();
            }
            return;
        }
        let next = self
            .active_search_hit
            .map(|index| (index + 1) % self.search_hits.len())
            .unwrap_or_else(|| {
                self.search_hits
                    .iter()
                    .position(|hit| hit.page_index >= self.page_index)
                    .unwrap_or(0)
            });
        self.active_search_hit = Some(next);
        let page = self.search_hits[next].page_index;
        self.go_to_page(page);
        self.status = format!("Search result {} of {}", next + 1, self.search_hits.len());
    }

    fn previous_search_hit(&mut self) {
        if self.search_hits.is_empty() {
            return;
        }
        let previous = self
            .active_search_hit
            .map(|index| index.checked_sub(1).unwrap_or(self.search_hits.len() - 1))
            .unwrap_or_else(|| {
                self.search_hits
                    .iter()
                    .rposition(|hit| hit.page_index <= self.page_index)
                    .unwrap_or(self.search_hits.len() - 1)
            });
        self.active_search_hit = Some(previous);
        let page = self.search_hits[previous].page_index;
        self.go_to_page(page);
        self.status = format!(
            "Search result {} of {}",
            previous + 1,
            self.search_hits.len()
        );
    }

    fn transform_pdf_bounds(&self, page_index: usize, bounds: [f32; 4]) -> [f32; 4] {
        let rotation = self.effective_rotation_for_page(page_index);
        let [x0, y0, x1, y1] = bounds;
        let mut points = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
        for point in &mut points {
            let (x, y) = *point;
            let (mut x, y) = match rotation % 4 {
                1 => (1.0 - y, x),
                2 => (1.0 - x, 1.0 - y),
                3 => (y, 1.0 - x),
                _ => (x, y),
            };
            // PDFium's render config applies rotation first and horizontal flip second.
            if self.settings.mirror_pages {
                x = 1.0 - x;
            }
            *point = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        }
        let min_x = points.iter().map(|point| point.0).fold(1.0_f32, f32::min);
        let max_x = points.iter().map(|point| point.0).fold(0.0_f32, f32::max);
        let min_y = points.iter().map(|point| point.1).fold(1.0_f32, f32::min);
        let max_y = points.iter().map(|point| point.1).fold(0.0_f32, f32::max);
        [min_x, min_y, max_x, max_y]
    }

    fn display_rect_to_pdf_rect(&self, page_index: usize, bounds: [f32; 4]) -> [f32; 4] {
        let rotation = self.effective_rotation_for_page(page_index);
        let [x0, y0, x1, y1] = bounds;
        let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
        let mut transformed = Vec::with_capacity(4);
        for (mut x, mut y) in corners {
            // Inverse of the render transform: undo the final horizontal mirror,
            // then undo the page rotation.
            if self.settings.mirror_pages {
                x = 1.0 - x;
            }
            match rotation % 4 {
                1 => (x, y) = (y, 1.0 - x),
                2 => (x, y) = (1.0 - x, 1.0 - y),
                3 => (x, y) = (1.0 - y, x),
                _ => {}
            }
            transformed.push((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
        }
        let min_x = transformed
            .iter()
            .map(|point| point.0)
            .fold(1.0_f32, f32::min);
        let max_x = transformed
            .iter()
            .map(|point| point.0)
            .fold(0.0_f32, f32::max);
        let min_y = transformed
            .iter()
            .map(|point| point.1)
            .fold(1.0_f32, f32::min);
        let max_y = transformed
            .iter()
            .map(|point| point.1)
            .fold(0.0_f32, f32::max);
        [min_x, min_y, max_x, max_y]
    }

    fn toggle_fullscreen(&mut self) {
        self.fullscreen_mode = !self.fullscreen_mode;
    }

    fn toggle_presentation(&mut self, _ctx: &egui::Context) {
        self.presentation_mode = !self.presentation_mode;
        self.fullscreen_mode = self.presentation_mode;
    }

    fn toolbar(&mut self, ctx: &egui::Context) {
        if self.presentation_mode {
            return;
        }
        let shortcuts = self.settings.shortcuts.clone();
        let hint = |action| shortcut_hint(&shortcuts, action);
        // Defer tab removal until the tab strip has finished iterating. Removing
        // an element while iterating over the original index range can leave a
        // stale index and panic when closing an inactive tab.
        let mut close_tab_index: Option<usize> = None;
        egui::TopBottomPanel::top("main_toolbar")
            .exact_height(82.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.menu_button("File", |ui| {
                        if ui.button(format!("Open…     {}", hint(ShortcutAction::Open))).clicked() { ui.close_menu(); self.open_dialog(); }
                        if ui.button(format!("Close tab     {}", hint(ShortcutAction::CloseTab))).clicked() {
                            ui.close_menu();
                            if let Some(index) = self.active_tab { self.close_tab(index); }
                        }
                        if ui.button(format!("New window     {}", hint(ShortcutAction::NewWindow))).clicked() { ui.close_menu(); self.open_new_window(); }
                        if ui.button(format!("Reload document     {}", hint(ShortcutAction::Reload))).clicked() { ui.close_menu(); self.reload_active(); }
                        if ui.button(format!("Save As…     {}", hint(ShortcutAction::SaveAs))).clicked() { ui.close_menu(); self.save_as(); }
                        if ui.button(format!("Print…     {}", hint(ShortcutAction::Print))).clicked() { ui.close_menu(); self.print_current(); }
                        if ui.button(format!("Copy selected text / page text     {}", hint(ShortcutAction::CopyText))).clicked() { ui.close_menu(); self.copy_page_text(); }
                        if ui.button("Extract text from document…").clicked() { ui.close_menu(); self.export_document_text(); }
                        if ui.button(format!("Document properties     {}", hint(ShortcutAction::Properties))).clicked() { ui.close_menu(); self.show_properties = true; }
                        ui.separator();
                        ui.menu_button("Recent files", |ui| {
                            for recent in self.settings.recent_files.clone() {
                                let label = PathBuf::from(&recent)
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| recent.clone());
                                if ui.button(self.filename_text(label, 14.0)).clicked() {
                                    ui.close_menu();
                                    self.open_path(PathBuf::from(recent));
                                }
                            }
                        });
                        if ui.button(format!("Quit     {}", hint(ShortcutAction::Quit))).clicked() { ui.close_menu(); ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                    });
                    ui.menu_button("View", |ui| {
                        for layout in PageLayout::ALL {
                            let action = match layout {
                                PageLayout::Single => ShortcutAction::SingleView,
                                PageLayout::Facing => ShortcutAction::FacingView,
                                PageLayout::Book => ShortcutAction::BookView,
                            };
                            let label = format!("{}     {}", layout.label(), hint(action));
                            if ui.selectable_label(self.settings.layout == layout, label).clicked() {
                                ui.close_menu(); self.set_layout(layout);
                            }
                        }
                        ui.separator();
                        ui.checkbox(&mut self.settings.continuous, format!("Continuous scrolling     {}", hint(ShortcutAction::ToggleContinuous)));
                        if ui.checkbox(&mut self.settings.facing_step_one, "Facing / Book: step one page").changed() {
                            self.page_index = self.normalize_page_start(self.page_index);
                            self.pending_scroll_to_page = Some(self.page_index);
                        }
                        ui.checkbox(&mut self.settings.manga_mode, "Manga mode (right-to-left)");
                        if ui.checkbox(&mut self.settings.auto_rotate_wide_pages, "Auto-rotate wide pages").changed() {
                            self.invalidate_render_cache();
                        }
                        ui.checkbox(&mut self.settings.show_sidebar, format!("Show sidebar     {}", hint(ShortcutAction::ToggleSidebar)));
                        ui.checkbox(&mut self.hand_tool, format!("Hand tool     {}", hint(ShortcutAction::ToggleHandTool)));
                        ui.checkbox(&mut self.settings.mirror_pages, "Mirror pages");
                        ui.separator();
                        if ui.button("Rotate left").clicked() { ui.close_menu(); self.settings.rotation_quarters = (self.settings.rotation_quarters + 3) % 4; self.invalidate_render_cache(); }
                        if ui.button("Rotate right").clicked() { ui.close_menu(); self.settings.rotation_quarters = (self.settings.rotation_quarters + 1) % 4; self.invalidate_render_cache(); }
                        if ui.button(format!("Presentation     {}", hint(ShortcutAction::Presentation))).clicked() { ui.close_menu(); self.toggle_presentation(ctx); }
                        if ui.button(format!("Fullscreen     {}", hint(ShortcutAction::Fullscreen))).clicked() { ui.close_menu(); self.toggle_fullscreen(); }
                    });
                    ui.menu_button("Go To", |ui| {
                        if ui.button(format!("First page     {}", hint(ShortcutAction::FirstPage))).clicked() { ui.close_menu(); self.go_to_page(0); }
                        if ui.button(format!("Previous page     {}", hint(ShortcutAction::PreviousPage))).clicked() { ui.close_menu(); self.previous_page(); }
                        if ui.button(format!("Next page     {}", hint(ShortcutAction::NextPage))).clicked() { ui.close_menu(); self.next_page(); }
                        if ui.button(format!("Last page     {}", hint(ShortcutAction::LastPage))).clicked() { ui.close_menu(); if self.page_count > 0 { self.go_to_page(self.page_count - 1); } }
                        if ui.button(format!("Go to page…     {}", hint(ShortcutAction::GoToPage))).clicked() {
                            ui.close_menu();
                            self.goto_page_input = if self.page_count > 0 { (self.page_index + 1).to_string() } else { String::new() };
                            self.show_goto_dialog = true;
                        }
                        ui.separator();
                        if ui.button(format!("Back     {}", hint(ShortcutAction::HistoryBack))).clicked() { ui.close_menu(); self.history_back(); }
                        if ui.button(format!("Forward     {}", hint(ShortcutAction::HistoryForward))).clicked() { ui.close_menu(); self.history_forward(); }
                    });
                    ui.menu_button("Favorites", |ui| {
                        if ui.button(format!("Add current page     {}", hint(ShortcutAction::ToggleFavorite))).clicked() { ui.close_menu(); self.toggle_favorite(); }
                        ui.separator();
                        for favorite in self.settings.favorites.clone() {
                            if ui.button(&favorite.label).clicked() {
                                ui.close_menu();
                                if self.document_path.as_ref().is_some_and(|path| path.to_string_lossy() == favorite.path) {
                                    self.go_to_page(favorite.page_index);
                                } else {
                                    self.open_path(PathBuf::from(&favorite.path));
                                    self.pending_favorite_page = Some(favorite.page_index);
                                }
                            }
                        }
                    });
                    if ui.button(format!("Find  {}", hint(ShortcutAction::Find))).clicked() { self.show_search = !self.show_search; }
                    if ui.button(format!("Commands  {}", hint(ShortcutAction::CommandPalette))).clicked() { self.show_command_palette = true; }
                    if ui.button("Settings").clicked() { self.show_settings_window = true; }
                    ui.separator();
                    if self.page_count > 0 {
                        ui.label(self.filename_text(format!("· {}", self.document_name), 14.0));
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Open").clicked() { self.open_dialog(); }
                    if ui.add_enabled(self.page_count > 0 && self.page_index > 0, egui::Button::new("‹")).clicked() { self.previous_page(); }
                    if ui.add_enabled(self.page_count > 0 && self.page_index + 1 < self.page_count, egui::Button::new("›")).clicked() { self.next_page(); }
                    if self.page_count > 0 {
                        let mut page_number = self.page_index + 1;
                        let response = ui.add(egui::DragValue::new(&mut page_number).range(1..=self.page_count.max(1)).speed(0.25).prefix("Page "));
                        if response.changed() { self.go_to_page(page_number.saturating_sub(1)); }
                        ui.label(format!("/ {}", self.page_count));
                    } else { ui.label("No document"); }
                    ui.separator();
                    if ui.button("−").clicked() { self.settings.zoom = (self.settings.zoom / 1.15).clamp(0.25, 5.0); self.settings.fit_width = false; self.settings.fit_page = false; self.settings.fit_height = false; }
                    ui.label(if self.settings.fit_width { "Fit Width".to_owned() } else if self.settings.fit_height { "Fit Height".to_owned() } else if self.settings.fit_page { "Fit Page".to_owned() } else { format!("{:.0}%", self.settings.zoom * 100.0) });
                    if ui.button("+").clicked() { self.settings.zoom = (self.settings.zoom * 1.15).clamp(0.25, 5.0); self.settings.fit_width = false; self.settings.fit_page = false; self.settings.fit_height = false; }
                    ui.menu_button("Zoom", |ui| {
                        if ui.button(format!("Fit Page     {}", hint(ShortcutAction::FitPage))).clicked() { ui.close_menu(); self.settings.fit_page = true; self.settings.fit_width = false; self.settings.fit_height = false; }
                        if ui.button(format!("Fit Width     {}", hint(ShortcutAction::FitWidth))).clicked() { ui.close_menu(); self.settings.fit_page = false; self.settings.fit_width = true; self.settings.fit_height = false; }
                        if ui.button(format!("Fit Content     {}", hint(ShortcutAction::FitContent))).clicked() { ui.close_menu(); self.settings.fit_page = true; self.settings.fit_width = false; self.settings.fit_height = false; }
                        if ui.button(format!("Fit Height     {}", hint(ShortcutAction::FitHeight))).clicked() { ui.close_menu(); self.settings.fit_page = false; self.settings.fit_width = false; self.settings.fit_height = true; }
                        ui.separator();
                        for (label, zoom) in [("50%", 0.5), ("75%", 0.75), ("100%", 1.0), ("125%", 1.25), ("150%", 1.5), ("200%", 2.0), ("300%", 3.0), ("400%", 4.0)] {
                            if ui.button(label).clicked() { ui.close_menu(); self.settings.zoom = zoom; self.settings.fit_width = false; self.settings.fit_page = false; self.settings.fit_height = false; }
                        }
                    });
                    ui.separator();
                    let mut color_changed = false;
                    egui::ComboBox::from_id_salt("color_mode")
                        .selected_text(self.settings.color_mode.label())
                        .show_ui(ui, |ui| {
                            for mode in ColorMode::ALL {
                                color_changed |= ui.selectable_value(&mut self.settings.color_mode, mode, mode.label()).changed();
                            }
                        });
                    if color_changed { self.invalidate_render_cache(); }
                    if ui.button("Sidebar").clicked() { self.settings.show_sidebar = !self.settings.show_sidebar; }
                    ui.separator();
                    if ui.selectable_label(self.hand_tool, "✋ Hand").on_hover_text("Hand tool (H): drag anywhere in the document viewport to pan across pages; hold Space to pan temporarily").clicked() {
                        self.hand_tool = !self.hand_tool;
                    }
                });

                if !self.tabs.is_empty() {
                    ui.separator();
                    egui::ScrollArea::horizontal()
                        .id_salt("document_tabs_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for index in 0..self.tabs.len() {
                                    // Clone only the small tab metadata needed by
                                    // this row so activating a tab does not hold a
                                    // borrow of the tabs vector.
                                    let tab = self.tabs[index].clone();
                                    let active = self.active_tab == Some(index);
                                    let title = if tab.name.chars().count() > 19 {
                                        format!(
                                            "{}…",
                                            tab.name.chars().take(17).collect::<String>()
                                        )
                                    } else {
                                        tab.name.clone()
                                    };

                                    ui.horizontal(|ui| {
                                        let tab_response = ui.add_sized(
                                            [176.0, ui.spacing().interact_size.y],
                                            egui::SelectableLabel::new(
                                                active,
                                                self.filename_text(title, 14.0),
                                            ),
                                        );
                                        let tab_response =
                                            tab_response.on_hover_text(tab.name.clone());
                                        if tab_response.clicked() {
                                            self.activate_tab(index);
                                        }

                                        if ui
                                            .small_button("×")
                                            .on_hover_text("Close tab")
                                            .clicked()
                                        {
                                            close_tab_index = Some(index);
                                        }
                                    });
                                }
                            });
                        });
                }
            });

        // Mutate the tabs vector only after the UI loop has completed.
        if let Some(index) = close_tab_index {
            self.close_tab(index);
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings_window {
            return;
        }

        let mut open = self.show_settings_window;
        let mut changed = false;
        let mut pending_icon: Option<egui::IconData> = None;
        let mut restore_default_icon = false;

        egui::Window::new("DDpdf Settings")
            .id(egui::Id::new("ddpdf_settings_window"))
            .open(&mut open)
            .default_size([760.0, 610.0])
            .min_width(620.0)
            .min_height(460.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (section, label) in [
                        (SettingsSection::General, "General"),
                        (SettingsSection::Appearance, "Appearance"),
                        (SettingsSection::Reading, "Reading"),
                        (SettingsSection::Shortcuts, "Shortcuts"),
                        (SettingsSection::Performance, "Performance"),
                    ] {
                        ui.selectable_value(&mut self.settings_section, section, label);
                    }
                });
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| match self.settings_section {
                    SettingsSection::General => {
                        ui.heading("General");
                        ui.label("Application behaviour and accessibility.");
                        ui.add_space(8.0);
                        changed |= ui.checkbox(
                            &mut self.settings.restore_last_session,
                            "Restore the previous session at startup",
                        ).changed();
                        changed |= ui.checkbox(
                            &mut self.settings.use_system_filename_font,
                            "Use the system UI font for document names",
                        ).changed();
                        ui.label("This affects DDpdf's file labels only; PDF page text remains rendered by PDFium.");
                        if self.settings.use_system_filename_font && !self.system_filename_font_available {
                            ui.colored_label(
                                Color32::YELLOW,
                                "A system font could not be loaded. The built-in font will be used instead.",
                            );
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.label("Interface scale");
                            changed |= ui.add(
                                egui::Slider::new(&mut self.settings.ui_scale, 0.80..=1.50)
                                    .step_by(0.05)
                                    .suffix("×"),
                            ).changed();
                        });
                        ui.label("The scale is applied immediately and saved for the next launch.");
                    }
                    SettingsSection::Appearance => {
                        ui.heading("Appearance");
                        ui.label("Choose a light or dark interface theme.");
                        egui::ComboBox::from_id_salt("ddpdf_interface_theme")
                            .selected_text(self.settings.interface_theme.label())
                            .show_ui(ui, |ui| {
                                for theme in UiTheme::ALL {
                                    changed |= ui.selectable_value(
                                        &mut self.settings.interface_theme,
                                        theme,
                                        theme.label(),
                                    ).changed();
                                }
                            });
                        ui.separator();
                        ui.heading("Application icon");
                        ui.label("Choose a built-in DDpdf dragon style or import your own transparent PNG.");
                        ui.horizontal_wrapped(|ui| {
                            for variant in AppIconVariant::ALL {
                                let selected = self.settings.app_icon_path.is_none()
                                    && self.settings.app_icon_variant == variant;
                                if ui.selectable_label(selected, variant.label()).clicked() {
                                    self.settings.app_icon_variant = variant;
                                    self.settings.app_icon_path = None;
                                    pending_icon = load_embedded_icon(variant);
                                    if pending_icon.is_some() {
                                        changed = true;
                                    } else {
                                        self.status = format!(
                                            "The built-in {} icon could not be loaded.",
                                            variant.label()
                                        );
                                    }
                                }
                            }
                        });
                        if let Some(path) = self.settings.app_icon_path.as_deref() {
                            ui.label(format!("Custom PNG: {path}"));
                        } else {
                            ui.label(format!("Selected style: {}", self.settings.app_icon_variant.label()));
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Choose PNG…").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("PNG image", &["png"])
                                    .pick_file()
                                {
                                    match load_icon_data_from_path(&path.to_string_lossy()) {
                                        Some(icon) => match store_custom_icon(&path) {
                                            Ok(stored_path) => {
                                                self.settings.app_icon_path = Some(stored_path.to_string_lossy().into_owned());
                                                pending_icon = Some(icon);
                                                changed = true;
                                            }
                                            Err(error) => self.status = error,
                                        },
                                        None => {
                                            self.status = "Could not load that PNG as an application icon. Use a valid PNG no larger than 1024 × 1024.".to_owned();
                                        }
                                    }
                                }
                            }
                            if ui.button("Use default icon").clicked() {
                                self.settings.app_icon_path = None;
                                self.settings.app_icon_variant = AppIconVariant::Crimson;
                                restore_default_icon = true;
                                changed = true;
                            }
                        });
                        ui.label("Preset and custom icons change the window/taskbar icon immediately. The EXE and installer icons use the primary Crimson design and are embedded at build time.");
                    }
                    SettingsSection::Reading => {
                        ui.heading("Reading defaults");
                        ui.label("These preferences apply immediately to the current reader and are saved for the next launch.");
                        changed |= ui.checkbox(&mut self.settings.continuous, "Continuous scrolling").changed();
                        changed |= ui.checkbox(&mut self.settings.manga_mode, "Right-to-left page order").changed();
                        changed |= ui.checkbox(&mut self.settings.facing_step_one, "Facing / Book view advances one page at a time").changed();
                        changed |= ui.checkbox(&mut self.settings.auto_rotate_wide_pages, "Automatically rotate landscape pages").changed();
                        changed |= ui.checkbox(&mut self.settings.mirror_pages, "Mirror pages").changed();
                        ui.horizontal(|ui| {
                            ui.label("Page layout");
                            egui::ComboBox::from_id_salt("ddpdf_default_layout")
                                .selected_text(self.settings.layout.label())
                                .show_ui(ui, |ui| {
                                    for layout in PageLayout::ALL {
                                        changed |= ui.selectable_value(
                                            &mut self.settings.layout,
                                            layout,
                                            layout.label(),
                                        ).changed();
                                    }
                                });
                        });
                        if changed {
                            self.page_index = self.normalize_page_start(self.page_index);
                            self.pending_scroll_to_page = Some(self.page_index);
                            self.invalidate_render_cache();
                        }
                    }
                    SettingsSection::Shortcuts => {
                        ui.heading("Keyboard shortcuts");
                        ui.label("Change the key and modifiers for an action. Changes are saved automatically.");
                        ui.horizontal(|ui| {
                            if ui.button("Restore defaults").clicked() {
                                self.settings.shortcuts = ShortcutBinding::defaults();
                                changed = true;
                            }
                            ui.label("Ctrl is Cmd on macOS. Space and Esc remain reserved; Ctrl+L and Ctrl+F4 stay as compatibility shortcuts.");
                        });
                        ui.separator();
                        egui::Grid::new("ddpdf_shortcut_grid")
                            .striped(true)
                            .num_columns(5)
                            .show(ui, |ui| {
                                ui.strong("Action");
                                ui.strong("Key");
                                ui.strong("Ctrl");
                                ui.strong("Shift");
                                ui.strong("Alt");
                                ui.end_row();
                                for action in ShortcutAction::ALL {
                                    if let Some(binding) = self.settings.shortcuts.iter_mut()
                                        .find(|binding| binding.action == action)
                                    {
                                        ui.label(action.label());
                                        egui::ComboBox::from_id_salt(("shortcut_key", action as u8))
                                            .selected_text(binding.key.label())
                                            .width(104.0)
                                            .show_ui(ui, |ui| {
                                                for key in ShortcutKey::ALL {
                                                    changed |= ui.selectable_value(&mut binding.key, key, key.label()).changed();
                                                }
                                            });
                                        changed |= ui.checkbox(&mut binding.ctrl, "").changed();
                                        changed |= ui.checkbox(&mut binding.shift, "").changed();
                                        changed |= ui.checkbox(&mut binding.alt, "").changed();
                                        ui.end_row();
                                    }
                                }
                            });
                        if let Some(conflict) = find_shortcut_conflict(&self.settings.shortcuts) {
                            ui.colored_label(
                                Color32::YELLOW,
                                format!("Shortcut conflict: {} and {} use the same key.", conflict.0.label(), conflict.1.label()),
                            );
                        }
                    }
                    SettingsSection::Performance => {
                        ui.heading("Performance");
                        ui.label("DDpdf keeps PDFium work on a dedicated worker and bounds the page texture caches.");
                        ui.separator();
                        ui.label(format!("Page texture cache: up to {TEXTURE_CACHE_LIMIT} entries"));
                        ui.label(format!("Estimated texture memory budget: {} MiB", TEXTURE_CACHE_BUDGET_BYTES / (1024 * 1024)));
                        ui.label(format!("High-resolution tile cache: up to {TILE_TEXTURE_CACHE_LIMIT} tiles"));
                        ui.label(format!("Thumbnail cache: up to {THUMBNAIL_CACHE_LIMIT} entries"));
                        ui.label(format!("Tile size: {TILE_SIZE} × {TILE_SIZE} pixels"));
                        ui.label("These limits are intentionally fixed to keep memory use predictable; advanced tuning can be added after profiling real documents.");
                    }
                });
            });

        self.show_settings_window = open;

        if let Some(icon) = pending_icon {
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon))));
        } else if restore_default_icon {
            if let Some(icon) = load_embedded_icon(AppIconVariant::Crimson) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon))));
            }
        }

        if changed {
            ctx.set_zoom_factor(self.settings.ui_scale.clamp(0.80, 1.50));
            ctx.set_visuals(match self.settings.interface_theme {
                UiTheme::Dark => egui::Visuals::dark(),
                UiTheme::Light => egui::Visuals::light(),
            });
            if let Err(error) = self.settings.save() {
                self.status = error;
            }
        }
    }

    fn command_palette(&mut self, ctx: &egui::Context) {
        if !self.show_command_palette {
            return;
        }

        #[derive(Clone)]
        enum Selection {
            Command(PaletteAction),
            Tab(usize),
            Open(PathBuf),
            Favorite(String, usize),
            Page(usize),
        }

        let actions = [
            ("Open document", PaletteAction::Open),
            ("Close current tab", PaletteAction::CloseTab),
            ("Find text", PaletteAction::Find),
            ("Previous page", PaletteAction::PreviousPage),
            ("Next page", PaletteAction::NextPage),
            ("First page", PaletteAction::FirstPage),
            ("Last page", PaletteAction::LastPage),
            ("Fit page", PaletteAction::FitPage),
            ("Fit width", PaletteAction::FitWidth),
            ("Fit height", PaletteAction::FitHeight),
            ("Save As", PaletteAction::SaveAs),
            ("Print document", PaletteAction::Print),
            ("Reload document", PaletteAction::Reload),
            ("Open new window", PaletteAction::NewWindow),
            (
                "Toggle continuous scrolling",
                PaletteAction::ToggleContinuous,
            ),
            ("Toggle fullscreen", PaletteAction::ToggleFullscreen),
            ("Toggle presentation", PaletteAction::TogglePresentation),
            ("Toggle sidebar", PaletteAction::ToggleSidebar),
            ("Add or remove favorite", PaletteAction::ToggleFavorite),
            ("Document properties", PaletteAction::Properties),
            ("Copy page text", PaletteAction::CopyText),
            ("Extract text from document", PaletteAction::ExportText),
            ("Single page view", PaletteAction::Single),
            ("Facing view", PaletteAction::Facing),
            ("Book view", PaletteAction::Book),
            ("Toggle manga mode", PaletteAction::Manga),
            (
                "Toggle auto-rotate wide pages",
                PaletteAction::ToggleAutoRotate,
            ),
            (
                "Toggle Facing / Book step-one-page",
                PaletteAction::ToggleFacingStepOne,
            ),
            ("Toggle mirror pages", PaletteAction::ToggleMirror),
            (
                "Toggle preserve saturated colors",
                PaletteAction::TogglePreserveColors,
            ),
            ("Cycle PDF color mode", PaletteAction::CycleColorMode),
        ];

        let trimmed = self.command_query.trim_start();
        let (mode, filter_text) = match trimmed.chars().next() {
            Some('@' | '#' | '$' | '%' | '&' | '>' | '=' | ':') => {
                let first = trimmed.chars().next().unwrap_or('>');
                (first, trimmed[first.len_utf8()..].trim().to_lowercase())
            }
            _ => ('>', trimmed.trim().to_lowercase()),
        };
        let tabs = self.tabs.clone();
        let recents = self.settings.recent_files.clone();
        let favorites = self.settings.favorites.clone();
        let outline = self.outline.clone();
        let page_count = self.page_count;
        let active_tab = self.active_tab;
        let active_page = self.page_index;

        let title = match mode {
            '@' => "Open tabs",
            '#' => "File history",
            '$' => "Favorites",
            '%' => "Table of contents",
            '&' => "Page thumbnails / pages",
            '=' => "Quick settings",
            ':' => "Everything",
            _ => "Commands",
        };
        let mut open = self.show_command_palette;
        let mut close_palette = false;
        let mut chosen: Option<Selection> = None;

        egui::Window::new(format!("Command Palette · {title}"))
            .id(egui::Id::new("ddpdf_command_palette"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .show(ctx, |ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.command_query)
                        .desired_width(f32::INFINITY)
                        .hint_text("Commands >  ·  Tabs @  ·  History #  ·  Favorites $  ·  Outline %  ·  Pages &  ·  Settings =  ·  All :"),
                );
                response.request_focus();
                ui.separator();

                let mut first_match: Option<Selection> = None;
                egui::ScrollArea::vertical().max_height(390.0).show(ui, |ui| {
                    match mode {
                        '@' => {
                            for (index, tab) in tabs.iter().enumerate() {
                                if filter_text.is_empty()
                                    || tab.name.to_lowercase().contains(&filter_text)
                                {
                                    let label = format!("{}  {}", if active_tab == Some(index) { "●" } else { "○" }, tab.name);
                                    let item = Selection::Tab(index);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.selectable_label(active_tab == Some(index), self.filename_text(label, 14.0)).clicked() {
                                        chosen = Some(item);
                                    }
                                }
                            }
                            if tabs.is_empty() {
                                ui.label("No open tabs.");
                            }
                        }
                        '#' => {
                            for recent in &recents {
                                let path = PathBuf::from(recent);
                                let label = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| recent.clone());
                                let full = recent.to_lowercase();
                                if filter_text.is_empty()
                                    || label.to_lowercase().contains(&filter_text)
                                    || full.contains(&filter_text)
                                {
                                    let item = Selection::Open(path);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.button(self.filename_text(label, 14.0)).on_hover_text(recent).clicked() {
                                        chosen = Some(item);
                                    }
                                }
                            }
                            if recents.is_empty() {
                                ui.label("No recent documents.");
                            }
                        }
                        '$' => {
                            for favorite in &favorites {
                                let label = format!("{}  ·  page {}", favorite.label, favorite.page_index + 1);
                                if filter_text.is_empty() || label.to_lowercase().contains(&filter_text) {
                                    let item = Selection::Favorite(favorite.path.clone(), favorite.page_index);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.button(label).clicked() {
                                        chosen = Some(item);
                                    }
                                }
                            }
                            if favorites.is_empty() {
                                ui.label("No saved favorites.");
                            }
                        }
                        '%' => {
                            for entry in &outline {
                                if entry.page_index.is_none()
                                    || (!filter_text.is_empty()
                                        && !entry.title.to_lowercase().contains(&filter_text))
                                {
                                    continue;
                                }
                                let page = entry.page_index.unwrap_or(0);
                                let item = Selection::Page(page);
                                let label = format!("{}{}  ·  page {}", "  ".repeat(entry.depth.min(8)), entry.title, page + 1);
                                first_match.get_or_insert_with(|| item.clone());
                                if ui.button(label).clicked() {
                                    chosen = Some(item);
                                }
                            }
                            if outline.is_empty() {
                                ui.label("This PDF has no table of contents.");
                            }
                        }
                        '&' => {
                            egui::ScrollArea::vertical().show_rows(ui, 28.0, page_count, |ui, rows| {
                                for page in rows {
                                    let label = format!("Page {}", page + 1);
                                    if !filter_text.is_empty() && !label.to_lowercase().contains(&filter_text) {
                                        continue;
                                    }
                                    let item = Selection::Page(page);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.selectable_label(page == active_page, label).clicked() {
                                        chosen = Some(item);
                                    }
                                }
                            });
                            if page_count == 0 {
                                ui.label("Open a PDF to navigate its pages.");
                            }
                        }
                        '=' => {
                            let settings = [
                                ("Toggle auto-rotate wide pages", PaletteAction::ToggleAutoRotate),
                                ("Toggle Facing / Book step-one-page", PaletteAction::ToggleFacingStepOne),
                                ("Toggle manga right-to-left", PaletteAction::Manga),
                                ("Toggle mirror pages", PaletteAction::ToggleMirror),
                                ("Toggle preserve saturated colors", PaletteAction::TogglePreserveColors),
                                ("Cycle PDF color mode", PaletteAction::CycleColorMode),
                                ("Toggle continuous scrolling", PaletteAction::ToggleContinuous),
                                ("Toggle sidebar", PaletteAction::ToggleSidebar),
                            ];
                            for (label, action) in settings {
                                if filter_text.is_empty() || label.to_lowercase().contains(&filter_text) {
                                    let item = Selection::Command(action);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.button(label).clicked() { chosen = Some(item); }
                                }
                            }
                        }
                        ':' => {
                            let filter = filter_text.as_str();
                            ui.strong("Commands");
                            for (label, action) in actions {
                                if filter.is_empty() || label.to_lowercase().contains(filter) {
                                    let item = Selection::Command(action);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.button(label).clicked() { chosen = Some(item); }
                                }
                            }
                            ui.separator();
                            ui.strong("Open tabs");
                            for (index, tab) in tabs.iter().enumerate() {
                                if filter.is_empty() || tab.name.to_lowercase().contains(filter) {
                                    let item = Selection::Tab(index);
                                    first_match.get_or_insert_with(|| item.clone());
                                    let label = format!("{}  {}", if active_tab == Some(index) { "●" } else { "○" }, tab.name);
                                    if ui.button(self.filename_text(label, 14.0)).clicked() {
                                        chosen = Some(item);
                                    }
                                }
                            }
                            ui.separator();
                            ui.strong("File history and favorites");
                            for recent in &recents {
                                let path = PathBuf::from(recent);
                                let label = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| recent.clone());
                                if filter.is_empty() || label.to_lowercase().contains(filter) || recent.to_lowercase().contains(filter) {
                                    let item = Selection::Open(path);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.button(self.filename_text(label, 14.0)).on_hover_text(recent).clicked() { chosen = Some(item); }
                                }
                            }
                            for favorite in &favorites {
                                let label = format!("{} · page {}", favorite.label, favorite.page_index + 1);
                                if filter.is_empty() || label.to_lowercase().contains(filter) {
                                    let item = Selection::Favorite(favorite.path.clone(), favorite.page_index);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.button(label).clicked() { chosen = Some(item); }
                                }
                            }
                            ui.separator();
                            ui.strong("Table of contents");
                            for entry in &outline {
                                if let Some(page) = entry.page_index {
                                    if filter.is_empty() || entry.title.to_lowercase().contains(filter) {
                                        let item = Selection::Page(page);
                                        first_match.get_or_insert_with(|| item.clone());
                                        if ui.button(format!("{}{} · page {}", "  ".repeat(entry.depth.min(8)), entry.title, page + 1)).clicked() {
                                            chosen = Some(item);
                                        }
                                    }
                                }
                            }
                        }
                        _ => {
                            let filter = filter_text.as_str();
                            for (label, action) in actions {
                                if filter.is_empty() || label.to_lowercase().contains(filter) {
                                    let item = Selection::Command(action);
                                    first_match.get_or_insert_with(|| item.clone());
                                    if ui.button(label).clicked() {
                                        chosen = Some(item);
                                    }
                                }
                            }
                        }
                    }
                });

                if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    chosen = first_match;
                }
                if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    close_palette = true;
                }
            });

        if close_palette {
            open = false;
        }
        self.show_command_palette = open;
        if !open && chosen.is_none() {
            self.command_query.clear();
        }
        if let Some(selection) = chosen {
            self.show_command_palette = false;
            self.command_query.clear();
            match selection {
                Selection::Command(action) => match action {
                    PaletteAction::Open => self.open_dialog(),
                    PaletteAction::CloseTab => {
                        if let Some(index) = self.active_tab {
                            self.close_tab(index);
                        }
                    }
                    PaletteAction::Find => self.show_search = true,
                    PaletteAction::PreviousPage => self.previous_page(),
                    PaletteAction::NextPage => self.next_page(),
                    PaletteAction::FirstPage => self.go_to_page(0),
                    PaletteAction::LastPage => {
                        if self.page_count > 0 {
                            self.go_to_page(self.page_count - 1);
                        }
                    }
                    PaletteAction::FitPage => {
                        self.settings.fit_page = true;
                        self.settings.fit_width = false;
                        self.settings.fit_height = false;
                    }
                    PaletteAction::FitWidth => {
                        self.settings.fit_width = true;
                        self.settings.fit_page = false;
                        self.settings.fit_height = false;
                    }
                    PaletteAction::FitHeight => {
                        self.settings.fit_height = true;
                        self.settings.fit_page = false;
                        self.settings.fit_width = false;
                    }
                    PaletteAction::SaveAs => self.save_as(),
                    PaletteAction::ExportText => self.export_document_text(),
                    PaletteAction::Print => self.print_current(),
                    PaletteAction::Reload => self.reload_active(),
                    PaletteAction::NewWindow => self.open_new_window(),
                    PaletteAction::ToggleContinuous => {
                        self.settings.continuous = !self.settings.continuous
                    }
                    PaletteAction::ToggleFullscreen => self.toggle_fullscreen(),
                    PaletteAction::TogglePresentation => self.toggle_presentation(ctx),
                    PaletteAction::ToggleSidebar => {
                        self.settings.show_sidebar = !self.settings.show_sidebar
                    }
                    PaletteAction::ToggleFavorite => self.toggle_favorite(),
                    PaletteAction::Properties => self.show_properties = true,
                    PaletteAction::CopyText => self.copy_page_text(),
                    PaletteAction::Single => self.set_layout(PageLayout::Single),
                    PaletteAction::Facing => self.set_layout(PageLayout::Facing),
                    PaletteAction::Book => self.set_layout(PageLayout::Book),
                    PaletteAction::Manga => self.settings.manga_mode = !self.settings.manga_mode,
                    PaletteAction::ToggleAutoRotate => {
                        self.settings.auto_rotate_wide_pages =
                            !self.settings.auto_rotate_wide_pages;
                        self.invalidate_render_cache();
                    }
                    PaletteAction::ToggleFacingStepOne => {
                        self.settings.facing_step_one = !self.settings.facing_step_one;
                        self.page_index = self.normalize_page_start(self.page_index);
                        self.pending_scroll_to_page = Some(self.page_index);
                    }
                    PaletteAction::ToggleMirror => {
                        self.settings.mirror_pages = !self.settings.mirror_pages;
                        self.invalidate_render_cache();
                    }
                    PaletteAction::TogglePreserveColors => {
                        self.settings.preserve_color_pixels = !self.settings.preserve_color_pixels;
                        self.invalidate_render_cache();
                    }
                    PaletteAction::CycleColorMode => {
                        let current = ColorMode::ALL
                            .iter()
                            .position(|mode| *mode == self.settings.color_mode)
                            .unwrap_or(0);
                        self.settings.color_mode =
                            ColorMode::ALL[(current + 1) % ColorMode::ALL.len()];
                        self.invalidate_render_cache();
                    }
                },
                Selection::Tab(index) => self.activate_tab(index),
                Selection::Open(path) => self.open_path(path),
                Selection::Favorite(path, page) => {
                    let active_path = self
                        .document_path
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned());
                    if active_path.as_deref() == Some(path.as_str()) {
                        self.go_to_page(page);
                    } else {
                        self.open_path(PathBuf::from(&path));
                        self.pending_favorite_page = Some(page);
                    }
                }
                Selection::Page(page) => self.go_to_page(page),
            }
        }
    }

    fn search_panel(&mut self, ctx: &egui::Context) {
        if !self.show_search || self.presentation_mode {
            return;
        }
        egui::TopBottomPanel::top("search_panel")
            .exact_height(62.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Find:");
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .desired_width(300.0)
                            .hint_text("Search in document"),
                    );
                    if response.changed()
                        && self.search_query.trim().is_empty()
                        && (self.search_pending
                            || !self.search_hits.is_empty()
                            || !self.last_search_query.is_empty())
                    {
                        self.clear_search();
                    }
                    if response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        if self.search_query.trim() == self.last_search_query
                            && !self.search_hits.is_empty()
                        {
                            self.next_search_hit();
                        } else {
                            self.run_search();
                        }
                    }
                    if ui.button("Find").clicked() {
                        self.run_search();
                    }
                    if ui
                        .button("↑")
                        .on_hover_text("Previous result · Shift+F3")
                        .clicked()
                    {
                        self.previous_search_hit();
                    }
                    if ui.button("↓").on_hover_text("Next result · F3").clicked() {
                        self.next_search_hit();
                    }
                    if self.search_pending {
                        ui.spinner();
                    } else if !self.search_hits.is_empty() {
                        ui.label(format!("{} matches", self.search_hits.len()));
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("Clear search text and all highlights")
                        .clicked()
                    {
                        self.clear_search();
                    }
                    if ui
                        .small_button("Close")
                        .on_hover_text("Close the search bar (keeps current results)")
                        .clicked()
                    {
                        self.show_search = false;
                    }
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.search_match_case, "Match case");
                    ui.checkbox(&mut self.search_whole_word, "Whole word");
                    if !self.last_search_query.is_empty() {
                        ui.label(format!("Last search: {}", self.last_search_query));
                    }
                });
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_sidebar || self.presentation_mode {
            return;
        }
        egui::SidePanel::left("document_sidebar")
            .default_width(205.0)
            .width_range(150.0..=360.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(
                        &mut self.settings.sidebar_mode,
                        SidebarMode::Thumbnails,
                        "Pages",
                    );
                    ui.selectable_value(
                        &mut self.settings.sidebar_mode,
                        SidebarMode::Outline,
                        "Outline",
                    );
                    ui.selectable_value(
                        &mut self.settings.sidebar_mode,
                        SidebarMode::Favorites,
                        "★",
                    );
                    ui.selectable_value(
                        &mut self.settings.sidebar_mode,
                        SidebarMode::Search,
                        "Find",
                    );
                    ui.selectable_value(
                        &mut self.settings.sidebar_mode,
                        SidebarMode::Attachments,
                        "Files",
                    );
                    ui.selectable_value(
                        &mut self.settings.sidebar_mode,
                        SidebarMode::Signatures,
                        "Signatures",
                    );
                });
                ui.separator();
                match self.settings.sidebar_mode {
                    SidebarMode::Thumbnails => self.thumbnail_sidebar(ui, ctx),
                    SidebarMode::Outline => self.outline_sidebar(ui),
                    SidebarMode::Favorites => self.favorites_sidebar(ui),
                    SidebarMode::Search => self.search_sidebar(ui),
                    SidebarMode::Attachments => self.attachments_sidebar(ui),
                    SidebarMode::Signatures => self.signatures_sidebar(ui),
                }
            });
    }

    fn thumbnail_sidebar(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        if self.page_count == 0 {
            ui.label("Open a PDF to see pages.");
            return;
        }
        egui::ScrollArea::vertical().show_rows(ui, 158.0, self.page_count, |ui, rows| {
            for page_index in rows {
                let key = self.texture_key(page_index, THUMBNAIL_TARGET_WIDTH);
                // Sidebar thumbnails are speculative/background work. They must
                // never delay the full-resolution page currently in the viewport.
                self.request_prefetch_texture(&key);
                let texture = self.thumbnail_cache.get(&key).cloned();
                let selected = page_index == self.page_index;
                ui.vertical_centered(|ui| {
                    let size = Vec2::new(145.0, 128.0);
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    if selected {
                        ui.painter().rect_stroke(
                            rect.expand(2.0),
                            2.0,
                            egui::Stroke::new(2.0_f32, Color32::from_rgb(70, 145, 245)),
                        );
                    }
                    if let Some(texture) = texture {
                        let texture_size = texture.size_vec2();
                        let scale = (rect.width() - 10.0)
                            .min((rect.height() - 8.0) * texture_size.x / texture_size.y.max(1.0))
                            / texture_size.x.max(1.0);
                        let image_size = texture_size * scale;
                        let image_rect = Rect::from_center_size(rect.center(), image_size);
                        ui.painter()
                            .rect_filled(image_rect.expand(2.0), 2.0, Color32::WHITE);
                        ui.painter().image(
                            texture.id(),
                            image_rect,
                            Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        ui.painter()
                            .rect_filled(rect.shrink(4.0), 2.0, Color32::from_gray(48));
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "…",
                            egui::FontId::proportional(18.0),
                            Color32::LIGHT_GRAY,
                        );
                    }
                    if response.clicked() {
                        self.go_to_page(page_index);
                    }
                    ui.label(format!("{}", page_index + 1));
                });
                ui.add_space(5.0);
            }
        });
    }

    fn outline_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.outline.is_empty() {
            if self.details_loaded_mask & DETAILS_OUTLINE == 0 {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading outline…");
                });
            } else {
                ui.label("This document has no outline/bookmarks.");
            }
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (index, entry) in self.outline.clone().into_iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space((entry.depth.min(8) as f32) * 12.0);
                    if entry.depth > 0 {
                        ui.label(egui::RichText::new("›").color(Color32::GRAY));
                    }
                    let label = egui::Button::new(entry.title).wrap();
                    let enabled = entry.page_index.is_some();
                    if ui.add_enabled(enabled, label).clicked() {
                        if let Some(page) = entry.page_index {
                            self.go_to_page(page);
                        }
                    }
                });
                if index + 1 < self.outline.len() {
                    let next_depth = self.outline[index + 1].depth;
                    if next_depth < entry.depth {
                        ui.add_space(1.0);
                    }
                }
            }
        });
    }

    fn favorites_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.settings.favorites.is_empty() {
            ui.label("No favorites yet. Press Ctrl+B to save this page.");
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (index, favorite) in self.settings.favorites.clone().into_iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            self.document_path
                                .as_ref()
                                .is_some_and(|path| path.to_string_lossy() == favorite.path)
                                && self.page_index == favorite.page_index,
                            &favorite.label,
                        )
                        .clicked()
                    {
                        if self
                            .document_path
                            .as_ref()
                            .is_some_and(|path| path.to_string_lossy() == favorite.path)
                        {
                            self.go_to_page(favorite.page_index);
                        } else {
                            self.open_path(PathBuf::from(&favorite.path));
                            self.pending_favorite_page = Some(favorite.page_index);
                        }
                    }
                    if ui.small_button("×").clicked() {
                        self.settings.favorites.remove(index);
                    }
                });
            }
        });
    }

    fn attachments_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.document_path.is_none() {
            ui.label("Open a PDF to inspect embedded files.");
            return;
        }
        if self.attachments.is_empty() {
            if self.details_loaded_mask & DETAILS_ATTACHMENTS == 0 {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading embedded files…");
                });
            } else {
                ui.label("This PDF has no document-level embedded attachments.");
                ui.small(
                    "File-attachment icons placed directly on a page are not listed here yet.",
                );
            }
            return;
        }

        ui.horizontal(|ui| {
            ui.label(format!("{} embedded file(s)", self.attachments.len()));
            if ui.button("Save All…").clicked() {
                if let Some(directory) = rfd::FileDialog::new().pick_folder() {
                    if let Some(worker) = self.worker.as_ref() {
                        match worker.save_all_attachments(self.generation, directory) {
                            Ok(()) => {
                                self.pending_attachment_saves =
                                    self.pending_attachment_saves.saturating_add(1);
                                self.status = "Extracting embedded files…".to_owned();
                                self.last_error = None;
                            }
                            Err(message) => self.last_error = Some(message),
                        }
                    }
                }
            }
        });
        ui.separator();
        for attachment in self.attachments.clone() {
            ui.group(|ui| {
                ui.label(egui::RichText::new(&attachment.name).strong());
                ui.small(format_attachment_size(attachment.size_bytes));
                if ui.button("Save attachment…").clicked() {
                    let safe_name = safe_attachment_filename(&attachment.name);
                    if let Some(destination) =
                        rfd::FileDialog::new().set_file_name(&safe_name).save_file()
                    {
                        if let Some(worker) = self.worker.as_ref() {
                            match worker.save_attachment(
                                self.generation,
                                attachment.index,
                                destination,
                            ) {
                                Ok(()) => {
                                    self.pending_attachment_saves =
                                        self.pending_attachment_saves.saturating_add(1);
                                    self.status = format!("Saving '{}'…", attachment.name);
                                    self.last_error = None;
                                }
                                Err(message) => self.last_error = Some(message),
                            }
                        }
                    }
                }
            });
            ui.add_space(4.0);
        }
    }

    fn signatures_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.document_path.is_none() {
            ui.label("Open a PDF to inspect digital signatures.");
            return;
        }
        if self.signatures.is_empty() {
            if self.details_loaded_mask & DETAILS_SIGNATURES == 0 {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Inspecting signatures…");
                });
            } else {
                ui.label("This document contains no digital signatures.");
            }
            return;
        }

        ui.heading(format!("{} signature(s)", self.signatures.len()));
        ui.colored_label(
            Color32::from_rgb(235, 180, 70),
            "Signature data is displayed for inspection only. DDpdf has not validated certificate trust, revocation, or document integrity.",
        );
        ui.separator();
        for signature in &self.signatures {
            ui.group(|ui| {
                ui.strong(format!("Signature {}", signature.index + 1));
                ui.label(format!(
                    "Signing date: {}",
                    signature.signing_date.as_deref().unwrap_or("Not provided")
                ));
                ui.label(format!(
                    "Reason: {}",
                    signature.reason.as_deref().unwrap_or("Not provided")
                ));
                ui.label(format!(
                    "Signature contents: {} bytes",
                    signature.contents_size
                ));
                ui.colored_label(
                    Color32::from_rgb(235, 180, 70),
                    "Not cryptographically validated",
                );
            });
        }
    }

    fn search_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.search_pending {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Searching…");
            });
            return;
        }
        if self.search_hits.is_empty() {
            ui.label("No matches yet.");
            if !self.search_query.trim().is_empty() && ui.button("Search again").clicked() {
                self.run_search();
            }
            return;
        }
        ui.label(format!("{} matches", self.search_hits.len()));
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (index, hit) in self.search_hits.clone().into_iter().enumerate() {
                let selected = self.active_search_hit == Some(index);
                let label = format!("p. {}  ·  {}", hit.page_index + 1, hit.preview);
                if ui
                    .add(egui::Button::new(label).selected(selected).wrap())
                    .clicked()
                {
                    self.active_search_hit = Some(index);
                    self.go_to_page(hit.page_index);
                    self.status =
                        format!("Search result {} of {}", index + 1, self.search_hits.len());
                }
            }
        });
    }

    fn status_bar(&self, ctx: &egui::Context) {
        if self.presentation_mode {
            return;
        }
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(self.filename_text(self.document_name.clone(), 14.0));
                ui.separator();
                if self.page_count > 0 {
                    ui.label(format!(
                        "Page {} of {}",
                        self.page_index + 1,
                        self.page_count
                    ));
                    ui.separator();
                    ui.label(format!(
                        "{:.0}% read",
                        (self.page_index + 1) as f32 / self.page_count as f32 * 100.0
                    ));
                    ui.separator();
                    ui.label(format!("{:.0}%", self.settings.zoom * 100.0));
                }
                ui.separator();
                ui.label(&self.status);
                if let Some(error) = &self.last_error {
                    ui.separator();
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
            });
        });
    }

    fn appearance_panel(&mut self, ctx: &egui::Context) {
        if self.presentation_mode {
            return;
        }
        egui::TopBottomPanel::bottom("appearance_panel")
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Appearance");
                    ui.separator();
                    let mut changed = ui
                        .checkbox(
                            &mut self.settings.preserve_color_pixels,
                            "Preserve saturated colors",
                        )
                        .changed();
                    if self.settings.color_mode == ColorMode::Custom {
                        ui.label("Text");
                        changed |= egui::color_picker::color_edit_button_srgb(
                            ui,
                            &mut self.settings.custom_text_rgb,
                        )
                        .changed();
                        ui.label("Page");
                        changed |= egui::color_picker::color_edit_button_srgb(
                            ui,
                            &mut self.settings.custom_background_rgb,
                        )
                        .changed();
                    }
                    if changed {
                        self.invalidate_render_cache();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label("Display-only recoloring · source PDF is unchanged");
                    });
                });
            });
    }

    fn goto_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_goto_dialog {
            return;
        }
        let mut open = self.show_goto_dialog;
        let mut close_dialog = false;
        let mut target_page = None;
        egui::Window::new("Go to page")
            .id(egui::Id::new("ddpdf_goto_page"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("Enter a page number (1–{}):", self.page_count));
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.goto_page_input)
                        .desired_width(180.0)
                        .hint_text("Page number"),
                );
                response.request_focus();
                let enter =
                    response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui.button("Go").clicked() || enter {
                        target_page = self.goto_page_input.trim().parse::<usize>().ok();
                        close_dialog = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close_dialog = true;
                    }
                });
            });
        if close_dialog {
            open = false;
        }
        self.show_goto_dialog = open;
        if let Some(page) = target_page {
            if page >= 1 && page <= self.page_count {
                self.go_to_page(page - 1);
            } else {
                self.status = format!("Page number must be between 1 and {}", self.page_count);
            }
        }
    }

    fn properties_window(&mut self, ctx: &egui::Context) {
        if !self.show_properties {
            return;
        }
        let path = self.document_path.clone();
        let name = self.document_name.clone();
        let filename_rich_text = self.filename_text(name.clone(), 14.0);
        let page_count = self.page_count;
        let page_index = self.page_index;
        let page_size = self.page_sizes.get(page_index).copied();
        let effective_rotation = self.effective_rotation_for_page(page_index);
        let display_page_size = page_size.map(|[width, height]| {
            if effective_rotation % 2 == 0 {
                [width, height]
            } else {
                [height, width]
            }
        });
        egui::Window::new("Document properties")
            .open(&mut self.show_properties)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    ui.label(filename_rich_text.clone());
                });
                ui.label(format!("Pages: {page_count}"));
                ui.label(format!("Current page: {}", page_index + 1));
                if let Some([width, height]) = page_size {
                    ui.label(format!("PDF page size: {:.1} × {:.1} pt", width, height));
                }
                if let Some([width, height]) = display_page_size {
                    ui.label(format!(
                        "Displayed page size: {:.1} × {:.1} pt",
                        width, height
                    ));
                }
                if let Some(path) = path {
                    ui.label(format!("Path: {}", path.display()));
                    if let Ok(metadata) = std::fs::metadata(&path) {
                        ui.label(format!(
                            "Size: {:.2} MB",
                            metadata.len() as f64 / 1_048_576.0
                        ));
                        if let Ok(modified) = metadata.modified() {
                            if let Ok(since_epoch) = modified.duration_since(std::time::UNIX_EPOCH)
                            {
                                ui.label(format!(
                                    "Modified (Unix time): {}",
                                    since_epoch.as_secs()
                                ));
                            }
                        }
                    }
                }
                ui.separator();
                ui.heading("PDF metadata");
                if self.metadata.is_empty() {
                    if self.details_loaded_mask & DETAILS_METADATA == 0 {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Loading metadata…");
                        });
                    } else {
                        ui.label("No embedded metadata is available.");
                    }
                } else {
                    for (label, value) in &self.metadata {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("{label}:"));
                            ui.label(value);
                        });
                    }
                }
            });
    }

    fn page_row_count(&self) -> usize {
        match self.settings.layout {
            PageLayout::Single => self.page_count,
            PageLayout::Facing if self.settings.facing_step_one => self.page_count,
            PageLayout::Facing => self.page_count.div_ceil(2),
            PageLayout::Book if self.settings.facing_step_one => self.page_count,
            PageLayout::Book => {
                if self.page_count == 0 {
                    0
                } else {
                    1 + self.page_count.saturating_sub(1).div_ceil(2)
                }
            }
        }
    }

    fn pages_for_row(&self, row: usize) -> Vec<usize> {
        let mut pages = match self.settings.layout {
            PageLayout::Single => vec![row],
            PageLayout::Facing if self.settings.facing_step_one => {
                (row..(row + 2).min(self.page_count)).collect()
            }
            PageLayout::Facing => {
                let first = row * 2;
                (first..(first + 2).min(self.page_count)).collect()
            }
            PageLayout::Book if self.settings.facing_step_one => {
                (row..(row + 2).min(self.page_count)).collect()
            }
            PageLayout::Book if row == 0 => vec![0],
            PageLayout::Book => {
                let first = 1 + (row - 1) * 2;
                (first..(first + 2).min(self.page_count)).collect()
            }
        };
        if self.settings.manga_mode && pages.len() == 2 {
            pages.reverse();
        }
        pages
    }

    fn row_for_page(&self, page_index: usize) -> usize {
        match self.settings.layout {
            PageLayout::Single => page_index,
            PageLayout::Facing if self.settings.facing_step_one => page_index,
            PageLayout::Facing => page_index / 2,
            PageLayout::Book if self.settings.facing_step_one => page_index,
            PageLayout::Book if page_index == 0 => 0,
            PageLayout::Book => 1 + (page_index - 1) / 2,
        }
    }

    fn page_aspect_ratio(&self, page_index: usize) -> f32 {
        if !self
            .page_sizes_known
            .get(page_index)
            .copied()
            .unwrap_or(false)
        {
            return 1.0 / 1.42;
        }
        let Some([width, height]) = self.page_sizes.get(page_index).copied() else {
            return 1.0 / 1.42;
        };
        let mut width = width.max(1.0);
        let mut height = height.max(1.0);
        if self.effective_rotation_for_size(width, height) % 2 == 1 {
            std::mem::swap(&mut width, &mut height);
        }
        (width / height).clamp(0.1, 5.0)
    }

    fn effective_rotation_for_size(&self, width: f32, height: f32) -> u8 {
        let wide_page_quarter_turn = self.settings.auto_rotate_wide_pages && width > height * 1.08;
        (self.settings.rotation_quarters + u8::from(wide_page_quarter_turn)) % 4
    }

    fn effective_rotation_for_page(&self, page_index: usize) -> u8 {
        if !self
            .page_sizes_known
            .get(page_index)
            .copied()
            .unwrap_or(false)
        {
            return self.settings.rotation_quarters % 4;
        }
        self.page_sizes
            .get(page_index)
            .map(|[width, height]| self.effective_rotation_for_size(*width, *height))
            .unwrap_or(self.settings.rotation_quarters % 4)
    }

    fn max_page_height_ratio(&self) -> f32 {
        self.page_sizes
            .iter()
            .zip(self.page_sizes_known.iter())
            .filter_map(|(size, known)| known.then_some(size))
            .map(|[width, height]| {
                let rotation = self.effective_rotation_for_size(*width, *height);
                if rotation % 2 == 0 {
                    height.max(1.0) / width.max(1.0)
                } else {
                    width.max(1.0) / height.max(1.0)
                }
            })
            .fold(1.42_f32, f32::max)
            .clamp(0.2, 8.0)
    }

    fn draw_row(
        &mut self,
        ui: &mut egui::Ui,
        page_indices: &[usize],
        slot_width: f32,
        target_width: i32,
        center_cover_right: bool,
    ) -> f32 {
        if page_indices.is_empty() {
            return 0.0;
        }
        let tile_mode = target_width > TILE_RENDER_THRESHOLD;
        let preview_width = if tile_mode {
            TILE_PREVIEW_WIDTH.min(target_width)
        } else {
            target_width
        };
        let mut estimated_page_height = slot_width * 1.42;
        for page_index in page_indices.iter().copied() {
            let key = self.texture_key(page_index, preview_width);
            self.request_texture(&key);
            estimated_page_height =
                estimated_page_height.max(slot_width / self.page_aspect_ratio(page_index).max(0.1));
        }
        let columns = page_indices.len();
        let row_width = slot_width * columns as f32 + PAGE_GAP * columns.saturating_sub(1) as f32;
        let available_width = ui.available_width();
        let row_height =
            estimated_page_height.max(slot_width * self.max_page_height_ratio()) + ROW_GAP;
        let (row_rect, _) = ui.allocate_exact_size(
            Vec2::new(row_width.max(available_width), row_height),
            egui::Sense::hover(),
        );
        let centered_left = row_rect.left()
            + ((available_width - row_width).max(0.0) * 0.5)
            + self.page_pan_offset.x;
        let start_x = if center_cover_right && self.settings.continuous && page_indices.len() == 1 {
            centered_left + slot_width + PAGE_GAP
        } else {
            centered_left
        };

        for (column, page_index) in page_indices.iter().copied().enumerate() {
            let key = self.texture_key(page_index, preview_width);
            let texture = self.cached_texture_for_display(&key);
            let aspect = self.page_aspect_ratio(page_index).max(0.1);
            let display_height = slot_width / aspect;
            let display_size = Vec2::new(slot_width, display_height);
            let image_rect = Rect::from_min_size(
                egui::pos2(
                    start_x + column as f32 * (slot_width + PAGE_GAP),
                    row_rect.top() + self.page_pan_offset.y,
                ),
                display_size,
            );
            ui.painter()
                .rect_filled(image_rect.expand(5.0), 2.0, Color32::from_black_alpha(65));
            ui.painter().rect_filled(image_rect, 0.0, Color32::WHITE);
            if let Some(texture) = texture {
                ui.painter().image(
                    texture.id(),
                    image_rect,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                ui.painter()
                    .rect_filled(image_rect, 0.0, Color32::from_gray(48));
                ui.painter().text(
                    image_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("Rendering page {}…", page_index + 1),
                    egui::FontId::proportional(14.0),
                    Color32::LIGHT_GRAY,
                );
            }

            let tile_supported = self.document_path.as_ref().map_or(true, |path| {
                !self
                    .tile_unsupported_pages
                    .contains(&(path.clone(), page_index))
            });
            if tile_mode && tile_supported {
                let (full_width, full_height) = tile_raster_dimensions(target_width, aspect);
                self.draw_visible_tiles(ui, page_index, image_rect, full_width, full_height);
            }
            for (hit_index, hit) in self.search_hits.iter().enumerate() {
                if hit.page_index != page_index {
                    continue;
                }
                let active = self.active_search_hit == Some(hit_index);
                for bounds in hit.bounds.iter().copied() {
                    let [x0, y0, x1, y1] = self.transform_pdf_bounds(page_index, bounds);
                    let highlight = Rect::from_min_max(
                        egui::pos2(
                            image_rect.left() + x0 * image_rect.width(),
                            image_rect.top() + y0 * image_rect.height(),
                        ),
                        egui::pos2(
                            image_rect.left() + x1 * image_rect.width(),
                            image_rect.top() + y1 * image_rect.height(),
                        ),
                    );
                    let fill = if active { 112 } else { 48 };
                    let stroke = if active { 220 } else { 110 };
                    ui.painter().rect_filled(
                        highlight,
                        1.0,
                        Color32::from_rgba_unmultiplied(255, 210, 55, fill),
                    );
                    if active {
                        ui.painter().rect_stroke(
                            highlight,
                            1.0,
                            egui::Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(235, 145, 20, stroke),
                            ),
                        );
                    }
                }
            }

            let (
                right_dragging,
                primary_down,
                space_down,
                pointer_delta,
                pointer_position,
                any_click,
            ) = ui.input(|input| {
                (
                    input.pointer.button_down(egui::PointerButton::Secondary),
                    input.pointer.button_down(egui::PointerButton::Primary),
                    input.key_down(egui::Key::Space),
                    input.pointer.delta(),
                    input.pointer.interact_pos(),
                    input.pointer.any_click(),
                )
            });
            if self.space_pan_used && !space_down && !primary_down {
                self.space_pan_used = false;
            }
            let pan_mode = self.hand_tool || space_down || self.space_pan_used;
            // Page-level drag is reserved for rectangular selection. Hand panning is
            // handled by one viewport-wide response in document_area(), so it keeps
            // working when the pointer crosses page edges or gaps between pages.
            let page_response = ui.interact(
                image_rect,
                egui::Id::new(("pdf_page_selection", self.generation, page_index)),
                if pan_mode {
                    egui::Sense::click()
                } else {
                    egui::Sense::click_and_drag()
                },
            );

            // Clicking outside the active rectangle dismisses the old selection.
            // This is evaluated while the selected page is still part of the visible rows.
            if any_click {
                if let Some(selection) = self.text_selection {
                    if selection.page_index == page_index {
                        let selected_rect = Rect::from_min_max(
                            egui::pos2(
                                image_rect.left()
                                    + selection.bounds[0].min(selection.bounds[2])
                                        * image_rect.width(),
                                image_rect.top()
                                    + selection.bounds[1].min(selection.bounds[3])
                                        * image_rect.height(),
                            ),
                            egui::pos2(
                                image_rect.left()
                                    + selection.bounds[0].max(selection.bounds[2])
                                        * image_rect.width(),
                                image_rect.top()
                                    + selection.bounds[1].max(selection.bounds[3])
                                        * image_rect.height(),
                            ),
                        );
                        if pointer_position
                            .map_or(true, |position| !selected_rect.contains(position))
                        {
                            self.text_selection = None;
                        }
                    } else if page_response.clicked() {
                        self.text_selection = None;
                    }
                }
            }

            // Right-button drag remains available as a secondary pan gesture.
            if page_response.hovered() && right_dragging {
                self.page_pan_offset += pointer_delta;
                let pan_limit = ui.clip_rect().size() * 0.70;
                self.page_pan_offset.x = self.page_pan_offset.x.clamp(-pan_limit.x, pan_limit.x);
                self.page_pan_offset.y = self.page_pan_offset.y.clamp(-pan_limit.y, pan_limit.y);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.ctx().request_repaint();
            }

            // Left drag creates an area selection only in selection mode.
            if page_response.drag_started() && !right_dragging && !pan_mode {
                if let Some(position) = page_response.interact_pointer_pos() {
                    let point = [
                        ((position.x - image_rect.left()) / image_rect.width().max(1.0))
                            .clamp(0.0, 1.0),
                        ((position.y - image_rect.top()) / image_rect.height().max(1.0))
                            .clamp(0.0, 1.0),
                    ];
                    self.text_selection = Some(TextSelection {
                        page_index,
                        bounds: [point[0], point[1], point[0], point[1]],
                    });
                    self.text_selection_dragging = true;
                }
            }

            if page_response.hovered() {
                if right_dragging {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if pan_mode {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                } else {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                }
            }

            if self.text_selection_dragging
                && self
                    .text_selection
                    .is_some_and(|selection| selection.page_index == page_index)
            {
                if let Some(position) = page_response.interact_pointer_pos() {
                    let point = [
                        ((position.x - image_rect.left()) / image_rect.width().max(1.0))
                            .clamp(0.0, 1.0),
                        ((position.y - image_rect.top()) / image_rect.height().max(1.0))
                            .clamp(0.0, 1.0),
                    ];
                    if let Some(selection) = self.text_selection.as_mut() {
                        selection.bounds[2] = point[0];
                        selection.bounds[3] = point[1];
                    }
                }
                if page_response.drag_stopped() {
                    self.text_selection_dragging = false;
                    if let Some(selection) = self.text_selection {
                        let width = (selection.bounds[2] - selection.bounds[0]).abs();
                        let height = (selection.bounds[3] - selection.bounds[1]).abs();
                        if width > 0.002 || height > 0.002 {
                            self.copy_page_text();
                        } else {
                            self.text_selection = None;
                        }
                    }
                }
            }
            if let Some(selection) = self
                .text_selection
                .filter(|selection| selection.page_index == page_index)
            {
                let rect = Rect::from_min_max(
                    egui::pos2(
                        image_rect.left()
                            + selection.bounds[0].min(selection.bounds[2]) * image_rect.width(),
                        image_rect.top()
                            + selection.bounds[1].min(selection.bounds[3]) * image_rect.height(),
                    ),
                    egui::pos2(
                        image_rect.left()
                            + selection.bounds[0].max(selection.bounds[2]) * image_rect.width(),
                        image_rect.top()
                            + selection.bounds[1].max(selection.bounds[3]) * image_rect.height(),
                    ),
                );
                ui.painter().rect_filled(
                    rect,
                    1.0,
                    Color32::from_rgba_unmultiplied(70, 135, 245, 72),
                );
                ui.painter().rect_stroke(
                    rect,
                    1.0,
                    egui::Stroke::new(1.0_f32, Color32::from_rgb(90, 155, 255)),
                );

                // A compact close affordance stays attached to the selection geometry.
                if rect.width() >= 18.0 && rect.height() >= 18.0 {
                    let close_rect = Rect::from_center_size(
                        egui::pos2(rect.right() - 9.0, rect.top() + 9.0),
                        Vec2::splat(18.0),
                    );
                    let close_response = ui.interact(
                        close_rect,
                        egui::Id::new(("clear_text_selection", self.generation, page_index)),
                        egui::Sense::click(),
                    );
                    ui.painter()
                        .rect_filled(close_rect, 5.0, Color32::from_rgb(35, 82, 145));
                    ui.painter().text(
                        close_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "×",
                        egui::FontId::proportional(15.0),
                        Color32::WHITE,
                    );
                    if close_response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if close_response.clicked() {
                        self.text_selection = None;
                        self.text_selection_dragging = false;
                    }
                }
            }
            page_response.context_menu(|ui| {
                if ui.button("Copy text from this page").clicked() {
                    self.text_selection = None;
                    self.page_index = page_index;
                    self.copy_page_text();
                    ui.close_menu();
                }
                if ui.button("Add / remove favorite").clicked() {
                    self.page_index = page_index;
                    self.toggle_favorite();
                    ui.close_menu();
                }
                if ui.button("Fit page").clicked() {
                    self.settings.fit_page = true;
                    self.settings.fit_width = false;
                    self.settings.fit_height = false;
                    ui.close_menu();
                }
                if ui.button("Document properties").clicked() {
                    self.show_properties = true;
                    ui.close_menu();
                }
            });

            let links = self
                .document_path
                .as_ref()
                .and_then(|path| self.page_links.get(path))
                .and_then(|pages| pages.get(&page_index))
                .cloned()
                .unwrap_or_default();
            for (link_index, link) in links.into_iter().enumerate() {
                // Reuse the exact same per-page transform as search highlights and
                // text selection. This also accounts for Auto-Rotate Wide Pages.
                let [x0, y0, x1, y1] = self.transform_pdf_bounds(page_index, link.bounds);
                let link_rect = Rect::from_min_max(
                    egui::pos2(
                        image_rect.left() + x0 * image_rect.width(),
                        image_rect.top() + y0 * image_rect.height(),
                    ),
                    egui::pos2(
                        image_rect.left() + x1 * image_rect.width(),
                        image_rect.top() + y1 * image_rect.height(),
                    ),
                );
                let response = ui.interact(
                    link_rect,
                    egui::Id::new(("pdf_link", self.generation, page_index, link_index)),
                    egui::Sense::click(),
                );
                if response.hovered() && !self.hand_tool {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                } else if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if response.clicked() {
                    match link.target {
                        PdfLinkTarget::InternalPage(target) => self.go_to_page(target),
                        PdfLinkTarget::ExternalUri(uri) => {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(uri));
                        }
                    }
                }
            }
        }
        row_height
    }

    fn paint_page_indicator(
        &self,
        ctx: &egui::Context,
        viewport: Rect,
        visible_row_pages: &[usize],
    ) {
        if self.page_count == 0 {
            return;
        }

        let mut pages = visible_row_pages.to_vec();
        pages.sort_unstable();
        pages.dedup();
        let label = match (pages.first(), pages.last()) {
            (Some(first), Some(last)) if first != last => {
                format!("Pages {}–{} / {}", first + 1, last + 1, self.page_count)
            }
            (Some(page), _) => format!("Page {} / {}", page + 1, self.page_count),
            _ => format!("Page {} / {}", self.page_index + 1, self.page_count),
        };
        let font_id = egui::FontId::proportional(13.0);
        let galley = ctx.fonts(|fonts| fonts.layout_no_wrap(label, font_id, Color32::WHITE));
        let size = galley.size() + Vec2::new(20.0, 12.0);
        let rect = Rect::from_min_size(
            egui::pos2(
                viewport.right() - size.x - 18.0,
                viewport.bottom() - size.y - 18.0,
            ),
            size,
        );
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("ddpdf_fixed_page_indicator"),
        ));
        painter.rect_filled(rect, 8.0, Color32::from_black_alpha(210));
        painter.rect_stroke(
            rect,
            8.0,
            egui::Stroke::new(1.0_f32, Color32::from_gray(105)),
        );
        painter.galley(rect.min + Vec2::new(10.0, 6.0), galley, Color32::WHITE);
    }

    fn document_area(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.page_count == 0 {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        self.paint_dragon_logo(ui, 96.0);
                        ui.add_space(10.0);
                        ui.heading("DDpdf");
                        ui.label("DarkDragon PDF · A lightweight reader written in Rust.");
                        ui.add_space(12.0);
                        if ui.button("Open a PDF  ·  Ctrl+O").clicked() {
                            self.open_dialog();
                        }
                        if let Some(error) = &self.last_error {
                            ui.add_space(8.0);
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }
                    });
                });
                return;
            }

            let viewport_rect = ui.max_rect();
            let available = ui.available_size();
            let zoom_pointer_in_viewport = self
                .zoom_anchor_pointer
                .filter(|pointer| viewport_rect.contains(*pointer))
                .map(|pointer| pointer - viewport_rect.min)
                .unwrap_or_else(|| viewport_rect.size() * 0.5);
            let pages_now = self.pages_for_row(self.row_for_page(self.page_index));
            let columns = pages_now.len().max(1) as f32;
            let fit_width =
                ((available.x - 48.0 - PAGE_GAP * (columns - 1.0)) / columns).max(260.0);
            let page_aspect = pages_now
                .iter()
                .map(|page| self.page_aspect_ratio(*page))
                .fold(f32::INFINITY, f32::min)
                .clamp(0.1, 5.0);
            let fit_height_width = (available.y - 90.0).max(180.0) * page_aspect;
            let fit_page_width = fit_width.min(fit_height_width);
            let slot_width = if self.settings.fit_page {
                fit_page_width
            } else if self.settings.fit_width {
                fit_width
            } else if self.settings.fit_height {
                fit_height_width
            } else {
                (BASE_DISPLAY_WIDTH * self.settings.zoom).clamp(240.0, 3600.0)
            };
            // 1.15× display resolution preserves clean text on high-DPI displays
            // while cutting roughly 15% of raster pixels versus the previous 1.25× path.
            // This reduces PDFium work, temporary RGBA memory and GPU upload bandwidth.
            let target_width = ((slot_width * ctx.pixels_per_point().max(1.0) * 1.15).round()
                as i32)
                .clamp(420, 9600);
            if target_width != self.last_target_width {
                let has_cached_preview = pages_now.iter().copied().any(|page| {
                    let key = self.texture_key(page, target_width);
                    self.has_cached_preview(&key)
                });
                if has_cached_preview {
                    // Reuse the existing page bitmap immediately while the zoom is
                    // moving; render a sharper bitmap only once the gesture settles.
                    self.zoom_render_debounce_until =
                        Some(Instant::now() + Duration::from_millis(140));
                }
            }
            self.last_target_width = target_width;

            // Apply viewport-level Hand Tool movement to the scroll coordinates. This is
            // what lets the virtualized reader pan across page rows rather than translating
            // only the textures currently visible in one row.
            let pending_pan = std::mem::replace(&mut self.pending_hand_pan_delta, Vec2::ZERO);

            if self.settings.continuous {
                let row_count = self.page_row_count();
                let row_height = slot_width * self.max_page_height_ratio() + ROW_GAP;
                // show_rows adds egui's item spacing to the supplied row height.
                let row_stride = row_height + ui.spacing().item_spacing.y;
                let row_content_width = slot_width * columns + PAGE_GAP * (columns - 1.0);
                let mut first_visible_page = None;
                let scroll_target = self
                    .pending_scroll_to_page
                    .map(|page| self.row_for_page(page) as f32 * row_stride);
                let suppress_scroll = self.zoom_scroll_lock_active;
                let alt_scroll = ui.input(|input| input.modifiers.alt);
                let scroll_multiplier = if alt_scroll {
                    Vec2::splat(3.2)
                } else {
                    Vec2::new(1.8, 2.35)
                };
                if !suppress_scroll && ui.rect_contains_pointer(viewport_rect) {
                    ui.ctx().input_mut(|input| {
                        let delta = input.smooth_scroll_delta;
                        input.smooth_scroll_delta =
                            Vec2::new(delta.x * scroll_multiplier.x, delta.y * scroll_multiplier.y);
                    });
                }
                let mut scroll_area = egui::ScrollArea::both()
                    .id_salt(("pdf_continuous_scroll", self.scroll_area_epoch))
                    .auto_shrink([false, false])
                    .drag_to_scroll(false)
                    .enable_scrolling(!suppress_scroll);

                let restored_tab_offset = self.pending_tab_scroll_offset.take();
                let restored_row_fraction = self.pending_tab_scroll_fraction.take();
                let mut desired_offset = if let Some(mut offset) = restored_tab_offset {
                    if let Some(fraction) = restored_row_fraction {
                        offset = restored_continuous_scroll_offset(
                            offset.x,
                            self.row_for_page(self.page_index),
                            row_stride,
                            fraction,
                        );
                    }
                    Some(offset)
                } else if let Some(target_y) = scroll_target {
                    Some(Vec2::new(self.last_continuous_scroll_offset.x, target_y))
                } else if self.zoom_anchor_pending
                    && self.last_continuous_row_stride > 0.0
                    && self.last_continuous_slot_width > 0.0
                    && self.last_continuous_content_width > 0.0
                {
                    Some(zoom_anchor_scroll_offset_at_pointer(
                        self.last_continuous_scroll_offset,
                        self.last_continuous_row_stride,
                        row_stride,
                        self.last_continuous_slot_width,
                        slot_width,
                        zoom_pointer_in_viewport,
                        self.page_pan_offset,
                        viewport_rect.width(),
                        self.last_continuous_content_width,
                        row_content_width,
                    ))
                } else if pending_pan != Vec2::ZERO || suppress_scroll {
                    // Preserve the continuous reader's own offset while pinch zoom
                    // or hand-pan temporarily suppresses ScrollArea input.
                    Some(self.last_continuous_scroll_offset)
                } else {
                    None
                };
                if let Some(offset) = desired_offset.as_mut() {
                    *offset = scroll_offset_after_hand_drag(*offset, pending_pan);
                    scroll_area = scroll_area.scroll_offset(*offset);
                }

                let scroll_output = scroll_area.show_rows(ui, row_height, row_count, |ui, rows| {
                    for row in rows {
                        let pages = self.pages_for_row(row);
                        if first_visible_page.is_none() {
                            first_visible_page = pages.iter().copied().min();
                        }
                        self.draw_row(
                            ui,
                            &pages,
                            slot_width,
                            target_width,
                            self.settings.layout == PageLayout::Book
                                && !self.settings.facing_step_one
                                && row == 0,
                        );
                    }
                });
                self.last_continuous_scroll_offset = scroll_output.state.offset;
                self.last_continuous_row_stride = row_stride;
                self.last_continuous_slot_width = slot_width;
                self.last_continuous_content_width = row_content_width;
                self.zoom_anchor_pending = false;
                self.zoom_anchor_pointer = None;
                if scroll_target.is_some() {
                    self.pending_scroll_to_page = None;
                }
                let visible_page = first_visible_page;
                if let Some(current_page) = visible_page {
                    if self.page_index != current_page {
                        self.page_index = current_page;
                        if self
                            .text_selection
                            .is_some_and(|selection| selection.page_index != current_page)
                        {
                            self.text_selection = None;
                            self.text_selection_dragging = false;
                        }
                        self.save_active_page();
                    }
                }
            } else {
                let row = self.row_for_page(self.page_index);
                let pages = self.pages_for_row(row);
                let row_height = slot_width * self.max_page_height_ratio() + ROW_GAP;
                let row_stride = row_height + ui.spacing().item_spacing.y;
                let row_content_width = slot_width * pages.len() as f32
                    + PAGE_GAP * pages.len().saturating_sub(1) as f32;
                let suppress_scroll = self.zoom_scroll_lock_active;
                let alt_scroll = ui.input(|input| input.modifiers.alt);
                let scroll_multiplier = if alt_scroll {
                    Vec2::splat(3.2)
                } else {
                    Vec2::new(1.8, 2.35)
                };
                if !suppress_scroll && ui.rect_contains_pointer(viewport_rect) {
                    ui.ctx().input_mut(|input| {
                        let delta = input.smooth_scroll_delta;
                        input.smooth_scroll_delta =
                            Vec2::new(delta.x * scroll_multiplier.x, delta.y * scroll_multiplier.y);
                    });
                }

                let mut scroll_area = egui::ScrollArea::both()
                    .id_salt(("pdf_single_spread_scroll", self.scroll_area_epoch))
                    .auto_shrink([false, false])
                    .drag_to_scroll(false)
                    .enable_scrolling(!suppress_scroll);
                let restored_tab_offset = self.pending_tab_scroll_offset.take();
                self.pending_tab_scroll_fraction = None;
                let mut desired_offset = if let Some(offset) = restored_tab_offset {
                    Some(offset)
                } else if self.zoom_anchor_pending
                    && self.last_spread_row_stride > 0.0
                    && self.last_spread_slot_width > 0.0
                    && self.last_spread_content_width > 0.0
                {
                    Some(zoom_anchor_scroll_offset_at_pointer(
                        self.last_spread_scroll_offset,
                        self.last_spread_row_stride,
                        row_stride,
                        self.last_spread_slot_width,
                        slot_width,
                        zoom_pointer_in_viewport,
                        Vec2::new(self.page_pan_offset.x, 20.0 + self.page_pan_offset.y),
                        viewport_rect.width(),
                        self.last_spread_content_width,
                        row_content_width,
                    ))
                } else if pending_pan != Vec2::ZERO || suppress_scroll {
                    Some(self.last_spread_scroll_offset)
                } else {
                    None
                };
                if let Some(offset) = desired_offset.as_mut() {
                    *offset = scroll_offset_after_hand_drag(*offset, pending_pan);
                    scroll_area = scroll_area.scroll_offset(*offset);
                }
                let scroll_output = scroll_area.show(ui, |ui| {
                    ui.add_space(20.0);
                    self.draw_row(ui, &pages, slot_width, target_width, false);
                    ui.add_space(24.0);
                });
                self.last_spread_scroll_offset = scroll_output.state.offset;
                self.last_spread_row_stride = row_stride;
                self.last_spread_slot_width = slot_width;
                self.last_spread_content_width = row_content_width;
                self.zoom_anchor_pending = false;
                self.zoom_anchor_pointer = None;
            }

            // Record every frame in the tab model. Tab switches therefore use the
            // latest ScrollArea offset even when the top visible page did not change.
            self.record_active_position();

            // One drag surface spans the entire document viewport. This is deliberately
            // created after page/link hit targets so Hand Tool captures the drag even in
            // the gaps between pages and after the pointer leaves the page it started on.
            let (space_down, primary_down, pointer_position) = ctx.input(|input| {
                (
                    input.key_down(egui::Key::Space),
                    input.pointer.button_down(egui::PointerButton::Primary),
                    input.pointer.interact_pos(),
                )
            });
            let pan_mode = self.hand_tool || space_down || self.space_pan_used;
            if pan_mode {
                let pan_response = ui.interact(
                    viewport_rect,
                    egui::Id::new(("pdf_viewport_hand_pan", self.generation)),
                    // Drag-only sense leaves ordinary clicks available to PDF hyperlinks.
                    egui::Sense::drag(),
                );
                if pan_response.drag_started() && primary_down {
                    self.pan_dragging = true;
                    self.pan_last_pointer = pointer_position;
                    if space_down {
                        self.space_pan_used = true;
                    }
                }
                if self.pan_dragging && primary_down {
                    if let Some(position) = pointer_position {
                        if let Some(previous) = self.pan_last_pointer {
                            // Scroll offsets move opposite to pointer movement so the
                            // document follows the hand. Applied in the next frame before
                            // ScrollArea lays out the virtualized page rows.
                            self.pending_hand_pan_delta += position - previous;
                        }
                        self.pan_last_pointer = Some(position);
                    }
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    ctx.request_repaint();
                }
                if pan_response.hovered() && !self.pan_dragging {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
                if pan_response.drag_stopped() || !primary_down {
                    self.pan_dragging = false;
                    self.pan_last_pointer = None;
                }
            } else if !primary_down {
                self.pan_dragging = false;
                self.pan_last_pointer = None;
            }

            let indicator_pages = self.pages_for_row(self.row_for_page(self.page_index));
            self.paint_page_indicator(ctx, viewport_rect, &indicator_pages);
        });
    }
}

/// Keep the document point under the mouse at the same screen position while zooming.
/// The vertical transform preserves the row and the point within it; horizontal
/// centering margins are accounted for separately when a page fits the viewport.
#[allow(clippy::too_many_arguments)]
fn zoom_anchor_scroll_offset_at_pointer(
    old_offset: Vec2,
    old_row_stride: f32,
    new_row_stride: f32,
    old_slot_width: f32,
    new_slot_width: f32,
    pointer: Vec2,
    content_origin: Vec2,
    viewport_width: f32,
    old_content_width: f32,
    new_content_width: f32,
) -> Vec2 {
    let values = [
        old_row_stride,
        new_row_stride,
        old_slot_width,
        new_slot_width,
        viewport_width,
        old_content_width,
        new_content_width,
        pointer.x,
        pointer.y,
        content_origin.x,
        content_origin.y,
    ];
    if values.iter().any(|value| !value.is_finite())
        || old_row_stride <= 0.0
        || new_row_stride <= 0.0
        || old_slot_width <= 0.0
        || new_slot_width <= 0.0
        || viewport_width <= 0.0
    {
        return old_offset;
    }

    let page_scale = new_slot_width / old_slot_width;

    let old_horizontal_origin =
        content_origin.x + ((viewport_width - old_content_width).max(0.0)) * 0.5;
    let new_horizontal_origin =
        content_origin.x + ((viewport_width - new_content_width).max(0.0)) * 0.5;
    let old_document_x = (old_offset.x + pointer.x - old_horizontal_origin).max(0.0);
    let new_document_x = new_horizontal_origin + old_document_x * page_scale;
    let new_offset_x = (new_document_x - pointer.x).max(0.0);

    let old_document_y = (old_offset.y + pointer.y - content_origin.y).max(0.0);
    let row_index = (old_document_y / old_row_stride).floor();
    let within_row = old_document_y - row_index * old_row_stride;
    let new_document_y = content_origin.y + row_index * new_row_stride + within_row * page_scale;
    let new_offset_y = (new_document_y - pointer.y).max(0.0);

    Vec2::new(new_offset_x, new_offset_y)
}

fn same_render_variant(left: &TextureKey, right: &TextureKey) -> bool {
    left.document_path == right.document_path
        && left.page_index == right.page_index
        && left.color_mode == right.color_mode
        && left.color_options == right.color_options
        && left.rotation_quarters == right.rotation_quarters
        && left.mirror_pages == right.mirror_pages
}

fn best_cached_resolution<'a>(
    requested: &TextureKey,
    candidates: impl Iterator<Item = &'a TextureKey>,
) -> Option<&'a TextureKey> {
    candidates
        .filter(|candidate| same_render_variant(candidate, requested))
        .min_by_key(|candidate| {
            let distance = candidate.target_width.abs_diff(requested.target_width);
            // At equal distance prefer the sharper (larger) bitmap to avoid blur.
            let lower_resolution_penalty =
                u8::from(candidate.target_width < requested.target_width);
            (distance, lower_resolution_penalty)
        })
}

/// Choose a bounded raster size for a page preview/tile grid. Neither bitmap
/// dimension is allowed to grow without bound for extremely tall/wide PDFs.
fn tile_raster_dimensions(target_width: i32, aspect_ratio: f32) -> (i32, i32) {
    let aspect = if aspect_ratio.is_finite() {
        aspect_ratio.clamp(0.1, 5.0)
    } else {
        1.0 / 1.42
    };
    let mut width = target_width.clamp(320, TILE_MAX_DIMENSION);
    let mut height = (width as f32 / aspect)
        .round()
        .clamp(1.0, TILE_MAX_DIMENSION as f32) as i32;
    if (width as f32 / aspect) > TILE_MAX_DIMENSION as f32 {
        height = TILE_MAX_DIMENSION;
        width = (height as f32 * aspect)
            .round()
            .clamp(320.0, TILE_MAX_DIMENSION as f32) as i32;
    }
    (width, height)
}

/// Return only tile cells which intersect the page's visible screen rectangle.
/// The tile coordinates are in the full, rotated raster coordinate space.
fn visible_tile_specs(
    page_rect: Rect,
    viewport_rect: Rect,
    full_width: i32,
    full_height: i32,
    tile_size: i32,
) -> Vec<PdfTileSpec> {
    if full_width <= 0
        || full_height <= 0
        || tile_size <= 0
        || page_rect.width() <= 0.0
        || page_rect.height() <= 0.0
    {
        return Vec::new();
    }
    let visible = page_rect.intersect(viewport_rect);
    if !visible.is_positive() {
        return Vec::new();
    }
    let x0 = (((visible.left() - page_rect.left()) / page_rect.width()) * full_width as f32)
        .floor()
        .clamp(0.0, full_width as f32) as i32;
    let y0 = (((visible.top() - page_rect.top()) / page_rect.height()) * full_height as f32)
        .floor()
        .clamp(0.0, full_height as f32) as i32;
    let x1 = (((visible.right() - page_rect.left()) / page_rect.width()) * full_width as f32)
        .ceil()
        .clamp(0.0, full_width as f32) as i32;
    let y1 = (((visible.bottom() - page_rect.top()) / page_rect.height()) * full_height as f32)
        .ceil()
        .clamp(0.0, full_height as f32) as i32;
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }

    let first_x = (x0 / tile_size) * tile_size;
    let first_y = (y0 / tile_size) * tile_size;
    let mut result = Vec::new();
    for y in (first_y..y1).step_by(tile_size as usize) {
        for x in (first_x..x1).step_by(tile_size as usize) {
            result.push(PdfTileSpec {
                full_width,
                full_height,
                x,
                y,
                width: tile_size.min(full_width - x),
                height: tile_size.min(full_height - y),
            });
        }
    }

    // Render the tiles nearest the centre of the visible region first. At high
    // zoom this makes the portion the reader is looking at sharpen before the
    // visible page edges, while the per-frame count remains strictly bounded.
    let center_x =
        ((visible.center().x - page_rect.left()) / page_rect.width()) * full_width as f32;
    let center_y =
        ((visible.center().y - page_rect.top()) / page_rect.height()) * full_height as f32;
    result.sort_by(|left, right| {
        let distance = |tile: &PdfTileSpec| {
            let dx = tile.x as f64 + tile.width as f64 * 0.5 - center_x as f64;
            let dy = tile.y as f64 + tile.height as f64 * 0.5 - center_y as f64;
            dx * dx + dy * dy
        };
        distance(left).total_cmp(&distance(right))
    });
    result.truncate(64);
    result
}

/// Rebuild a continuous-view scroll position from its logical page row and
/// normalized offset inside that row. This remains stable when zoom/window size
/// changes the row stride between sessions or tab activations.
fn restored_continuous_scroll_offset(
    horizontal_offset: f32,
    row_index: usize,
    row_stride: f32,
    row_fraction: f32,
) -> Vec2 {
    if !row_stride.is_finite() || row_stride <= 0.0 {
        return Vec2::new(horizontal_offset.max(0.0), 0.0);
    }
    let vertical_offset = row_index as f32 * row_stride + row_fraction.clamp(0.0, 1.0) * row_stride;
    Vec2::new(horizontal_offset.max(0.0), vertical_offset.max(0.0))
}

/// Translate a pointer drag into a ScrollArea offset. The document follows the
/// pointer, so its offset changes in the opposite direction and never goes negative.
fn scroll_offset_after_hand_drag(current_offset: Vec2, pointer_delta: Vec2) -> Vec2 {
    Vec2::new(
        (current_offset.x - pointer_delta.x).max(0.0),
        (current_offset.y - pointer_delta.y).max(0.0),
    )
}

fn shortcut_hint(bindings: &[ShortcutBinding], action: ShortcutAction) -> String {
    let Some(binding) = bindings.iter().find(|binding| binding.action == action) else {
        return "Unassigned".to_owned();
    };

    let mut parts = Vec::with_capacity(4);
    if binding.ctrl {
        parts.push("Ctrl");
    }
    if binding.shift {
        parts.push("Shift");
    }
    if binding.alt {
        parts.push("Alt");
    }
    parts.push(binding.key.label());
    parts.join("+")
}

fn shortcut_pressed(
    input: &egui::InputState,
    bindings: &[ShortcutBinding],
    action: ShortcutAction,
) -> bool {
    let Some(binding) = bindings.iter().find(|binding| binding.action == action) else {
        return false;
    };
    input.key_pressed(shortcut_key_to_egui(binding.key))
        && input.modifiers.command == binding.ctrl
        && input.modifiers.shift == binding.shift
        && input.modifiers.alt == binding.alt
}

fn shortcut_key_to_egui(key: ShortcutKey) -> egui::Key {
    use ShortcutKey as K;
    match key {
        K::A => egui::Key::A,
        K::B => egui::Key::B,
        K::C => egui::Key::C,
        K::D => egui::Key::D,
        K::E => egui::Key::E,
        K::F => egui::Key::F,
        K::G => egui::Key::G,
        K::H => egui::Key::H,
        K::I => egui::Key::I,
        K::J => egui::Key::J,
        K::K => egui::Key::K,
        K::L => egui::Key::L,
        K::M => egui::Key::M,
        K::N => egui::Key::N,
        K::O => egui::Key::O,
        K::P => egui::Key::P,
        K::Q => egui::Key::Q,
        K::R => egui::Key::R,
        K::S => egui::Key::S,
        K::T => egui::Key::T,
        K::U => egui::Key::U,
        K::V => egui::Key::V,
        K::W => egui::Key::W,
        K::X => egui::Key::X,
        K::Y => egui::Key::Y,
        K::Z => egui::Key::Z,
        K::Num0 => egui::Key::Num0,
        K::Num1 => egui::Key::Num1,
        K::Num2 => egui::Key::Num2,
        K::Num3 => egui::Key::Num3,
        K::Num4 => egui::Key::Num4,
        K::Num5 => egui::Key::Num5,
        K::Num6 => egui::Key::Num6,
        K::Num7 => egui::Key::Num7,
        K::Num8 => egui::Key::Num8,
        K::Num9 => egui::Key::Num9,
        K::F3 => egui::Key::F3,
        K::F4 => egui::Key::F4,
        K::F5 => egui::Key::F5,
        K::F11 => egui::Key::F11,
        K::F12 => egui::Key::F12,
        K::PageDown => egui::Key::PageDown,
        K::PageUp => egui::Key::PageUp,
        K::ArrowLeft => egui::Key::ArrowLeft,
        K::ArrowRight => egui::Key::ArrowRight,
        K::Home => egui::Key::Home,
        K::End => egui::Key::End,
        K::Escape => egui::Key::Escape,
        K::Space => egui::Key::Space,
        K::Tab => egui::Key::Tab,
    }
}

fn find_shortcut_conflict(
    bindings: &[ShortcutBinding],
) -> Option<(ShortcutAction, ShortcutAction)> {
    for (index, left) in bindings.iter().enumerate() {
        for right in bindings.iter().skip(index + 1) {
            if left.key == right.key
                && left.ctrl == right.ctrl
                && left.shift == right.shift
                && left.alt == right.alt
            {
                return Some((left.action, right.action));
            }
        }
    }
    None
}

fn store_custom_icon(source: &std::path::Path) -> Result<PathBuf, String> {
    let project_dirs = directories::ProjectDirs::from("com", "DarkDragon", "DDpdf")
        .ok_or_else(|| "Could not determine the application config directory.".to_owned())?;
    let icon_dir = project_dirs.config_dir().join("appearance");
    std::fs::create_dir_all(&icon_dir)
        .map_err(|error| format!("Could not create icon settings directory: {error}"))?;
    let destination = icon_dir.join("custom-icon.png");

    let source = source
        .canonicalize()
        .unwrap_or_else(|_| source.to_path_buf());
    let destination_existing = destination.canonicalize().ok();
    if destination_existing.as_deref() != Some(source.as_path()) {
        std::fs::copy(&source, &destination)
            .map_err(|error| format!("Could not store the custom application icon: {error}"))?;
    }

    Ok(destination)
}

fn load_icon_data_from_path(path: &str) -> Option<egui::IconData> {
    let decoded = image::open(path).ok()?.into_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return None;
    }
    Some(egui::IconData {
        rgba: decoded.into_raw(),
        width,
        height,
    })
}

fn load_embedded_icon(variant: AppIconVariant) -> Option<egui::IconData> {
    let bytes: &[u8] = match variant {
        AppIconVariant::Crimson => include_bytes!("../assets/icons/ddpdf-primary.png"),
        AppIconVariant::Obsidian => include_bytes!("../assets/icons/ddpdf-obsidian.png"),
        AppIconVariant::Ivory => include_bytes!("../assets/icons/ddpdf-ivory.png"),
        AppIconVariant::Frost => include_bytes!("../assets/icons/ddpdf-frost.png"),
        AppIconVariant::Ember => include_bytes!("../assets/icons/ddpdf-ember.png"),
        AppIconVariant::Christmas => include_bytes!("../assets/icons/ddpdf-christmas.png"),
    };
    let decoded = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = decoded.dimensions();
    Some(egui::IconData {
        rgba: decoded.into_raw(),
        width,
        height,
    })
}

fn install_system_filename_font(ctx: &egui::Context) -> bool {
    let mut candidates = Vec::<PathBuf>::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            let fonts = PathBuf::from(windir).join("Fonts");
            candidates.push(fonts.join("segoeui.ttf"));
            candidates.push(fonts.join("arial.ttf"));
            candidates.push(fonts.join("tahoma.ttf"));
        }
        candidates.push(PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"));
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ));
        candidates.push(PathBuf::from("/Library/Fonts/Arial.ttf"));
    }
    #[cfg(target_os = "linux")]
    {
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ));
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        ));
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ));
    }

    let Some(bytes) = candidates
        .into_iter()
        .find_map(|path| std::fs::read(path).ok())
    else {
        return false;
    };

    let mut fonts = egui::FontDefinitions::default();
    let font_name = "ddpdf_system_filename".to_owned();
    fonts
        .font_data
        .insert(font_name.clone(), egui::FontData::from_owned(bytes));
    let fallback_fonts = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut filename_fonts = Vec::with_capacity(fallback_fonts.len() + 1);
    filename_fonts.push(font_name);
    filename_fonts.extend(fallback_fonts);
    fonts.families.insert(
        egui::FontFamily::Name("ddpdf_system_filename".into()),
        filename_fonts,
    );
    ctx.set_fonts(fonts);
    true
}

impl eframe::App for DdPdfApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker(ctx);
        self.handle_input(ctx);
        if self.applied_fullscreen_mode != Some(self.fullscreen_mode) {
            self.applied_fullscreen_mode = Some(self.fullscreen_mode);
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen_mode));
        }

        if !self.presentation_mode {
            self.toolbar(ctx);
            self.search_panel(ctx);
            self.sidebar(ctx);
            self.appearance_panel(ctx);
            self.status_bar(ctx);
        }
        self.document_area(ctx);
        self.prefetch_next_row();
        self.request_document_details_if_needed();
        self.command_palette(ctx);
        self.goto_dialog(ctx);
        self.properties_window(ctx);
        self.settings_window(ctx);

        // A short checkpoint interval protects the current tab/page position
        // against crashes or forced process termination without writing every
        // rendered frame.
        if self.settings.restore_last_session {
            if self.last_session_checkpoint.elapsed() >= Duration::from_secs(2) {
                self.persist_session_snapshot();
            }
            // Keep the checkpoint alive even while the window is otherwise idle.
            ctx.request_repaint_after(Duration::from_secs(2));
        }

        if self.pending_favorite_page.is_some() && self.page_count > 0 {
            if let Some(page) = self.pending_favorite_page.take() {
                self.go_to_page(page);
            }
        }

        if let Some(deadline) = self.zoom_render_debounce_until {
            let now = Instant::now();
            if let Some(remaining) = deadline.checked_duration_since(now) {
                ctx.request_repaint_after(remaining);
            } else {
                self.zoom_render_debounce_until = None;
                ctx.request_repaint();
            }
        }
        if (self.page_count == 0 && self.status.starts_with("Opening"))
            || !self.pending.is_empty()
            || self.search_pending
            || self.pending_attachment_saves > 0
            || self.pending_text_export
        {
            ctx.request_repaint_after(Duration::from_millis(35));
        }
    }
}

impl Drop for DdPdfApp {
    fn drop(&mut self) {
        if self.page_count > 0 {
            self.save_active_page();
        }
        if self.settings.restore_last_session {
            self.persist_session_snapshot();
        } else if self.session_claim.is_some() {
            remove_session_window(&self.session_window_id);
        }
        // Keep the old fields in the JSON schema for backwards compatibility,
        // but stop using the single global list now that each window owns a file.
        self.settings.session_files.clear();
        self.settings.active_session_file = None;
        let _ = self.settings.save();
    }
}

fn format_attachment_size(size_bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let size = size_bytes as f64;
    if size >= MB {
        format!("{:.2} MB", size / MB)
    } else if size >= KB {
        format!("{:.1} KB", size / KB)
    } else {
        format!("{} bytes", size_bytes)
    }
}

fn safe_attachment_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect();
    let sanitized = sanitized.trim().trim_matches('.').trim().to_owned();
    if sanitized.is_empty() {
        return "attachment.bin".to_owned();
    }
    let stem = sanitized
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if reserved {
        format!("_{sanitized}")
    } else {
        sanitized
    }
}

#[cfg(test)]
mod zoom_anchor_tests {
    use super::{
        best_cached_resolution, restored_continuous_scroll_offset, same_render_variant,
        scroll_offset_after_hand_drag, tile_raster_dimensions, visible_tile_specs,
        zoom_anchor_scroll_offset_at_pointer, TextureKey,
    };
    use crate::color::ColorMode;
    use crate::pdf::ColorOptionsKey;
    use eframe::egui::Vec2;

    fn texture_key(target_width: i32, page_index: usize) -> TextureKey {
        TextureKey {
            document_path: std::path::PathBuf::from("document.pdf"),
            page_index,
            target_width,
            color_mode: ColorMode::Original,
            color_options: ColorOptionsKey {
                preserve_color_pixels: true,
                text_rgb: [0, 0, 0],
                background_rgb: [255, 255, 255],
            },
            rotation_quarters: 0,
            mirror_pages: false,
        }
    }

    #[test]
    fn cached_resolution_reuses_nearest_raster_for_zoom_preview() {
        let requested = texture_key(1800, 2);
        let candidates = [
            texture_key(900, 2),
            texture_key(1600, 2),
            texture_key(2400, 2),
        ];
        let best = best_cached_resolution(&requested, candidates.iter()).unwrap();
        assert_eq!(best.target_width, 1600);
    }

    #[test]
    fn cached_resolution_does_not_cross_document_or_render_variants() {
        let requested = texture_key(1800, 2);
        let mut other_document = texture_key(1600, 2);
        other_document.document_path = std::path::PathBuf::from("other.pdf");
        let other_page = texture_key(1600, 3);
        let mut other_color = texture_key(1600, 2);
        other_color.color_mode = ColorMode::SmartDark;
        let mut other_rotation = texture_key(1600, 2);
        other_rotation.rotation_quarters = 1;
        let mut other_mirror = texture_key(1600, 2);
        other_mirror.mirror_pages = true;
        let candidates = [
            other_document,
            other_page,
            other_color,
            other_rotation,
            other_mirror,
        ];
        assert!(best_cached_resolution(&requested, candidates.iter()).is_none());
        for candidate in &candidates {
            assert!(!same_render_variant(&requested, candidate));
        }
    }

    #[test]
    fn continuous_tab_restore_preserves_page_row_and_fraction_after_resize() {
        let before_resize = restored_continuous_scroll_offset(18.0, 12, 980.0, 0.35);
        assert_eq!(before_resize, Vec2::new(18.0, 12.0 * 980.0 + 0.35 * 980.0));

        let after_resize = restored_continuous_scroll_offset(18.0, 12, 1260.0, 0.35);
        assert_eq!(after_resize, Vec2::new(18.0, 12.0 * 1260.0 + 0.35 * 1260.0));
        assert!((after_resize.y / 1260.0 - 12.35).abs() < 0.001);
    }

    #[test]
    fn invalid_row_stride_restores_to_safe_top_position() {
        assert_eq!(
            restored_continuous_scroll_offset(24.0, 5, 0.0, 0.7),
            Vec2::new(24.0, 0.0),
        );
    }

    #[test]
    fn continuous_zoom_keeps_the_point_under_the_pointer_fixed() {
        let old_offset = Vec2::new(100.0, 1000.0);
        let pointer = Vec2::new(300.0, 200.0);
        let new_offset = zoom_anchor_scroll_offset_at_pointer(
            old_offset,
            1000.0,
            1250.0,
            700.0,
            875.0,
            pointer,
            Vec2::ZERO,
            900.0,
            800.0,
            1000.0,
        );

        // The point at the cursor was x=350/y=1200 in document space before zoom.
        // After scaling it must still appear at the exact same viewport coordinates.
        let old_margin = 50.0;
        let new_margin = 0.0;
        let old_document_x = old_offset.x + pointer.x - old_margin;
        let new_document_x = new_margin + old_document_x * 1.25;
        assert!((new_document_x - new_offset.x - pointer.x).abs() < 0.01);
        let new_document_y = 1.0 * 1250.0 + 200.0 * 1.25;
        assert!((new_document_y - new_offset.y - pointer.y).abs() < 0.01);
        assert!((new_offset.x - 137.5).abs() < 0.01);
        assert!((new_offset.y - 1300.0).abs() < 0.01);
    }

    #[test]
    fn spread_zoom_preserves_pointer_position_below_fixed_top_inset() {
        let old_offset = Vec2::new(100.0, 900.0);
        let pointer = Vec2::new(300.0, 250.0);
        let origin = Vec2::new(0.0, 20.0);
        let new_offset = zoom_anchor_scroll_offset_at_pointer(
            old_offset, 1000.0, 1250.0, 700.0, 875.0, pointer, origin, 900.0, 800.0, 1000.0,
        );
        let old_document_y = old_offset.y + pointer.y - origin.y;
        let row = (old_document_y / 1000.0).floor();
        let within = old_document_y - row * 1000.0;
        let new_document_y = origin.y + row * 1250.0 + within * 1.25;
        assert!((new_document_y - new_offset.y - pointer.y).abs() < 0.01);
        assert!((new_offset.y - 1182.5).abs() < 0.01);
    }

    #[test]
    fn zoom_anchor_accounts_for_centering_margin_when_page_fits_viewport() {
        let old_offset = Vec2::ZERO;
        let pointer = Vec2::new(450.0, 200.0);
        let new_offset = zoom_anchor_scroll_offset_at_pointer(
            old_offset,
            1000.0,
            1250.0,
            600.0,
            750.0,
            pointer,
            Vec2::ZERO,
            900.0,
            600.0,
            750.0,
        );
        // Old/new margins are 150/75. The point below the cursor remains anchored.
        let old_document_x = pointer.x - 150.0;
        let new_document_x = 75.0 + old_document_x * 1.25;
        assert!((new_document_x - new_offset.x - pointer.x).abs() < 0.01);
    }

    #[test]
    fn zoom_anchor_preserves_pointer_with_fixed_page_pan_offset() {
        let pointer = Vec2::new(320.0, 180.0);
        let fixed_origin = Vec2::new(35.0, 12.0);
        let old_offset = Vec2::new(40.0, 700.0);
        let new_offset = zoom_anchor_scroll_offset_at_pointer(
            old_offset,
            900.0,
            1125.0,
            650.0,
            812.5,
            pointer,
            fixed_origin,
            900.0,
            650.0,
            812.5,
        );

        let old_margin = fixed_origin.x + (900.0 - 650.0) * 0.5;
        let new_margin = fixed_origin.x + (900.0 - 812.5) * 0.5;
        let old_point_x = old_offset.x + pointer.x - old_margin;
        let new_point_x = new_margin + old_point_x * 1.25;
        assert!((new_point_x - new_offset.x - pointer.x).abs() < 0.01);

        let old_point_y = old_offset.y + pointer.y - fixed_origin.y;
        let row = (old_point_y / 900.0).floor();
        let within = old_point_y - row * 900.0;
        let new_point_y = fixed_origin.y + row * 1125.0 + within * 1.25;
        assert!((new_point_y - new_offset.y - pointer.y).abs() < 0.01);
    }

    #[test]
    fn hand_drag_moves_the_document_with_the_pointer() {
        let current = Vec2::new(240.0, 900.0);
        let pointer_delta = Vec2::new(30.0, -45.0);
        assert_eq!(
            scroll_offset_after_hand_drag(current, pointer_delta),
            Vec2::new(210.0, 945.0),
        );
        assert_eq!(
            scroll_offset_after_hand_drag(Vec2::ZERO, Vec2::new(-50.0, 25.0)),
            Vec2::new(50.0, 0.0),
        );
    }

    #[test]
    fn invalid_zoom_geometry_leaves_scroll_offset_unchanged() {
        let old_offset = Vec2::new(30.0, 400.0);
        assert_eq!(
            zoom_anchor_scroll_offset_at_pointer(
                old_offset,
                0.0,
                900.0,
                700.0,
                900.0,
                Vec2::new(10.0, 20.0),
                Vec2::ZERO,
                800.0,
                700.0,
                900.0,
            ),
            old_offset,
        );
    }
    #[test]
    fn tile_raster_dimensions_keep_page_aspect_and_bound_extreme_dimensions() {
        let (width, height) = tile_raster_dimensions(8000, 1.0 / 1.414);
        assert_eq!(width, 8000);
        assert!(height <= 16_000);
        assert!((width as f32 / height as f32 - 1.0 / 1.414).abs() < 0.002);

        let (width, height) = tile_raster_dimensions(9000, 0.1);
        assert!(width <= 16_000 && height <= 16_000);
        assert!((width as f32 / height as f32 - 0.1).abs() < 0.002);
    }

    #[test]
    fn visible_tiles_include_only_cells_intersecting_the_viewport() {
        let page = eframe::egui::Rect::from_min_max(
            eframe::egui::pos2(0.0, 0.0),
            eframe::egui::pos2(1024.0, 1024.0),
        );
        let viewport = eframe::egui::Rect::from_min_max(
            eframe::egui::pos2(510.0, 0.0),
            eframe::egui::pos2(1024.0, 510.0),
        );
        let tiles = visible_tile_specs(page, viewport, 1024, 1024, 512);
        assert_eq!(tiles.len(), 2);
        assert!(tiles.iter().all(|tile| tile.x == 0 || tile.x == 512));
        assert!(tiles.iter().all(|tile| tile.y == 0));
        assert!(tiles.iter().all(|tile| tile.width > 0 && tile.height > 0));
    }

    #[test]
    fn visible_tiles_prioritize_the_center_of_the_viewport() {
        let page = eframe::egui::Rect::from_min_max(
            eframe::egui::pos2(0.0, 0.0),
            eframe::egui::pos2(2048.0, 2048.0),
        );
        let viewport = eframe::egui::Rect::from_min_max(
            eframe::egui::pos2(700.0, 700.0),
            eframe::egui::pos2(1300.0, 1300.0),
        );
        let tiles = visible_tile_specs(page, viewport, 2048, 2048, 512);
        assert!(!tiles.is_empty());
        assert_eq!((tiles[0].x, tiles[0].y), (512, 512));
    }

    #[test]
    fn completely_offscreen_page_does_not_schedule_tiles() {
        let page = eframe::egui::Rect::from_min_max(
            eframe::egui::pos2(0.0, 1500.0),
            eframe::egui::pos2(800.0, 2600.0),
        );
        let viewport = eframe::egui::Rect::from_min_max(
            eframe::egui::pos2(0.0, 0.0),
            eframe::egui::pos2(800.0, 800.0),
        );
        assert!(visible_tile_specs(page, viewport, 1600, 2200, 512).is_empty());
    }
}
