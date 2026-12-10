//! The custom title row: logo, document tabs, new-tab button and window controls.
//!
//! The native title bar is turned off (see `main.rs`), so this row also moves
//! the window (drag on empty space), toggles maximise (double-click) and
//! carries the minimise / maximise / close buttons.

use crate::app::*;

pub(in crate::app) const TITLE_BAR_HEIGHT: f32 = 36.0;
const TAB_HEIGHT: f32 = 30.0;
const TAB_MIN_WIDTH: f32 = 96.0;
const TAB_MAX_WIDTH: f32 = 220.0;
const TAB_TEXT_PADDING: f32 = 14.0;
const TAB_CLOSE_SIZE: f32 = 20.0;
const WINDOW_BUTTON_WIDTH: f32 = 46.0;
const NEW_TAB_SIZE: f32 = 24.0;
const OVERFLOW_WIDTH: f32 = 40.0;
/// Empty title-bar space always left for dragging the window.
const MIN_DRAG_WIDTH: f32 = 56.0;

/// Which tabs fit in `available` width. The active tab is always shown; the
/// rest keep their order and the ones that do not fit go to the overflow list.
pub(in crate::app) fn visible_tabs(
    widths: &[f32],
    active: Option<usize>,
    available: f32,
    overflow_width: f32,
) -> (Vec<usize>, Vec<usize>) {
    let total: f32 = widths.iter().sum();
    if total <= available {
        return ((0..widths.len()).collect(), Vec::new());
    }
    let budget = (available - overflow_width).max(0.0);
    let mut shown = Vec::new();
    let mut used = 0.0;
    for (index, width) in widths.iter().enumerate() {
        if used + width > budget {
            break;
        }
        used += width;
        shown.push(index);
    }
    if let Some(active) = active.filter(|active| *active < widths.len()) {
        if !shown.contains(&active) {
            while !shown.is_empty() && used + widths[active] > budget {
                if let Some(last) = shown.pop() {
                    used -= widths[last];
                }
            }
            shown.push(active);
        }
    }
    let hidden = (0..widths.len())
        .filter(|index| !shown.contains(index))
        .collect();
    (shown, hidden)
}

fn elided_galley(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.fonts(|fonts| fonts.layout_job(job))
}

impl DdPdfApp {
    fn tab_font(&self) -> egui::FontId {
        let p = self.palette();
        if p.classic {
            text_font(&p, 13.0)
        } else if self.settings.use_system_filename_font && self.system_filename_font_available {
            egui::FontId::new(13.0, egui::FontFamily::Name("ddpdf_system_filename".into()))
        } else {
            egui::FontId::proportional(13.0)
        }
    }

