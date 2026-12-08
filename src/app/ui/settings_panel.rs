//! Settings, shown as a left panel in place of the document sidebar.

use crate::app::*;

/// Width of the section list.
const SETTINGS_NAV_WIDTH: f32 = 150.0;
/// Width of the chosen section's content.
const SETTINGS_CONTENT_WIDTH: f32 = 400.0;

impl DdPdfApp {
    /// Settings open as a left panel in the sidebar's place: a card with the
    /// sections listed on the left and the chosen section beside them.
    pub(in crate::app) fn settings_panel(&mut self, ctx: &egui::Context) {
        if !self.show_settings_window {
            return;
        }

        let previous_style = self.settings.interface_style;
        let previous_theme = self.settings.interface_theme;
        let previous_ui_scale = self.settings.ui_scale;
        let p = self.palette();
        let mut open = true;
        let mut changed = false;
        let mut pending_icon: Option<egui::IconData> = None;
        let mut restore_default_icon = false;

        let gap = 12.0;
        let slack = 4.0;
        let content_width = self
            .settings
            .settings_panel_width
            .clamp(SETTINGS_CONTENT_WIDTH, 900.0);
        let card_width = SETTINGS_NAV_WIDTH + 1.0 + content_width + 2.0;
        egui::SidePanel::left("settings_panel")
            .exact_width(gap + card_width + slack)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::none().inner_margin(egui::Margin {
                left: gap,
                right: slack,
                top: gap,
                bottom: gap,
            }))
            .show(ctx, |ui| {
                let card = Rect::from_min_size(
                    ui.max_rect().min,
                    Vec2::new(card_width, ui.max_rect().height()),
                );
                ui.painter()
                    .rect(card, p.card_rounding, p.card, egui::Stroke::new(1.0_f32, p.stroke));
                let area = card.shrink(1.0);
                let nav = Rect::from_min_size(area.min, Vec2::new(SETTINGS_NAV_WIDTH, area.height()));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(nav.shrink(8.0)), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new("Settings")
                                .size(15.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, &p, Icon::Close, Vec2::new(28.0, 28.0), false, "Close settings · Esc")
                                .clicked()
                            {
                                open = false;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (section, label) in [
                        (SettingsSection::General, "General"),
                        (SettingsSection::Appearance, "Appearance"),
                        (SettingsSection::Reading, "Reading"),
                        (SettingsSection::Shortcuts, "Shortcuts"),
                        (SettingsSection::Performance, "Performance"),
                    ] {
                        if settings_nav_item(ui, &p, label, self.settings_section == section).clicked() {
                            self.settings_section = section;
                        }
                    }
                });
                ui.painter().vline(
                    nav.right() + 0.5,
                    area.y_range(),
                    egui::Stroke::new(1.0_f32, p.stroke),
                );
                let content = Rect::from_min_max(egui::pos2(nav.right() + 1.0, area.top()), area.max)
                    .shrink2(Vec2::new(16.0, 14.0));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(content), |ui| {
                egui::ScrollArea::both().id_salt("settings_panel_scroll").auto_shrink([false, false]).show(ui, |ui| match self.settings_section {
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
                        ui.label("This affects DDpdf's file labels only; PDF page text is drawn by the PDF engine.");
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
                        ui.label(
                            "Choose the visual style and colour mode independently. PDF page rendering is not affected.",
                        );
                        ui.horizontal(|ui| {
                            ui.label("Visual style");
                            egui::ComboBox::from_id_salt("ddpdf_interface_style")
                                .selected_text(self.settings.interface_style.label())
                                .show_ui(ui, |ui| {
                                    for style in UiStyle::ALL {
                                        changed |= ui.selectable_value(
                                            &mut self.settings.interface_style,
                                            style,
                                            style.label(),
                                        ).changed();
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Colour mode");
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
                        });
                        if self.settings.interface_style == UiStyle::ClassicRespect {
                            ui.label(
                                "Classic Respect uses square-edged desktop controls, a darker graphite palette, compact Tahoma / Arial-style typography and simple legacy icons. Layout and PDF rendering stay unchanged.",
                            );
                        }
                        ui.separator();
                        ui.heading("Application icon");
                        ui.label("Choose a built-in DDpdf icon or import a PNG / Windows ICO file.");
                        ui.horizontal_wrapped(|ui| {
                            for variant in AppIconVariant::ALL {
                                let selected = self.settings.app_icon_path.is_none()
                                    && self.settings.app_icon_variant == variant;
                                if ui.selectable_label(selected, variant.label()).clicked() {
                                    if let Some(icon) = load_embedded_icon(variant) {
                                        self.settings.app_icon_variant = variant;
                                        self.settings.app_icon_path = None;
                                        pending_icon = Some(icon);
                                        changed = true;
                                    } else {
                                        self.status = format!(
                                            "The built-in {} icon could not be loaded; the current icon was kept.",
                                            variant.label()
                                        );
                                    }
                                }
                            }
                        });
                        if let Some(path) = self.settings.app_icon_path.as_deref() {
                            ui.label(format!("Custom icon: {path}"));
                        } else {
                            ui.label(format!("Selected style: {}", self.settings.app_icon_variant.label()));
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Choose PNG / ICO…").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Application icons (PNG, ICO)", &["png", "ico"])
                                    .add_filter("Windows icon (*.ico)", &["ico"])
                                    .add_filter("PNG image (*.png)", &["png"])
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
                                            self.status = "Could not decode that application icon. Choose a valid PNG or ICO no larger than 1024 × 1024.".to_owned();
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
                        ui.label("Built-in icons and imported PNG / ICO files update the window and taskbar icon immediately and are saved for the next launch. The Windows EXE and installer keep their build-time embedded icon.");
                    }
                    SettingsSection::Reading => {
                        ui.heading("Reading defaults");
                        ui.label("These preferences apply immediately to the current reader and are saved for the next launch.");
                        changed |= ui.checkbox(&mut self.settings.continuous, "Continuous scrolling").changed();
                        changed |= ui.checkbox(&mut self.settings.manga_mode, "Right-to-left page order").changed();
                        changed |= ui.checkbox(&mut self.settings.facing_step_one, "Facing / Book view advances one page at a time").changed();
                        changed |= ui.checkbox(&mut self.settings.auto_rotate_wide_pages, "Automatically rotate landscape pages").changed();
                        changed |= ui.checkbox(&mut self.settings.mirror_pages, "Mirror pages").changed();
                        changed |= ui
                            .checkbox(
                                &mut self.settings.auto_hide_bars,
                                "On a narrow window, hide the toolbar while reading down",
                            )
                            .changed();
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
                            self.normalize_current_slot();
                            self.pending_scroll_to_slot = Some(self.current_slot());
                            self.invalidate_render_cache();
                        }
                        // Margins, spacing and quality change what is shown but not
                        // what has to be rendered again: cache keys carry the crop.
                        if self.reading_settings_ui(ui) {
                            ctx.request_repaint();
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
                        ui.label("DDpdf keeps PDF rendering on a dedicated worker and bounds the page texture caches.");
                        ui.separator();
                        ui.label(format!("Page texture cache: up to {TEXTURE_CACHE_LIMIT} entries"));
                        ui.label(format!("Estimated texture memory budget: {} MiB", TEXTURE_CACHE_BUDGET_BYTES / (1024 * 1024)));
                        ui.label(format!("High-resolution tile cache: up to {TILE_TEXTURE_CACHE_LIMIT} tiles"));
                        ui.label(format!("Thumbnail cache: up to {THUMBNAIL_CACHE_LIMIT} entries"));
                        ui.label(format!("Tile size: {TILE_SIZE} × {TILE_SIZE} pixels"));
                        ui.separator();
                        ui.label("Memory saving");
                        if ui
                            .add(egui::Slider::new(&mut self.settings.memory_saving, 0..=100))
                            .changed()
                        {
                            self.release_cache_for_memory_pressure();
                        }
                        ui.label("When Windows is short of memory, DDpdf releases cached pages it is not showing. Higher values release more, sooner. 0 keeps only the limits above; 100 keeps as little as possible.");
                    }
                });
                });
                let grow = width_grip(ui, "settings_width_grip", card, &p);
                if grow != 0.0 {
                    self.settings.settings_panel_width = (content_width + grow).clamp(SETTINGS_CONTENT_WIDTH, 900.0);
                    changed = true;
                }
                ui.allocate_rect(card, egui::Sense::hover());
            });

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) && !ctx.wants_keyboard_input() {
            open = false;
        }
        self.show_settings_window = open;

        let icon_changed = pending_icon.is_some() || restore_default_icon;
        if let Some(icon) = pending_icon {
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon))));
        } else if restore_default_icon {
            if let Some(icon) = load_embedded_icon(AppIconVariant::Crimson) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon))));
            }
        }
        if icon_changed {
            // The title row and the start page show the chosen icon too.
            self.refresh_logo(ctx);
        }

        if changed {
            if (self.settings.ui_scale - previous_ui_scale).abs() > f32::EPSILON {
                ctx.set_zoom_factor(self.settings.ui_scale.clamp(0.80, 1.50));
            }
            // Updating egui's style invalidates layout work, so do it only when
            // the visual style or colour mode changed—not for unrelated settings.
            if self.settings.interface_style != previous_style
                || self.settings.interface_theme != previous_theme
            {
                apply_theme(
                    ctx,
                    self.settings.interface_style,
                    self.settings.interface_theme,
                );
            }
            if let Err(error) = self.settings.save() {
                self.status = error;
            }
        }
    }
}

