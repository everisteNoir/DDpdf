//! The Print dialog: what to print and how, a preview of each side of paper as
//! it will come out, then the progress of the job.

use std::sync::mpsc::{Receiver, TryRecvError};

use crate::app::actions::parse_page_range;
use crate::app::*;
use crate::pdf::{
    list_printers, printer_info, start_print, PreviewRequest, Previewer, PrintEvent, PrintJob,
    PrintOrientation, PrintScale, PrintSides, PrintTask, PrinterInfo, Printers, Sheet, SheetSetup,
};

/// The printer of Windows that writes a PDF. Its own question about the file
/// can open behind the app, so the app asks instead.
const PDF_PRINTER: &str = "Microsoft Print to PDF";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Choice {
    #[default]
    All,
    Current,
    Chosen,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Subset {
    #[default]
    All,
    Odd,
    Even,
}

struct Running {
    task: PrintTask,
    total: usize,
    ready: usize,
    sending: bool,
    /// What to say once it is done.
    done: String,
}

pub(in crate::app) struct PrintDialog {
    document: PathBuf,
    title: String,
    password: Option<String>,
    page_count: usize,
    current: usize,

    printers: Option<Result<Printers, String>>,
    listing: Receiver<Result<Printers, String>>,
    printer: Option<String>,
    /// What each printer asked so far can do; `None` when it could not say.
    infos: HashMap<String, Option<PrinterInfo>>,
    asking: Option<(String, Receiver<Result<PrinterInfo, String>>)>,

    choice: Choice,
    typed: String,
    subset: Subset,
    reverse: bool,
    copies: u16,
    /// `None` is the paper the printer is set to.
    paper: Option<String>,
    sides: PrintSides,
    grayscale: bool,
    per_sheet: usize,
    scale: PrintScale,
    percent: u16,
    orientation: PrintOrientation,

    previewer: Previewer,
    /// The side of paper shown, and whether its picture has come.
    asked: Option<PreviewRequest>,
    answered: bool,
    picture: Option<(Sheet, egui::TextureHandle)>,
    preview_error: Option<String>,
    preview: usize,

    running: Option<Running>,
}

impl PrintDialog {
    /// For the end of the app.
    pub(in crate::app) fn stop(&mut self) {
        if let Some(running) = self.running.as_mut() {
            running.task.stop();
        }
    }

    /// Takes in what the system and the previewer have answered.
    fn listen(&mut self, ctx: &egui::Context) {
        let mut waiting = false;
        if self.printers.is_none() {
            match self.listing.try_recv() {
                Ok(found) => {
                    if let Ok(printers) = &found {
                        self.printer = printers
                            .default
                            .clone()
                            .or_else(|| printers.names.first().cloned());
                    }
                    self.printers = Some(found);
                }
                Err(TryRecvError::Empty) => waiting = true,
                Err(TryRecvError::Disconnected) => self.printers = Some(Ok(Printers::default())),
            }
        }
        if let Some((name, answer)) = &self.asking {
            match answer.try_recv() {
                Ok(info) => {
                    self.infos.insert(name.clone(), info.ok());
                    self.asking = None;
                }
                Err(TryRecvError::Empty) => waiting = true,
                Err(TryRecvError::Disconnected) => {
                    self.infos.insert(name.clone(), None);
                    self.asking = None;
                }
            }
        }
        if let Some(name) = &self.printer {
            if !self.infos.contains_key(name) && self.asking.is_none() {
                self.asking = Some((name.clone(), printer_info(name.clone())));
                waiting = true;
            }
        }
        while let Ok((request, sheet)) = self.previewer.results.try_recv() {
            if self.asked.as_ref() != Some(&request) {
                continue;
            }
            self.answered = true;
            match sheet {
                Ok((sheet, image)) => {
                    let texture = ctx.load_texture(
                        "ddpdf_print_preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.picture = Some((sheet, texture));
                    self.preview_error = None;
                }
                Err(error) => {
                    self.picture = None;
                    self.preview_error = Some(error);
                }
            }
        }
        if waiting || (self.asked.is_some() && !self.answered) {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    /// Whether the printer has been asked what it can do.
    fn ready(&self) -> bool {
        self.printers.is_some()
            && self
                .printer
                .as_ref()
                .is_none_or(|name| self.infos.contains_key(name))
    }

    fn known_info(&self) -> Option<&PrinterInfo> {
        self.infos.get(self.printer.as_ref()?)?.as_ref()
    }

    fn info(&self) -> PrinterInfo {
        self.known_info().cloned().unwrap_or_default()
    }

    /// The name and size of the paper to be used.
    fn chosen_paper(&self, info: &PrinterInfo) -> (String, [f32; 2]) {
        let wanted = self.paper.as_ref().unwrap_or(&info.paper);
        info.papers
            .iter()
            .find(|paper| &paper.name == wanted)
            .or_else(|| info.papers.first())
            .map_or_else(
                || ("A4".to_owned(), [595.0, 842.0]),
                |paper| (paper.name.clone(), paper.size),
            )
    }

    fn setup(&self, info: &PrinterInfo) -> SheetSetup {
        SheetSetup {
            paper: self.chosen_paper(info).1,
            margins: info.margins,
            per_sheet: self.per_sheet,
            scale: match self.scale {
                PrintScale::Percent(_) => PrintScale::Percent(self.percent),
                other => other,
            },
            orientation: self.orientation,
            grayscale: self.grayscale || !info.color,
        }
    }

    fn two_sided(&self, info: &PrinterInfo) -> bool {
        info.duplex
            && match self.sides {
                PrintSides::Printer => info.two_sided,
                PrintSides::One => false,
                PrintSides::LongEdge | PrintSides::ShortEdge => true,
            }
    }

    /// The pages in printing order; `None` when there is none to print.
    fn pages(&self) -> Option<Vec<usize>> {
        let chosen = match self.choice {
            Choice::All => (0..self.page_count).collect(),
            Choice::Current => vec![self.current.min(self.page_count.saturating_sub(1))],
            Choice::Chosen => parse_page_list(&self.typed, self.page_count)?,
        };
        let pages = arrange(chosen, self.subset, self.reverse);
        (!pages.is_empty()).then_some(pages)
    }
}

/// Page indexes named by a list such as "1-5, 8", in the document's order and
/// each once. `None` when it names no page or one outside the document.
fn parse_page_list(list: &str, page_count: usize) -> Option<Vec<usize>> {
    let mut pages = Vec::new();
    for item in list.split(',').filter(|item| !item.trim().is_empty()) {
        let (from, to) = item.split_once('-').unwrap_or((item, item));
        pages.extend(parse_page_range(from, to, page_count)?);
    }
    pages.sort_unstable();
    pages.dedup();
    (!pages.is_empty()).then_some(pages)
}

/// Keeps the odd or even pages (by their number, from 1) and turns the order.
fn arrange(mut pages: Vec<usize>, subset: Subset, reverse: bool) -> Vec<usize> {
    pages.retain(|page| match subset {
        Subset::All => true,
        Subset::Odd => page % 2 == 0,
        Subset::Even => page % 2 == 1,
    });
    if reverse {
        pages.reverse();
    }
    pages
}

impl DdPdfApp {
    /// Opens the Print dialog for the document being read.
    pub(in crate::app) fn print_current(&mut self) {
        let Some(document) = self.document_path.clone() else {
            return;
        };
        if self.print.is_some() || self.page_count == 0 {
            return;
        }
        let password = self
            .active_tab
            .and_then(|index| self.tabs[index].password.clone())
            .or_else(|| self.session_password(&document))
            .map(|secret| secret.0);
        self.print = Some(PrintDialog {
            previewer: Previewer::new(document.clone(), password.clone()),
            title: self.document_name.clone(),
            document,
            password,
            page_count: self.page_count,
            current: self.page_index,
            printers: None,
            listing: list_printers(),
            printer: None,
            infos: HashMap::new(),
            asking: None,
            choice: Choice::All,
            typed: String::new(),
            subset: Subset::All,
            reverse: false,
            copies: 1,
            paper: None,
            sides: PrintSides::Printer,
            grayscale: false,
            per_sheet: 1,
            scale: PrintScale::Fit,
            percent: 100,
            orientation: PrintOrientation::Auto,
            asked: None,
            answered: false,
            picture: None,
            preview_error: None,
            preview: 0,
            running: None,
        });
    }

    pub(in crate::app) fn print_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.print.take() else {
            return;
        };
        if dialog.running.is_some() {
            if self.print_progress(ctx, &mut dialog) {
                self.print = Some(dialog);
            }
            return;
        }
        // Another document came to the front: this dialog is not about it.
        if self.document_path.as_ref() != Some(&dialog.document) {
            return;
        }
        dialog.listen(ctx);

        let pages = dialog.pages();
        let mut open = true;
        let mut cancel = false;
        let mut print = false;
        egui::Window::new("Print")
            .id(egui::Id::new("ddpdf_print"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| self.print_preview(ui, &mut dialog, pages.as_deref()));
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.set_width(350.0);
                        print_options(ui, &mut dialog);
                        ui.add_space(8.0);
                        match &pages {
                            Some(pages) => {
                                ui.label(summary(&dialog, pages.len()));
                            }
                            None => {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    "There is no page to print: check the page numbers.",
                                );
                            }
                        }
                        ui.horizontal(|ui| {
                            let ready = pages.is_some() && dialog.ready();
                            if ui.add_enabled(ready, egui::Button::new("Print")).clicked() {
                                print = true;
                            }
                            if ui.button("Cancel").clicked() {
                                cancel = true;
                            }
                        });
                    });
                });
            });
        if !open || cancel || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            return;
        }
        if let (true, Some(pages)) = (print, pages) {
            self.begin_print(&mut dialog, pages);
        }
        self.print = Some(dialog);
    }

    fn begin_print(&mut self, dialog: &mut PrintDialog, pages: Vec<usize>) {
        let mut output = None;
        if cfg!(windows) && dialog.printer.as_deref() == Some(PDF_PRINTER) {
            let name = dialog
                .document
                .file_stem()
                .map(|stem| format!("{} (printed).pdf", stem.to_string_lossy()))
                .unwrap_or_else(|| "printed.pdf".to_owned());
            output = rfd::FileDialog::new()
                .set_file_name(name)
                .add_filter("PDF documents", &["pdf"])
                .save_file();
            match &output {
                None => return,
                Some(path) if *path == dialog.document => {
                    self.last_error = Some("Choose a different file to print into".to_owned());
                    return;
                }
                Some(_) => {}
            }
        }
        let done = match (&output, &dialog.printer) {
            (Some(path), _) => format!("Printed to {}", path.display()),
            (None, Some(printer)) => format!("Sent to {printer}"),
            (None, None) => "Sent to the default printer".to_owned(),
        };
        let info = dialog.info();
        let total = pages.len().div_ceil(dialog.per_sheet);
        match start_print(PrintJob {
            document: dialog.document.clone(),
            password: dialog.password.clone(),
            title: dialog.title.clone(),
            pages,
            printer: dialog.printer.clone(),
            copies: dialog.copies,
            // A printer that could not be asked keeps the paper it is set to.
            paper: dialog.known_info().map(|info| dialog.chosen_paper(info).0),
            sides: if info.duplex {
                dialog.sides
            } else {
                PrintSides::Printer
            },
            two_sided: dialog.two_sided(&info),
            setup: dialog.setup(&info),
            output,
        }) {
            Ok(task) => {
                dialog.running = Some(Running {
                    task,
                    total,
                    ready: 0,
                    sending: false,
                    done,
                });
                self.last_error = None;
            }
            Err(error) => self.last_error = Some(error),
        }
    }

    /// The window of a job under way; `false` once it is over.
    fn print_progress(&mut self, ctx: &egui::Context, dialog: &mut PrintDialog) -> bool {
        let Some(running) = dialog.running.as_mut() else {
            return false;
        };
        loop {
            match running.task.events.try_recv() {
                Ok(PrintEvent::Prepared(ready)) => running.ready = ready,
                Ok(PrintEvent::Sending) => running.sending = true,
                Ok(PrintEvent::Finished(Ok(()))) => {
                    self.status = running.done.clone();
                    return false;
                }
                Ok(PrintEvent::Finished(Err(error))) => {
                    self.last_error = Some(error);
                    return false;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.last_error = Some("Printing stopped unexpectedly".to_owned());
                    return false;
                }
            }
        }
        let mut cancel = false;
        egui::Window::new("Printing")
            .id(egui::Id::new("ddpdf_printing"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(300.0);
                if running.sending {
                    ui.label("Sending to the printer…");
                    return;
                }
                ui.label(format!(
                    "Preparing side {} of {}…",
                    (running.ready + 1).min(running.total),
                    running.total
                ));
                ui.add(egui::ProgressBar::new(
                    running.ready as f32 / running.total.max(1) as f32,
                ));
                cancel = ui.button("Cancel").clicked();
            });
        ctx.request_repaint_after(Duration::from_millis(100));
        if cancel {
            running.task.cancel();
            self.status = "Printing cancelled".to_owned();
        }
        !cancel
    }

    /// One side of paper at a time, as it will come out of the printer.
    fn print_preview(
        &mut self,
        ui: &mut egui::Ui,
        dialog: &mut PrintDialog,
        pages: Option<&[usize]>,
    ) {
        let info = dialog.info();
        let setup = dialog.setup(&info);
        let sides: Vec<&[usize]> = pages
            .map(|pages| pages.chunks(dialog.per_sheet).collect())
            .unwrap_or_default();
        dialog.preview = dialog.preview.min(sides.len().saturating_sub(1));
        let request = sides.get(dialog.preview).map(|side| PreviewRequest {
            pages: side.to_vec(),
            setup,
        });
        // Not before the printer has said what its paper and margins are.
        if dialog.ready() && request.is_some() && request != dialog.asked {
            if let Some(request) = request.clone() {
                dialog.previewer.ask(request);
            }
            dialog.asked = request.clone();
            dialog.answered = false;
            ui.ctx().request_repaint();
        }

        let side = (ui.ctx().screen_rect().height() - 230.0).clamp(220.0, 430.0);
        // The same room for every paper, so the dialog does not jump.
        let (room, _) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::hover());
        let picture = dialog.picture.as_ref().filter(|_| request.is_some());
        let paper = picture.map_or(setup.paper, |(sheet, _)| sheet.paper);
        let scale = side / paper[0].max(paper[1]).max(1.0);
        let shown = Rect::from_center_size(room.center(), Vec2::from(paper) * scale);
        ui.painter().rect_filled(shown, 0.0, Color32::WHITE);
        ui.painter().rect_stroke(
            shown,
            0.0,
            egui::Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
        );
        if let Some((sheet, texture)) = picture {
            let area = Rect::from_min_size(
                shown.min + Vec2::from(sheet.margins) * scale,
                Vec2::from(sheet.printable()) * scale,
            );
            ui.painter().image(
                texture.id(),
                area,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if let Some(error) = &dialog.preview_error {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        }

        ui.horizontal(|ui| {
            if ui
                .add_enabled(dialog.preview > 0, egui::Button::new("⏴"))
                .clicked()
            {
                dialog.preview -= 1;
            }
            match sides.get(dialog.preview) {
                Some(on_it) => {
                    let labels: Vec<String> =
                        on_it.iter().map(|&page| self.page_label(page)).collect();
                    let which = if dialog.two_sided(&info) {
                        format!(
                            "Sheet {}, {}",
                            dialog.preview / 2 + 1,
                            if dialog.preview.is_multiple_of(2) {
                                "front"
                            } else {
                                "back"
                            }
                        )
                    } else {
                        format!("Sheet {} of {}", dialog.preview + 1, sides.len())
                    };
                    ui.label(format!("{which} · p. {}", labels.join(", ")));
                }
                None => {
                    ui.label("—");
                }
            }
            if ui
                .add_enabled(dialog.preview + 1 < sides.len(), egui::Button::new("⏵"))
                .clicked()
            {
                dialog.preview += 1;
            }
            if dialog.asked.is_some() && !dialog.answered {
                ui.spinner();
            }
        });
        let [width, height] = setup.paper.map(|points| points * 25.4 / 72.0);
        ui.small(format!(
            "{} · {width:.0} × {height:.0} mm",
            dialog.chosen_paper(&info).0
        ));
    }
}

