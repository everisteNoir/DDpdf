//! Sidebar: thumbnails, outline, favorites, search results, attachments and signatures.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn sidebar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_sidebar || self.presentation_mode {
            return;
        }
        let p = self.palette();
        egui::SidePanel::left("document_sidebar")
            .default_width(220.0)
            .width_range(190.0..=360.0)
            .resizable(true)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0_f32, p.stroke))
                    .rounding(egui::Rounding::same(16.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .outer_margin(egui::Margin {
                        left: 12.0,
                        right: 0.0,
                        top: 12.0,
                        bottom: 12.0,
                    }),
            )
            .show(ctx, |ui| {
                self.sidebar_mode_switch(ui, &p);
                ui.add_space(4.0);
                let separator = ui.available_rect_before_wrap();
                ui.painter().hline(
                    separator.x_range(),
                    separator.top(),
                    egui::Stroke::new(1.0_f32, p.stroke),
                );
                ui.add_space(8.0);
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

    /// One row: Pages and Outline as text, Favorites and search results as
    /// icons, and a "more" button for the rarely used Files and Signatures views.
    fn sidebar_mode_switch(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let icon_size = Vec2::new(28.0, 28.0);
        let gap = 3.0;
        let text_width = ((ui.available_width() - 3.0 * icon_size.x - 4.0 * gap) / 2.0).max(40.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (mode, label) in [
                (SidebarMode::Thumbnails, "Pages"),
                (SidebarMode::Outline, "Outline"),
            ] {
                let selected = self.settings.sidebar_mode == mode;
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(text_width, 28.0), egui::Sense::click());
                let fill = if selected {
                    p.hover
                } else if response.hovered() {
                    p.raised
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(rect, 8.0, fill);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(13.0),
                    if selected { p.text } else { p.text_muted },
                );
                if response.clicked() {
                    self.settings.sidebar_mode = mode;
                }
            }
            let favorites = self.settings.sidebar_mode == SidebarMode::Favorites;
            if icon_button(ui, p, Icon::Star, icon_size, favorites, "Favorites").clicked() {
                self.settings.sidebar_mode = SidebarMode::Favorites;
            }
            let search = self.settings.sidebar_mode == SidebarMode::Search;
            if icon_button(ui, p, Icon::Search, icon_size, search, "Search results").clicked() {
                self.settings.sidebar_mode = SidebarMode::Search;
            }
            let more_selected = matches!(
                self.settings.sidebar_mode,
                SidebarMode::Attachments | SidebarMode::Signatures
            );
            let more = icon_button(
                ui,
                p,
                Icon::More,
                icon_size,
                more_selected,
                "More views: Files and Signatures",
            );
            let popup_id = egui::Id::new("sidebar_more_views");
            if more.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(popup_id));
            }
            egui::popup::popup_below_widget(
                ui,
                popup_id,
                &more,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(200.0);
                    let count =
                        |loaded: bool, n: usize| if loaded { n.to_string() } else { String::new() };
                    let files_count = count(
                        self.details_loaded_mask & DETAILS_ATTACHMENTS != 0,
                        self.attachments.len(),
                    );
                    let signatures_count = count(
                        self.details_loaded_mask & DETAILS_SIGNATURES != 0,
                        self.signatures.len(),
                    );
                    let files_selected = self.settings.sidebar_mode == SidebarMode::Attachments;
                    if sidebar_menu_item(
                        ui,
                        p,
                        Icon::Paperclip,
                        "Files",
                        &files_count,
                        files_selected,
                    )
                    .clicked()
                    {
                        self.settings.sidebar_mode = SidebarMode::Attachments;
                    }
                    let signatures_selected = self.settings.sidebar_mode == SidebarMode::Signatures;
                    if sidebar_menu_item(
                        ui,
                        p,
                        Icon::Signature,
                        "Signatures",
                        &signatures_count,
                        signatures_selected,
                    )
                    .clicked()
                    {
                        self.settings.sidebar_mode = SidebarMode::Signatures;
                    }
                    ui.separator();
                    if sidebar_menu_item(ui, p, Icon::Info, "Document properties", "", false)
                        .clicked()
                    {
                        self.show_properties = true;
                    }
                },
            );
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
                self.drawing.textures.insert(key.clone());
                // Sidebar thumbnails are speculative/background work. They must
                // never delay the full-resolution page currently in the viewport.
                self.request_prefetch_texture(&key);
                let texture = self.thumbnail_cache.get(&key).cloned();
                let selected = page_index == self.page_index;
                ui.vertical_centered(|ui| {
                    let size = Vec2::new(145.0, 128.0);
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    let accent = self.palette().accent;
                    if let Some(texture) = texture {
                        let texture_size = texture.size_vec2();
                        let scale = (rect.width() - 10.0)
                            .min((rect.height() - 8.0) * texture_size.x / texture_size.y.max(1.0))
                            / texture_size.x.max(1.0);
                        let image_size = texture_size * scale;
                        let image_rect = Rect::from_center_size(rect.center(), image_size);
                        if selected {
                            ui.painter().rect_stroke(
                                image_rect.expand(6.0),
                                10.0,
                                egui::Stroke::new(5.0_f32, accent.gamma_multiply(0.18)),
                            );
                            ui.painter().rect_stroke(
                                image_rect.expand(3.5),
                                9.0,
                                egui::Stroke::new(1.5_f32, accent),
                            );
                        }
                        egui::Image::new((texture.id(), image_size))
                            .rounding(6.0)
                            .paint_at(ui, image_rect);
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
                    ui.label(
                        egui::RichText::new(format!("{}", page_index + 1))
                            .font(mono(11.0))
                            .color(if selected {
                                accent
                            } else {
                                self.palette().text_muted
                            }),
                    );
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

/// A row in the sidebar's "more views" menu: icon, label and an optional count.
fn sidebar_menu_item(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    count: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width().max(190.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), egui::Sense::click());
    let fill = if selected {
        p.hover
    } else if response.hovered() {
        p.raised
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 18.0, rect.center().y),
            Vec2::splat(15.0),
        ),
        icon,
        p.text_muted,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        p.text,
    );
    if !count.is_empty() {
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count,
            mono(11.0),
            p.text_muted,
        );
    }
    response
}
