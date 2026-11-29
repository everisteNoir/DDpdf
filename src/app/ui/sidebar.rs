//! Sidebar: thumbnails, outline, favorites, search results, attachments and signatures.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn sidebar(&mut self, ctx: &egui::Context) {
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

    pub(in crate::app) fn thumbnail_sidebar(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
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

    pub(in crate::app) fn outline_sidebar(&mut self, ui: &mut egui::Ui) {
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

    pub(in crate::app) fn favorites_sidebar(&mut self, ui: &mut egui::Ui) {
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

    pub(in crate::app) fn attachments_sidebar(&mut self, ui: &mut egui::Ui) {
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

    pub(in crate::app) fn signatures_sidebar(&mut self, ui: &mut egui::Ui) {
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

    pub(in crate::app) fn search_sidebar(&mut self, ui: &mut egui::Ui) {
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
}

pub(in crate::app) fn format_attachment_size(size_bytes: usize) -> String {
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

pub(in crate::app) fn safe_attachment_filename(name: &str) -> String {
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
