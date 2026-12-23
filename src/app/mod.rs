//! The DDpdf application window.
//!
//! `DdPdfApp` and its shared state live here. Its methods are split by concern
//! across the child modules; `ui` holds the code that draws each part of the window.

mod actions;
mod assets;
mod bookmarks;
mod input;
mod layout;
mod margin_store;
mod margins;
mod memory;
mod navigation;
mod notes;
mod notes_store;
mod render_cache;
mod search;
mod session;
mod shortcuts;
mod smart_margin;
mod structure;
mod structure_store;
mod tabs;
#[cfg(test)]
mod tests;
mod trust;
mod trust_store;
mod ui;
mod ui_bench;
mod views;
mod worker_events;

pub use self::ui_bench::mark_process_start;

use self::assets::{
    install_system_filename_font, load_embedded_icon, load_icon_data_from_path, store_custom_icon,
};
use self::layout::{
    restored_continuous_scroll_offset, scroll_offset_after_hand_drag,
    zoom_anchor_scroll_offset_at_pointer, RowMetrics,
};
use self::render_cache::{render_oversample, tile_raster_dimensions, visible_tile_specs, OnScreen};
use self::shortcuts::{find_shortcut_conflict, shortcut_hint, shortcut_pressed};
use self::ui::icons::{icon_button, paint_icon, Icon};
use self::ui::theme::{
    apply_theme, compact_font, divider, paint_classic_control, text_font, Palette,
};
use self::views::{Analysed, PageView, PageViews};
use crate::color::{ColorMode, ColorOptions};
use crate::pdf::{
    safe_attachment_filename, AttachmentInfo, ColorOptionsKey, CropKey, OutlineEntry, PdfEvent,
    PdfLinkArea, PdfLinkTarget, PdfRenderRequest, PdfTileSpec, PdfWorker, SearchHit, SearchScope,
    SignatureInfo,
};
use crate::settings::{
    any_session_window_in_use, claim_session_window, load_session_window, load_session_windows,
    new_session_window_id, remove_session_window, save_session_window, take_open_requests,
    AnalysisWorkload, AppIconVariant, AppSettings, DocumentPageState, FavoritePage, PageLayout,
    SessionClaim, SessionTabState, SessionWindowState, ShortcutAction, ShortcutBinding,
    ShortcutKey, SidebarMode, SmartMarginMode, UiStyle, UiTheme, SESSION_WINDOW_ARGUMENT,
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
const ROW_GAP: f32 = 6.0;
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
    /// Smart Margin crop: the raster shows only this part of the page.
    crop: Option<CropKey>,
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
    crop: Option<CropKey>,
}