/// How much paper the job takes.
fn summary(dialog: &PrintDialog, pages: usize) -> String {
    let sides = pages.div_ceil(dialog.per_sheet);
    let sheets = if dialog.two_sided(&dialog.info()) {
        sides.div_ceil(2)
    } else {
        sides
    } * usize::from(dialog.copies);
    format!(
        "{pages} page{} on {sheets} sheet{} of paper",
        if pages == 1 { "" } else { "s" },
        if sheets == 1 { "" } else { "s" }
    )
}

/// A drop-down of the named values of a setting.
fn combo<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, value: &mut T, names: &[(T, &str)]) {
    let selected = names
        .iter()
        .find(|(named, _)| named == value)
        .map_or("", |(_, name)| name);
    egui::ComboBox::from_id_salt(id)
        .width(220.0)
        .selected_text(selected)
        .show_ui(ui, |ui| {
            for (named, name) in names {
                ui.selectable_value(value, *named, *name);
            }
        });
}

fn print_options(ui: &mut egui::Ui, dialog: &mut PrintDialog) {
    let info = dialog.info();
    egui::Grid::new("ddpdf_print_options")
        .num_columns(2)
        .spacing([10.0, 8.0])
        .show(ui, |ui| {
            ui.label("Printer");
            printer_choice(ui, dialog);
            ui.end_row();

            ui.label("Paper");
            let (paper, _) = dialog.chosen_paper(&info);
            egui::ComboBox::from_id_salt("ddpdf_paper")
                .width(220.0)
                .selected_text(paper.clone())
                .show_ui(ui, |ui| {
                    for offered in &info.papers {
                        if ui
                            .selectable_label(offered.name == paper, &offered.name)
                            .clicked()
                        {
                            dialog.paper = Some(offered.name.clone());
                        }
                    }
                });
            ui.end_row();

            ui.label("Pages");
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(
                        &mut dialog.choice,
                        Choice::All,
                        format!("All {}", dialog.page_count),
                    );
                    ui.radio_value(&mut dialog.choice, Choice::Current, "Current");
                });
                ui.horizontal(|ui| {
                    ui.radio_value(&mut dialog.choice, Choice::Chosen, "Only");
                    let typed = ui.add(
                        egui::TextEdit::singleline(&mut dialog.typed)
                            .desired_width(150.0)
                            .hint_text("1-5, 8"),
                    );
                    if typed.changed() || typed.gained_focus() {
                        dialog.choice = Choice::Chosen;
                    }
                });
            });
            ui.end_row();

            ui.label("Of those");
            combo(
                ui,
                "ddpdf_subset",
                &mut dialog.subset,
                &[
                    (Subset::All, "Every page"),
                    (Subset::Odd, "Odd pages only"),
                    (Subset::Even, "Even pages only"),
                ],
            );
            ui.end_row();

            ui.label("Order");
            ui.checkbox(&mut dialog.reverse, "Last page first");
            ui.end_row();

            ui.label("Copies");
            ui.add(egui::DragValue::new(&mut dialog.copies).range(1..=99));
            ui.end_row();

            ui.label("Two-sided");
            ui.add_enabled_ui(info.duplex, |ui| {
                combo(
                    ui,
                    "ddpdf_sides",
                    &mut dialog.sides,
                    &[
                        (PrintSides::Printer, "As the printer is set"),
                        (PrintSides::One, "One side only"),
                        (PrintSides::LongEdge, "Both, flip on long edge"),
                        (PrintSides::ShortEdge, "Both, flip on short edge"),
                    ],
                );
            })
            .response
            .on_disabled_hover_text("This printer prints on one side only");
            ui.end_row();

            ui.label("Colour");
            let mut grayscale = dialog.grayscale || !info.color;
            ui.add_enabled_ui(info.color, |ui| {
                combo(
                    ui,
                    "ddpdf_colour",
                    &mut grayscale,
                    &[(false, "Colour"), (true, "Black and white")],
                );
            });
            if info.color {
                dialog.grayscale = grayscale;
            }
            ui.end_row();

            ui.label("Pages per sheet");
            combo(
                ui,
                "ddpdf_per_sheet",
                &mut dialog.per_sheet,
                &[(1, "1"), (2, "2"), (4, "4"), (6, "6"), (9, "9")],
            );
            ui.end_row();

            ui.label("Size");
            ui.add_enabled_ui(dialog.per_sheet == 1, |ui| {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("ddpdf_scale")
                        .width(130.0)
                        .selected_text(match dialog.scale {
                            PrintScale::Fit => "Fit to paper",
                            PrintScale::Actual => "Actual size",
                            PrintScale::Percent(_) => "Custom",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut dialog.scale, PrintScale::Fit, "Fit to paper");
                            ui.selectable_value(
                                &mut dialog.scale,
                                PrintScale::Actual,
                                "Actual size",
                            );
                            ui.selectable_value(
                                &mut dialog.scale,
                                PrintScale::Percent(100),
                                "Custom",
                            );
                        });
                    if matches!(dialog.scale, PrintScale::Percent(_)) {
                        ui.add(
                            egui::DragValue::new(&mut dialog.percent)
                                .range(25..=400)
                                .suffix("%"),
                        );
                    }
                });
            })
            .response
            .on_disabled_hover_text("Pages that share a sheet are fitted to their part of it");
            ui.end_row();

            ui.label("Orientation");
            ui.horizontal(|ui| {
                for (value, label) in [
                    (PrintOrientation::Auto, "Auto"),
                    (PrintOrientation::Portrait, "Portrait"),
                    (PrintOrientation::Landscape, "Landscape"),
                ] {
                    ui.selectable_value(&mut dialog.orientation, value, label);
                }
            });
            ui.end_row();
        });
}

