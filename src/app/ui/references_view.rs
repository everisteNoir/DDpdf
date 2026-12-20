//! References in the text as links: a mention that names one object has a
//! box around it, resting on it shows what it points at (a picture of that
//! place), a click goes there, and a statement can be pinned in a window to
//! stay in view while reading on.

use crate::app::structure::Pin;
use crate::app::*;
use crate::math::structure::Resolution;
use crate::pdf::PdfLinkTarget;

/// Raster width of the cropped picture of a target.
const PEEK_WIDTH: i32 = 720;
/// The largest the preview is shown, in points.
const PEEK_BOX: Vec2 = Vec2::new(460.0, 300.0);
/// The largest a pinned statement is shown.
const PIN_BOX: Vec2 = Vec2::new(520.0, 420.0);
/// A crop is at least this share of the page each way.
const MIN_SPAN: f32 = 0.06;

/// The region to show for something at `bounds`: a little room around it, and
/// at least `MIN_SPAN` each way, inside the page.
fn peek_rect(bounds: [f32; 4]) -> [f32; 4] {
    let grow = |low: f32, high: f32, pad: f32| {
        let (mut low, mut high) = (low - pad, high + pad);
        if high - low < MIN_SPAN {
            let middle = (low + high) * 0.5;
            (low, high) = (middle - MIN_SPAN * 0.5, middle + MIN_SPAN * 0.5);
        }
        if low < 0.0 {
            high -= low;
            low = 0.0;
        }
        if high > 1.0 {
            low -= high - 1.0;
            high = 1.0;
        }
        (low.max(0.0), high)
    };
    let (x0, x1) = grow(bounds[0], bounds[2], 0.01);
    let (y0, y1) = grow(bounds[1], bounds[3], 0.008);
    [x0, y0, x1, y1]
}

/// `size` scaled down to fit in `limit`, keeping its shape.
fn fit(size: Vec2, limit: Vec2) -> Vec2 {
    let scale = (limit.x / size.x.max(1.0)).min(limit.y / size.y.max(1.0));
    size * scale
}

/// Whether `bounds` and any of `others` share some area.
fn overlaps_any(others: &[[f32; 4]], bounds: [f32; 4]) -> bool {
    others.iter().any(|other| {
        other[0] < bounds[2] && bounds[0] < other[2] && other[1] < bounds[3] && bounds[1] < other[3]
    })
}

/// A hollow box around a link, tinted while the pointer rests on it; dashed
/// for a link chosen by position.
pub(in crate::app) fn link_box(
    ui: &egui::Ui,
    rect: Rect,
    ink: Color32,
    dashed: bool,
    hovered: bool,
) {
    let frame = rect.expand2(Vec2::new(1.5, 1.0));
    let stroke = egui::Stroke::new(1.0_f32, ink.gamma_multiply(0.9));
    if dashed {
        let outline = [
            frame.left_top(),
            frame.right_top(),
            frame.right_bottom(),
            frame.left_bottom(),
            frame.left_top(),
        ];
        ui.painter()
            .extend(egui::Shape::dashed_line(&outline, stroke, 3.0, 2.0));
    } else {
        ui.painter().rect_stroke(frame, 2.0, stroke);
    }
    if hovered {
        ui.painter()
            .rect_filled(rect, 2.0, ink.gamma_multiply(0.14));
    }
}

/// The box of a link that covers only the number of a mention ("IV" of "Sect.
/// IV"): the whole mention when it ends where the link does, on the same line.
fn reach_back(link: [f32; 4], mention: [f32; 4]) -> [f32; 4] {
    let [x0, y0, x1, y1] = mention;
    let same_line = y0 < link[3] && link[1] < y1;
    let ends_together = (x1 - link[2]).abs() < 0.012 && x0 <= link[0] + 0.002;
    if same_line && ends_together {
        [
            x0.min(link[0]),
            y0.min(link[1]),
            link[2].max(x1),
            y1.max(link[3]),
        ]
    } else {
        link
    }
}