    pub(in crate::app) fn title_bar(&mut self, ctx: &egui::Context) {
        let p = self.palette();
        let mut close_tab_index: Option<usize> = None;
        let mut activate_index: Option<usize> = None;
        let mut open_dialog = false;

        egui::TopBottomPanel::top("title_bar")
            .exact_height(TITLE_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(p.title_bar))
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                let controls = Rect::from_min_max(
                    egui::pos2(bar.right() - WINDOW_BUTTON_WIDTH * 3.0, bar.top()),
                    bar.right_bottom(),
                );

                // Logo and name. Also a drag handle.
                let logo = Rect::from_center_size(
                    egui::pos2(bar.left() + 20.0, bar.center().y),
                    Vec2::splat(16.0),
                );
                ui.painter().image(
                    self.dragon_logo.id(),
                    logo,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                let name =
                    ui.painter()
                        .layout_no_wrap("DDpdf".to_owned(), text_font(&p, 13.0), p.text);
                let name_pos = egui::pos2(logo.right() + 8.0, bar.center().y - name.size().y / 2.0);
                let brand_right = name_pos.x + name.size().x + 16.0;
                ui.painter().galley(name_pos, name, p.text);
                let brand =
                    Rect::from_min_max(bar.left_top(), egui::pos2(brand_right, bar.bottom()));
                self.window_drag_area(ui, ctx, brand, "title_brand_drag");

                // Tabs, bottom-aligned so the active one joins the canvas below.
                let font = self.tab_font();
                let tabs_left = brand_right;
                let tabs_right = controls.left() - MIN_DRAG_WIDTH - NEW_TAB_SIZE - 8.0;
                let widths: Vec<f32> = self
                    .tabs
                    .iter()
                    .map(|tab| {
                        let text =
                            ui.painter()
                                .layout_no_wrap(tab.name.clone(), font.clone(), p.text);
                        (text.size().x + TAB_TEXT_PADDING + 8.0 + TAB_CLOSE_SIZE + 6.0)
                            .clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH)
                    })
                    .collect();
                let (shown, hidden) = visible_tabs(
                    &widths,
                    self.active_tab,
                    (tabs_right - tabs_left).max(0.0),
                    OVERFLOW_WIDTH,
                );

                let mut x = tabs_left;
                // Classic tabs sit on the bar's bottom edge; Modern tabs are pills
                // centred in the bar, so the name is centred in the pill.
                let tab_top = if p.classic {
                    bar.bottom() - TAB_HEIGHT
                } else {
                    bar.center().y - TAB_HEIGHT / 2.0
                };
                for index in shown.iter().copied() {
                    let rect = Rect::from_min_size(
                        egui::pos2(x, tab_top),
                        Vec2::new(widths[index], TAB_HEIGHT),
                    );
                    x += widths[index] + 2.0;
                    let active = self.active_tab == Some(index);
                    let tab_name = self.tabs[index].name.clone();
                    let response = ui
                        .interact(
                            rect,
                            egui::Id::new(("doc_tab", index)),
                            egui::Sense::click(),
                        )
                        .on_hover_text(&tab_name);
                    let close_rect = Rect::from_center_size(
                        egui::pos2(rect.right() - 6.0 - TAB_CLOSE_SIZE / 2.0, rect.center().y),
                        Vec2::splat(TAB_CLOSE_SIZE),
                    );
                    let close = ui
                        .interact(
                            close_rect,
                            egui::Id::new(("doc_tab_close", index)),
                            egui::Sense::click(),
                        )
                        .on_hover_text("Close tab");

                    let painter = ui.painter();
                    if active && !p.classic {
                        // A rounded pill like the web bar's controls, with a
                        // short crimson line under the name.
                        let pill = tab_pill(rect, bar);
                        painter.add(squircle(pill, p.card, egui::Stroke::new(1.0_f32, p.stroke)));
                    } else if active {
                        let shape = egui::Rounding {
                            nw: if p.classic { 0.0 } else { 10.0 },
                            ne: if p.classic { 0.0 } else { 10.0 },
                            sw: 0.0,
                            se: 0.0,
                        };
                        painter.rect_filled(rect, shape, p.canvas);
                        painter.rect_stroke(rect, shape, egui::Stroke::new(1.0_f32, p.stroke));
                        // Cover the stroke's bottom edge so the tab joins the canvas.
                        painter.hline(
                            rect.x_range().shrink(1.0),
                            rect.bottom(),
                            egui::Stroke::new(2.0_f32, p.canvas),
                        );
                        painter.hline(
                            rect.x_range().shrink(if p.classic { 1.0 } else { 8.0 }),
                            rect.top() + 1.0,
                            egui::Stroke::new(if p.classic { 1.0_f32 } else { 2.0_f32 }, p.accent),
                        );
                    } else if p.classic {
                        // Old-style document tabs: every tab is a rectangular,
                        // bordered control instead of a floating rounded pill.
                        painter.rect(
                            rect.shrink2(Vec2::new(0.0, 1.0)),
                            0.0,
                            if response.hovered() {
                                p.hover
                            } else {
                                p.raised
                            },
                            egui::Stroke::new(
                                1.0_f32,
                                if response.hovered() {
                                    p.stroke_strong
                                } else {
                                    p.stroke
                                },
                            ),
                        );
                    } else {
                        if response.hovered() {
                            painter.add(squircle(
                                tab_pill(rect, bar),
                                p.raised,
                                egui::Stroke::NONE,
                            ));
                        }
                    }
                    let text_color = if active { p.text } else { p.text_muted };
                    let text_width = close_rect.left() - rect.left() - TAB_TEXT_PADDING - 6.0;
                    let galley = elided_galley(ui, &tab_name, font.clone(), text_color, text_width);
                    painter.galley(
                        egui::pos2(
                            rect.left() + TAB_TEXT_PADDING,
                            rect.center().y - galley.size().y / 2.0,
                        ),
                        galley,
                        text_color,
                    );
                    if p.classic && (active || close.hovered()) {
                        paint_classic_control(
                            ui.painter(),
                            &p,
                            close_rect,
                            close.hovered(),
                            close.is_pointer_button_down_on(),
                            close.hovered(),
                        );
                    } else if close.hovered() {
                        painter.rect_filled(close_rect, 0.0, p.hover);
                    }
                    if active || response.hovered() || close.hovered() {
                        paint_icon(
                            painter,
                            close_rect.shrink(4.5),
                            Icon::Close,
                            if close.hovered() {
                                p.text
                            } else {
                                p.text_muted
                            },
                            p.classic,
                        );
                    }

                    if close.clicked() || response.middle_clicked() {
                        close_tab_index = Some(index);
                    } else if response.clicked() {
                        activate_index = Some(index);
                    }
                }

                // "+N": tabs that did not fit.
                if !hidden.is_empty() {
                    let rect = Rect::from_min_size(
                        egui::pos2(x + 4.0, tab_top + (TAB_HEIGHT - 22.0) / 2.0),
                        Vec2::new(OVERFLOW_WIDTH - 8.0, 22.0),
                    );
                    x = rect.right() + 4.0;
                    let response = ui
                        .interact(
                            rect,
                            egui::Id::new("doc_tab_overflow"),
                            egui::Sense::click(),
                        )
                        .on_hover_text(format!("{} more tabs", hidden.len()));
                    let painter = ui.painter();
                    painter.rect(
                        rect,
                        if p.classic { 0.0 } else { 7.0 },
                        if p.classic {
                            if response.hovered() {
                                p.hover
                            } else {
                                p.raised
                            }
                        } else if response.hovered() {
                            p.raised
                        } else {
                            Color32::TRANSPARENT
                        },
                        egui::Stroke::new(1.0_f32, p.stroke_strong),
                    );
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("+{}", hidden.len()),
                        compact_font(&p, 11.5),
                        p.text_soft,
                    );
                    let popup_id = egui::Id::new("doc_tab_overflow_popup");
                    if response.clicked() {
                        ui.memory_mut(|memory| memory.toggle_popup(popup_id));
                    }
                    egui::popup::popup_below_widget(
                        ui,
                        popup_id,
                        &response,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_min_width(220.0);
                            for index in hidden.iter().copied() {
                                let label = self.filename_text(self.tabs[index].name.clone(), 13.0);
                                if ui.selectable_label(false, label).clicked() {
                                    activate_index = Some(index);
                                }
                            }
                        },
                    );
                }

                // "+": open a document in a new tab, centred on the tabs' close buttons.
                let plus = Rect::from_min_size(
                    egui::pos2(x + 4.0, tab_top + (TAB_HEIGHT - NEW_TAB_SIZE) / 2.0),
                    Vec2::splat(NEW_TAB_SIZE),
                );
                let plus_response = ui
                    .interact(plus, egui::Id::new("doc_tab_new"), egui::Sense::click())
                    .on_hover_text("Open a document in a new tab");
                if p.classic {
                    paint_classic_control(
                        ui.painter(),
                        &p,
                        plus,
                        plus_response.hovered(),
                        plus_response.is_pointer_button_down_on(),
                        false,
                    );
                } else if plus_response.hovered() {
                    ui.painter().rect_filled(plus, 0.0, p.raised);
                }
                paint_icon(
                    ui.painter(),
                    plus.shrink(5.0),
                    Icon::Plus,
                    p.text_muted,
                    p.classic,
                );
                if plus_response.clicked() {
                    open_dialog = true;
                }

                // Everything between the tabs and the window buttons drags the window.
                let drag = Rect::from_min_max(
                    egui::pos2(plus.right() + 4.0, bar.top()),
                    egui::pos2(controls.left(), bar.bottom()),
                );
                self.window_drag_area(ui, ctx, drag, "title_drag");
                self.window_controls(ui, ctx, controls, &p);
            });

        if let Some(index) = close_tab_index {
            self.close_tab(index);
        } else if let Some(index) = activate_index {
            self.activate_tab(index);
        }
        if open_dialog {
            self.open_dialog();
        }
    }

    fn window_drag_area(&self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect, id: &str) {
        if rect.width() <= 0.0 {
            return;
        }
        let response = ui.interact(rect, egui::Id::new(id), egui::Sense::click_and_drag());
        if response.double_clicked() {
            let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if response.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    fn window_controls(&self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect, p: &Palette) {
        let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        let buttons = [
            (Icon::Minimize, "Minimize"),
            (
                if maximized {
                    Icon::Restore
                } else {
                    Icon::Maximize
                },
                if maximized { "Restore" } else { "Maximize" },
            ),
            (Icon::Close, "Close"),
        ];
        for (slot, (icon, label)) in buttons.iter().enumerate() {
            let button = Rect::from_min_size(
                egui::pos2(rect.left() + slot as f32 * WINDOW_BUTTON_WIDTH, rect.top()),
                Vec2::new(WINDOW_BUTTON_WIDTH, rect.height()),
            );
            let response = ui
                .interact(
                    button,
                    egui::Id::new(("window_button", slot)),
                    egui::Sense::click(),
                )
                .on_hover_text(*label);
            let is_close = *icon == Icon::Close;
            let close_hover = response.hovered() && is_close;
            let danger_fill = if p.classic {
                Color32::from_rgb(0x8D, 0x3B, 0x38)
            } else {
                Color32::from_rgb(0xC4, 0x2B, 0x1C)
            };
            let (fill, color) = match (response.hovered(), is_close) {
                (true, true) => (danger_fill, Color32::WHITE),
                (true, false) => (p.hover, p.text),
                _ if p.classic => (p.raised, p.text_soft),
                _ => (Color32::TRANSPARENT, p.text_soft),
            };
            if p.classic {
                ui.painter().rect(
                    button,
                    0.0,
                    fill,
                    egui::Stroke::new(
                        1.0_f32,
                        if close_hover {
                            p.danger
                        } else if response.hovered() {
                            p.stroke_strong
                        } else {
                            p.stroke
                        },
                    ),
                );
            } else {
                ui.painter().rect_filled(button, 0.0, fill);
            }
            paint_icon(
                ui.painter(),
                Rect::from_center_size(button.center(), Vec2::splat(13.0)),
                *icon,
                color,
                p.classic,
            );
            if response.clicked() {
                let command = match icon {
                    Icon::Minimize => egui::ViewportCommand::Minimized(true),
                    Icon::Close => egui::ViewportCommand::Close,
                    _ => egui::ViewportCommand::Maximized(!maximized),
                };
                ctx.send_viewport_cmd(command);
            }
        }
    }

    /// Lets the borderless window be resized from its edges.
    pub(in crate::app) fn window_resize_edges(&self, ctx: &egui::Context) {
        let (maximized, fullscreen) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.maximized.unwrap_or(false),
                viewport.fullscreen.unwrap_or(false),
            )
        });
        if maximized || fullscreen {
            return;
        }
        let screen = ctx.screen_rect();
        let Some(pointer) = ctx.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        const EDGE: f32 = 5.0;
        let left = pointer.x <= screen.left() + EDGE;
        let right = pointer.x >= screen.right() - EDGE;
        let top = pointer.y <= screen.top() + EDGE;
        let bottom = pointer.y >= screen.bottom() - EDGE;
        use egui::viewport::ResizeDirection as Dir;
        let direction = match (left, right, top, bottom) {
            (true, _, true, _) => Dir::NorthWest,
            (_, true, true, _) => Dir::NorthEast,
            (true, _, _, true) => Dir::SouthWest,
            (_, true, _, true) => Dir::SouthEast,
            (true, _, _, _) => Dir::West,
            (_, true, _, _) => Dir::East,
            (_, _, true, _) => Dir::North,
            (_, _, _, true) => Dir::South,
            _ => return,
        };
        ctx.set_cursor_icon(match direction {
            Dir::North | Dir::South => egui::CursorIcon::ResizeVertical,
            Dir::East | Dir::West => egui::CursorIcon::ResizeHorizontal,
            Dir::NorthWest | Dir::SouthEast => egui::CursorIcon::ResizeNwSe,
            Dir::NorthEast | Dir::SouthWest => egui::CursorIcon::ResizeNeSw,
        });
        if ctx.input(|input| input.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

/// The pill behind a Modern tab: the tab's width, nearly the whole bar high.
fn tab_pill(rect: Rect, bar: Rect) -> Rect {
    Rect::from_min_max(
        egui::pos2(rect.left(), bar.top() + 3.0),
        egui::pos2(rect.right(), bar.bottom() - 3.0),
    )
}

/// A pill with Apple's continuous corners (a superellipse of exponent 5 at the
/// ends), which looks rounder and calmer than circular arcs.
fn squircle(rect: Rect, fill: Color32, stroke: egui::Stroke) -> egui::Shape {
    const STEPS: usize = 96;
    const EXPONENT: f32 = 5.0;
    let (a, b) = (rect.width() / 2.0, rect.height() / 2.0);
    let r = a.min(b);
    let (ix, iy) = (a - r, b - r);
    let c = rect.center();
    let points = (0..STEPS)
        .map(|k| {
            let t = k as f32 / STEPS as f32 * std::f32::consts::TAU;
            let (cos, sin) = (t.cos(), t.sin());
            let x = cos.signum() * (cos.abs().powf(2.0 / EXPONENT) * r + ix);
            let y = sin.signum() * (sin.abs().powf(2.0 / EXPONENT) * r + iy);
            c + Vec2::new(x, y)
        })
        .collect();
    egui::Shape::convex_polygon(points, fill, stroke)
}

#[cfg(test)]
mod tests {
    use super::visible_tabs;

    #[test]
    fn all_tabs_show_when_they_fit() {
        let (shown, hidden) = visible_tabs(&[100.0, 100.0, 100.0], Some(1), 400.0, 40.0);
        assert_eq!(shown, vec![0, 1, 2]);
        assert!(hidden.is_empty());
    }

    #[test]
    fn overflowing_tabs_keep_order_and_leave_room_for_the_overflow_button() {
        let (shown, hidden) = visible_tabs(&[100.0, 100.0, 100.0, 100.0], Some(0), 260.0, 40.0);
        assert_eq!(shown, vec![0, 1]);
        assert_eq!(hidden, vec![2, 3]);
    }

    #[test]
    fn the_active_tab_is_always_shown() {
        let (shown, hidden) = visible_tabs(&[100.0, 100.0, 100.0, 100.0], Some(3), 260.0, 40.0);
        assert_eq!(shown, vec![0, 3]);
        assert_eq!(hidden, vec![1, 2]);
    }
}
