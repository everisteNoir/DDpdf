//! The Structure view of the sidebar: the labelled statements (definitions,
//! theorems, proofs, examples) found in the document, in reading order, to jump to and to correct.

use crate::app::structure::ItemRef;
use crate::app::*;
use crate::math::formula;
use crate::math::structure::{Confidence, Kind, MathItem};

const ROW_HEIGHT: f32 = 40.0;

/// What the reader chose in a row's menu.
enum RowAction {
    Retype(Kind),
    ToggleConfirmed,
    ToggleHidden,
    AddNote,
    Pin,
}

/// One visible row, copied out so the list can change the state while drawing.
struct Row {
    at: ItemRef,
    item: MathItem,
    kind: Kind,
    hidden: bool,
    confirmed: bool,
}

impl DdPdfApp {
    pub(in crate::app) fn structure_sidebar(&mut self, ui: &mut egui::Ui) {
        let Some(path) = self.document_path.clone() else {
            ui.label("Open a PDF to see its structure.");
            return;
        };
        let p = self.palette();
        ui.horizontal(|ui| {
            let filter = &mut self.structure.filter;
            egui::ComboBox::from_id_salt("structure_kind")
                .width(92.0)
                .selected_text(filter.kind.map_or("All kinds", Kind::label))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut filter.kind, None, "All kinds");
                    for kind in Kind::ALL.into_iter().filter(|kind| *kind != Kind::Section) {
                        ui.selectable_value(&mut filter.kind, Some(kind), kind.label());
                    }
                });
            ui.checkbox(&mut filter.candidates, "Weak")
                .on_hover_text("Also list weak matches (candidates)");
            ui.checkbox(&mut filter.hidden, "Hidden")
                .on_hover_text("Also list items you hid");
        });
        ui.separator();

        let visible = self.structure.visible(&path);
        let (done, total) = self.structure.progress(&path);
        let unreadable = self.structure.unreadable_pages(&path);
        let footer_height = 22.0;
        let selected = self
            .structure
            .selected
            .filter(|at| self.structure.item(&path, *at).is_some());
        let panel_height = if selected.is_some() {
            super::relations_view::PANEL_HEIGHT
        } else {
            0.0
        };
        let list_height = (ui.available_height() - footer_height - panel_height).max(60.0);
        let mut chosen: Option<(ItemRef, RowAction)> = None;
        let mut jump: Option<ItemRef> = None;
        if visible.is_empty() {
            ui.add_space(6.0);
            if done < total || total == 0 {
                ui.label("Reading the pages…");
            } else if unreadable * 10 >= total * 9 {
                ui.label("This looks like a scanned document: its pages have no text layer.");
                ui.small("Recognising text in images is not available yet.");
            } else if unreadable > 0 {
                ui.label("Nothing recognised with this filter.");
                ui.small(format!("{unreadable} of {total} pages have no text layer."));
            } else {
                ui.label("Nothing recognised with this filter.");
            }
        } else {
            egui::ScrollArea::vertical()
                .max_height(list_height)
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, visible.len(), |ui, range| {
                    for at in &visible[range] {
                        let Some(item) = self.structure.item(&path, *at).cloned() else {
                            continue;
                        };
                        let correction = self.structure.correction(&path, &item);
                        let row = Row {
                            at: *at,
                            kind: correction.kind.unwrap_or(item.kind),
                            hidden: correction.hidden,
                            confirmed: correction.confirmed,
                            item,
                        };
                        let page_label = self.page_label(row.item.page as usize);
                        let selected = self.structure.highlight.is_some_and(|(page, bounds)| {
                            page == row.item.page as usize && bounds == row.item.bounds
                        });
                        let response = structure_row(ui, &p, &row, &page_label, selected);
                        if response.clicked() {
                            jump = Some(row.at);
                        }
                        response.context_menu(|ui| {
                            ui.label(egui::RichText::new("Change type").weak());
                            for kind in Kind::ALL.into_iter().filter(|kind| *kind != Kind::Section)
                            {
                                if ui
                                    .selectable_label(row.kind == kind, kind.label())
                                    .clicked()
                                {
                                    chosen = Some((row.at, RowAction::Retype(kind)));
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("Pin on screen").clicked() {
                                chosen = Some((row.at, RowAction::Pin));
                                ui.close_menu();
                            }
                            if ui.button("Add note").clicked() {
                                chosen = Some((row.at, RowAction::AddNote));
                                ui.close_menu();
                            }
                            let confirm = if row.confirmed {
                                "Unconfirm"
                            } else {
                                "Confirm"
                            };
                            if ui.button(confirm).clicked() {
                                chosen = Some((row.at, RowAction::ToggleConfirmed));
                                ui.close_menu();
                            }
                            let hide = if row.hidden { "Show again" } else { "Hide" };
                            if ui.button(hide).clicked() {
                                chosen = Some((row.at, RowAction::ToggleHidden));
                                ui.close_menu();
                            }
                        });
                    }
                });
        }
        let mut related_jump = None;
        if let Some(at) = selected {
            related_jump = self.relations_panel(ui, &path, at);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if done < total || total == 0 {
                ui.spinner();
                ui.small(format!("Reading pages… {done}/{total}"));
            } else if unreadable > 0 {
                ui.small(format!(
                    "{} items · {unreadable} pages without text",
                    visible.len()
                ));
            } else {
                ui.small(format!("{} items", visible.len()));
            }
        });

        if let Some(at) = jump {
            if let Some(item) = self.structure.item(&path, at).cloned() {
                self.structure.selected = Some(at);
                self.jump_to_bounds(item.page as usize, item.bounds);
            }
        }
        if let Some((page, bounds)) = related_jump {
            self.jump_to_bounds(page, bounds);
        }
        if let Some((at, action)) = chosen {
            if let Some(item) = self.structure.item(&path, at).cloned() {
                if matches!(action, RowAction::AddNote) {
                    self.add_note_to_structure(&item, item.bounds);
                    return;
                }
                if matches!(action, RowAction::Pin) {
                    self.pin_statement(&item.label, item.page as usize, item.bounds);
                    return;
                }
                self.structure.correct(&path, &item, |entry| match action {
                    RowAction::Retype(kind) => {
                        entry.kind = (kind != item.kind).then_some(kind);
                        entry.confirmed = true;
                    }
                    RowAction::ToggleConfirmed => entry.confirmed = !entry.confirmed,
                    RowAction::ToggleHidden => entry.hidden = !entry.hidden,
                    RowAction::AddNote | RowAction::Pin => {}
                });
            }
        }
    }
}

