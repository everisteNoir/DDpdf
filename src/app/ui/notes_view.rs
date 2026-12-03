//! The Notes view of the sidebar: the notes of the document, to read, edit,
//! filter and jump to.

use crate::app::notes::{AnchorStatus, SUGGESTED_TAGS};
use crate::app::notes_store::{AnchorKind, Note};
use crate::app::*;
use crate::math::formula;
use std::path::Path;

impl DdPdfApp {
    pub(in crate::app) fn notes_sidebar(&mut self, ui: &mut egui::Ui) {
        let Some(path) = self.document_path.clone() else {
            ui.label("Open a PDF to take notes on it.");
            return;
        };
        let p = self.palette();
        let total = self.notes.notes(&path).len();
        ui.horizontal(|ui| {
            ui.label(format!("{total} notes"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("+ Note")
                    .on_hover_text("A note on the current page. To attach one to a passage or a formula: select a rectangle, then right-click it.")
                    .clicked()
                {
                    self.add_note_at(self.page_index, [0.05, 0.05]);
                }
            });
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.notes.filter_text)
                .hint_text("Search notes")
                .desired_width(f32::INFINITY),
        );
        let tags = self.notes.tags(&path);
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("notes_tag")
                .width(92.0)
                .selected_text(
                    self.notes
                        .filter_tag
                        .clone()
                        .unwrap_or_else(|| "All tags".to_owned()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.notes.filter_tag, None, "All tags");
                    for tag in &tags {
                        ui.selectable_value(&mut self.notes.filter_tag, Some(tag.clone()), tag);
                    }
                });
            ui.checkbox(&mut self.notes.this_page_only, "This page");
        });
        ui.separator();

        let visible = self.notes.visible(&path, self.page_index);
        if visible.is_empty() {
            ui.add_space(6.0);
            ui.label(if total == 0 {
                "No notes yet."
            } else {
                "No note matches the filters."
            });
            if total == 0 {
                ui.small("Right-click a page to add one.");
            }
            return;
        }
        let mut jump = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for id in visible {
                    let Some(note) = self.notes.note(&path, id).cloned() else {
                        continue;
                    };
                    if self.notes.selected == Some(id) {
                        self.note_editor(ui, &path, &note, &p);
                    } else if note_row(
                        ui,
                        &p,
                        &note,
                        self.notes.status(&path, id),
                        &self.page_label(note.anchor.page as usize),
                    )
                    .clicked()
                    {
                        jump = Some(id);
                    }
                    ui.add_space(3.0);
                }
            });
        if let Some(id) = jump {
            self.go_to_note(id);
        }
    }

    fn note_editor(&mut self, ui: &mut egui::Ui, path: &Path, note: &Note, p: &Palette) {
        let id = note.id;
        let status = self.notes.status(path, id);
        egui::Frame::none()
            .fill(p.raised)
            .rounding(p.control_rounding)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "p. {} · {}",
                            self.page_label(note.anchor.page as usize),
                            anchor_name(note)
                        ))
                        .color(p.text_muted)
                        .size(11.5),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Close").clicked() {
                            self.notes.selected = None;
                            self.notes.flush(Duration::ZERO);
                        }
                        let pin = if note.pinned { "Unpin" } else { "Pin" };
                        if ui.small_button(pin).clicked() {
                            self.notes.edit(path, id, |note| note.pinned = !note.pinned);
                        }
                    });
                });
                if !note.anchor.excerpt.is_empty() {
                    ui.label(
                        egui::RichText::new(formula::readable(&note.anchor.excerpt))
                            .italics()
                            .color(p.text_muted)
                            .size(11.5),
                    );
                }
                if status == AnchorStatus::Detached {
                    ui.colored_label(
                        Color32::from_rgb(230, 120, 80),
                        "Detached: this text is no longer inside the note's rectangle.",
                    );
                }
                let mut text = note.text.clone();
                let editor = ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text("Write the note…"),
                );
                if std::mem::take(&mut self.notes.focus_editor) {
                    editor.request_focus();
                }
                if editor.changed() {
                    self.notes.edit_later(path, id, |note| note.text = text);
                }
                if editor.lost_focus() {
                    self.notes.flush(Duration::ZERO);
                }
                ui.horizontal_wrapped(|ui| {
                    let tags_in_use = self.notes.tags(path);
                    let mut offered: Vec<String> = SUGGESTED_TAGS.iter().map(|tag| (*tag).to_owned()).collect();
                    for tag in tags_in_use {
                        if !offered.iter().any(|own| own.eq_ignore_ascii_case(&tag)) {
                            offered.push(tag);
                        }
                    }
                    for tag in offered {
                        let on = note.tags.iter().any(|own| own.eq_ignore_ascii_case(&tag));
                        if ui.selectable_label(on, &tag).clicked() {
                            self.notes.edit(path, id, |note| {
                                if on {
                                    note.tags.retain(|own| !own.eq_ignore_ascii_case(&tag));
                                } else {
                                    note.tags.push(tag.clone());
                                }
                            });
                        }
                    }
                });
                let tag_input = ui.add(
                    egui::TextEdit::singleline(&mut self.notes.tag_input)
                        .hint_text("New tag, then Enter")
                        .desired_width(f32::INFINITY),
                );
                if tag_input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    let tag = self.notes.tag_input.trim().to_owned();
                    self.notes.tag_input.clear();
                    if !tag.is_empty() && !note.tags.iter().any(|own| own.eq_ignore_ascii_case(&tag)) {
                        self.notes.edit(path, id, |note| note.tags.push(tag));
                    }
                }
                ui.horizontal(|ui| {
                    if ui.small_button("Go to").clicked() {
                        self.go_to_note(id);
                    }
                    let reanchor = ui
                        .small_button("Re-anchor")
                        .on_hover_text("Select a rectangle on the page, then click: the note moves there and keeps the text in it.");
                    if reanchor.clicked() {
                        self.reanchor_note(id);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.notes.confirm_delete == Some(id) {
                            if ui.small_button("Confirm delete").clicked() {
                                self.notes.delete(path, id);
                            }
                        } else if ui.small_button("Delete").clicked() {
                            self.notes.confirm_delete = Some(id);
                        }
                    });
                });
            });
    }
}

