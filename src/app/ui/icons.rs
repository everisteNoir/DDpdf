//! Small line icons painted with egui shapes, so the chrome needs no icon font.

use crate::app::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Icon {
    Pointer,
    Shrink,
    PanelOpen,
    PanelClose,
    Pages,
    Outline,
    Grow,
    Hand,
    Magnifier,
    Search,
    Settings,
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
    Sun,
    SunFilled,
    File,
    Eye,
    Menu,
    Undo,
    Redo,
    Star,
    Paperclip,
    Signature,
    Info,
    Structure,
    Note,
}

/// Paints `icon` centred in `rect` with a stroke of `color`.
pub(in crate::app) fn paint_icon(
    painter: &egui::Painter,
    rect: Rect,
    icon: Icon,
    color: Color32,
    classic: bool,
) {
    if classic {
        paint_classic_icon(painter, rect, icon, color);
        return;
    }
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
        Icon::PanelOpen | Icon::PanelClose => {
            painter.rect_stroke(
                Rect::from_two_pos(p(3.0, 4.0), p(21.0, 20.0)),
                3.0 * s,
                stroke,
            );
            line((9.0, 4.0), (9.0, 20.0));
            if icon == Icon::PanelOpen {
                poly(&[(13.0, 9.0), (16.0, 12.0), (13.0, 15.0)]);
            } else {
                poly(&[(16.0, 9.0), (13.0, 12.0), (16.0, 15.0)]);
            }
        }
        Icon::Pages => {
            poly(&[
                (6.0, 3.0),
                (14.0, 3.0),
                (19.0, 8.0),
                (19.0, 21.0),
                (6.0, 21.0),
                (6.0, 3.0),
            ]);
            poly(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
        }
        Icon::Outline => {
            line((4.0, 6.0), (20.0, 6.0));
            line((8.0, 12.0), (20.0, 12.0));
            line((8.0, 18.0), (20.0, 18.0));
        }
        // A summation sign: the sign of mathematics.
        Icon::Note => {
            poly(&[
                (5.0, 4.0),
                (19.0, 4.0),
                (19.0, 16.0),
                (13.0, 16.0),
                (9.0, 20.0),
                (9.0, 16.0),
                (5.0, 16.0),
                (5.0, 4.0),
            ]);
            line((8.0, 8.5), (16.0, 8.5));
            line((8.0, 12.0), (13.0, 12.0));
        }
        Icon::Structure => poly(&[
            (18.0, 5.0),
            (6.0, 5.0),
            (12.0, 12.0),
            (6.0, 19.0),
            (18.0, 19.0),
        ]),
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
        // A lens with a plus: the search glyph that enlarges.
        Icon::Magnifier => {
            painter.circle_stroke(p(10.0, 10.0), 6.5 * s, stroke);
            line((15.0, 15.0), (20.0, 20.0));
            line((7.5, 10.0), (12.5, 10.0));
            line((10.0, 7.5), (10.0, 12.5));
        }
        Icon::Settings => {
            // A small circle inside a rounded hexagon.
            painter.add(egui::Shape::closed_line(
                rounded_hexagon(c, 9.5 * s, 2.2 * s),
                stroke,
            ));
            painter.circle_stroke(c, 3.0 * s, stroke);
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
        Icon::Sun => {
            // A plain sun: a ring and eight short rays.
            painter.circle_stroke(c, 5.0 * s, stroke);
            for k in 0..8 {
                let angle = k as f32 * std::f32::consts::FRAC_PI_4;
                let (dx, dy) = (angle.cos(), angle.sin());
                line(
                    (12.0 + 8.0 * dx, 12.0 + 8.0 * dy),
                    (12.0 + 11.2 * dx, 12.0 + 11.2 * dy),
                );
            }
        }
        Icon::SunFilled => {
            // The same sun with its disc filled in.
            painter.circle_filled(c, 5.0 * s, color);
            for k in 0..8 {
                let angle = k as f32 * std::f32::consts::FRAC_PI_4;
                let (dx, dy) = (angle.cos(), angle.sin());
                line(
                    (12.0 + 8.0 * dx, 12.0 + 8.0 * dy),
                    (12.0 + 11.2 * dx, 12.0 + 11.2 * dy),
                );
            }
        }
        Icon::File => {
            poly(&[
                (6.0, 3.0),
                (14.0, 3.0),
                (19.0, 8.0),
                (19.0, 21.0),
                (6.0, 21.0),
                (6.0, 3.0),
            ]);
            poly(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
        }
        Icon::Eye => {
            poly(&[
                (2.0, 12.0),
                (6.0, 7.5),
                (12.0, 5.5),
                (18.0, 7.5),
                (22.0, 12.0),
                (18.0, 16.5),
                (12.0, 18.5),
                (6.0, 16.5),
                (2.0, 12.0),
            ]);
            painter.circle_stroke(c, 3.2 * s, stroke);
        }
        Icon::Menu => {
            line((4.0, 6.0), (20.0, 6.0));
            line((4.0, 12.0), (20.0, 12.0));
            line((4.0, 18.0), (20.0, 18.0));
        }
        Icon::Undo => {
            poly(&[(9.0, 14.0), (4.0, 9.0), (9.0, 4.0)]);
            poly(&[
                (4.0, 9.0),
                (14.0, 9.0),
                (18.0, 10.5),
                (20.0, 14.0),
                (18.0, 18.5),
                (14.0, 21.0),
                (11.0, 21.0),
            ]);
        }
        Icon::Redo => {
            poly(&[(15.0, 14.0), (20.0, 9.0), (15.0, 4.0)]);
            poly(&[
                (20.0, 9.0),
                (10.0, 9.0),
                (6.0, 10.5),
                (4.0, 14.0),
                (6.0, 18.5),
                (10.0, 21.0),
                (13.0, 21.0),
            ]);
        }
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

/// Geometric, square-ended glyphs for Classic Respect. These deliberately avoid
/// rounded caps, rounded boxes and contemporary outline-icon details.
fn paint_classic_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let center = rect.center();
    let scale = rect.width().min(rect.height()) / 24.0;
    let point =
        |x: f32, y: f32| egui::pos2(center.x + (x - 12.0) * scale, center.y + (y - 12.0) * scale);
    let stroke = egui::Stroke::new(1.55_f32.max(1.45 * scale), color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([point(a.0, a.1), point(b.0, b.1)], stroke);
    };
    let poly = |coords: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            coords.iter().map(|(x, y)| point(*x, *y)).collect(),
            stroke,
        ));
    };
    let outline = |min: (f32, f32), max: (f32, f32)| {
        painter.rect_stroke(
            Rect::from_min_max(point(min.0, min.1), point(max.0, max.1)),
            0.0,
            stroke,
        );
    };

    match icon {
        Icon::Pointer => {
            poly(&[
                (5.0, 3.5),
                (19.0, 13.0),
                (12.8, 14.0),
                (10.0, 20.5),
                (5.0, 3.5),
            ]);
            line((12.8, 14.0), (17.0, 19.0));
        }
        Icon::Shrink => {
            poly(&[(4.0, 13.0), (10.0, 13.0), (10.0, 19.0)]);
            poly(&[(20.0, 11.0), (14.0, 11.0), (14.0, 5.0)]);
            line((14.0, 11.0), (20.0, 5.0));
            line((4.0, 19.0), (10.0, 13.0));
        }
        Icon::PanelOpen | Icon::PanelClose => {
            outline((3.0, 4.0), (21.0, 20.0));
            line((9.0, 4.0), (9.0, 20.0));
            if icon == Icon::PanelOpen {
                poly(&[(13.0, 9.0), (16.0, 12.0), (13.0, 15.0)]);
            } else {
                poly(&[(16.0, 9.0), (13.0, 12.0), (16.0, 15.0)]);
            }
        }
        Icon::Pages => {
            outline((5.0, 3.0), (19.0, 21.0));
            line((8.0, 9.0), (16.0, 9.0));
            line((8.0, 13.0), (16.0, 13.0));
            line((8.0, 17.0), (14.0, 17.0));
        }
        Icon::Outline => {
            line((4.0, 6.0), (20.0, 6.0));
            line((8.0, 12.0), (20.0, 12.0));
            line((8.0, 18.0), (20.0, 18.0));
            for y in [5.0, 11.0, 17.0] {
                painter.rect_filled(
                    Rect::from_center_size(point(5.0, y), Vec2::splat(1.5 * scale)),
                    0.0,
                    color,
                );
            }
        }
        Icon::Note => {
            poly(&[
                (5.0, 4.0),
                (19.0, 4.0),
                (19.0, 16.0),
                (13.0, 16.0),
                (9.0, 20.0),
                (9.0, 16.0),
                (5.0, 16.0),
                (5.0, 4.0),
            ]);
            line((8.0, 8.5), (16.0, 8.5));
            line((8.0, 12.0), (13.0, 12.0));
        }
        Icon::Structure => poly(&[
            (18.0, 5.0),
            (6.0, 5.0),
            (12.0, 12.0),
            (6.0, 19.0),
            (18.0, 19.0),
        ]),
        Icon::Grow => {
            poly(&[(15.0, 3.0), (21.0, 3.0), (21.0, 9.0)]);
            poly(&[(9.0, 21.0), (3.0, 21.0), (3.0, 15.0)]);
            line((21.0, 3.0), (14.0, 10.0));
            line((3.0, 21.0), (10.0, 14.0));
        }
        Icon::Hand => {
            // Blocky, simplified hand: four straight fingers and an angular palm.
            line((7.0, 12.0), (7.0, 6.0));
            line((10.0, 12.0), (10.0, 4.5));
            line((13.0, 12.0), (13.0, 5.0));
            line((16.0, 12.0), (16.0, 7.0));
            poly(&[
                (7.0, 12.0),
                (4.5, 10.0),
                (3.5, 12.0),
                (7.0, 17.0),
                (9.0, 20.0),
                (15.0, 20.0),
                (18.0, 17.0),
                (18.0, 12.0),
            ]);
        }
        Icon::Search => {
            outline((5.0, 5.0), (15.0, 15.0));
            line((14.0, 14.0), (20.0, 20.0));
        }
        Icon::Magnifier => {
            outline((4.0, 4.0), (15.0, 15.0));
            line((14.0, 14.0), (20.0, 20.0));
            line((7.0, 9.5), (12.0, 9.5));
            line((9.5, 7.0), (9.5, 12.0));
        }
        Icon::Settings => {
            // Eight-tooth mechanical gear drawn as a polygon, not a rounded hexagon.
            let radii = [7.0_f32, 7.0, 9.5, 9.5];
            let points: Vec<egui::Pos2> = (0..32)
                .map(|index| {
                    let angle =
                        -std::f32::consts::FRAC_PI_2 + index as f32 * std::f32::consts::TAU / 32.0;
                    let radius = radii[index % radii.len()] * scale;
                    center + Vec2::new(angle.cos(), angle.sin()) * radius
                })
                .collect();
            painter.add(egui::Shape::closed_line(points, stroke));
            painter.circle_stroke(center, 2.7 * scale, stroke);
        }
        Icon::Plus => {
            line((12.0, 5.0), (12.0, 19.0));
            line((5.0, 12.0), (19.0, 12.0));
        }
        Icon::Minus => line((5.0, 12.0), (19.0, 12.0)),
        Icon::Close => {
            line((6.0, 6.0), (18.0, 18.0));
            line((18.0, 6.0), (6.0, 18.0));
        }
        Icon::Minimize => line((5.0, 17.0), (19.0, 17.0)),
        Icon::Maximize => outline((6.0, 6.0), (18.0, 18.0)),
        Icon::Restore => {
            outline((5.0, 9.0), (15.0, 19.0));
            line((9.0, 9.0), (9.0, 5.0));
            line((9.0, 5.0), (19.0, 5.0));
            line((19.0, 5.0), (19.0, 15.0));
            line((19.0, 15.0), (15.0, 15.0));
        }
        Icon::ChevronLeft => poly(&[(14.0, 6.0), (8.0, 12.0), (14.0, 18.0)]),
        Icon::ChevronRight => poly(&[(10.0, 6.0), (16.0, 12.0), (10.0, 18.0)]),
        Icon::ChevronDown => poly(&[(6.0, 10.0), (12.0, 16.0), (18.0, 10.0)]),
        Icon::ChevronUp => poly(&[(6.0, 14.0), (12.0, 8.0), (18.0, 14.0)]),
        Icon::Sun => {
            painter.circle_stroke(center, 5.0 * scale, stroke);
            for k in 0..8 {
                let angle = k as f32 * std::f32::consts::FRAC_PI_4;
                let (dx, dy) = (angle.cos(), angle.sin());
                line(
                    (12.0 + 8.0 * dx, 12.0 + 8.0 * dy),
                    (12.0 + 11.2 * dx, 12.0 + 11.2 * dy),
                );
            }
        }
        Icon::SunFilled => {
            painter.circle_filled(center, 5.0 * scale, color);
            for k in 0..8 {
                let angle = k as f32 * std::f32::consts::FRAC_PI_4;
                let (dx, dy) = (angle.cos(), angle.sin());
                line(
                    (12.0 + 8.0 * dx, 12.0 + 8.0 * dy),
                    (12.0 + 11.2 * dx, 12.0 + 11.2 * dy),
                );
            }
        }
        Icon::File => {
            poly(&[
                (6.0, 3.0),
                (14.0, 3.0),
                (19.0, 8.0),
                (19.0, 21.0),
                (6.0, 21.0),
                (6.0, 3.0),
            ]);
            poly(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
        }
        Icon::Eye => {
            poly(&[
                (2.0, 12.0),
                (6.0, 7.5),
                (12.0, 5.5),
                (18.0, 7.5),
                (22.0, 12.0),
                (18.0, 16.5),
                (12.0, 18.5),
                (6.0, 16.5),
                (2.0, 12.0),
            ]);
            painter.circle_stroke(center, 3.2 * scale, stroke);
        }
        Icon::Menu => {
            line((4.0, 6.0), (20.0, 6.0));
            line((4.0, 12.0), (20.0, 12.0));
            line((4.0, 18.0), (20.0, 18.0));
        }
        Icon::Undo => {
            poly(&[(9.0, 14.0), (4.0, 9.0), (9.0, 4.0)]);
            poly(&[
                (4.0, 9.0),
                (14.0, 9.0),
                (18.0, 10.5),
                (20.0, 14.0),
                (18.0, 18.5),
                (14.0, 21.0),
                (11.0, 21.0),
            ]);
        }
        Icon::Redo => {
            poly(&[(15.0, 14.0), (20.0, 9.0), (15.0, 4.0)]);
            poly(&[
                (20.0, 9.0),
                (10.0, 9.0),
                (6.0, 10.5),
                (4.0, 14.0),
                (6.0, 18.5),
                (10.0, 21.0),
                (13.0, 21.0),
            ]);
        }
        Icon::More => {
            for x in [6.0, 12.0, 18.0] {
                painter.rect_filled(
                    Rect::from_center_size(point(x, 12.0), Vec2::splat(2.0 * scale)),
                    0.0,
                    color,
                );
            }
        }
        Icon::Star => {
            let points: Vec<egui::Pos2> = (0..10)
                .map(|index| {
                    let radius = (if index % 2 == 0 { 9.0 } else { 4.0 }) * scale;
                    let angle =
                        -std::f32::consts::FRAC_PI_2 + index as f32 * std::f32::consts::PI / 5.0;
                    center + Vec2::new(angle.cos(), angle.sin()) * radius
                })
                .collect();
            painter.add(egui::Shape::closed_line(points, stroke));
        }
        Icon::Paperclip => {
            poly(&[
                (15.0, 6.0),
                (18.0, 6.0),
                (18.0, 16.0),
                (16.0, 20.0),
                (11.0, 20.0),
                (8.0, 17.0),
                (8.0, 6.0),
                (10.0, 4.0),
                (13.0, 4.0),
                (15.0, 6.0),
                (15.0, 15.0),
                (13.0, 17.0),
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
            outline((4.0, 4.0), (20.0, 20.0));
            line((12.0, 10.0), (12.0, 16.0));
            painter.rect_filled(
                Rect::from_center_size(point(12.0, 7.0), Vec2::splat(1.8 * scale)),
                0.0,
                color,
            );
        }
    }
}

/// Outline of a pointy-top hexagon around `center` with rounded corners.
fn rounded_hexagon(center: egui::Pos2, radius: f32, corner: f32) -> Vec<egui::Pos2> {
    let vertices: Vec<egui::Pos2> = (0..6)
        .map(|k| {
            let angle = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::FRAC_PI_3;
            center + Vec2::new(angle.cos(), angle.sin()) * radius
        })
        .collect();
    let mut points = Vec::with_capacity(6 * 5);
    for k in 0..6 {
        let vertex = vertices[k];
        let previous = vertices[(k + 5) % 6];
        let next = vertices[(k + 1) % 6];
        let start = vertex + (previous - vertex).normalized() * corner;
        let end = vertex + (next - vertex).normalized() * corner;
        // Quadratic curve through the corner, sampled at five points.
        for step in 0..5 {
            let t = step as f32 / 4.0;
            let a = start + (vertex - start) * t;
            let b = vertex + (end - vertex) * t;
            points.push(a + (b - a) * t);
        }
    }
    points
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
    let pressed = response.is_pointer_button_down_on();
    let fill = if selected || pressed {
        palette.hover
    } else if response.hovered() {
        palette.raised
    } else {
        Color32::TRANSPARENT
    };
    if palette.classic {
        paint_classic_control(
            ui.painter(),
            palette,
            rect,
            response.hovered(),
            pressed,
            selected,
        );
    } else {
        ui.painter()
            .rect_filled(rect, palette.control_rounding, fill);
    }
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
        palette.classic,
    );
    response.on_hover_text(tooltip)
}