/// What a mention points at, ready to draw.
struct Shown {
    rect: Rect,
    label: String,
    page: usize,
    bounds: [f32; 4],
    /// What of it stands on later pages: the rest of a statement or a table.
    more: Vec<(usize, [f32; 4])>,
    by_context: bool,
    /// Named by where it stands ("the previous lemma"), not by a number.
    relative: bool,
    /// Names an entry of the list of references.
    citation: bool,
}

impl DdPdfApp {
    /// The colour of a link's box: the one the PDF gives the link when the
    /// setting says so, else the colour for links to the list of references
    /// or for any other.
    pub(in crate::app) fn link_ink(&self, citation: bool, pdf: Option<[u8; 3]>) -> Color32 {
        let [red, green, blue] = match pdf {
            Some(own) if self.settings.link_use_pdf_colors => own,
            _ if citation => self.settings.link_color_citation,
            _ => self.settings.link_color_other,
        };
        Color32::from_rgb(red, green, blue)
    }

    /// What a link of the PDF stands on, when the text says: whether it is a
    /// bracketed number that names an entry of the list of references, and
    /// the whole of the mention (hyperref links only the number of "Sect. IV"
    /// or "Theorem 2"; the box takes in the word before it).
    pub(in crate::app) fn pdf_link_mention(
        &self,
        page_index: usize,
        bounds: [f32; 4],
    ) -> Option<(bool, [f32; 4])> {
        let path = self.document_path.as_ref()?;
        let found = self.structure.references(path, page_index)?;
        let mention = found
            .mentions
            .iter()
            .find(|mention| overlaps_any(&[bounds], mention.bounds))?;
        let citation = mention.target == crate::math::structure::Target::Citation;
        let span = reach_back(bounds, mention.bounds);
        Some((citation, span))
    }

    /// A picture of a place in the open document, or `None` until it has been
    /// drawn (it is asked for, and the next frame shows it).
    fn peek_texture(&mut self, page: usize, bounds: [f32; 4]) -> Option<egui::TextureHandle> {
        let crop = CropKey::from_rect(peek_rect(bounds))?;
        let key = TextureKey {
            crop: Some(crop),
            ..self.uncropped_texture_key(page, PEEK_WIDTH)
        };
        if let Some(texture) = self.cached_texture_for_display(&key) {
            return Some(texture);
        }
        self.request_texture(&key);
        None
    }

    /// Draws a box around each mention on a page and makes it a link.
    pub(in crate::app) fn draw_mentions(
        &mut self,
        ui: &mut egui::Ui,
        view: PageView,
        page_index: usize,
        image_rect: Rect,
        slot: usize,
    ) {
        if !self.settings.reference_links {
            return;
        }
        let Some(path) = self.document_path.clone() else {
            return;
        };
        let Some(graph) = self.structure.graph(&path) else {
            return;
        };
        let citations = graph.citations_on(page_index);
        // A mention the PDF already links is left to its own link (which
        // takes a peek too).
        let own_links: Vec<[f32; 4]> = self
            .page_links
            .get(&path)
            .and_then(|pages| pages.get(&page_index))
            .map(|links| {
                links
                    .iter()
                    .filter(|link| matches!(link.target, PdfLinkTarget::InternalPage(_)))
                    .map(|link| link.bounds)
                    .collect()
            })
            .unwrap_or_default();
        let mut shown = Vec::new();
        if let Some(found) = self.structure.references(&path, page_index) {
            // A page read after the graph was built has no citations in it yet.
            if citations.len() != found.mentions.len() {
                return;
            }
            for (citation, mention) in citations.iter().zip(&found.mentions) {
                let Resolution::Resolved(spot) = &citation.resolution else {
                    continue;
                };
                if !self.view_shows(view, mention.bounds)
                    || overlaps_any(&own_links, mention.bounds)
                    || self.structure.mention_removed(&path, mention)
                {
                    continue;
                }
                let Some((label, page, bounds)) = self.structure.spot_info(&path, *spot) else {
                    continue;
                };
                let more = self.structure.more_parts(&path, *spot);
                let [x0, y0, x1, y1] = self.transform_pdf_bounds(view, mention.bounds);
                shown.push(Shown {
                    rect: Rect::from_min_max(
                        egui::pos2(
                            image_rect.left() + x0 * image_rect.width(),
                            image_rect.top() + y0 * image_rect.height(),
                        ),
                        egui::pos2(
                            image_rect.left() + x1 * image_rect.width(),
                            image_rect.top() + y1 * image_rect.height(),
                        ),
                    ),
                    label,
                    page,
                    bounds,
                    more,
                    by_context: citation.by_context,
                    relative: citation.relative,
                    citation: mention.target == crate::math::structure::Target::Citation,
                });
            }
        }
        for (index, target) in shown.into_iter().enumerate() {
            let response = ui.interact(
                target.rect,
                egui::Id::new(("reference_link", self.generation, slot, index)),
                egui::Sense::click(),
            );
            let ink = self.link_ink(target.citation, None);
            // A link chosen by position, not by the text, has a dashed box.
            link_box(
                ui,
                target.rect,
                ink,
                target.by_context || target.relative,
                response.hovered(),
            );
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let response = response.on_hover_ui_at_pointer(|ui| self.peek_ui(ui, &target));
            if response.clicked() {
                self.jump_to_bounds(target.page, target.bounds);
            }
            response.context_menu(|ui| {
                if ui.button("Go there").clicked() {
                    self.jump_to_bounds(target.page, target.bounds);
                    ui.close_menu();
                }
                if ui.button("Pin on screen").clicked() {
                    self.pin_statement(&target.label, target.page, target.bounds);
                    ui.close_menu();
                }
            });
        }
    }

