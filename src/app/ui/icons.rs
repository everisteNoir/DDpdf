//! Small line icons painted with egui shapes, so the chrome needs no icon font.

use crate::app::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Icon {
    Pointer,
    Shrink,
    Grow,
    Hand,
    Search,
    Settings,
    Folder,
    Plus,
    Minus,
    Close,
    Minimize,
    Maximize,
    Restore,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    More,
    Star,
    Paperclip,
    Signature,
    Info,
}

/// Paints `icon` centred in `rect` with a stroke of `color`.
pub(in crate::app) fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 24.0;
    let p = |x: f32, y: f32| egui::pos2(c.x + (x - 12.0) * s, c.y + (y - 12.0) * s);
    let stroke = egui::Stroke::new(1.6_f32.max(1.5 * s), color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], stroke);
    };
    let poly = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|(x, y)| p(*x, *y)).collect(),
            stroke,
        ));
    };
    match icon {
        Icon::Shrink => {
            poly(&[(4.0, 14.0), (10.0, 14.0), (10.0, 20.0)]);
            poly(&[(20.0, 10.0), (14.0, 10.0), (14.0, 4.0)]);
            line((14.0, 10.0), (21.0, 3.0));
            line((3.0, 21.0), (10.0, 14.0));
        }
        Icon::Grow => {
            poly(&[(15.0, 3.0), (21.0, 3.0), (21.0, 9.0)]);
            poly(&[(9.0, 21.0), (3.0, 21.0), (3.0, 15.0)]);
            line((21.0, 3.0), (14.0, 10.0));
            line((3.0, 21.0), (10.0, 14.0));
        }
        Icon::Pointer => poly(&[
            (6.0, 4.0),
            (19.0, 11.0),
            (13.0, 13.0),
            (10.5, 19.5),
            (6.0, 4.0),
        ]),
        Icon::Hand => {
            for (x, top) in [(8.0, 6.0), (11.0, 4.0), (14.0, 5.0), (17.0, 8.0)] {
                line((x, top), (x, 13.0));
            }
            poly(&[
                (8.0, 13.0),
                (8.0, 15.5),
                (10.0, 19.5),
                (15.0, 20.5),
                (17.5, 18.0),
                (17.0, 13.0),
            ]);
            poly(&[(8.0, 14.0), (5.5, 11.5), (4.5, 12.5), (8.0, 17.0)]);
        }
        Icon::Search => {
            painter.circle_stroke(p(11.0, 11.0), 6.5 * s, stroke);
            line((16.0, 16.0), (20.0, 20.0));
        }
        Icon::Settings => {
            painter.circle_stroke(c, 3.0 * s, stroke);
            painter.circle_stroke(c, 7.5 * s, stroke);
            for k in 0..8 {
                let angle = k as f32 * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = angle.sin_cos();
                painter.line_segment(
                    [
                        c + Vec2::new(cos, sin) * 7.5 * s,
                        c + Vec2::new(cos, sin) * 10.0 * s,
                    ],
                    stroke,
                );
            }
        }
        Icon::Folder => {
            poly(&[
                (3.0, 7.0),
                (3.0, 18.0),
                (21.0, 18.0),
                (21.0, 9.0),
                (11.5, 9.0),
                (9.5, 6.5),
                (3.0, 6.5),
                (3.0, 7.0),
            ]);
        }
        Icon::Plus => {
            line((12.0, 5.0), (12.0, 19.0));
            line((5.0, 12.0), (19.0, 12.0));
        }
        Icon::Minus => line((5.0, 12.0), (19.0, 12.0)),
        Icon::Close => {
            line((6.5, 6.5), (17.5, 17.5));
            line((17.5, 6.5), (6.5, 17.5));
        }
        Icon::Minimize => line((6.0, 12.0), (18.0, 12.0)),
        Icon::Maximize => {
            painter.rect_stroke(
                Rect::from_min_max(p(6.5, 6.5), p(17.5, 17.5)),
                1.0 * s,
                stroke,
            );
        }
        Icon::Restore => {
            painter.rect_stroke(
                Rect::from_min_max(p(6.0, 9.0), p(15.0, 18.0)),
                1.0 * s,
                stroke,
            );
            poly(&[
                (9.0, 9.0),
                (9.0, 6.0),
                (18.0, 6.0),
                (18.0, 15.0),
                (15.0, 15.0),
            ]);
        }
        Icon::ChevronLeft => poly(&[(14.5, 6.0), (8.5, 12.0), (14.5, 18.0)]),
        Icon::ChevronRight => poly(&[(9.5, 6.0), (15.5, 12.0), (9.5, 18.0)]),
        Icon::ChevronDown => poly(&[(6.0, 9.5), (12.0, 15.5), (18.0, 9.5)]),
        Icon::ChevronUp => poly(&[(6.0, 14.5), (12.0, 8.5), (18.0, 14.5)]),
        Icon::More => {
            for x in [5.0, 12.0, 19.0] {
                painter.circle_filled(p(x, 12.0), 1.7 * s, color);
            }
        }
        Icon::Star => {
            let points: Vec<(f32, f32)> = (0..11)
                .map(|k| {
                    let r = if k % 2 == 0 { 9.0 } else { 4.0 };
                    let angle =
                        -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
                    (12.0 + r * angle.cos(), 12.5 + r * angle.sin())
                })
                .collect();
            poly(&points);
        }
        Icon::Paperclip => {
            poly(&[
                (16.0, 7.0),
                (16.0, 16.0),
                (14.5, 19.0),
                (12.0, 20.0),
                (9.5, 19.0),
                (8.0, 16.0),
                (8.0, 6.0),
                (9.5, 4.0),
                (11.5, 4.0),
                (13.0, 6.0),
                (13.0, 15.0),
                (12.0, 16.0),
                (11.0, 15.0),
                (11.0, 8.0),
            ]);
        }
        Icon::Signature => {
            poly(&[
                (3.0, 16.0),
                (6.0, 10.0),
                (8.0, 16.0),
                (10.0, 11.0),
                (12.0, 15.0),
                (15.0, 13.0),
                (21.0, 13.0),
            ]);
            line((3.0, 20.0), (21.0, 20.0));
        }
        Icon::Info => {
            painter.circle_stroke(c, 9.0 * s, stroke);
            line((12.0, 11.0), (12.0, 16.5));
            painter.circle_filled(p(12.0, 7.8), 1.1 * s, color);
        }
    }
}

/// A square icon button: transparent until hovered, `selected` keeps it lit.
pub(in crate::app) fn icon_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    size: Vec2,
    selected: bool,
    tooltip: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if selected || response.is_pointer_button_down_on() {
        palette.hover
    } else if response.hovered() {
        palette.raised
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    let color = if selected || response.hovered() {
        palette.text
    } else {
        palette.text_soft
    };
    let icon_size = (size.y * 0.55).clamp(12.0, 18.0);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(icon_size)),
        icon,
        color,
    );
    response.on_hover_text(tooltip)
}
