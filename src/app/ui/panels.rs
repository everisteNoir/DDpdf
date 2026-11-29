//! The status line at the bottom of the window, with the reading-progress bar.

use crate::app::*;

pub(in crate::app) const STATUS_LINE_HEIGHT: f32 = 26.0;

impl DdPdfApp {
    pub(in crate::app) fn status_bar(&self, ctx: &egui::Context) {
        if self.presentation_mode {
            return;
        }
        let p = self.palette();
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(STATUS_LINE_HEIGHT)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(p.canvas)
                    .inner_margin(egui::Margin::symmetric(16.0, 0.0)),
            )
            .show(ctx, |ui| {
                let full = ui.max_rect().expand2(Vec2::new(16.0, 0.0));
                // Reading progress: a 2 px line along the top edge.
                ui.painter().hline(
                    full.x_range(),
                    full.top(),
                    egui::Stroke::new(2.0_f32, p.stroke),
                );
                if self.page_count > 0 {
                    let read = (self.page_index + 1) as f32 / self.page_count as f32;
                    let end = full.left() + full.width() * read.clamp(0.0, 1.0);
                    ui.painter().hline(
                        full.left()..=end,
                        full.top(),
                        egui::Stroke::new(2.0_f32, p.accent),
                    );
                }

                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let dot = || egui::RichText::new("·").size(12.0).color(p.text_muted);
                    let number = |text: String| {
                        egui::RichText::new(text)
                            .font(mono(11.5))
                            .color(p.text_muted)
                    };
                    ui.label(
                        self.filename_text(self.document_name.clone(), 12.5)
                            .color(p.text_soft),
                    );
                    if self.page_count > 0 {
                        ui.label(dot());
                        ui.label(number(format!(
                            "Page {} of {}",
                            self.page_index + 1,
                            self.page_count
                        )));
                        ui.label(dot());
                        let read = (self.page_index + 1) as f32 / self.page_count as f32 * 100.0;
                        ui.label(number(format!("{read:.0}% read")));
                        ui.label(dot());
                        let zoom = if self.settings.fit_width {
                            "Fit Width".to_owned()
                        } else if self.settings.fit_height {
                            "Fit Height".to_owned()
                        } else if self.settings.fit_page {
                            "Fit Page".to_owned()
                        } else {
                            format!("{:.0}%", self.settings.zoom * 100.0)
                        };
                        ui.label(number(zoom));
                        ui.label(dot());
                        ui.label(
                            egui::RichText::new(format!("{} pages", self.page_count))
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    }
                    if !self.status.is_empty() {
                        ui.label(dot());
                        ui.label(
                            egui::RichText::new(&self.status)
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    }
                    if let Some(error) = &self.last_error {
                        ui.label(dot());
                        ui.label(egui::RichText::new(error).size(12.0).color(p.danger));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(
                                "Display-only recoloring · source PDF is unchanged",
                            )
                            .size(12.0)
                            .color(p.text_muted),
                        );
                    });
                });
            });
    }
}
