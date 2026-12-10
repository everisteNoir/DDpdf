//! Go To, Export text and Properties dialogs.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn export_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_export_dialog {
            return;
        }
        let mut open = self.show_export_dialog;
        let mut close_dialog = false;
        let mut pages = None;
        egui::Window::new("Extract text")
            .id(egui::Id::new("ddpdf_export_text"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("Pages to extract (1–{}):", self.page_count));
                ui.horizontal(|ui| {
                    ui.label("From");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.export_from_input).desired_width(60.0),
                    );
                    ui.label("to");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.export_to_input).desired_width(60.0),
                    );
                });
                let range = crate::app::actions::parse_page_range(
                    &self.export_from_input,
                    &self.export_to_input,
                    self.page_count,
                );
                if range.is_none() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "Enter page numbers inside the document.",
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(range.is_some(), egui::Button::new("Extract…"))
                        .clicked()
                    {
                        pages = range.clone();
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
        self.show_export_dialog = open;
        if let Some(pages) = pages {
            self.export_document_text_pages(pages);
        }
    }

    /// Asks for the password of an encrypted document. The password stays on
    /// the tab, in memory, so Reload does not ask again.
    pub(in crate::app) fn password_dialog(&mut self, ctx: &egui::Context) {
        let Some(wrong) = self.password_prompt.as_ref().map(|prompt| prompt.wrong) else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new("This PDF is password-protected")
            .id(egui::Id::new("ddpdf_password"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(&self.document_name);
                ui.add_space(4.0);
                if wrong {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "That password did not work. Try again.",
                    );
                }
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.password_input)
                        .password(true)
                        .desired_width(240.0)
                        .hint_text("Password"),
                );
                response.request_focus();
                let enter =
                    response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui.button("Open").clicked() || enter {
                        submit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if submit {
            let password = std::mem::take(&mut self.password_input);
            self.password_prompt = None;
            if let Some(index) = self.active_tab {
                let path = self.tabs[index].path.clone();
                self.remember_password(&path, Secret(password.clone()));
                self.tabs[index].password = Some(Secret(password));
                self.active_tab = None;
                self.activate_tab(index);
            }
        } else if cancel {
            self.password_input.clear();
            self.password_prompt = None;
            if let Some(index) = self.active_tab {
                self.tabs[index].password = None;
            }
            self.last_error = Some("You shall not pass! No password, no PDF.".to_owned());
            self.status = "Could not open document".to_owned();
        }
    }

    pub(in crate::app) fn goto_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_goto_dialog {
            return;
        }
        let mut open = self.show_goto_dialog;
        let mut close_dialog = false;
        let mut target_text = None;
        egui::Window::new("Go to page")
            .id(egui::Id::new("ddpdf_goto_page"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!(
                    "Enter a page number (1–{}) or a label such as iii or 12L:",
                    self.page_count
                ));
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
                        target_text = Some(self.goto_page_input.clone());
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
        if let Some(text) = target_text {
            if !self.go_to_label(&text) {
                self.status = format!("No page \"{}\" (1–{})", text.trim(), self.page_count);
            }
        }
    }

    pub(in crate::app) fn properties_window(&mut self, ctx: &egui::Context) {
        if !self.show_properties {
            return;
        }
        let path = self.document_path.clone();
        let name = self.document_name.clone();
        let filename_rich_text = self.filename_text(name.clone(), 14.0);
        let page_count = self.page_count;
        let page_index = self.page_index;
        let current_label = self.view_label(self.current_slot());
        let page_size = self.page_sizes.get(page_index).copied();
        let effective_rotation = self.effective_rotation_for_page(page_index);
        let trust = self.document_trust;
        let mut trust_action = 0_u8; // 1 = ask to trust, 2 = stop trusting
        let display_page_size = page_size.map(|[width, height]| {
            if effective_rotation.is_multiple_of(2) {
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
                ui.label(format!("Current page: {}", current_label));
                if let Some([width, height]) = page_size {
                    ui.label(format!("PDF page size: {:.1} × {:.1} pt", width, height));
                }
                if let Some([width, height]) = display_page_size {
                    ui.label(format!(
                        "Displayed page size: {:.1} × {:.1} pt",
                        width, height
                    ));
                }
                ui.horizontal(|ui| {
                    ui.label(format!("Trust: {}", trust.label()));
                    if trust == trust_store::TrustState::Trusted {
                        if ui.small_button("Stop trusting").clicked() {
                            trust_action = 2;
                        }
                    } else if ui.small_button("Trust this document…").clicked() {
                        trust_action = 1;
                    }
                });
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
        match trust_action {
            1 => self.open_trust_dialog(None),
            2 => self.revoke_trust(),
            _ => {}
        }
    }
}