fn structure_row(
    ui: &mut egui::Ui,
    p: &Palette,
    row: &Row,
    page_label: &str,
    selected: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ROW_HEIGHT),
        egui::Sense::click(),
    );
    let painter = ui.painter_at(rect);
    if selected || response.hovered() {
        painter.rect_filled(
            rect,
            p.control_rounding,
            if selected { p.hover } else { p.raised },
        );
    }
    let indent = if row.kind == Kind::Section {
        f32::from(row.item.depth.min(4)) * 10.0
    } else {
        0.0
    };
    let left = rect.left() + 6.0 + indent;
    // Room for the scroll bar.
    let right = rect.right() - 14.0;
    let muted = if row.hidden {
        p.text_muted.gamma_multiply(0.6)
    } else {
        p.text_muted
    };
    let title = if row.kind == row.item.kind {
        row.item.label.clone()
    } else {
        // The reader's type with the number the detector read.
        match &row.item.number {
            Some(number) => format!("{} {number}", row.kind.label()),
            None => row.kind.label().to_owned(),
        }
    };
    let title = match &row.item.title {
        Some(name) if row.kind != Kind::Section => format!("{title} ({name})"),
        _ => title,
    };
    let page = painter.text(
        egui::pos2(right, rect.top() + 12.0),
        egui::Align2::RIGHT_CENTER,
        format!("p. {page_label}"),
        compact_font(p, 10.5),
        muted,
    );
    clipped_text(
        &painter,
        egui::pos2(left, rect.top() + 12.0),
        (page.left() - 6.0 - left).max(20.0),
        &title,
        text_font(p, 13.0),
        if row.hidden { muted } else { p.text },
    );
    let mut tags = String::new();
    if row.confirmed {
        tags.push_str("confirmed · ");
    } else if row.item.confidence == Confidence::Low {
        tags.push_str("candidate · ");
    }
    clipped_text(
        &painter,
        egui::pos2(left, rect.top() + 28.0),
        (right - left).max(20.0),
        &format!("{tags}{}", formula::readable(snippet(&row.item))),
        text_font(p, 11.0),
        muted,
    );
    response
}

/// Paints `text` on one line, cut with an ellipsis to fit `width`.
fn clipped_text(
    painter: &egui::Painter,
    at: egui::Pos2,
    width: f32,
    text: &str,
    font: egui::FontId,
    color: Color32,
) {
    let fits = |text: &str| {
        painter
            .layout_no_wrap(text.to_owned(), font.clone(), color)
            .size()
            .x
            <= width
    };
    let mut shown = text.to_owned();
    if !fits(&shown) {
        let characters: Vec<char> = text.chars().collect();
        // Binary search for the longest prefix that fits with the ellipsis.
        let (mut low, mut high) = (0, characters.len());
        while low < high {
            let middle = (low + high).div_ceil(2);
            let candidate: String = characters[..middle].iter().collect::<String>() + "…";
            if fits(&candidate) {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        shown = characters[..low].iter().collect::<String>() + "…";
    }
    painter.text(at, egui::Align2::LEFT_CENTER, shown, font, color);
}

/// The evidence without the label it begins with (the title line shows that).
fn snippet(item: &MathItem) -> &str {
    item.evidence
        .strip_prefix(item.label.as_str())
        .unwrap_or(&item.evidence)
        .trim_start_matches(['.', ':', ' '])
}
