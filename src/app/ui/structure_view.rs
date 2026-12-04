//! The Structure view of the sidebar: the labelled statements (definitions,
//! theorems, proofs, examples) found in the document, in reading order, to jump to and to correct.

use crate::app::structure::{AnalysisStatus, ItemRef, StructureTab};
use crate::app::structure_store::ManualLink;
use crate::app::*;
use crate::math::formula;
use crate::math::structure::{Confidence, Kind, MathItem};
use std::path::Path;

const ROW_HEIGHT: f32 = 40.0;

/// What the reader chose in a row's menu.
enum RowAction {
    Retype(Kind),
    ToggleConfirmed,
    ToggleHidden,
    AddNote,
    Pin,
    /// The item selected in the list mentions this one.
    LinkFromSelected,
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
        // The controls of this panel wrap instead of running past its edge: a
        // row that is too wide would widen everything under it.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 6.0;
            ui.spacing_mut().item_spacing.x = 3.0;
            for (tab, label) in [
                (StructureTab::Statements, "Statements"),
                (StructureTab::Equations, "Equations"),
                (StructureTab::Symbols, "Symbols"),
            ] {
                ui.selectable_value(&mut self.structure.tab, tab, label);
            }
        });
        self.analysis_strip(ui, &path);
        let chapters = self.structure.chapters(&path);
        {
            // The chapter chosen, as the reading has made it now.
            let filter = &mut self.structure.filter;
            filter.chapter = filter.chapter.take().and_then(|chosen| {
                chapters
                    .iter()
                    .find(|chapter| chapter.from == chosen.from && chapter.label == chosen.label)
                    .cloned()
            });
        }
        ui.horizontal(|ui| {
            let filter = &mut self.structure.filter;
            egui::ComboBox::from_id_salt("structure_chapter")
                .width((ui.available_width() - 8.0).max(80.0))
                .selected_text(
                    filter
                        .chapter
                        .as_ref()
                        .map_or("All chapters", |chapter| chapter.label.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut filter.chapter, None, "All chapters");
                    for chapter in chapters.iter() {
                        ui.selectable_value(
                            &mut filter.chapter,
                            Some(chapter.clone()),
                            chapter.label.as_str(),
                        );
                    }
                });
        });
        if self.structure.tab == StructureTab::Statements {
            ui.horizontal_wrapped(|ui| {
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
                egui::ComboBox::from_id_salt("structure_confidence")
                    .width(84.0)
                    .selected_text(confidence_label(filter.min_confidence))
                    .show_ui(ui, |ui| {
                        for level in [Confidence::Low, Confidence::Medium, Confidence::High] {
                            ui.selectable_value(
                                &mut filter.min_confidence,
                                level,
                                confidence_label(level),
                            );
                        }
                    })
                    .response
                    .on_hover_text("How sure the recognition must be");
                ui.checkbox(&mut filter.hidden, "Hidden")
                    .on_hover_text("Also list items you hid");
            });
        }
        ui.separator();
        match self.structure.tab {
            StructureTab::Statements => self.statements_list(ui, &path, &p),
            StructureTab::Equations => self.equations_list(ui, &path, &p),
            StructureTab::Symbols => self.symbols_list(ui, &path, &p),
        }
    }

    fn statements_list(&mut self, ui: &mut egui::Ui, path: &Path, p: &Palette) {
        let path = path.to_path_buf();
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
        let selected_label = selected
            .and_then(|at| self.structure.item(&path, at))
            .map(|item| item.label.clone());
        let mut chosen: Option<(ItemRef, RowAction)> = None;
        let mut jump: Option<ItemRef> = None;
        if visible.is_empty() {
            ui.add_space(6.0);
            let status = self.analysis_status();
            if status == AnalysisStatus::NotRead && self.settings.analysis_manual {
                ui.label("Analysis is set to manual.");
                ui.small("Press Analyse to read this document.");
            } else if matches!(status, AnalysisStatus::Paused | AnalysisStatus::Cancelled) {
                ui.label(format!("Reading is {}.", status.label().to_lowercase()));
            } else if done < total || total == 0 {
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
                        let row_selected = self.structure.selected == Some(row.at);
                        let response = structure_row(ui, p, &row, &page_label, selected);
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
                            if let Some(from) = selected_label.as_ref().filter(|_| !row_selected) {
                                if ui
                                    .button(format!("Make {from} mention this"))
                                    .on_hover_text("Adds a link by hand; remove it from the relations of the item")
                                    .clicked()
                                {
                                    chosen = Some((row.at, RowAction::LinkFromSelected));
                                    ui.close_menu();
                                }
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
                ui.small(format!(
                    "{} items · {done}/{total} pages read",
                    visible.len()
                ));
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
                if matches!(action, RowAction::LinkFromSelected) {
                    let from = selected
                        .and_then(|at| self.structure.item(&path, at))
                        .map(MathItem::id);
                    if let Some(from) = from {
                        let link = ManualLink::Added {
                            from,
                            to: item.id(),
                        };
                        self.structure.change_link(&path, link, true);
                    }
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
                    RowAction::AddNote | RowAction::Pin | RowAction::LinkFromSelected => {}
                });
            }
        }
    }
}

