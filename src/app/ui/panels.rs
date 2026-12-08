//! The status line at the bottom of the window, with the reading-progress bar.

use crate::app::*;

pub(in crate::app) const STATUS_LINE_HEIGHT: f32 = 26.0;

impl DdPdfApp {
    /// Link hints (F): reads the keys for the hint being typed.
    pub(in crate::app) fn link_hint_keys(&mut self, ctx: &egui::Context) {
        self.hint_counter = 0;
        if !self.link_hints {
            if !ctx.wants_keyboard_input()
                && ctx.input(|input| input.key_pressed(egui::Key::F) && !input.modifiers.any())
            {
                self.link_hints = true;
                self.hint_typed.clear();
                self.status = "Link hints: type the letters of a link, Esc to cancel".to_owned();
            }
            return;
        }
        let (escape, backspace, typed) = ctx.input(|input| {
            let typed: String = input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Text(text) => Some(text.to_ascii_lowercase()),
                    _ => None,
                })
                .collect();
            (
                input.key_pressed(egui::Key::Escape),
                input.key_pressed(egui::Key::Backspace),
                typed,
            )
        });
        if escape {
            self.link_hints = false;
            return;
        }
        if backspace {
            self.hint_typed.pop();
        }
        // The F that started the hints arrives as text in the same frame.
        for character in typed.chars().filter(char::is_ascii_lowercase) {
            if self.hint_typed.len() < 2 {
                self.hint_typed.push(character);
            }
        }
    }

    /// Controls drawn over a presentation: B / W blank the screen, L is a
    /// laser dot, and a small page counter sits in the corner.
    pub(in crate::app) fn presentation_overlay(&mut self, ctx: &egui::Context) {
        if !self.presentation_mode {
            return;
        }
        let typing = ctx.wants_keyboard_input();
        if !typing {
            let (black, white, laser) = ctx.input(|input| {
                (
                    input.key_pressed(egui::Key::B) && !input.modifiers.command,
                    input.key_pressed(egui::Key::W) && !input.modifiers.command,
                    input.key_pressed(egui::Key::L) && !input.modifiers.command,
                )
            });
            let toggle = |current: Option<Color32>, color: Color32| {
                if current == Some(color) {
                    None
                } else {
                    Some(color)
                }
            };
            if black {
                self.presentation_blank = toggle(self.presentation_blank, Color32::BLACK);
            }
            if white {
                self.presentation_blank = toggle(self.presentation_blank, Color32::WHITE);
            }
            if laser {
                self.presentation_laser = !self.presentation_laser;
            }
        }
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("ddpdf_presentation_overlay"),
        ));
        if let Some(color) = self.presentation_blank {
            painter.rect_filled(screen, 0.0, color);
            // Any click, arrow or page key brings the page back.
            let wake = ctx.input(|input| {
                input.pointer.any_click()
                    || input.key_pressed(egui::Key::ArrowLeft)
                    || input.key_pressed(egui::Key::ArrowRight)
                    || input.key_pressed(egui::Key::PageUp)
                    || input.key_pressed(egui::Key::PageDown)
            });
            if wake {
                self.presentation_blank = None;
            }
            return;
        }
        if self.presentation_laser {
            if let Some(position) = ctx.input(|input| input.pointer.hover_pos()) {
                painter.circle_filled(
                    position,
                    9.0,
                    Color32::from_rgba_unmultiplied(255, 0, 0, 80),
                );
                painter.circle_filled(position, 4.0, Color32::from_rgb(230, 20, 20));
            }
            ctx.set_cursor_icon(egui::CursorIcon::None);
            ctx.request_repaint();
        }
        if self.page_count > 0 {
            painter.text(
                screen.right_bottom() - Vec2::new(14.0, 10.0),
                egui::Align2::RIGHT_BOTTOM,
                format!("{} / {}", self.page_label(self.page_index), self.page_count),
                egui::FontId::proportional(13.0),
                Color32::from_rgba_unmultiplied(140, 140, 140, 150),
            );
        }
    }

    pub(in crate::app) fn status_bar(&mut self, ctx: &egui::Context) {
        if self.presentation_mode {
            return;
        }
        let p = self.palette();
        let mut ask_trust = false;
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
                    let read = (self.current_slot() + 1) as f32 / self.slot_count().max(1) as f32;
                    let end = full.left() + full.width() * read.clamp(0.0, 1.0);
                    ui.painter().hline(
                        full.left()..=end,
                        full.top(),
                        egui::Stroke::new(2.0_f32, p.accent),
                    );
                }

                // The note on the right is dropped in a narrow window, and what is
                // on the left (a long file name above all) never runs under it.
                let note = "Display-only recoloring · source PDF is unchanged";
                let note_font = egui::FontId::proportional(12.0);
                let note_width = ui
                    .painter()
                    .layout_no_wrap(note.to_owned(), note_font.clone(), p.text_muted)
                    .size()
                    .x;
                let show_note = ui.available_width() > note_width + 560.0;
                let reserved = if show_note { note_width + 24.0 } else { 0.0 };
                if show_note {
                    ui.painter().text(
                        egui::pos2(ui.max_rect().right(), ui.max_rect().center().y),
                        egui::Align2::RIGHT_CENTER,
                        note,
                        note_font,
                        p.text_muted,
                    );
                }
                let left = Vec2::new(
                    (ui.available_width() - reserved).max(0.0),
                    ui.available_height(),
                );
                ui.allocate_ui_with_layout(
                    left,
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let dot = || egui::RichText::new("·").size(12.0).color(p.text_muted);
                        let number = |text: String| {
                            egui::RichText::new(text)
                                .font(compact_font(&p, 11.5))
                                .color(p.text_muted)
                        };
                        // A long file name is cut with "…" instead of pushing the rest out.
                        let name_width = (ui.available_width() * 0.45).max(140.0);
                        ui.scope(|ui| {
                            ui.set_max_width(name_width);
                            ui.add(
                                egui::Label::new(
                                    self.filename_text(self.document_name.clone(), 12.5)
                                        .color(p.text_soft),
                                )
                                .truncate(),
                            );
                        });
                        if self.document_path.is_some() {
                            ui.label(dot());
                            let trusted = self.document_trust == trust_store::TrustState::Trusted;
                            let label = egui::RichText::new(self.document_trust.label())
                                .font(compact_font(&p, 11.5))
                                .color(if trusted { p.accent } else { p.danger });
                            let hint = if trusted {
                                "You trust this document. Click to stop trusting it."
                            } else {
                                "Not trusted: links outside the reader and saving embedded \
                                 files are blocked. Click to trust it."
                            };
                            if ui
                                .add(egui::Label::new(label).sense(egui::Sense::click()))
                                .on_hover_text(hint)
                                .clicked()
                            {
                                ask_trust = true;
                            }
                        }
                        if self.page_count > 0 {
                            ui.label(dot());
                            ui.label(number(format!(
                                "Page {} of {}",
                                self.view_label(self.current_slot()),
                                self.page_count
                            )));
                            ui.label(dot());
                            let read = (self.current_slot() + 1) as f32
                                / self.slot_count().max(1) as f32
                                * 100.0;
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
                        }
                        if !self.status.is_empty() {
                            ui.label(dot());
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&self.status)
                                        .size(12.0)
                                        .color(p.text_muted),
                                )
                                .truncate(),
                            );
                        }
                        if let Some(error) = &self.last_error {
                            ui.label(dot());
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(error).size(12.0).color(p.danger),
                                )
                                .truncate(),
                            );
                        }
                    },
                );
            });
        if ask_trust {
            if self.document_trust == trust_store::TrustState::Trusted {
                self.revoke_trust();
            } else {
                self.open_trust_dialog(None);
            }
        }
    }
}
