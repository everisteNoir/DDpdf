//! The toolbar row under the title bar: menus, the Find · Commands pill and
//! the Open / Settings buttons.

use crate::app::*;

pub(in crate::app) const TOOLBAR_HEIGHT: f32 = 48.0;
/// Below this window width, Open and Settings show icons only.
const COMPACT_WIDTH: f32 = 1100.0;
/// Below this width the menus fold into one "Menu" button and Find is an icon.
const NARROW_WIDTH: f32 = 720.0;
/// From this window width the toolbar carries the page controls.
const DOCK_IN_TOOLBAR_WIDTH: f32 = 940.0;

impl DdPdfApp {
    pub(in crate::app) fn toolbar(&mut self, ctx: &egui::Context) {
        if self.presentation_mode {
            return;
        }
        // On a narrow window, with the option on, the bar slides away while reading down.
        if self.settings.auto_hide_bars
            && self.bars_hidden
            && !self.show_search
            && ctx.screen_rect().width() < NARROW_WIDTH
        {
            return;
        }
        let p = self.palette();
        let mut mode_button: Option<egui::Response> = None;
        egui::TopBottomPanel::top("main_toolbar")
            .exact_height(TOOLBAR_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(p.canvas))
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                // Modern: the controls sit on one rounded card, as on the web page.
                let bar = if p.classic {
                    bar
                } else {
                    let card = bar.shrink2(Vec2::new(8.0, 4.0));
                    ui.painter().rect(
                        card,
                        p.control_rounding + 4.0,
                        p.card,
                        egui::Stroke::new(1.0_f32, p.stroke),
                    );
                    card
                };
                if bar.width() < NARROW_WIDTH {
                    self.narrow_toolbar(ui, bar, ctx, &p, &mut mode_button);
                    return;
                }
                let screen_width = ctx.screen_rect().width();
                let compact = screen_width < COMPACT_WIDTH;
                let hosts_dock = self.toolbar_hosts_dock(screen_width);
                if p.classic {
                    ui.painter().hline(
                        bar.x_range(),
                        bar.bottom() - 0.5,
                        egui::Stroke::new(1.0_f32, p.stroke),
                    );
                }
                // The right group: page controls (when the bar hosts the dock),
                // then the colour-mode and Settings buttons.
                let right_width = 96.0
                    + if hosts_dock {
                        400.0 + if compact { 0.0 } else { 120.0 }
                    } else {
                        0.0
                    };
                let right = Rect::from_min_max(
                    egui::pos2(bar.right() - right_width, bar.top()),
                    egui::pos2(bar.right() - 10.0, bar.bottom()),
                );
                let left = Rect::from_min_max(
                    egui::pos2(bar.left() + 10.0, bar.top()),
                    egui::pos2(right.left() - 8.0, bar.bottom()),
                );
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left), |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        self.open_button(ui, &p);
                        // Enough room: File, View, Go To and Favorites sit on the bar.
                        let inline_menus = ui.available_width() >= 62.0 + 250.0 + 220.0;
                        let menus_width = if inline_menus { 250.0 } else { 60.0 };
                        ui.allocate_ui(Vec2::new(menus_width, 32.0), |ui| {
                            egui::menu::bar(ui, |ui| {
                                if inline_menus {
                                    self.main_menus(ui, ctx);
                                } else {
                                    ui.menu_button("Menu", |ui| self.main_menus(ui, ctx));
                                }
                            });
                        });
                        let room = (ui.available_width() - 4.0).max(0.0);
                        let wanted = if self.show_search { 420.0 } else { 300.0 };
                        let width = room.min(wanted);
                        if width >= 150.0 {
                            let (pill, _) = ui
                                .allocate_exact_size(Vec2::new(width, 34.0), egui::Sense::hover());
                            self.search_pill(ui, pill, &p, compact);
                        }
                    });
                });
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right), |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if icon_button(
                            ui,
                            &p,
                            Icon::Settings,
                            Vec2::new(34.0, 32.0),
                            self.show_settings_window,
                            "Settings",
                        )
                        .clicked()
                        {
                            self.show_settings_window = !self.show_settings_window;
                        }
                        mode_button = Some(self.colour_mode_button(ui, &p));
                        if hosts_dock {
                            divider(ui, &p, 22.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if !compact {
                                    self.dock_tools(ui, &p);
                                    divider(ui, &p, 22.0);
                                }
                                self.dock_pages(ui, &p, compact);
                                divider(ui, &p, 22.0);
                                self.dock_zoom(ui, &p, false);
                            });
                        }
                    });
                });
            });
        if let Some(button) = mode_button {
            self.appearance_panel(ctx, &p, button);
        } else {
            self.appearance_open = false;
        }
    }

    /// Whether the toolbar carries the page controls (tools, pages, zoom) that
    /// otherwise float at the bottom: on a wide window with a document open.
    pub(in crate::app) fn toolbar_hosts_dock(&self, width: f32) -> bool {
        self.page_count > 0
            && !self.presentation_mode
            && !self.dock_in_sidebar()
            && width >= DOCK_IN_TOOLBAR_WIDTH
    }

    /// The primary button, as on the web page: opens a document.
    fn open_button(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(62.0, 32.0), egui::Sense::click());
        let fill = if response.is_pointer_button_down_on() || response.hovered() {
            p.accent.gamma_multiply(0.85)
        } else {
            p.accent
        };
        ui.painter()
            .rect_filled(rect, if p.classic { 0.0 } else { p.control_rounding }, fill);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Open",
            text_font(p, 13.0),
            Color32::WHITE,
        );
        let hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::Open);
        if response
            .on_hover_text(format!("Open a PDF · {hint}"))
            .clicked()
        {
            self.open_dialog();
        }
    }

    /// The colour-mode button: a sun while the page is shown light, an eclipse
    /// (a ring with a dark disc in it) while it is shown dark. Opens the
    /// appearance panel.
    fn colour_mode_button(&mut self, ui: &mut egui::Ui, p: &Palette) -> egui::Response {
        let dark = match self.settings.color_mode {
            ColorMode::SmartDark | ColorMode::FullInvert => true,
            ColorMode::Original | ColorMode::WarmPaper => false,
            ColorMode::Custom => {
                let [r, g, b] = self.settings.custom_background_rgb;
                0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b) < 128.0
            }
        };
        let response = icon_button(
            ui,
            p,
            if dark { Icon::Eclipse } else { Icon::Sun },
            Vec2::new(34.0, 32.0),
            self.appearance_open,
            &format!(
                "Page colours: {} (display only, the PDF is not changed)",
                self.settings.color_mode.label()
            ),
        );
        if response.clicked() {
            self.appearance_open = !self.appearance_open;
        }
        response
    }

    /// The toolbar of a narrow window: one Menu button, a Find icon and Settings.
    /// Find, once open, takes the whole row.
    fn narrow_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        bar: Rect,
        ctx: &egui::Context,
        p: &Palette,
        mode_button: &mut Option<egui::Response>,
    ) {
        let opened_now = self.show_search && !self.search_bar_was_open;
        self.search_bar_was_open = self.show_search;
        if self.show_search {
            let field = Rect::from_center_size(bar.center(), Vec2::new(bar.width() - 16.0, 34.0));
            self.search_field(ui, field, p, opened_now);
            return;
        }
        let left = Rect::from_min_max(
            egui::pos2(bar.left() + 8.0, bar.top()),
            egui::pos2(bar.center().x, bar.bottom()),
        );
        let right = Rect::from_min_max(
            egui::pos2(bar.center().x, bar.top()),
            egui::pos2(bar.right() - 10.0, bar.bottom()),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                self.open_button(ui, p);
                egui::menu::bar(ui, |ui| {
                    ui.menu_button("Menu", |ui| self.main_menus(ui, ctx));
                });
            });
        });
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let size = Vec2::new(34.0, 32.0);
                if icon_button(
                    ui,
                    p,
                    Icon::Settings,
                    size,
                    self.show_settings_window,
                    "Settings",
                )
                .clicked()
                {
                    self.show_settings_window = !self.show_settings_window;
                }
                *mode_button = Some(self.colour_mode_button(ui, p));
                if icon_button(ui, p, Icon::Search, size, false, "Find (Ctrl+F)").clicked() {
                    self.show_search = true;
                }
                if icon_button(ui, p, Icon::More, size, false, "Commands (Ctrl+K)").clicked() {
                    self.show_command_palette = true;
                }
            });
        });
    }

    fn main_menus(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let shortcuts = self.settings.shortcuts.clone();
        let hint = |action| shortcut_hint(&shortcuts, action);
        ui.menu_button("File", |ui| {
            if ui
                .button(format!("Open…     {}", hint(ShortcutAction::Open)))
                .clicked()
            {
                ui.close_menu();
                self.open_dialog();
            }
            if ui
                .button(format!("Close tab     {}", hint(ShortcutAction::CloseTab)))
                .clicked()
            {
                ui.close_menu();
                if let Some(index) = self.active_tab {
                    self.close_tab(index);
                }
            }
            if ui
                .button(format!(
                    "New window     {}",
                    hint(ShortcutAction::NewWindow)
                ))
                .clicked()
            {
                ui.close_menu();
                self.open_new_window();
            }
            if ui
                .button(format!(
                    "Reload document     {}",
                    hint(ShortcutAction::Reload)
                ))
                .clicked()
            {
                ui.close_menu();
                self.reload_active();
            }
            if ui
                .button(format!("Save As…     {}", hint(ShortcutAction::SaveAs)))
                .clicked()
            {
                ui.close_menu();
                self.save_as();
            }
            if ui
                .button(format!("Print…     {}", hint(ShortcutAction::Print)))
                .clicked()
            {
                ui.close_menu();
                self.print_current();
            }
            if ui
                .button(format!(
                    "Copy selected text / page text     {}",
                    hint(ShortcutAction::CopyText)
                ))
                .clicked()
            {
                ui.close_menu();
                self.copy_page_text();
            }
            if ui.button("Extract text from document…").clicked() {
                ui.close_menu();
                self.export_document_text();
            }
            if ui
                .button(format!(
                    "Document properties     {}",
                    hint(ShortcutAction::Properties)
                ))
                .clicked()
            {
                ui.close_menu();
                self.show_properties = true;
            }
            ui.separator();
            if self.document_trust == trust_store::TrustState::Trusted {
                if ui.button("Stop trusting this document").clicked() {
                    ui.close_menu();
                    self.revoke_trust();
                }
            } else if ui
                .add_enabled(
                    self.document_path.is_some(),
                    egui::Button::new("Trust this document…"),
                )
                .clicked()
            {
                ui.close_menu();
                self.open_trust_dialog(None);
            }
            if ui.button("Settings…").clicked() {
                ui.close_menu();
                self.show_settings_window = true;
            }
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
            if ui
                .button(format!("Quit     {}", hint(ShortcutAction::Quit)))
                .clicked()
            {
                ui.close_menu();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        ui.menu_button("View", |ui| {
            for layout in PageLayout::ALL {
                let action = match layout {
                    PageLayout::Single => ShortcutAction::SingleView,
                    PageLayout::Facing => ShortcutAction::FacingView,
                    PageLayout::Book => ShortcutAction::BookView,
                };
                let label = format!("{}     {}", layout.label(), hint(action));
                if ui
                    .selectable_label(self.settings.layout == layout, label)
                    .clicked()
                {
                    ui.close_menu();
                    self.set_layout(layout);
                }
            }
            ui.separator();
            ui.checkbox(
                &mut self.settings.continuous,
                format!(
                    "Continuous scrolling     {}",
                    hint(ShortcutAction::ToggleContinuous)
                ),
            );
            if ui
                .checkbox(
                    &mut self.settings.facing_step_one,
                    "Facing / Book: step one page",
                )
                .changed()
            {
                self.normalize_current_slot();
                self.pending_scroll_to_slot = Some(self.current_slot());
            }
            ui.checkbox(&mut self.settings.manga_mode, "Manga mode (right-to-left)");
            if ui
                .checkbox(
                    &mut self.settings.auto_rotate_wide_pages,
                    "Auto-rotate wide pages",
                )
                .changed()
            {
                self.invalidate_render_cache();
            }
            if ui
                .checkbox(
                    &mut self.settings.split_columns,
                    format!(
                        "Split two-column pages     {}",
                        hint(ShortcutAction::SplitColumns)
                    ),
                )
                .changed()
            {
                ui.close_menu();
            }
            ui.menu_button("Margins", |ui| {
                for mode in SmartMarginMode::ALL {
                    if ui
                        .selectable_label(self.settings.smart_margin == mode, mode.label())
                        .clicked()
                    {
                        self.settings.smart_margin = mode;
                    }
                }
                ui.separator();
                ui.checkbox(&mut self.margins.preview, "Preview the crop");
                if ui.button("Reset to original page bounds").clicked() {
                    ui.close_menu();
                    self.reset_page_bounds();
                }
            });
            ui.checkbox(
                &mut self.settings.show_sidebar,
                format!("Show sidebar     {}", hint(ShortcutAction::ToggleSidebar)),
            );
            ui.checkbox(
                &mut self.hand_tool,
                format!("Hand tool     {}", hint(ShortcutAction::ToggleHandTool)),
            );
            ui.checkbox(&mut self.settings.mirror_pages, "Mirror pages");
            ui.separator();
            if ui.button("Rotate left").clicked() {
                ui.close_menu();
                self.settings.rotation_quarters = (self.settings.rotation_quarters + 3) % 4;
                self.invalidate_render_cache();
            }
            if ui.button("Rotate right").clicked() {
                ui.close_menu();
                self.settings.rotation_quarters = (self.settings.rotation_quarters + 1) % 4;
                self.invalidate_render_cache();
            }
            if ui
                .button(format!(
                    "Presentation     {}",
                    hint(ShortcutAction::Presentation)
                ))
                .clicked()
            {
                ui.close_menu();
                self.toggle_presentation(ctx);
            }
            if ui
                .button(format!(
                    "Fullscreen     {}",
                    hint(ShortcutAction::Fullscreen)
                ))
                .clicked()
            {
                ui.close_menu();
                self.toggle_fullscreen();
            }
        });
        ui.menu_button("Go To", |ui| {
            if ui
                .button(format!(
                    "First page     {}",
                    hint(ShortcutAction::FirstPage)
                ))
                .clicked()
            {
                ui.close_menu();
                self.go_to_page(0);
            }
            if ui
                .button(format!(
                    "Previous page     {}",
                    hint(ShortcutAction::PreviousPage)
                ))
                .clicked()
            {
                ui.close_menu();
                self.previous_page();
            }
            if ui
                .button(format!("Next page     {}", hint(ShortcutAction::NextPage)))
                .clicked()
            {
                ui.close_menu();
                self.next_page();
            }
            if ui
                .button(format!("Last page     {}", hint(ShortcutAction::LastPage)))
                .clicked()
            {
                ui.close_menu();
                if self.page_count > 0 {
                    self.go_to_page(self.page_count - 1);
                }
            }
            if ui
                .button(format!(
                    "Go to page…     {}",
                    hint(ShortcutAction::GoToPage)
                ))
                .clicked()
            {
                ui.close_menu();
                self.goto_page_input = if self.page_count > 0 {
                    self.view_label(self.current_slot())
                } else {
                    String::new()
                };
                self.show_goto_dialog = true;
            }
            ui.separator();
            if ui
                .button(format!("Back     {}", hint(ShortcutAction::HistoryBack)))
                .clicked()
            {
                ui.close_menu();
                self.history_back();
            }
            if ui
                .button(format!(
                    "Forward     {}",
                    hint(ShortcutAction::HistoryForward)
                ))
                .clicked()
            {
                ui.close_menu();
                self.history_forward();
            }
        });
        ui.menu_button("Favorites", |ui| {
            if ui
                .button(format!(
                    "Add current page     {}",
                    hint(ShortcutAction::ToggleFavorite)
                ))
                .clicked()
            {
                ui.close_menu();
                self.toggle_favorite();
            }
            ui.separator();
            for favorite in self.settings.favorites.clone() {
                if ui.button(&favorite.label).clicked() {
                    ui.close_menu();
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
            }
        });
    }

    /// The centred pill. Closed, it reads "Find Ctrl+F · Commands Ctrl+K":
    /// the left part opens Find in place, the right part the command palette.
    /// Open, it is the search field with its options and result stepping.
    fn search_pill(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Palette, compact: bool) {
        let opened_now = self.show_search && !self.search_bar_was_open;
        self.search_bar_was_open = self.show_search;
        if self.show_search {
            self.search_field(ui, rect, p, opened_now);
            return;
        }

        let find_hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::Find);
        let palette_hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::CommandPalette);
        let response = ui.interact(rect, egui::Id::new("search_pill"), egui::Sense::click());
        let painter = ui.painter();
        painter.rect(
            rect,
            if p.classic { 0.0 } else { 10.0 },
            if p.classic {
                if response.hovered() {
                    p.hover
                } else {
                    p.raised
                }
            } else if response.hovered() {
                p.raised
            } else {
                p.card
            },
            egui::Stroke::new(
                1.0_f32,
                if response.hovered() {
                    p.stroke_strong
                } else {
                    p.stroke
                },
            ),
        );
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.left() + 20.0, rect.center().y),
            Vec2::splat(15.0),
        );
        paint_icon(painter, icon_rect, Icon::Search, p.text_muted, p.classic);

        let text_font = text_font(p, 13.0);
        let mut job = egui::text::LayoutJob::default();
        let push =
            |job: &mut egui::text::LayoutJob, text: &str, font: egui::FontId, color: Color32| {
                job.append(
                    text,
                    0.0,
                    egui::TextFormat {
                        font_id: font,
                        color,
                        ..Default::default()
                    },
                );
            };
        let commands_start;
        if compact || rect.width() < 330.0 {
            push(&mut job, "Find  ", text_font.clone(), p.text_muted);
            push(&mut job, &find_hint, compact_font(p, 11.5), p.text_muted);
            commands_start = None;
        } else {
            push(&mut job, "Find  ", text_font.clone(), p.text_muted);
            push(&mut job, &find_hint, compact_font(p, 11.5), p.text_muted);
            push(&mut job, "   ·   ", text_font.clone(), p.text_muted);
            let before = ui.fonts(|fonts| fonts.layout_job(job.clone())).size().x;
            commands_start = Some(before);
            push(&mut job, "Commands  ", text_font, p.text_muted);
            push(&mut job, &palette_hint, compact_font(p, 11.5), p.text_muted);
        }
        let galley = ui.fonts(|fonts| fonts.layout_job(job));
        let text_pos = egui::pos2(
            icon_rect.right() + 10.0,
            rect.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(text_pos, galley, p.text_muted);

        if response.clicked() {
            let pointer_x = response.interact_pointer_pos().map(|pos| pos.x);
            match (commands_start, pointer_x) {
                (Some(start), Some(x)) if x >= text_pos.x + start - 8.0 => {
                    self.show_command_palette = true
                }
                _ => self.show_search = true,
            }
        }
    }

    fn search_field(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Palette, focus: bool) {
        ui.painter().rect(
            rect,
            if p.classic { 0.0 } else { 10.0 },
            p.field,
            egui::Stroke::new(1.0_f32, if p.classic { p.stroke_strong } else { p.accent }),
        );
        paint_icon(
            ui.painter(),
            Rect::from_center_size(
                egui::pos2(rect.left() + 18.0, rect.center().y),
                Vec2::splat(15.0),
            ),
            Icon::Search,
            p.text_muted,
            p.classic,
        );
        let inner = Rect::from_min_max(
            egui::pos2(rect.left() + 32.0, rect.top()),
            egui::pos2(rect.right() - 6.0, rect.bottom()),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let small = Vec2::new(26.0, 26.0);
                if icon_button(
                    ui,
                    p,
                    Icon::Close,
                    small,
                    false,
                    "Close Find and clear the highlights · Esc",
                )
                .clicked()
                {
                    self.clear_search();
                    self.show_search = false;
                }
                if icon_button(ui, p, Icon::ChevronDown, small, false, "Next result · F3").clicked()
                {
                    self.next_search_hit();
                }
                if icon_button(
                    ui,
                    p,
                    Icon::ChevronUp,
                    small,
                    false,
                    "Previous result · Shift+F3",
                )
                .clicked()
                {
                    self.previous_search_hit();
                }
                let word = ui
                    .add(egui::SelectableLabel::new(
                        self.search_whole_word,
                        egui::RichText::new("ab").font(compact_font(p, 12.0)),
                    ))
                    .on_hover_text("Whole word");
                if word.clicked() {
                    self.search_whole_word = !self.search_whole_word;
                }
                let case = ui
                    .add(egui::SelectableLabel::new(
                        self.search_match_case,
                        egui::RichText::new("Aa").font(compact_font(p, 12.0)),
                    ))
                    .on_hover_text("Match case");
                if case.clicked() {
                    self.search_match_case = !self.search_match_case;
                }
                let (scope_label, scope_tip) = match self.search_scope {
                    SearchScope::All => ("All", "Searching all the text. Click: formulas only"),
                    SearchScope::Formulas => (
                        "Σ",
                        "Searching formulas only, by their symbols (ϵ = ε = \\varepsilon, x² = x^2, spaces ignored). Click: text only",
                    ),
                    SearchScope::Text => ("Text", "Searching text outside formulas. Click: all"),
                };
                let scope = ui
                    .add(egui::SelectableLabel::new(
                        self.search_scope != SearchScope::All,
                        egui::RichText::new(scope_label).font(compact_font(p, 12.0)),
                    ))
                    .on_hover_text(scope_tip);
                if scope.clicked() {
                    self.search_scope = match self.search_scope {
                        SearchScope::All => SearchScope::Formulas,
                        SearchScope::Formulas => SearchScope::Text,
                        SearchScope::Text => SearchScope::All,
                    };
                    if !self.search_query.trim().is_empty() {
                        self.run_search();
                    }
                }
                if self.search_pending {
                    ui.spinner();
                } else if !self.search_hits.is_empty() {
                    let current = self.active_search_hit.map(|index| index + 1).unwrap_or(0);
                    ui.label(
                        egui::RichText::new(format!("{current} / {}", self.search_hits.len()))
                            .font(compact_font(p, 11.5))
                            .color(p.text_muted),
                    );
                }
                ui.add_space(4.0);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .frame(false)
                        .desired_width(ui.available_width())
                        .hint_text(match self.search_scope {
                            SearchScope::Formulas => "Find a formula: x^2 + y^2, ε > 0 …",
                            SearchScope::Text | SearchScope::All => "Find in document",
                        }),
                );
                if focus {
                    response.request_focus();
                }
                if response.changed()
                    && self.search_query.trim().is_empty()
                    && (self.search_pending
                        || !self.search_hits.is_empty()
                        || !self.last_search_query.is_empty())
                {
                    self.clear_search();
                }
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    if self.search_query.trim() == self.last_search_query
                        && !self.search_hits.is_empty()
                    {
                        self.next_search_hit();
                    } else {
                        self.run_search();
                    }
                    response.request_focus();
                }
            });
        });
    }
}