fn confidence_label(level: Confidence) -> &'static str {
    match level {
        Confidence::Low => "Any match",
        Confidence::Medium => "Fairly sure",
        Confidence::High => "Sure",
    }
}

impl DdPdfApp {
    /// The numbered equations of the document, to jump to.
    fn equations_list(&mut self, ui: &mut egui::Ui, path: &Path, p: &Palette) {
        let found = self.structure.equations(path);
        let (done, total) = self.structure.progress(path);
        let list_height = (ui.available_height() - 22.0).max(60.0);
        let mut jump = None;
        if found.is_empty() {
            ui.add_space(6.0);
            ui.label(if done < total {
                "Reading the pages…"
            } else {
                "No numbered equation found."
            });
        } else {
            egui::ScrollArea::vertical()
                .max_height(list_height)
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, found.len(), |ui, range| {
                    for (page, index) in &found[range] {
                        let Some(label) = self
                            .structure
                            .references(path, *page)
                            .and_then(|references| references.equations.get(*index))
                        else {
                            continue;
                        };
                        let selected = self
                            .structure
                            .highlight
                            .is_some_and(|(at, bounds)| at == *page && bounds == label.bounds);
                        let page_label = self.page_label(*page);
                        let title = format!("({})", label.number);
                        let text = formula::readable(&label.text);
                        let (bounds, number) = (label.bounds, label.number.clone());
                        let response = list_row(ui, p, &title, &text, &page_label, selected);
                        if response.clicked() {
                            jump = Some((*page, bounds));
                        }
                        response.on_hover_text(format!("Equation ({number})"));
                    }
                });
        }
        ui.add_space(4.0);
        ui.small(format!(
            "{} equations · {done}/{total} pages read",
            found.len()
        ));
        if let Some((page, bounds)) = jump {
            self.jump_to_bounds(page, bounds);
        }
    }

    /// The symbols of the document with what the text says they are.
    fn symbols_list(&mut self, ui: &mut egui::Ui, path: &Path, p: &Palette) {
        let rows = self.structure.symbols(path);
        let (done, total) = self.structure.progress(path);
        let list_height = (ui.available_height() - 22.0).max(60.0);
        let mut jump = None;
        if rows.is_empty() {
            ui.add_space(6.0);
            ui.label(if done < total {
                "Reading the pages…"
            } else {
                "No symbol found."
            });
        } else {
            egui::ScrollArea::vertical()
                .max_height(list_height)
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                    for row in &rows[range] {
                        let page_label = self.page_label(row.page);
                        let selected = self
                            .structure
                            .highlight
                            .is_some_and(|(at, bounds)| at == row.page && bounds == row.bounds);
                        let title = format!("{} · {} uses", row.symbol, row.uses);
                        let text = row
                            .meaning
                            .clone()
                            .unwrap_or_else(|| "no definition found".to_owned());
                        let response = list_row(ui, p, &title, &text, &page_label, selected);
                        if response.clicked() {
                            jump = Some((row.page, row.bounds));
                        }
                    }
                });
        }
        ui.add_space(4.0);
        ui.small(format!(
            "{} symbols · {done}/{total} pages read",
            rows.len()
        ));
        if let Some((page, bounds)) = jump {
            self.jump_to_bounds(page, bounds);
        }
    }
}