/// A document password, kept in memory only; it never prints in a debug dump.
#[derive(Clone)]
struct Secret(String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// The password box is open for the active tab; `wrong` after a failed try.
struct PasswordPrompt {
    wrong: bool,
}

#[derive(Debug, Clone)]
struct OpenTab {
    path: PathBuf,
    /// The password this document was opened with, kept in memory for
    /// Reload; never saved.
    password: Option<Secret>,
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
    /// The view (column or band) the selection was made in.
    slot: usize,
    bounds: [f32; 4],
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
    last_inbox_check: Instant,
    tabs: Vec<OpenTab>,
    active_tab: Option<usize>,
    document_path: Option<PathBuf>,
    document_name: String,
    page_count: usize,
    // True only after the PDF engine has opened this tab's document in the worker.
    // Cached textures may still be shown while a tab is being reactivated.
    document_ready: bool,
    page_sizes: Vec<[f32; 2]>,
    page_sizes_known: Vec<bool>,
    /// The label of each page of the open document, as the PDF names them.
    page_labels: Vec<String>,
    /// The PDF names its pages itself (a page-label tree), so the numbers
    /// printed on the pages are not looked for.
    pdf_names_pages: bool,
    /// The number printed on each page, found in the text where the PDF
    /// names none; `None` where it cannot be told.
    printed_labels: Vec<Option<String>>,
    page_index: usize,
    /// Which of the views of the current page is shown (0 = the first).
    view_part: usize,
    /// The pages as the layouts see them (see `views`).
    views: PageViews,
    views_key: Option<(bool, usize, u64, u64)>,
    /// The text of the page box in the dock.
    page_field: String,
    page_pan_offset: Vec2,
    generation: u64,
    texture_cache: HashMap<TextureKey, TextureHandle>,
    texture_order: VecDeque<TextureKey>,
    tile_texture_cache: HashMap<TileTextureKey, TextureHandle>,
    tile_texture_order: VecDeque<TileTextureKey>,
    thumbnail_cache: HashMap<TextureKey, TextureHandle>,
    thumbnail_order: VecDeque<TextureKey>,
    tile_pending: HashSet<TileTextureKey>,
    pending: HashSet<TextureKey>,
    background_pending: HashSet<TextureKey>,
    outline: Vec<OutlineEntry>,
    metadata: Vec<(String, String)>,
    attachments: Vec<AttachmentInfo>,
    signatures: Vec<SignatureInfo>,
    page_links: HashMap<PathBuf, HashMap<usize, Vec<PdfLinkArea>>>,
    details_requested_mask: u8,
    details_loaded_mask: u8,
    /// Scroll the continuous view to the row of this view (the current one).
    pending_scroll_to_slot: Option<usize>,
    /// With it, how far down that view to scroll (a share of its height).
    pending_scroll_within: Option<f32>,
    peek: ui::peek::Peek,
    print: Option<ui::print_dialog::PrintDialog>,
    pending_tab_scroll_offset: Option<Vec2>,
    pending_tab_scroll_fraction: Option<f32>,
    last_target_width: i32,
    /// Row height over page width for this frame (see `update_page_height_ratio`).
    page_height_ratio: f32,
    page_height_signature: Option<layout::PageHeightSignature>,
    show_search: bool,
    search_query: String,
    last_search_query: String,
    search_match_case: bool,
    search_whole_word: bool,
    search_scope: SearchScope,
    search_hits: Vec<SearchHit>,
    active_search_hit: Option<usize>,
    search_id: u64,
    search_pending: bool,
    show_goto_dialog: bool,
    password_prompt: Option<PasswordPrompt>,
    password_input: String,
    /// Passwords entered in this run, by file (path, size, modified time), so a
    /// document closed and opened again does not ask twice. Memory only.
    session_passwords: HashMap<(PathBuf, u64, std::time::SystemTime), Secret>,
    show_export_dialog: bool,
    /// The toolbar is out of the way: the last scroll went down (see `auto_hide_bars`).
    bars_hidden: bool,
    /// An embedded PDF written to a temporary file, to open once it is there.
    pending_open_attachment: Option<PathBuf>,
    /// The view a word or line selection was asked for, until the worker answers.
    pending_unit_slot: Option<usize>,
    renaming_favorite: Option<(usize, String)>,
    export_from_input: String,
    export_to_input: String,
    /// The active document as the trust store knows it, and what it says.
    document_identity: Option<trust_store::Identity>,
    document_trust: trust_store::TrustState,
    /// The "Trust this document?" dialog, while it is open.
    trust_prompt: Option<trust::TrustDialog>,
    goto_page_input: String,
    pending_copy: bool,
    pending_attachment_saves: usize,
    pending_text_export: bool,
    text_selection: Option<TextSelection>,
    text_selection_dragging: bool,
    hand_tool: bool,
    /// The magnifier tool is chosen: holding the mouse button shows a lens.
    magnifier_tool: bool,
    /// The last render the lens showed (texture, the part of the page it
    /// covers, the page), kept for the moment a new one is awaited.
    magnifier_last: Option<(egui::TextureHandle, [f32; 4], usize)>,
    pan_dragging: bool,
    pan_last_pointer: Option<egui::Pos2>,
    space_pan_used: bool,
    /// The lens was started by a press and the button is still down: it stays,
    /// on whichever page the pointer is over (egui forgets a press that moved).
    magnifier_holding: bool,
    // Keep the same document location anchored when continuous-page geometry changes on zoom.
    last_continuous_scroll_offset: Vec2,
    last_continuous_rows: RowMetrics,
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
    // ask the PDF engine for the final resolution after a short quiet period.
    zoom_render_debounce_until: Option<Instant>,
    dragon_logo: TextureHandle,
    show_settings_window: bool,
    settings_section: SettingsSection,
    system_filename_font_available: bool,
    // Hand-tool movement is translated into ScrollArea offsets on the next frame.
    // This pans the virtualized document, not just the currently-painted page texture.
    pending_hand_pan_delta: Vec2,
    // Present only when DDPDF_UI_BENCH is set; see `ui_bench`.
    ui_bench: Option<ui_bench::UiBench>,
    // Present only when DDPDF_UI_SHOT is set.
    ui_shot: Option<ui_bench::UiShot>,
    // Smart Margin: analysis results, crops and the margin preview.
    margins: margins::MarginState,
    structure: structure::StructureState,
    notes: notes::NotesState,
    applied_margin_epoch: u64,
    // Smart prefetch follows the direction of reading.
    prefetch_row: usize,
    prefetch_direction: i8,
    pending_favorite_page: Option<usize>,
    show_command_palette: bool,
    command_query: String,
    show_properties: bool,
    presentation_mode: bool,
    /// F: every link on screen shows a two-letter hint; typing it follows the link.
    link_hints: bool,
    hint_typed: String,
    hint_counter: usize,
    /// B or W in a presentation: a black or white screen over the page.
    presentation_blank: Option<Color32>,
    /// L in a presentation: a red dot follows the pointer.
    presentation_laser: bool,
    fullscreen_mode: bool,
    // Last fullscreen state sent to the window. Viewport commands request a
    // repaint, so sending one every frame would keep the UI redrawing forever.
    applied_fullscreen_mode: Option<bool>,
    search_bar_was_open: bool,
    appearance_open: bool,
    // Bitmaps drawn (or prefetched) in the last finished frame and in the one
    // being drawn. Cache trimming never drops these: dropping a page that is on
    // screen only makes it render again, over and over.
    on_screen: OnScreen,
    drawing: OnScreen,
    /// Page the thumbnail list last scrolled to, and the rows it showed.
    thumbnail_followed: Option<usize>,
    thumbnail_rows: std::ops::Range<usize>,
    // System memory readings for releasing cached bitmaps under pressure.
    system_memory: memory::SystemMemory,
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
        apply_theme(
            &cc.egui_ctx,
            settings.interface_style,
            settings.interface_theme,
        );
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
        let logo_image =
            image::load_from_memory(include_bytes!("../../assets/dragon-head-256.png"))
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
            last_inbox_check: Instant::now(),
            tabs: Vec::new(),
            active_tab: None,
            document_path: None,
            document_name: "No document open".to_owned(),
            page_count: 0,
            document_ready: false,
            page_sizes: Vec::new(),
            page_sizes_known: Vec::new(),
            page_labels: Vec::new(),
            pdf_names_pages: false,
            printed_labels: Vec::new(),
            page_index: 0,
            view_part: 0,
            views: PageViews::default(),
            views_key: None,
            page_field: String::new(),
            page_pan_offset: Vec2::ZERO,
            generation: 0,
            texture_cache: HashMap::new(),
            texture_order: VecDeque::new(),
            tile_texture_cache: HashMap::new(),
            tile_texture_order: VecDeque::new(),
            thumbnail_cache: HashMap::new(),
            thumbnail_order: VecDeque::new(),
            tile_pending: HashSet::new(),
            pending: HashSet::new(),
            background_pending: HashSet::new(),
            outline: Vec::new(),
            metadata: Vec::new(),
            attachments: Vec::new(),
            signatures: Vec::new(),
            page_links: HashMap::new(),
            details_requested_mask: 0,
            details_loaded_mask: 0,
            pending_scroll_to_slot: None,
            pending_scroll_within: None,
            peek: Default::default(),
            print: None,
            pending_tab_scroll_offset: None,
            pending_tab_scroll_fraction: None,
            last_target_width: 1200,
            page_height_ratio: 1.42,
            page_height_signature: None,
            show_search: false,
            search_query: String::new(),
            last_search_query: String::new(),
            search_match_case: false,
            search_whole_word: false,
            search_scope: SearchScope::default(),
            search_hits: Vec::new(),
            active_search_hit: None,
            search_id: 0,
            search_pending: false,
            show_goto_dialog: false,
            password_prompt: None,
            password_input: String::new(),
            session_passwords: HashMap::new(),
            show_export_dialog: false,
            bars_hidden: false,
            pending_open_attachment: None,
            pending_unit_slot: None,
            renaming_favorite: None,
            export_from_input: String::new(),
            export_to_input: String::new(),
            document_identity: None,
            document_trust: trust_store::TrustState::Untrusted,
            trust_prompt: None,
            goto_page_input: String::new(),
            pending_copy: false,
            pending_attachment_saves: 0,
            pending_text_export: false,
            text_selection: None,
            text_selection_dragging: false,
            hand_tool: false,
            magnifier_tool: false,
            magnifier_last: None,
            pan_dragging: false,
            pan_last_pointer: None,
            space_pan_used: false,
            magnifier_holding: false,
            last_continuous_scroll_offset: Vec2::ZERO,
            last_continuous_rows: RowMetrics::default(),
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
            ui_bench: ui_bench::UiBench::from_environment(),
            ui_shot: ui_bench::UiShot::from_environment(),
            margins: margins::MarginState::default(),
            structure: structure::StructureState::default(),
            notes: notes::NotesState::default(),
            applied_margin_epoch: 0,
            prefetch_row: 0,
            prefetch_direction: 1,
            pending_favorite_page: None,
            show_command_palette: false,
            command_query: String::new(),
            show_properties: false,
            presentation_mode: false,
            link_hints: false,
            hint_typed: String::new(),
            hint_counter: 0,
            presentation_blank: None,
            presentation_laser: false,
            fullscreen_mode: false,
            applied_fullscreen_mode: None,
            search_bar_was_open: false,
            appearance_open: false,
            on_screen: OnScreen::default(),
            drawing: OnScreen::default(),
            thumbnail_followed: None,
            thumbnail_rows: 0..0,
            system_memory: memory::SystemMemory::new(),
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
        // previously saved window ("New window" does this).
        let mut merged_windows = Vec::<String>::new();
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
            let saved_windows = load_session_windows();
            if !saved_windows.is_empty() {
                // One window: the newest saved window is this one, and the
                // tabs of the others (left by earlier runs) are added to it
                // rather than each being started as a window of its own.
                let primary_id = saved_windows[0].id.clone();
                if let Some(claim) = claim_session_window(&primary_id) {
                    app.adopt_session_claim(claim);
                    merged_windows = saved_windows
                        .iter()
                        .skip(1)
                        .map(|snapshot| snapshot.id.clone())
                        .collect();
                    app.restore_window_sessions(saved_windows);
                }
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

        app.refresh_logo(&cc.egui_ctx);
        app.persist_session_snapshot();
        // Their tabs are in this window's snapshot now.
        if app.last_saved_session.is_some() {
            for session_id in merged_windows {
                remove_session_window(&session_id);
            }
        }
        app
    }
}

impl eframe::App for DdPdfApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let frame_started = Instant::now();
        if self.ui_shot.is_some() {
            let drawn = self.page_count > 0
                && self.pending.is_empty()
                && self.tile_pending.is_empty()
                && !self.content_analysis_in_progress()
                && !self.structure_in_progress();
            if let Some(shot) = self.ui_shot.as_mut() {
                shot.frame(ctx, drawn);
            }
        }
        if let Some(bench) = self.ui_bench.as_mut() {
            if let Some(zoom) = bench.zoom.take() {
                self.settings.zoom = zoom;
            }
            self.pending_hand_pan_delta += bench.begin_frame();
        }
        self.on_screen = std::mem::take(&mut self.drawing);
        self.poll_worker(ctx);
        self.refresh_views();
        self.handle_input(ctx);
        self.link_hint_keys(ctx);
        if self.applied_fullscreen_mode != Some(self.fullscreen_mode) {
            self.applied_fullscreen_mode = Some(self.fullscreen_mode);
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen_mode));
        }

        if !self.presentation_mode {
            self.window_resize_edges(ctx);
            self.title_bar(ctx);
            self.toolbar(ctx);
            // Settings take the sidebar's place while open.
            if self.show_settings_window {
                self.settings_panel(ctx);
            } else {
                self.sidebar(ctx);
            }
            self.status_bar(ctx);
        }
        self.keep_reading_position_after_crop_change();
        self.document_area(ctx);
        self.drive_content_analysis();
        self.drive_structure_analysis(ctx);
        self.drive_note_checks();
        self.prefetch_next_row();
        self.request_document_details_if_needed();
        self.command_palette(ctx);
        self.goto_dialog(ctx);
        self.password_dialog(ctx);
        self.presentation_overlay(ctx);
        self.export_dialog(ctx);
        self.print_dialog(ctx);
        self.relations_map(ctx);
        self.pinned_statements(ctx);
        self.peek_window(ctx);
        self.properties_window(ctx);
        self.trust_dialog(ctx);
        self.open_requested_documents(ctx);
        ctx.request_repaint_after(Duration::from_millis(500));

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
            || self.content_analysis_in_progress()
            || self.structure_in_progress()
            || self.notes_in_progress()
        {
            ctx.request_repaint_after(Duration::from_millis(35));
        }
        if let Some(bench) = self.ui_bench.as_mut() {
            bench.end_frame(ctx, frame_started.elapsed());
        }
    }
}

impl Drop for DdPdfApp {
    fn drop(&mut self) {
        if let Some(print) = self.print.as_mut() {
            print.stop();
        }
        self.margins.flush_all();
        self.structure.flush_all();
        self.notes.flush(Duration::ZERO);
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
