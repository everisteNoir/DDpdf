//! The magnifier: with its tool chosen, holding the mouse button on a page
//! shows a lens around the pointer that enlarges what is under it. The lens
//! shows a fresh render of that part of the page, so print stays sharp.

use crate::app::*;
use egui::epaint::{Mesh, Vertex};

/// The lens moves over a grid of this many parts of the page; a render covers
/// the lens plus a cell on every side, so moving a little needs no new render.
const CELL: f32 = 0.02;
/// What a lens shows is at least this share of the page each way: the least a
/// crop can be.
const MIN_REGION: f32 = 0.06;
pub(in crate::app) const MIN_ZOOM: f32 = 1.5;
pub(in crate::app) const MAX_ZOOM: f32 = 8.0;
pub(in crate::app) const MIN_SIZE: f32 = 120.0;
pub(in crate::app) const MAX_SIZE: f32 = 480.0;
/// Steps of the outline of a round lens.
const OUTLINE_STEPS: usize = 64;

/// The part of the shown page a lens enlarges, in fractions of the page.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lens {
    /// Exactly what the lens shows; may reach past the edge of the page.
    region: [f32; 4],
    /// The part of the page to render: the region on the grid, inside the page.
    crop: [f32; 4],
    /// The enlargement in use (less than asked when the region would be tiny).
    zoom: f32,
}

/// The lens at `at` (fractions of the shown page) for a lens of `dims` points
/// on a page shown `page` points large.
fn lens_geometry(at: [f32; 2], page: Vec2, dims: Vec2, zoom: f32) -> Lens {
    let zoom = zoom
        .clamp(MIN_ZOOM, MAX_ZOOM)
        .min(dims.x / (MIN_REGION * page.x.max(1.0)))
        .min(dims.y / (MIN_REGION * page.y.max(1.0)))
        .max(1.0);
    let half = [
        dims.x / (2.0 * zoom * page.x.max(1.0)),
        dims.y / (2.0 * zoom * page.y.max(1.0)),
    ];
    let region = [
        at[0] - half[0],
        at[1] - half[1],
        at[0] + half[0],
        at[1] + half[1],
    ];
    let low = |value: f32| (((value / CELL).floor() - 1.0) * CELL).max(0.0);
    let high = |value: f32| (((value / CELL).ceil() + 1.0) * CELL).min(1.0);
    Lens {
        region,
        crop: [
            low(region[0]),
            low(region[1]),
            high(region[2]),
            high(region[3]),
        ],
        zoom,
    }
}

/// The width and height of a lens: a square for a round one.
fn lens_dims(size: f32, round: bool) -> Vec2 {
    let size = size.clamp(MIN_SIZE, MAX_SIZE);
    if round {
        Vec2::splat(size)
    } else {
        Vec2::new(size * 1.3, size * 0.75)
    }
}