fn printer_choice(ui: &mut egui::Ui, dialog: &mut PrintDialog) {
    match &dialog.printers {
        None => {
            ui.label("Looking for printers…");
        }
        Some(Err(error)) => {
            ui.vertical(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, error);
                ui.small("The job will go to the default printer.");
            });
        }
        Some(Ok(printers)) if printers.names.is_empty() => {
            ui.label("No printer was found.");
        }
        Some(Ok(printers)) => {
            let before = dialog.printer.clone();
            egui::ComboBox::from_id_salt("ddpdf_printer")
                .width(220.0)
                .selected_text(dialog.printer.clone().unwrap_or_default())
                .show_ui(ui, |ui| {
                    for name in &printers.names {
                        ui.selectable_value(&mut dialog.printer, Some(name.clone()), name);
                    }
                });
            if dialog.printer != before {
                // Another printer has other paper.
                dialog.paper = None;
                dialog.sides = PrintSides::Printer;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_pages_is_read_in_order_and_without_repeats() {
        assert_eq!(parse_page_list("8, 1-3,2", 10), Some(vec![0, 1, 2, 7]));
        assert_eq!(parse_page_list(" 5 - 4 ,", 10), Some(vec![3, 4]));
        for bad in ["", ",", "0", "11", "3-", "a", "1-2-3"] {
            assert_eq!(parse_page_list(bad, 10), None, "{bad:?}");
        }
    }

    #[test]
    fn odd_and_even_go_by_the_page_number() {
        let all = vec![0, 1, 2, 3, 4];
        assert_eq!(arrange(all.clone(), Subset::Odd, false), [0, 2, 4]);
        assert_eq!(arrange(all.clone(), Subset::Even, true), [3, 1]);
        assert_eq!(arrange(all, Subset::All, true), [4, 3, 2, 1, 0]);
    }
}