/// A row of a list: a title and a line under it, with the page at the right.
fn list_row(
    ui: &mut egui::Ui,
    p: &Palette,
    title: &str,
    detail: &str,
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
    let left = rect.left() + 6.0;
    let right = rect.right() - 14.0;
    let page = painter.text(
        egui::pos2(right, rect.top() + 12.0),
        egui::Align2::RIGHT_CENTER,
        format!("p. {page_label}"),
        compact_font(p, 10.5),
        p.text_muted,
    );
    clipped_text(
        &painter,
        egui::pos2(left, rect.top() + 12.0),
        (page.left() - 6.0 - left).max(20.0),
        title,
        text_font(p, 13.0),
        p.text,
    );
    clipped_text(
        &painter,
        egui::pos2(left, rect.top() + 28.0),
        (right - left).max(20.0),
        detail,
        text_font(p, 11.0),
        p.text_muted,
    );
    response
}

/// What the strip's buttons ask for.
enum AnalysisAction {
    Start,
    Pause,
    Cancel,
    Resume,
    Restart,
}

impl DdPdfApp {
    /// The state of the reading of the document, with the means to stop and
    /// start it again.
    fn analysis_strip(&mut self, ui: &mut egui::Ui, path: &Path) {
        let status = self.analysis_status();
        let (done, total) = self.structure.progress(path);
        let mut action = None;
        ui.horizontal(|ui| {
            if status == AnalysisStatus::Reading {
                ui.spinner();
            }
            let text = match status {
                AnalysisStatus::Reading | AnalysisStatus::Paused | AnalysisStatus::Cancelled => {
                    format!("{} · {done}/{total}", status.label())
                }
                _ => status.label().to_owned(),
            };
            ui.small(text).on_hover_text(match status {
                AnalysisStatus::NotRead => "No page of this document has been read.",
                AnalysisStatus::Reading => "Pages are read in the background, nearest first.",
                AnalysisStatus::Paused => "Paused. Pages already asked for still arrive.",
                AnalysisStatus::Cancelled => "Cancelled. Pages not yet read were dropped.",
                AnalysisStatus::Partly => "Pages near where you read are read; the rest wait.",
                AnalysisStatus::Ready => "Every page is read.",
                AnalysisStatus::NeedsReview => {
                    "Every page is read; some weak matches have not been checked."
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let small = |ui: &mut egui::Ui, label: &str| ui.small_button(label).clicked();
                match status {
                    AnalysisStatus::Reading => {
                        if small(ui, "Cancel") {
                            action = Some(AnalysisAction::Cancel);
                        }
                        if small(ui, "Pause") {
                            action = Some(AnalysisAction::Pause);
                        }
                    }
                    AnalysisStatus::Paused | AnalysisStatus::Cancelled => {
                        if small(ui, "Restart") {
                            action = Some(AnalysisAction::Restart);
                        }
                        if small(ui, "Resume") {
                            action = Some(AnalysisAction::Resume);
                        }
                    }
                    AnalysisStatus::NotRead | AnalysisStatus::Partly => {
                        let label = if self.settings.analysis_manual {
                            "Analyse"
                        } else {
                            "Read all"
                        };
                        if small(ui, label) {
                            action = Some(AnalysisAction::Start);
                        }
                    }
                    AnalysisStatus::Ready | AnalysisStatus::NeedsReview => {
                        if small(ui, "Restart") {
                            action = Some(AnalysisAction::Restart);
                        }
                    }
                }
            });
        });
        match action {
            Some(AnalysisAction::Pause) => self.structure.pause(path),
            Some(AnalysisAction::Cancel) => self.structure.cancel(path),
            Some(AnalysisAction::Resume | AnalysisAction::Start) => self.structure.resume(path),
            Some(AnalysisAction::Restart) => self.structure.restart(path),
            None => {}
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