    /// Follows a link of the PDF itself to the place the peek showed: the
    /// statement, entry or equation that starts at the height it names (and what
    /// goes on from it), else that height, else the top of the page.
    pub(in crate::app) fn follow_internal_link(&mut self, page: usize, top: Option<f32>) {
        let Some(top) = top else {
            return self.go_to_page(page);
        };
        let known = self
            .document_path
            .as_deref()
            .and_then(|path| self.structure.spot_at(path, page, top));
        match known {
            Some(bounds) => self.jump_to_bounds(page, bounds),
            None => self.go_to_spot(page, 0.5, top),
        }
    }

    /// The take-a-peek preview of where a link of the PDF itself lands: the
    /// part of the page from the height it names, or the top of the page.
    pub(in crate::app) fn peek_destination(
        &mut self,
        ui: &mut egui::Ui,
        page: usize,
        top: Option<f32>,
    ) {
        // What the document has there, else a band of the page from that height.
        let known = match (&self.document_path, top) {
            (Some(path), Some(top)) => self.structure.spot_at(path, page, top),
            _ => None,
        };
        let bounds = known.unwrap_or_else(|| match top {
            Some(top) => [0.05, (top - 0.01).max(0.0), 0.95, (top + 0.09).min(1.0)],
            None => [0.0, 0.0, 1.0, 0.25],
        });
        let more = match (&self.document_path, known) {
            (Some(path), Some(_)) => self.structure.more_at(path, page, bounds),
            _ => Vec::new(),
        };
        self.peek_parts(ui, (page, bounds), &more);
        ui.small(format!("p. {} · click to go there", self.page_label(page)));
    }

    /// The pictures of a place and of what goes on from it on later pages.
    fn peek_parts(
        &mut self,
        ui: &mut egui::Ui,
        first: (usize, [f32; 4]),
        more: &[(usize, [f32; 4])],
    ) {
        for (at, (page, bounds)) in std::iter::once(first)
            .chain(more.iter().copied())
            .enumerate()
        {
            if at > 0 {
                ui.small(format!("… goes on on p. {}", self.page_label(page)));
            }
            match self.peek_texture(page, bounds) {
                Some(texture) => {
                    let size = fit(texture.size_vec2(), PEEK_BOX);
                    ui.image((texture.id(), size));
                }
                None => {
                    ui.label("Loading…");
                    ui.ctx().request_repaint_after(Duration::from_millis(80));
                }
            }
        }
    }

    fn peek_ui(&mut self, ui: &mut egui::Ui, target: &Shown) {
        self.peek_parts(ui, (target.page, target.bounds), &target.more);
        ui.small(format!(
            "{} · p. {}",
            target.label,
            self.page_label(target.page)
        ));
        if target.by_context {
            ui.small(
                "The number is used more than once; this one was chosen by position (same section or chapter, or the next list of references).",
            );
        }
        if target.relative {
            ui.small(
                "Named by where it stands (\"the previous ...\"): the nearest one of that kind in that direction.",
            );
        }
        ui.small("Click to go there · right-click to pin");
    }