/// The outline of the lens: a circle in the rectangle, or the rectangle.
fn lens_outline(rect: Rect, round: bool) -> Vec<egui::Pos2> {
    if !round {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    let (center, radius) = (rect.center(), rect.width().min(rect.height()) * 0.5);
    (0..OUTLINE_STEPS)
        .map(|step| {
            let angle = step as f32 / OUTLINE_STEPS as f32 * std::f32::consts::TAU;
            center + Vec2::new(angle.cos(), angle.sin()) * radius
        })
        .collect()
}

impl DdPdfApp {
    /// The magnifier tool is the one in use (the hand tool wins).
    pub(in crate::app) fn magnifier_active(&self) -> bool {
        self.magnifier_tool && !self.hand_tool
    }

    /// Draws the lens at `pointer` over the page shown in `image_rect`.
    pub(in crate::app) fn draw_magnifier(
        &mut self,
        ui: &egui::Ui,
        view: PageView,
        page_index: usize,
        image_rect: Rect,
        pointer: egui::Pos2,
    ) {
        let round = self.settings.magnifier_round;
        let dims = lens_dims(self.settings.magnifier_size, round);
        let at = [
            (pointer.x - image_rect.left()) / image_rect.width().max(1.0),
            (pointer.y - image_rect.top()) / image_rect.height().max(1.0),
        ];
        let lens = lens_geometry(at, image_rect.size(), dims, self.settings.magnifier_zoom);

        // The render of this part of the page, asked for until it arrives.
        let ppp = ui.ctx().pixels_per_point();
        let crop_points = (lens.crop[2] - lens.crop[0]) * image_rect.width();
        let width = ((crop_points * lens.zoom * ppp / 32.0).ceil() as i32 * 32).clamp(160, 4096);
        let page_crop = self.display_rect_to_pdf_rect(view, lens.crop);
        let fresh = CropKey::from_rect(page_crop).and_then(|crop| {
            let key = TextureKey {
                crop: Some(crop),
                ..self.uncropped_texture_key(page_index, width)
            };
            match self.cached_texture_for_display(&key) {
                Some(texture) => Some(texture),
                None => {
                    self.request_texture(&key);
                    None
                }
            }
        });
        let (texture, shown) = match fresh {
            Some(texture) => {
                self.magnifier_last = Some((texture.clone(), lens.crop, page_index));
                (texture, lens.crop)
            }
            None => {
                ui.ctx().request_repaint_after(Duration::from_millis(40));
                match self.magnifier_last.clone() {
                    Some((texture, crop, page)) if page == page_index => (texture, crop),
                    _ => return,
                }
            }
        };

        let rect = Rect::from_center_size(pointer, dims);
        let region_size = [
            (lens.region[2] - lens.region[0]).max(1e-6),
            (lens.region[3] - lens.region[1]).max(1e-6),
        ];
        // Where a point of the lens is on the page, and in the render.
        let place = |point: egui::Pos2| {
            [
                lens.region[0] + (point.x - rect.left()) / dims.x * region_size[0],
                lens.region[1] + (point.y - rect.top()) / dims.y * region_size[1],
            ]
        };
        let from_page = |on_page: [f32; 2]| {
            egui::pos2(
                rect.left() + (on_page[0] - lens.region[0]) / region_size[0] * dims.x,
                rect.top() + (on_page[1] - lens.region[1]) / region_size[1] * dims.y,
            )
        };
        // Only the part of the lens that is on the page shows the page.
        let content = Rect::from_min_max(
            from_page([lens.region[0].max(0.0), lens.region[1].max(0.0)]),
            from_page([lens.region[2].min(1.0), lens.region[3].min(1.0)]),
        );
        // Nothing of the page under the lens (the pointer is off the page).
        if content.min.x >= content.max.x || content.min.y >= content.max.y {
            return;
        }
        let shown_size = [
            (shown[2] - shown[0]).max(1e-6),
            (shown[3] - shown[1]).max(1e-6),
        ];
        let vertex = |point: egui::Pos2| {
            let point = point.clamp(content.min, content.max);
            let on_page = place(point);
            Vertex {
                pos: point,
                uv: egui::pos2(
                    ((on_page[0] - shown[0]) / shown_size[0]).clamp(0.0, 1.0),
                    ((on_page[1] - shown[1]) / shown_size[1]).clamp(0.0, 1.0),
                ),
                color: Color32::WHITE,
            }
        };

        let outline = lens_outline(rect, round);
        let mut mesh = Mesh::with_texture(texture.id());
        mesh.vertices.push(vertex(rect.center()));
        mesh.vertices
            .extend(outline.iter().map(|point| vertex(*point)));
        let count = outline.len() as u32;
        for step in 0..count {
            mesh.indices.extend([0, 1 + step, 1 + (step + 1) % count]);
        }

        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("ddpdf_magnifier"),
        ));
        painter.add(egui::Shape::convex_polygon(
            outline.clone(),
            Color32::from_gray(28),
            egui::Stroke::NONE,
        ));
        painter.add(egui::Shape::mesh(mesh));
        painter.add(egui::Shape::closed_line(
            outline.clone(),
            egui::Stroke::new(4.0_f32, Color32::from_black_alpha(90)),
        ));
        painter.add(egui::Shape::closed_line(
            outline,
            egui::Stroke::new(2.0_f32, Color32::from_rgb(235, 235, 240)),
        ));
        // A small label so the enlargement is known while it is changed.
        painter.text(
            egui::pos2(rect.center().x, rect.bottom() + 12.0),
            egui::Align2::CENTER_CENTER,
            format!("{:.1}×", lens.zoom),
            egui::FontId::proportional(12.0),
            Color32::from_gray(150),
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn the_region_is_centred_on_the_pointer_and_scaled_by_the_zoom() {
        let page = Vec2::new(800.0, 1000.0);
        let lens = lens_geometry([0.5, 0.5], page, Vec2::splat(260.0), 4.0);
        let width = lens.region[2] - lens.region[0];
        let height = lens.region[3] - lens.region[1];
        assert!(approx(width * page.x, 65.0) && approx(height * page.y, 65.0));
        assert!(approx((lens.region[0] + lens.region[2]) * 0.5, 0.5));
        assert!(approx((lens.region[1] + lens.region[3]) * 0.5, 0.5));
        assert!(approx(lens.zoom, 4.0));
    }

    #[test]
    fn the_render_covers_the_region_with_room_and_stays_on_the_page() {
        let page = Vec2::new(800.0, 1000.0);
        let lens = lens_geometry([0.5, 0.5], page, Vec2::splat(260.0), 3.0);
        assert!(lens.crop[0] < lens.region[0] - 0.5 * CELL);
        assert!(lens.crop[3] > lens.region[3] + 0.5 * CELL);
        let edge = lens_geometry([0.0, 1.0], page, Vec2::splat(260.0), 3.0);
        assert!(edge.crop.iter().all(|value| (0.0..=1.0).contains(value)));
        // At the corner the region reaches past the page but the render does not.
        assert!(edge.region[0] < 0.0 && edge.region[3] > 1.0);
    }

    #[test]
    fn a_small_move_keeps_the_same_render() {
        let page = Vec2::new(800.0, 1000.0);
        let a = lens_geometry([0.500, 0.5], page, Vec2::splat(260.0), 3.0);
        let b = lens_geometry([0.503, 0.5], page, Vec2::splat(260.0), 3.0);
        assert_eq!(a.crop, b.crop);
    }

    #[test]
    fn the_zoom_is_held_where_the_region_would_be_smaller_than_a_crop_can_be() {
        // A page shown very large: 260 points would be a tiny share of it.
        let page = Vec2::new(4000.0, 5000.0);
        let lens = lens_geometry([0.5, 0.5], page, Vec2::splat(260.0), 8.0);
        assert!(lens.region[2] - lens.region[0] >= MIN_REGION - 1e-5);
        assert!(lens.zoom >= 1.0 && lens.zoom < 8.0);
        // And an absurd request is brought into range.
        let lens = lens_geometry(
            [0.5, 0.5],
            Vec2::new(600.0, 800.0),
            Vec2::splat(260.0),
            50.0,
        );
        assert!(lens.zoom <= MAX_ZOOM);
    }

    #[test]
    fn a_round_lens_is_a_circle_and_a_rectangular_one_is_wider_than_tall() {
        let rect = Rect::from_center_size(egui::pos2(100.0, 100.0), Vec2::splat(200.0));
        for point in lens_outline(rect, true) {
            assert!(((point - rect.center()).length() - 100.0).abs() < 1e-3);
        }
        assert_eq!(lens_outline(rect, false).len(), 4);
        let dims = lens_dims(260.0, false);
        assert!(dims.x > dims.y);
        assert_eq!(lens_dims(10_000.0, true), Vec2::splat(MAX_SIZE));
        assert_eq!(lens_dims(1.0, true), Vec2::splat(MIN_SIZE));
    }
}
