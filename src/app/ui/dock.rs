//! The floating reading dock at the bottom of the document view.
//!
//! It replaces the old second toolbar row, the appearance strip and the page
//! badge: sidebar and hand toggles, page navigation, zoom with the fit and
//! preset menu, and the appearance (colour mode) panel. While the document is
//! being scrolled it shrinks to the page position so it covers less of the page.

use crate::app::*;

const DOCK_HEIGHT: f32 = 48.0;
const DOCK_BOTTOM_GAP: f32 = 18.0;
/// The dock stays compact this long after the last scroll.
const COMPACT_AFTER_SCROLL: Duration = Duration::from_millis(1200);
/// Moving the pointer this close to the dock expands it again.
const DOCK_HOT_ZONE: f32 = 110.0;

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
        if self.page_count == 0 {
            return;
        }
        let p = self.palette();
        let now = Instant::now();
        let pointer = ctx.input(|input| input.pointer.hover_pos());
        let scrolled = ctx.input(|input| {
            input.raw_scroll_delta != Vec2::ZERO || input.smooth_scroll_delta != Vec2::ZERO
        });
        if scrolled && pointer.is_some_and(|pos| viewport.contains(pos)) {
            self.last_document_scroll = Some(now);
        }
        let near_dock = pointer.is_some_and(|pos| {
            viewport.contains(pos) && pos.y >= viewport.bottom() - DOCK_HOT_ZONE
        });
        let recently_scrolled = self
            .last_document_scroll
            .is_some_and(|at| now.duration_since(at) < COMPACT_AFTER_SCROLL);
        let compact =
            self.presentation_mode || (recently_scrolled && !near_dock && !self.appearance_open);
        if recently_scrolled {
            let remaining = COMPACT_AFTER_SCROLL.saturating_sub(
                self.last_document_scroll
                    .map(|at| now.duration_since(at))
                    .unwrap_or_default(),
            );
            ctx.request_repaint_after(remaining + Duration::from_millis(16));
        }

        let anchor = egui::pos2(viewport.center().x, viewport.bottom() - DOCK_BOTTOM_GAP);
        let frame = egui::Frame::none()
            .fill(Color32::from_rgba_unmultiplied(
                p.card.r(),
                p.card.g(),
                p.card.b(),
                236,
            ))
            .stroke(egui::Stroke::new(1.0_f32, p.stroke))
            .rounding(egui::Rounding::same(DOCK_HEIGHT / 2.0))
            .shadow(egui::epaint::Shadow {
                offset: Vec2::new(0.0, 12.0),
                blur: 32.0,
                spread: 0.0,
                color: Color32::from_black_alpha(140),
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
                    });
                });
            });

        if let Some(button) = appearance_button {
            self.appearance_panel(ctx, &p, button, area.response.rect);
        } else {
            self.appearance_open = false;
        }
    }

    fn dock_tools(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let sidebar_hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::ToggleSidebar);
        let hand_hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::ToggleHandTool);
        if labelled_icon_button(ui, p, Icon::Sidebar, "Sidebar", self.settings.show_sidebar)
            .on_hover_text(format!("Show or hide the sidebar · {sidebar_hint}"))
            .clicked()
        {
            self.settings.show_sidebar = !self.settings.show_sidebar;
        }
        if labelled_icon_button(ui, p, Icon::Hand, "Hand", self.hand_tool)
            .on_hover_text(format!(
                "Hand tool: drag to pan · {hand_hint}, or hold Space"
            ))
            .clicked()
        {
            self.hand_tool = !self.hand_tool;
        }
    }

    fn dock_pages(&mut self, ui: &mut egui::Ui, p: &Palette, compact: bool) {
        let size = Vec2::new(28.0, 32.0);
        let can_go_back = self.page_index > 0;
        let can_go_forward = self.page_index + 1 < self.page_count;
        let back = ui
            .add_enabled_ui(can_go_back, |ui| {
                icon_button(ui, p, Icon::ChevronLeft, size, false, "Previous page")
            })
            .inner;
        if back.clicked() {
            self.previous_page();
        }
        let mut page_number = self.page_index + 1;
        let changed = ui
            .scope(|ui| {
                ui.style_mut().override_font_id = Some(mono(13.0));
                ui.visuals_mut().override_text_color = Some(p.accent);
                ui.visuals_mut().widgets.inactive.weak_bg_fill = p.field;
                ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, p.stroke);
                let width = if compact { 40.0 } else { 46.0 };
                ui.add_sized(
                    [width, 26.0],
                    egui::DragValue::new(&mut page_number)
                        .range(1..=self.page_count.max(1))
                        .speed(0.25),
                )
                .on_hover_text("Page number: type or drag")
                .changed()
            })
            .inner;
        if changed {
            self.go_to_page(page_number.saturating_sub(1));
        }
        ui.label(
            egui::RichText::new(format!("/ {}", self.page_count))
                .font(mono(13.0))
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
                    .font(mono(13.0))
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
                        .selectable_label(selected, egui::RichText::new(label).font(mono(13.0)))
                        .clicked()
                    {
                        self.set_manual_zoom(zoom);
                    }
                }
            },
        );
    }

    fn dock_appearance_button(&mut self, ui: &mut egui::Ui, p: &Palette) -> egui::Response {
        let title = format!("Appearance: {}", self.settings.color_mode.label());
        let title_galley =
            ui.painter()
                .layout_no_wrap(title, egui::FontId::proportional(13.0), p.text);
        let detail = if self.settings.preserve_color_pixels {
            "Preserve saturated colors"
        } else {
            "Saturated colors recolored"
        };
        let detail_galley = ui.painter().layout_no_wrap(
            detail.to_owned(),
            egui::FontId::proportional(11.0),
            p.text_muted,
        );
        let detail_indent = if self.settings.preserve_color_pixels {
            15.0
        } else {
            0.0
        };
        let width =
            (title_galley.size().x + 18.0).max(detail_galley.size().x + detail_indent) + 24.0;
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 36.0), egui::Sense::click());
        if response.hovered() || self.appearance_open {
            ui.painter().rect_filled(rect, 18.0, p.hover);
        }
        let top = rect.top() + 3.0;
        let title_width = title_galley.size().x;
        ui.painter()
            .galley(egui::pos2(rect.left() + 12.0, top), title_galley, p.text);
        paint_icon(
            ui.painter(),
            Rect::from_min_size(
                egui::pos2(rect.left() + 16.0 + title_width, top + 2.0),
                Vec2::splat(12.0),
            ),
            Icon::ChevronDown,
            p.text_muted,
        );
        if self.settings.preserve_color_pixels {
            paint_icon(
                ui.painter(),
                Rect::from_min_size(
                    egui::pos2(rect.left() + 11.0, top + 19.0),
                    Vec2::splat(12.0),
                ),
                Icon::Check,
                p.accent,
            );
        }
        ui.painter().galley(
            egui::pos2(rect.left() + 12.0 + detail_indent, top + 18.0),
            detail_galley,
            p.text_muted,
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
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), egui::FontId::proportional(13.0), p.text);
    let size = Vec2::new(galley.size().x + 34.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 8.0, p.raised);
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
    );
    response
}

/// Icon plus label, for the dock's Sidebar and Hand toggles.
fn labelled_icon_button(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(12.5),
        p.text_soft,
    );
    let size = Vec2::new(galley.size().x + 38.0, 32.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if selected {
        p.hover
    } else if response.hovered() {
        p.raised
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 16.0, fill);
    let color = if selected { p.text } else { p.text_soft };
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 18.0, rect.center().y),
            Vec2::splat(16.0),
        ),
        icon,
        if selected { p.accent } else { color },
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response
}