fn anchor_name(note: &Note) -> String {
    match (&note.anchor.structure_label, note.anchor.kind) {
        (Some(label), AnchorKind::Structure) => label.clone(),
        (_, kind) => kind.label().to_owned(),
    }
}

/// One note in the list, closed.
fn note_row(
    ui: &mut egui::Ui,
    p: &Palette,
    note: &Note,
    status: AnchorStatus,
    page_label: &str,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), egui::Sense::click());
    let painter = ui.painter_at(rect);
    if response.hovered() {
        painter.rect_filled(rect, p.control_rounding, p.raised);
    }
    let left = rect.left() + 6.0;
    let right = rect.right() - 6.0;
    let mut head = format!("p. {page_label} · {}", anchor_name(note));
    if note.pinned {
        head.push_str(" · pinned");
    }
    if status == AnchorStatus::Detached {
        head.push_str(" · detached");
    }
    let colour = if status == AnchorStatus::Detached {
        Color32::from_rgb(230, 120, 80)
    } else {
        p.text_muted
    };
    painter.text(
        egui::pos2(left, rect.top() + 10.0),
        egui::Align2::LEFT_CENTER,
        head,
        compact_font(p, 10.5),
        colour,
    );
    let body = note.text.lines().next().unwrap_or("").trim();
    let body = if body.is_empty() {
        "(empty note)"
    } else {
        body
    };
    let width = (right - left).max(20.0);
    let galley = painter.layout(formula::readable(body), text_font(p, 13.0), p.text, width);
    painter.galley(egui::pos2(left, rect.top() + 20.0), galley, p.text);
    if !note.tags.is_empty() {
        painter.text(
            egui::pos2(left, rect.bottom() - 8.0),
            egui::Align2::LEFT_CENTER,
            note.tags.join(" · "),
            text_font(p, 10.5),
            p.text_muted,
        );
    }
    response
}
