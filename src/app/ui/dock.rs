//! The floating reading dock at the bottom of the document view.
//!
//! It replaces the old second toolbar row, the appearance strip and the page
//! badge: pointer tools, page navigation, zoom with the fit and preset menu,
//! and the appearance (colour mode) panel. The user can collapse it to page
//! navigation, and from there move it into the sidebar rail; both are
//! remembered.

use crate::app::*;

const DOCK_HEIGHT: f32 = 48.0;
const DOCK_BOTTOM_GAP: f32 = 18.0;

const ZOOM_PRESETS: [(&str, f32); 8] = [
    ("50%", 0.5),
    ("75%", 0.75),
    ("100%", 1.0),
    ("125%", 1.25),
    ("150%", 1.5),
    ("200%", 2.0),
    ("300%", 3.0),
    ("400%", 4.0),
];

impl DdPdfApp {
    fn zoom_mode_label(&self) -> &'static str {
        if self.settings.fit_width {
            "Fit Width"
        } else if self.settings.fit_height {
            "Fit Height"
        } else if self.settings.fit_page {
            "Fit Page"
        } else {
            "Zoom"
        }
    }

    fn set_manual_zoom(&mut self, zoom: f32) {
        self.settings.zoom = zoom.clamp(0.25, 5.0);
        self.settings.fit_width = false;
        self.settings.fit_page = false;
        self.settings.fit_height = false;
    }

    pub(in crate::app) fn reading_dock(&mut self, ctx: &egui::Context, viewport: Rect) {
        if self.page_count == 0 || self.dock_in_sidebar() {
            return;
        }
        let p = self.palette();
        // Only the user collapses the dock; scrolling leaves it as it is.
        let collapsed = self.settings.dock_collapsed;
        let compact = self.presentation_mode || collapsed;

        let anchor = egui::pos2(viewport.center().x, viewport.bottom() - DOCK_BOTTOM_GAP);
        let dock_alpha = if p.classic { 255 } else { 236 };
        let frame = egui::Frame::none()
            .fill(Color32::from_rgba_unmultiplied(
                p.card.r(),
                p.card.g(),
                p.card.b(),
                dock_alpha,
            ))
            .stroke(egui::Stroke::new(1.0_f32, p.stroke))
            .rounding(egui::Rounding::same(if p.classic {
                0.0
            } else {
                DOCK_HEIGHT / 2.0
            }))
            .shadow(if p.classic {
                egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 0.0),
                    blur: 0.0,
                    spread: 0.0,
                    color: Color32::TRANSPARENT,
                }
            } else {
                egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 12.0),
                    blur: 32.0,
                    spread: 0.0,
                    color: Color32::from_black_alpha(140),
                }
            })
            .inner_margin(egui::Margin::symmetric(10.0, 6.0));

        let mut appearance_button = None;
        let area = egui::Area::new(egui::Id::new("reading_dock"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .interactable(!self.presentation_mode)
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_height(DOCK_HEIGHT - 12.0);
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if !compact {
                            self.dock_tools(ui, &p);
                            divider(ui, &p, 22.0);
                        }
                        self.dock_pages(ui, &p, compact);
                        if !compact {
                            divider(ui, &p, 22.0);
                            self.dock_zoom(ui, &p);
                            divider(ui, &p, 22.0);
                            appearance_button = Some(self.dock_appearance_button(ui, &p));
                        }
                        if !self.presentation_mode {
                            divider(ui, &p, 22.0);
                            if collapsed
                                && self.settings.show_sidebar
                                && icon_button(
                                    ui,
                                    &p,
                                    Icon::PanelClose,
                                    Vec2::new(28.0, 30.0),
                                    false,
                                    "Move the page controls into the sidebar",
                                )
                                .clicked()
                            {
                                self.settings.dock_in_sidebar = true;
                            }
                            let (icon, tip) = if collapsed {
                                (Icon::Grow, "Expand the dock")
                            } else {
                                (Icon::Shrink, "Collapse the dock to page navigation")
                            };
                            if icon_button(ui, &p, icon, Vec2::new(28.0, 30.0), false, tip)
                                .clicked()
                            {
                                self.settings.dock_collapsed = !collapsed;
                            }
                        }
                    });
                });
            });

        if let Some(button) = appearance_button {
            self.appearance_panel(ctx, &p, button, area.response.rect);
        } else {
            self.appearance_open = false;
        }
    }

    /// Pointer tools as a switch: select text, drag to pan, or hold to magnify.
    fn dock_tools(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let hand_hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::ToggleHandTool);
        let lens_hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::ToggleMagnifier);
        let size = Vec2::new(32.0, 30.0);
        let (tray, _) =
            ui.allocate_exact_size(Vec2::new(size.x * 3.0 + 10.0, 36.0), egui::Sense::hover());
        ui.painter().rect(
            tray,
            if p.classic { p.control_rounding } else { 12.0 },
            p.field,
            egui::Stroke::new(1.0_f32, p.stroke),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(tray.shrink(3.0)), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal_centered(|ui| {
                let selecting = !self.hand_tool && !self.magnifier_tool;
                if icon_button(ui, p, Icon::Pointer, size, selecting, "Select text").clicked() {
                    self.hand_tool = false;
                    self.magnifier_tool = false;
                }
                let hand_tip = format!("Hand: drag to pan · {hand_hint}, or hold Space");
                if icon_button(ui, p, Icon::Hand, size, self.hand_tool, &hand_tip).clicked() {
                    self.hand_tool = true;
                    self.magnifier_tool = false;
                }
                let lens_tip =
                    format!("Magnifier: hold the mouse button on the page · {lens_hint}");
                if icon_button(ui, p, Icon::Magnifier, size, self.magnifier_tool, &lens_tip)
                    .clicked()
                {
                    self.magnifier_tool = true;
                    self.hand_tool = false;
                }
            });
        });
    }

    fn dock_pages(&mut self, ui: &mut egui::Ui, p: &Palette, compact: bool) {
        let size = Vec2::new(28.0, 32.0);
        let can_go_back = self.current_slot() > 0;
        let can_go_forward = self.current_slot() + 1 < self.slot_count();
        let back = ui
            .add_enabled_ui(can_go_back, |ui| {
                icon_button(ui, p, Icon::ChevronLeft, size, false, "Previous page")
            })
            .inner;
        if back.clicked() {
            self.previous_page();
        }
        // The page box shows the label of the view ("iii", "12L") and takes
        // a label or a number.
        let field_id = egui::Id::new("dock_page_field");
        if !ui.memory(|memory| memory.has_focus(field_id)) {
            self.page_field = self.view_label(self.current_slot());
        }
        let response = ui
            .scope(|ui| {
                ui.style_mut().override_font_id = Some(compact_font(p, 13.0));
                ui.visuals_mut().override_text_color = Some(p.text);
                let widgets = &mut ui.visuals_mut().widgets;
                widgets.inactive.weak_bg_fill = p.page_field;
                widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, p.stroke_strong);
                widgets.hovered.weak_bg_fill = p.page_field;
                widgets.active.weak_bg_fill = p.page_field;
                let width = if compact { 48.0 } else { 56.0 };
                ui.add_sized(
                    [width, 26.0],
                    egui::TextEdit::singleline(&mut self.page_field)
                        .id(field_id)
                        .horizontal_align(egui::Align::Center)
                        .vertical_align(egui::Align::Center),
                )
                .on_hover_text("Page: type a number or a label such as iii or 12L, then Enter")
            })
            .inner;
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            let text = self.page_field.clone();
            if !self.go_to_label(&text) {
                self.status = format!("No page \"{}\"", text.trim());
            }
        }
        ui.label(
            egui::RichText::new(format!("/ {}", self.page_count))
                .font(compact_font(p, 13.0))
                .color(p.text_muted),
        );
        let forward = ui
            .add_enabled_ui(can_go_forward, |ui| {
                icon_button(ui, p, Icon::ChevronRight, size, false, "Next page")
            })
            .inner;
        if forward.clicked() {
            self.next_page();
        }
    }

    fn dock_zoom(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let size = Vec2::new(28.0, 32.0);
        if icon_button(ui, p, Icon::Minus, size, false, "Zoom out").clicked() {
            self.set_manual_zoom(self.settings.zoom / 1.15);
        }
        let fitting = self.settings.fit_width || self.settings.fit_page || self.settings.fit_height;
        if !fitting {
            ui.label(
                egui::RichText::new(format!("{:.0}%", self.settings.zoom * 100.0))
                    .font(compact_font(p, 13.0))
                    .color(p.text),
            );
        }
        if icon_button(ui, p, Icon::Plus, size, false, "Zoom in").clicked() {
            self.set_manual_zoom(self.settings.zoom * 1.15);
        }
        let hint = |action| shortcut_hint(&self.settings.shortcuts, action);
        let (fit_page, fit_width, fit_content, fit_height) = (
            hint(ShortcutAction::FitPage),
            hint(ShortcutAction::FitWidth),
            hint(ShortcutAction::FitContent),
            hint(ShortcutAction::FitHeight),
        );
        let button =
            chevron_button(ui, p, self.zoom_mode_label()).on_hover_text("Fit and zoom presets");
        let popup_id = egui::Id::new("dock_zoom_menu");
        if button.clicked() {
            ui.memory_mut(|memory| memory.toggle_popup(popup_id));
        }
        egui::popup::popup_above_or_below_widget(
            ui,
            popup_id,
            &button,
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(190.0);
                if ui
                    .selectable_label(
                        self.settings.fit_page && !self.settings.fit_width,
                        format!("Fit Page     {fit_page}"),
                    )
                    .clicked()
                {
                    self.settings.fit_page = true;
                    self.settings.fit_width = false;
                    self.settings.fit_height = false;
                }
                if ui
                    .selectable_label(
                        self.settings.fit_width,
                        format!("Fit Width     {fit_width}"),
                    )
                    .clicked()
                {
                    self.settings.fit_page = false;
                    self.settings.fit_width = true;
                    self.settings.fit_height = false;
                }
                if ui
                    .button(format!("Fit Content     {fit_content}"))
                    .clicked()
                {
                    self.settings.fit_page = true;
                    self.settings.fit_width = false;
                    self.settings.fit_height = false;
                }
                if ui
                    .selectable_label(
                        self.settings.fit_height,
                        format!("Fit Height     {fit_height}"),
                    )
                    .clicked()
                {
                    self.settings.fit_page = false;
                    self.settings.fit_width = false;
                    self.settings.fit_height = true;
                }
                ui.separator();
                for (label, zoom) in ZOOM_PRESETS {
                    let selected = !(self.settings.fit_width
                        || self.settings.fit_page
                        || self.settings.fit_height)
                        && (self.settings.zoom - zoom).abs() < 0.001;
                    if ui
                        .selectable_label(
                            selected,
                            egui::RichText::new(label).font(compact_font(p, 13.0)),
                        )
                        .clicked()
                    {
                        self.set_manual_zoom(zoom);
                    }
                }
            },
        );
    }

    fn dock_appearance_button(&mut self, ui: &mut egui::Ui, p: &Palette) -> egui::Response {
        // One line: the saturated-colours switch lives in the panel it opens.
        let title = format!("Appearance: {}", self.settings.color_mode.label());
        let title_galley = ui
            .painter()
            .layout_no_wrap(title, text_font(p, 13.0), p.text);
        let title_size = title_galley.size();
        let width = title_size.x + 18.0 + 24.0;
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), egui::Sense::click());
        if p.classic {
            paint_classic_control(
                ui.painter(),
                p,
                rect,
                response.hovered(),
                response.is_pointer_button_down_on(),
                self.appearance_open,
            );
        } else if response.hovered() || self.appearance_open {
            ui.painter().rect_filled(rect, 0.0, p.hover);
        }
        let text_pos = egui::pos2(rect.left() + 12.0, rect.center().y - title_size.y / 2.0);
        ui.painter().galley(text_pos, title_galley, p.text);
        paint_icon(
            ui.painter(),
            Rect::from_center_size(
                egui::pos2(text_pos.x + title_size.x + 10.0, rect.center().y),
                Vec2::splat(12.0),
            ),
            Icon::ChevronDown,
            p.text_muted,
            p.classic,
        );
        if response.clicked() {
            self.appearance_open = !self.appearance_open;
        }
        response.on_hover_text("Display-only recoloring · the PDF file is not changed")
    }

    /// The appearance panel opened from the dock. It is an area of its own
    /// (not an egui menu) so the colour pickers inside it can open their own
    /// popups without closing it.
    fn appearance_panel(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        button: egui::Response,
        dock: Rect,
    ) {
        if !self.appearance_open {
            return;
        }
        let mut changed = false;
        let panel = egui::Area::new(egui::Id::new("appearance_panel"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(button.rect.left() - 6.0, dock.top() - 8.0))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.set_min_width(230.0);
                        ui.label(egui::RichText::new("Appearance").strong().color(p.text));
                        ui.add_space(2.0);
                        for mode in ColorMode::ALL {
                            changed |= ui
                                .selectable_value(&mut self.settings.color_mode, mode, mode.label())
                                .changed();
                        }
                        if self.settings.color_mode == ColorMode::Custom {
                            ui.horizontal(|ui| {
                                ui.add_space(14.0);
                                ui.label(egui::RichText::new("Text").color(p.text_muted));
                                changed |= egui::color_picker::color_edit_button_srgb(
                                    ui,
                                    &mut self.settings.custom_text_rgb,
                                )
                                .changed();
                                ui.add_space(8.0);
                                ui.label(egui::RichText::new("Page").color(p.text_muted));
                                changed |= egui::color_picker::color_edit_button_srgb(
                                    ui,
                                    &mut self.settings.custom_background_rgb,
                                )
                                .changed();
                            });
                        }
                        ui.separator();
                        changed |= ui
                            .checkbox(
                                &mut self.settings.preserve_color_pixels,
                                "Preserve saturated colors",
                            )
                            .changed();
                        ui.label(
                            egui::RichText::new(
                                "Display-only recoloring · source PDF is unchanged",
                            )
                            .size(11.0)
                            .color(p.text_muted),
                        );
                    });
            });
        if changed {
            self.invalidate_render_cache();
        }

        // Close on Escape or a click outside the panel, the dock button and any
        // colour picker the panel opened.
        let clicked_outside = ctx.input(|input| {
            input.pointer.any_pressed()
                && input.pointer.interact_pos().is_some_and(|pos| {
                    !panel.response.rect.contains(pos) && !button.rect.contains(pos)
                })
        });
        let picker_open = ctx.memory(|memory| memory.any_popup_open());
        if ctx.input(|input| input.key_pressed(egui::Key::Escape))
            || (clicked_outside && !picker_open)
        {
            self.appearance_open = false;
        }
    }
}

/// A text button with a painted chevron, for menus opened from the dock.
fn chevron_button(ui: &mut egui::Ui, p: &Palette, label: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), text_font(p, 13.0), p.text);
    let size = Vec2::new(galley.size().x + 34.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if p.classic {
        paint_classic_control(
            ui.painter(),
            p,
            rect,
            response.hovered(),
            response.is_pointer_button_down_on(),
            false,
        );
    } else if response.hovered() {
        ui.painter().rect_filled(rect, p.control_rounding, p.raised);
    }
    let text_width = galley.size().x;
    ui.painter().galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        p.text,
    );
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 18.0 + text_width, rect.center().y),
            Vec2::splat(12.0),
        ),
        Icon::ChevronDown,
        p.text_muted,
        p.classic,
    );
    response
}
