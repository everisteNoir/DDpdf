//! Settings for reading mathematics: Smart Margin, page spacing and
//! rendering quality. They are part of the Reading page of the settings and
//! of the View menu; there is no separate mode.

use super::magnifier::{MAX_SIZE, MAX_ZOOM, MIN_SIZE, MIN_ZOOM};
use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn row_gap(&self) -> f32 {
        self.settings
            .page_spacing
            .unwrap_or(ROW_GAP)
            .clamp(0.0, 80.0)
    }

    pub(in crate::app) fn page_gap(&self) -> f32 {
        self.settings
            .gutter_spacing
            .unwrap_or(PAGE_GAP)
            .clamp(0.0, 80.0)
    }

    /// Shows every page whole again and forgets manual margins.
    pub(in crate::app) fn reset_page_bounds(&mut self) {
        self.settings.smart_margin = SmartMarginMode::Off;
        self.settings.manual_margins = [0.0; 4];
        self.margins.preview = false;
    }

    /// The Smart Margin, spacing and quality controls. Returns whether
    /// anything changed (the caller saves settings).
    pub(in crate::app) fn reading_settings_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui.separator();
        if let Some(path) = self.document_path.clone() {
            let path = path.to_string_lossy().into_owned();
            let mut own = self.settings.has_document_profile(&path);
            if ui
                .checkbox(&mut own, "Keep appearance and margins for this document")
                .on_hover_text("This document remembers its colour profile and Smart Margin")
                .changed()
            {
                self.settings.set_document_profile(&path, own);
                changed = true;
            }
        }
        ui.heading("Page layout");
        ui.label("Margins are trimmed for display only; the PDF itself is never changed.");
        ui.horizontal(|ui| {
            ui.label("Smart Margin");
            egui::ComboBox::from_id_salt("ddpdf_smart_margin")
                .selected_text(self.settings.smart_margin.label())
                .show_ui(ui, |ui| {
                    for mode in SmartMarginMode::ALL {
                        changed |= ui
                            .selectable_value(&mut self.settings.smart_margin, mode, mode.label())
                            .changed();
                    }
                });
        });
        let analysing = matches!(
            self.settings.smart_margin,
            SmartMarginMode::Auto | SmartMarginMode::Tight
        );
        if analysing {
            let mut percent = self.settings.content_padding * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut percent, 0.0..=8.0)
                        .suffix(" %")
                        .text("Content padding"),
                )
                .changed()
            {
                self.settings.content_padding = percent / 100.0;
                changed = true;
            }
            changed |= ui
                .checkbox(
                    &mut self.settings.document_wide_margin,
                    "Document-wide margin (steady page width)",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut self.settings.preserve_header_footer,
                    "Keep headers, footers and page numbers",
                )
                .changed();
        }
        if self.settings.smart_margin == SmartMarginMode::Manual {
            for (index, label) in ["Left", "Top", "Right", "Bottom"].into_iter().enumerate() {
                let mut percent = self.settings.manual_margins[index] * 100.0;
                if ui
                    .add(
                        egui::Slider::new(&mut percent, 0.0..=35.0)
                            .suffix(" %")
                            .text(format!("{label} margin")),
                    )
                    .changed()
                {
                    self.settings.manual_margins[index] = percent / 100.0;
                    changed = true;
                }
            }
        }
        if self.settings.smart_margin != SmartMarginMode::Off {
            changed |= ui
                .checkbox(
                    &mut self.settings.fit_content_width,
                    "Fit width to the content (off trims only top and bottom)",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut self.margins.preview,
                    "Preview the crop (whole page with the crop outlined)",
                )
                .changed();
        }
        changed |= ui
            .checkbox(
                &mut self.settings.split_columns,
                "Split two-column pages: the left and the right column are pages of their own (5L, 5R)",
            )
            .on_hover_text("Also in the View menu and with the V key")
            .changed();
        if ui.button("Reset to original page bounds").clicked() {
            self.reset_page_bounds();
            changed = true;
        }

        ui.separator();
        ui.heading("Spacing");
        let mut spacing = self.row_gap();
        if ui
            .add(
                egui::Slider::new(&mut spacing, 0.0..=60.0)
                    .suffix(" pt")
                    .text("Space between pages"),
            )
            .changed()
        {
            self.settings.page_spacing = Some(spacing);
            changed = true;
        }
        let mut gutter = self.page_gap();
        if ui
            .add(
                egui::Slider::new(&mut gutter, 0.0..=60.0)
                    .suffix(" pt")
                    .text("Gutter between facing pages"),
            )
            .changed()
        {
            self.settings.gutter_spacing = Some(gutter);
            changed = true;
        }

        ui.separator();
        ui.heading("Scrolling");
        changed |= ui
            .add(
                egui::Slider::new(&mut self.settings.scroll_speed, 0.5..=4.0)
                    .suffix("×")
                    .text("Mouse wheel and touchpad speed"),
            )
            .changed();
        if ui.button("Usual speed").clicked() {
            self.settings.scroll_speed = 1.0;
            changed = true;
        }

        ui.separator();
        ui.heading("Mathematics");
        changed |= ui
            .checkbox(
                &mut self.settings.reference_links,
                "Take a peek at references (Theorem 2.3 → its statement; [12] → its entry)",
            )
            .on_hover_text(
                "Draws a box around mentions that name one object and shows it when you rest on one. Links the PDF already has are left as they are; resting on them shows where they go.                  Pages near the one you are reading are read in the background (about 3 ms each, then kept in a small file).",
            )
            .changed();
        ui.horizontal(|ui| {
            changed |= egui::color_picker::color_edit_button_srgb(
                ui,
                &mut self.settings.link_color_citation,
            )
            .changed();
            ui.label("Box around a link to the list of references");
        });
        ui.horizontal(|ui| {
            changed |=
                egui::color_picker::color_edit_button_srgb(ui, &mut self.settings.link_color_other)
                    .changed();
            ui.label("Box around any other link");
        });
        changed |= ui
            .checkbox(
                &mut self.settings.link_use_pdf_colors,
                "Use the colour the PDF gives its own links",
            )
            .on_hover_text(
                "A PDF made with hyperref names a colour for each link (red, green for citations). Every link gets a box either way, so you can see where the links are.",
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut self.settings.background_reading,
                "Read the whole document when idle",
            )
            .on_hover_text(
                "Links to places far from the page you are on need those pages read. This does it while you are not scrolling or typing, and stops when you start.",
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut self.settings.analysis_manual,
                "Read a document's structure only when I ask",
            )
            .on_hover_text(
                "Nothing is read in the background: no reference links, no printed page numbers, no Structure list until you press Analyse in the Structure view. Pages already read stay.",
            )
            .changed();
        ui.horizontal(|ui| {
            ui.label("Background reading workload");
            egui::ComboBox::from_id_salt("analysis_workload")
                .selected_text(self.settings.analysis_workload.label())
                .show_ui(ui, |ui| {
                    for workload in AnalysisWorkload::ALL {
                        changed |= ui
                            .selectable_value(
                                &mut self.settings.analysis_workload,
                                workload,
                                workload.label(),
                            )
                            .changed();
                    }
                });
        })
        .response
        .on_hover_text(
            "Low reads one page at a time with pauses, so a slow machine stays quiet. High asks for pages as fast as they are taken.",
        );

        ui.separator();
        ui.heading("Magnifier");
        changed |= ui
            .add(
                egui::Slider::new(&mut self.settings.magnifier_size, MIN_SIZE..=MAX_SIZE)
                    .suffix(" pt")
                    .text("Lens size"),
            )
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut self.settings.magnifier_zoom, MIN_ZOOM..=MAX_ZOOM)
                    .suffix("×")
                    .text("Enlargement"),
            )
            .on_hover_text("While holding the lens: Ctrl + mouse wheel changes it.")
            .changed();
        changed |= ui
            .checkbox(&mut self.settings.magnifier_round, "Round lens")
            .changed();

        ui.separator();
        ui.heading("Rendering quality");
        let mut quality_changed = false;
        quality_changed |= ui
            .checkbox(
                &mut self.settings.high_quality_zoom,
                "High-quality zoom (sharpen once zooming stops)",
            )
            .changed();
        quality_changed |= ui
            .checkbox(
                &mut self.settings.fine_stroke_preservation,
                "Preserve fine strokes (render finer when zoomed out)",
            )
            .changed();
        quality_changed |= ui
            .checkbox(
                &mut self.settings.smart_prefetch,
                "Prefetch pages next to the reading position",
            )
            .changed();
        changed |= quality_changed;
        changed
    }
}
