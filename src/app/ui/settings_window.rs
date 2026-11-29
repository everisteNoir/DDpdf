//! The Settings window.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn settings_window(&mut self, ctx: &egui::Context) {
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
}
