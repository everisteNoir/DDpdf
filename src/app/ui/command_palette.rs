//! The command palette (Ctrl+K).

use crate::app::*;

#[derive(Debug, Clone, Copy)]
pub(in crate::app) enum PaletteAction {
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
    TrustDocument,
    StopTrusting,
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
    SplitColumns,
}

impl DdPdfApp {
    pub(in crate::app) fn command_palette(&mut self, ctx: &egui::Context) {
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
            ("Trust this document", PaletteAction::TrustDocument),
            ("Stop trusting this document", PaletteAction::StopTrusting),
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
            (
                "Split two-column pages (left and right pages)",
                PaletteAction::SplitColumns,
            ),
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
                    PaletteAction::TrustDocument => self.open_trust_dialog(None),
                    PaletteAction::StopTrusting => self.revoke_trust(),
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
                        self.normalize_current_slot();
                        self.pending_scroll_to_slot = Some(self.current_slot());
                    }
                    PaletteAction::ToggleMirror => {
                        self.settings.mirror_pages = !self.settings.mirror_pages;
                        self.invalidate_render_cache();
                    }
                    PaletteAction::TogglePreserveColors => {
                        self.settings.preserve_color_pixels = !self.settings.preserve_color_pixels;
                        self.invalidate_render_cache();
                    }
                    PaletteAction::SplitColumns => self.toggle_split_columns(),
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
}
