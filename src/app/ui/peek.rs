//! The take-a-peek window: resting on a link shows the place it points at, as
//! a window into the rendered page. The pointer can move into it, drag the
//! picture to look around (for when less was recognised than belongs there)
//! and drag a corner to see more of the page.

use crate::app::*;
use crate::pdf::geometry::to_view;

/// Raster width of the page a peek looks into.
const PAGE_WIDTH: i32 = 1400;
/// The largest a picture is at first, in points.
const PEEK_BOX: Vec2 = Vec2::new(460.0, 300.0);
/// How long the pointer rests on a link before the peek opens.
const DELAY: Duration = Duration::from_millis(300);
/// How long the peek stays after the pointer leaves it and its link.
const GRACE: Duration = Duration::from_millis(250);
/// The corner that is dragged to see more.
const GRIP: f32 = 16.0;
/// Room kept for the button above the pictures and the text under them.
const FOOTER: f32 = 104.0;

/// What a link wants shown.
pub(in crate::app) struct PeekContent {
    /// The page and box of the place, then of what goes on from it.
    pub parts: Vec<(usize, [f32; 4])>,
    /// Lines of text under the pictures.
    pub notes: Vec<String>,
}

struct Part {
    page: usize,
    bounds: [f32; 4],
}

/// How the reader left the view of a place.
#[derive(Clone, Copy, Default)]
struct View {
    /// How far the view was moved, in shares of the page.
    pan: Vec2,
    /// How much larger the picture was made, in points.
    grow: Vec2,
}

/// A place in a document as it is shown: its page, the top-left corner of its
/// box (in thousandths, so that every link to it finds it), rotation, mirror.
type ViewKey = (PathBuf, usize, [i32; 2], u8, bool);

fn view_key(path: PathBuf, page: usize, bounds: [f32; 4], rotation: u8, mirror: bool) -> ViewKey {
    let corner = [bounds[0], bounds[1]].map(|edge| (edge * 1000.0).round() as i32);
    (path, page, corner, rotation, mirror)
}

struct OpenPeek {
    id: egui::Id,
    generation: u64,
    link: Rect,
    parts: Vec<Part>,
    notes: Vec<String>,
    /// Where the window was drawn in the last frame.
    rect: Rect,
    /// Set once a corner is dragged, so that the window grows from there.
    pinned_at: Option<egui::Pos2>,
    last_inside: Instant,
}

#[derive(Default)]
pub(in crate::app) struct Peek {
    /// The link the pointer rests on, and since when.
    waiting: Option<(egui::Id, Instant)>,
    open: Option<OpenPeek>,
    /// Kept until the app is closed; never saved.
    views: HashMap<ViewKey, View>,
}

/// The part of the page a picture shows. `start` is the box first shown (shares
/// of the page), `aspect` the page's height over its width. Returns the shares
/// of the page to draw, the size in points, and `pan` and `grow` cut back to
/// what the page and `max` allow.
fn window(
    start: [f32; 4],
    aspect: f32,
    max: Vec2,
    pan: Vec2,
    grow: Vec2,
) -> (Rect, Vec2, Vec2, Vec2) {
    let width = (start[2] - start[0]).max(0.01);
    let height = (start[3] - start[1]).max(0.01);
    let limit = PEEK_BOX.min(max);
    // Points for the whole page: across and down.
    let across = (limit.x / width).min(limit.y / (height * aspect));
    let page = Vec2::new(across, across * aspect);
    let first = Vec2::new(width * page.x, height * page.y);
    let size = (first + grow).max(first).min(max.min(page).max(first));
    let span = Vec2::new(size.x / page.x, size.y / page.y).min(Vec2::splat(1.0));
    let origin = egui::pos2(start[0], start[1]);
    let corner = (origin + pan).clamp(egui::Pos2::ZERO, egui::pos2(1.0, 1.0) - span);
    (
        Rect::from_min_size(corner, span),
        size,
        corner - origin,
        size - first,
    )
}

impl DdPdfApp {
    /// Called for every link each frame: opens the peek when the pointer has
    /// rested on it, and keeps it open while it stays there.
    pub(in crate::app) fn offer_peek(
        &mut self,
        response: &egui::Response,
        content: impl FnOnce(&mut Self) -> PeekContent,
    ) {
        if response.clicked() || response.context_menu_opened() {
            self.peek.open = None;
            self.peek.waiting = None;
            return;
        }
        if !response.hovered() {
            return;
        }
        if let Some(open) = self.peek.open.as_mut() {
            if open.id == response.id {
                open.link = response.rect;
                open.last_inside = Instant::now();
                return;
            }
        }
        // Not while the page is being dragged under the pointer.
        if response.ctx.input(|input| input.pointer.any_down()) {
            return;
        }
        let since = match self.peek.waiting {
            Some((id, since)) if id == response.id => since,
            _ => Instant::now(),
        };
        if since.elapsed() < DELAY {
            self.peek.waiting = Some((response.id, since));
            response.ctx.request_repaint_after(DELAY - since.elapsed());
            return;
        }
        self.peek.waiting = None;
        let content = content(self);
        self.peek.open = Some(OpenPeek {
            id: response.id,
            generation: self.generation,
            link: response.rect,
            parts: content
                .parts
                .into_iter()
                .map(|(page, bounds)| Part { page, bounds })
                .collect(),
            notes: content.notes,
            rect: Rect::NOTHING,
            pinned_at: None,
            last_inside: Instant::now(),
        });
        response.ctx.request_repaint();
    }

