//! Search bar, status bar and appearance strip.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn search_panel(&mut self, ctx: &egui::Context) {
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

    pub(in crate::app) fn status_bar(&self, ctx: &egui::Context) {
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

    pub(in crate::app) fn appearance_panel(&mut self, ctx: &egui::Context) {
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
}