    pub(in crate::app) fn pin_statement(&mut self, title: &str, page: usize, bounds: [f32; 4]) {
        if let Some(path) = self.document_path.clone() {
            self.structure.pin(Pin {
                path,
                title: title.to_owned(),
                page,
                bounds,
            });
        }
    }

    /// The pinned statements of the open document, each in a window.
    pub(in crate::app) fn pinned_statements(&mut self, ctx: &egui::Context) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        let pins: Vec<Pin> = self
            .structure
            .pins
            .iter()
            .filter(|pin| pin.path == path)
            .cloned()
            .collect();
        let mut closed = Vec::new();
        let mut go_to = None;
        for (index, pin) in pins.iter().enumerate() {
            let mut open = true;
            let title = format!("{} · p. {}", pin.title, self.page_label(pin.page));
            egui::Window::new(title)
                .id(egui::Id::new((
                    "ddpdf_pin",
                    pin.page,
                    (pin.bounds[1] * 1000.0) as i32,
                    (pin.bounds[0] * 1000.0) as i32,
                )))
                .open(&mut open)
                .resizable(false)
                .default_pos(egui::pos2(
                    80.0 + 36.0 * index as f32,
                    140.0 + 30.0 * index as f32,
                ))
                .show(ctx, |ui| match self.peek_texture(pin.page, pin.bounds) {
                    Some(texture) => {
                        let size = fit(texture.size_vec2(), PIN_BOX);
                        let picture = ui
                            .add(egui::Image::new((texture.id(), size)).sense(egui::Sense::click()))
                            .on_hover_text("Click to go to it in the document");
                        if picture.clicked() {
                            go_to = Some((pin.page, pin.bounds));
                        }
                    }
                    None => {
                        ui.label("Loading…");
                        ui.ctx().request_repaint_after(Duration::from_millis(80));
                    }
                });
            if !open {
                closed.push(pin.clone());
            }
        }
        if !closed.is_empty() {
            self.structure.pins.retain(|pin| !closed.contains(pin));
        }
        if let Some((page, bounds)) = go_to {
            self.jump_to_bounds(page, bounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_keeps_room_around_a_line_and_stays_inside_the_page() {
        // A line of an equation is far thinner than the smallest crop.
        let [x0, y0, x1, y1] = peek_rect([0.2, 0.50, 0.8, 0.52]);
        assert!(y1 - y0 >= MIN_SPAN - 1e-6 && x1 - x0 >= 0.6);
        // Near the top edge the region is moved down, not cut.
        let [_, top, _, bottom] = peek_rect([0.1, 0.0, 0.9, 0.01]);
        assert!(top >= 0.0 && bottom - top >= MIN_SPAN - 1e-6);
        let [_, top, _, bottom] = peek_rect([0.1, 0.99, 0.9, 1.0]);
        assert!(bottom <= 1.0 && bottom - top >= MIN_SPAN - 1e-6);
    }

    #[test]
    fn a_link_on_the_number_is_boxed_with_the_word_before_it() {
        // "Sect. IV": the link covers "IV" only.
        let link = [0.40, 0.30, 0.43, 0.32];
        let mention = [0.34, 0.30, 0.43, 0.32];
        assert_eq!(reach_back(link, mention), mention);
        // A mention elsewhere on the line is not joined.
        assert_eq!(reach_back(link, [0.10, 0.30, 0.20, 0.32]), link);
        // Nor one on another line.
        assert_eq!(reach_back(link, [0.34, 0.50, 0.43, 0.52]), link);
    }

    #[test]
    fn a_picture_is_scaled_down_to_fit_and_never_distorted() {
        let size = fit(Vec2::new(720.0, 900.0), PEEK_BOX);
        assert!(size.x <= PEEK_BOX.x + 1e-3 && size.y <= PEEK_BOX.y + 1e-3);
        assert!((size.x / size.y - 0.8).abs() < 1e-3);
    }
}