    /// Draws the open peek, and closes it once the pointer has left.
    pub(in crate::app) fn peek_window(&mut self, ctx: &egui::Context) {
        let Some(mut open) = self.peek.open.take() else {
            return;
        };
        let (pointer, pressed, held, escape) = ctx.input(|input| {
            (
                input.pointer.latest_pos(),
                input.pointer.any_pressed(),
                input.pointer.any_down(),
                input.key_pressed(egui::Key::Escape),
            )
        });
        let inside = pointer.is_some_and(|at| {
            open.rect.expand(10.0).contains(at) || open.link.expand(6.0).contains(at)
        });
        // A drag that began inside may leave the window before it ends.
        if inside || (held && !pressed && open.rect.is_positive() && ctx.dragged_id().is_some()) {
            open.last_inside = Instant::now();
        }
        if escape
            || open.generation != self.generation
            || (pressed && !inside)
            || open.last_inside.elapsed() > GRACE
        {
            return;
        }
        if !inside {
            ctx.request_repaint_after(GRACE);
        }

        let screen = ctx.screen_rect();
        let below = open.link.center().y < screen.center().y;
        let room = if below {
            screen.bottom() - open.link.bottom()
        } else {
            open.link.top() - screen.top()
        };
        let count = open.parts.len().max(1) as f32;
        let max = Vec2::new(screen.width() * 0.9, ((room - FOOTER) / count).max(120.0));
        let area = egui::Area::new(egui::Id::new("ddpdf_peek"))
            .order(egui::Order::Tooltip)
            .constrain(true);
        let area = match open.pinned_at {
            Some(position) => area.fixed_pos(position),
            None if below => area.fixed_pos(open.link.left_bottom() + Vec2::new(0.0, 4.0)),
            None => area
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(open.link.left_top() - Vec2::new(0.0, 4.0)),
        };
        let mut resizing = false;
        let mut restored = false;
        let shown = area.show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                let changed = open
                    .parts
                    .iter()
                    .any(|part| self.peek.views.contains_key(&self.peek_place(part)));
                let button = egui::Button::new("Reset view").small();
                if ui.add_enabled(changed, button).clicked() {
                    for part in &open.parts {
                        let place = self.peek_place(part);
                        self.peek.views.remove(&place);
                    }
                    restored = true;
                }
                let mut widest: f32 = 300.0;
                for (at, part) in open.parts.iter().enumerate() {
                    if at > 0 {
                        ui.small(format!("… goes on on p. {}", self.page_label(part.page)));
                    }
                    let (width, grip) = self.peek_picture(ui, at, part, max);
                    widest = widest.max(width);
                    resizing |= grip;
                }
                ui.set_max_width(widest);
                for note in &open.notes {
                    ui.small(note);
                }
                ui.small(
                    "Drag to look around · drag the corner to see more · double-click to reset",
                );
            });
        });
        // The corner stays where it is, so that the button is still under the
        // pointer once the pictures are small again.
        if (resizing || restored) && open.pinned_at.is_none() {
            open.pinned_at = Some(shown.response.rect.min);
        }
        open.rect = shown.response.rect;
        self.peek.open = Some(open);
    }

    /// Which remembered view belongs to a picture.
    fn peek_place(&self, part: &Part) -> ViewKey {
        view_key(
            self.document_path.clone().unwrap_or_default(),
            part.page,
            part.bounds,
            self.effective_rotation_for_page(part.page),
            self.settings.mirror_pages,
        )
    }

    /// One picture of the peek. Returns its width and whether its corner is
    /// being dragged.
    fn peek_picture(
        &mut self,
        ui: &mut egui::Ui,
        at: usize,
        part: &Part,
        max: Vec2,
    ) -> (f32, bool) {
        let key = self.uncropped_texture_key(part.page, PAGE_WIDTH);
        self.request_texture(&key);
        let Some(texture) = self.cached_texture_for_display(&key) else {
            ui.label("Loading…");
            ui.ctx().request_repaint_after(Duration::from_millis(80));
            return (0.0, false);
        };
        if !self.texture_cache.contains_key(&key) {
            // A blurry stand-in is up; come back for the sharp one.
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }
        let rotation = self.effective_rotation_for_page(part.page);
        let start = to_view(
            rotation,
            self.settings.mirror_pages,
            None,
            super::references_view::peek_rect(part.bounds),
        );
        let aspect = texture.size_vec2().y / texture.size_vec2().x.max(1.0);
        let place = self.peek_place(part);
        let mut view = self.peek.views.get(&place).copied().unwrap_or_default();
        // What is shown may be cut back to the room there is now; what the
        // reader left is only replaced when they change it.
        let (uv, size, pan, grow) = window(start, aspect, max, view.pan, view.grow);

        let (rect, picture) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
        let grip_rect = Rect::from_min_max(rect.max - Vec2::splat(GRIP), rect.max);
        let grip = ui.interact(grip_rect, ui.id().with(("grip", at)), egui::Sense::drag());

        // Shares of the page per point.
        let per_point = Vec2::new(uv.width() / size.x, uv.height() / size.y);
        let mut moved = Vec2::ZERO;
        if picture.dragged() {
            moved += picture.drag_delta();
        }
        if picture.hovered() || grip.hovered() {
            moved += ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta));
        }
        if moved != Vec2::ZERO {
            view.pan = pan - Vec2::new(moved.x * per_point.x, moved.y * per_point.y);
        }
        if grip.dragged() {
            view.grow = grow + grip.drag_delta();
        }
        if picture.double_clicked() {
            self.peek.views.remove(&place);
        } else if moved != Vec2::ZERO || grip.dragged() {
            self.peek.views.insert(place, view);
        }
        if picture.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if grip.hovered() || grip.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
        } else if picture.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        ui.painter()
            .rect_filled(grip_rect, 3.0, Color32::from_black_alpha(150));
        for step in [4.0, 8.0, 12.0] {
            ui.painter().line_segment(
                [
                    egui::pos2(rect.right() - step, rect.bottom() - 2.0),
                    egui::pos2(rect.right() - 2.0, rect.bottom() - step),
                ],
                egui::Stroke::new(1.0_f32, Color32::WHITE),
            );
        }
        (size.x, grip.dragged())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_to_the_same_place_share_its_view() {
        let key = |bounds| view_key(PathBuf::from("a.pdf"), 3, bounds, 0, false);
        assert_eq!(key([0.1, 0.4, 0.9, 0.5]), key([0.1001, 0.4, 0.9, 0.62]));
        assert_ne!(key([0.1, 0.4, 0.9, 0.5]), key([0.1, 0.6, 0.9, 0.7]));
    }

    const START: [f32; 4] = [0.1, 0.4, 0.9, 0.5];
    const MAX: Vec2 = Vec2::new(1000.0, 600.0);

    #[test]
    fn at_first_a_peek_shows_the_place_undistorted() {
        let (uv, size, _, _) = window(START, 1.4, MAX, Vec2::ZERO, Vec2::ZERO);
        assert!((uv.min.x - 0.1).abs() < 1e-4 && (uv.max.y - 0.5).abs() < 1e-4);
        assert!(size.x <= PEEK_BOX.x + 1e-3 && size.y <= PEEK_BOX.y + 1e-3);
        assert!((size.x / size.y - 0.8 / (0.1 * 1.4)).abs() < 1e-3);
    }

    #[test]
    fn dragging_and_enlarging_stay_on_the_page_at_the_same_scale() {
        let (first, small, _, _) = window(START, 1.4, MAX, Vec2::ZERO, Vec2::ZERO);
        // Further down than the page goes.
        let (uv, _, pan, _) = window(START, 1.4, MAX, Vec2::new(0.0, 5.0), Vec2::ZERO);
        assert!((uv.max.y - 1.0).abs() < 1e-4 && (pan.y - 0.5).abs() < 1e-4);
        // A taller window shows more below, without zooming.
        let (more, large, _, grow) = window(START, 1.4, MAX, Vec2::ZERO, Vec2::new(0.0, 100.0));
        assert!((grow.y - 100.0).abs() < 1e-3 && large.x == small.x);
        assert!((more.min.y - first.min.y).abs() < 1e-4);
        assert!((more.height() / large.y - first.height() / small.y).abs() < 1e-6);
        // Never past the limit, never smaller than at first.
        let (_, huge, _, _) = window(START, 1.4, MAX, Vec2::ZERO, Vec2::splat(9000.0));
        assert!(huge.x <= MAX.x + 1e-3 && huge.y <= MAX.y + 1e-3);
        let (_, same, _, _) = window(START, 1.4, MAX, Vec2::ZERO, Vec2::splat(-9000.0));
        assert_eq!(same, small);
    }
}
