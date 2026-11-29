//! Menu bar and main toolbar.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn toolbar(&mut self, ctx: &egui::Context) {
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
}