/// A section row in the settings list: lit when selected, soft when hovered.
fn settings_nav_item(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    selected: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), egui::Sense::click());
    let fill = if selected {
        p.hover
    } else if response.hovered() {
        p.raised
    } else {
        Color32::TRANSPARENT
    };
    if p.classic {
        paint_classic_control(
            ui.painter(),
            p,
            rect,
            response.hovered(),
            response.is_pointer_button_down_on(),
            selected,
        );
        if selected {
            ui.painter().vline(
                rect.left() + 1.0,
                rect.y_range().shrink(1.0),
                egui::Stroke::new(2.0_f32, p.accent),
            );
        }
    } else {
        ui.painter().rect_filled(rect, p.control_rounding, fill);
    }
    ui.painter().text(
        egui::pos2(rect.left() + 12.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        text_font(p, 13.0),
        if selected { p.text } else { p.text_soft },
    );
    response
}

/// A thin drag handle on the right edge of a left-hand card; returns how far
/// it was dragged this frame (0 when idle).
pub(in crate::app) fn width_grip(ui: &mut egui::Ui, id: &str, card: Rect, p: &Palette) -> f32 {
    let grip = Rect::from_center_size(
        egui::pos2(card.right(), card.center().y),
        Vec2::new(8.0, card.height() - 24.0),
    );
    let response = ui
        .interact(grip, egui::Id::new(id), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text("Drag to change the width");
    if response.hovered() || response.dragged() {
        ui.painter().rect_filled(
            Rect::from_center_size(grip.center(), Vec2::new(3.0, 40.0)),
            2.0,
            p.accent,
        );
    }
    if response.dragged() {
        response.drag_delta().x
    } else {
        0.0
    }
}
