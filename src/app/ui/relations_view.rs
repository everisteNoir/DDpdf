//! What the item chosen in the Structure list is related to: its section,
//! its proof or statement, what it mentions and what mentions it, with the
//! way each link was found, and a small map of them.

use crate::app::structure::ItemRef;
use crate::app::*;
use crate::math::structure::{Basis, Loc, Resolution, Spot, Target};
use std::path::Path;

/// Links listed per group; a hub such as a basic lemma may be cited hundreds
/// of times.
const MAX_PER_GROUP: usize = 40;
/// Nodes on the map besides the chosen item.
const MAX_MAP_NODES: usize = 12;
pub(super) const PANEL_HEIGHT: f32 = 170.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    Section,
    Proves,
    ProvedBy,
    Cites,
    CitedBy,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Section => "In",
            Self::Proves => "Proof of",
            Self::ProvedBy => "Proved by",
            Self::Cites => "Mentions",
            Self::CitedBy => "Mentioned by",
        }
    }
}

/// How sure a link is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    /// The text names the target, or the position says it (a section).
    Plain,
    /// The text says so: "Proof of Theorem 2.3".
    Written,
    /// Position only; the reader should check.
    Inferred,
    /// Several objects carry the number mentioned.
    Ambiguous,
    /// No object carries it.
    Unresolved,
}

#[derive(Debug, Clone)]
pub(super) struct Link {
    pub group: Group,
    pub title: String,
    pub page: usize,
    pub status: Status,
    /// How it was found, for the tooltip.
    pub note: String,
    /// Where to go: page and box, as fractions.
    pub target: (usize, [f32; 4]),
}

impl DdPdfApp {
    /// The links of an item, grouped in the order of `Group`.
    fn relation_links(&mut self, path: &Path, at: ItemRef) -> Vec<Link> {
        let Some(graph) = self.structure.graph(path) else {
            return Vec::new();
        };
        let relations = graph.relations(Loc {
            page: at.page,
            index: at.index,
        });
        let state = &self.structure;
        let item_info = |loc: Loc| {
            state
                .item(
                    path,
                    ItemRef {
                        page: loc.page,
                        index: loc.index,
                    },
                )
                .map(|item| (item.label.clone(), item.page as usize, item.bounds))
        };
        let spot_info = |spot: Spot| state.spot_info(path, spot);
        let mut links = Vec::new();
        let mut push = |group, (title, page, bounds): (String, usize, [f32; 4]), status, note| {
            links.push(Link {
                group,
                title,
                page,
                status,
                note,
                target: (page, bounds),
            });
        };
        if let Some(info) = relations.section.and_then(item_info) {
            push(
                Group::Section,
                info,
                Status::Plain,
                "The section above it".to_owned(),
            );
        }
        let basis = |basis| match basis {
            Basis::Written => Status::Written,
            Basis::Inferred => Status::Inferred,
        };
        if let Some(link) = &relations.proves {
            if let Some(info) = item_info(link.statement) {
                push(
                    Group::Proves,
                    info,
                    basis(link.basis),
                    link.evidence.clone(),
                );
            }
        }
        for link in relations.proved_by.iter().take(MAX_PER_GROUP) {
            if let Some(info) = item_info(link.proof) {
                push(
                    Group::ProvedBy,
                    info,
                    basis(link.basis),
                    link.evidence.clone(),
                );
            }
        }
        for index in relations.cites.iter().take(MAX_PER_GROUP) {
            let citation = &graph.citations[*index];
            let Some(mention) = state
                .references(path, citation.page)
                .and_then(|found| found.mentions.get(citation.mention))
            else {
                continue;
            };
            // A bracketed number that names no entry is most likely not a citation.
            if mention.target == Target::Citation
                && !matches!(citation.resolution, Resolution::Resolved(_))
            {
                continue;
            }
            let here = (citation.page, mention.bounds);
            let context = format!("…{}…", mention.context.trim());
            match &citation.resolution {
                Resolution::Resolved(spot) => {
                    if let Some((label, page, bounds)) = spot_info(*spot) {
                        push(
                            Group::Cites,
                            (format!("{} → {label}", mention.text), page, bounds),
                            if citation.by_context {
                                Status::Inferred
                            } else {
                                Status::Plain
                            },
                            if citation.by_context {
                                format!(
                                    "The number is used more than once; this one was chosen by position (same section or chapter, or the next list of references). {context}"
                                )
                            } else {
                                context
                            },
                        );
                    }
                }
                Resolution::Ambiguous(spots) => {
                    let names: Vec<String> = spots
                        .iter()
                        .take(4)
                        .filter_map(|spot| spot_info(*spot))
                        .map(|(label, page, _)| format!("{label} (p. {})", page + 1))
                        .collect();
                    push(
                        Group::Cites,
                        (
                            format!("{} → {} candidates", mention.text, spots.len()),
                            here.0,
                            here.1,
                        ),
                        Status::Ambiguous,
                        format!("Could be {}", names.join(", ")),
                    );
                }
                Resolution::Unresolved => push(
                    Group::Cites,
                    (format!("{} → not found", mention.text), here.0, here.1),
                    Status::Unresolved,
                    "No object with this number was found; its page may not be read yet".to_owned(),
                ),
            }
        }
        for index in relations.cited_by.iter().take(MAX_PER_GROUP) {
            let citation = &graph.citations[*index];
            let Some(mention) = state
                .references(path, citation.page)
                .and_then(|found| found.mentions.get(citation.mention))
            else {
                continue;
            };
            let title = citation
                .source
                .and_then(item_info)
                .map_or_else(|| "Text".to_owned(), |(label, _, _)| label);
            push(
                Group::CitedBy,
                (title, citation.page, mention.bounds),
                if citation.by_context {
                    Status::Inferred
                } else {
                    Status::Plain
                },
                format!("…{}…", mention.context.trim()),
            );
        }
        links
    }

    /// The panel under the list. Returns where the reader asked to go.
    pub(super) fn relations_panel(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        at: ItemRef,
    ) -> Option<(usize, [f32; 4])> {
        let item = self.structure.item(path, at)?.clone();
        let links = self.relation_links(path, at);
        let p = self.palette();
        let mut jump = None;
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&item.label).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.structure.map_open {
                    "Close map"
                } else {
                    "Map"
                };
                if ui.small_button(label).clicked() {
                    self.structure.map_open = !self.structure.map_open;
                }
            });
        });
        egui::ScrollArea::vertical()
            .id_salt("relations")
            .max_height(PANEL_HEIGHT - 28.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if links.is_empty() {
                    ui.small("No relations found.");
                }
                let mut last = None;
                for link in &links {
                    if last != Some(link.group) {
                        last = Some(link.group);
                        ui.label(egui::RichText::new(link.group.title()).small().weak());
                    }
                    let page = self.page_label(link.page);
                    ui.horizontal(|ui| {
                        let text = egui::RichText::new(&link.title).color(p.text);
                        let response = ui
                            .add(
                                egui::Label::new(text)
                                    .truncate()
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(&link.note);
                        if response.clicked() {
                            jump = Some(link.target);
                        }
                        ui.small(format!("p. {page}"));
                        if let Some((tag, color)) = status_tag(&p, link.status) {
                            ui.label(egui::RichText::new(tag).small().italics().color(color));
                        }
                    });
                }
            });
        jump
    }

    /// The small map of the chosen item's neighbourhood.
    pub(in crate::app) fn relations_map(&mut self, ctx: &egui::Context) {
        if !self.structure.map_open {
            return;
        }
        let (Some(path), Some(at)) = (self.document_path.clone(), self.structure.selected) else {
            return;
        };
        let Some(item) = self.structure.item(&path, at).cloned() else {
            return;
        };
        let links = self.relation_links(&path, at);
        let p = self.palette();
        let mut open = true;
        let mut jump = None;
        egui::Window::new(format!("Map · {}", item.label))
            .id(egui::Id::new("ddpdf_relations_map"))
            .open(&mut open)
            .collapsible(false)
            .default_size(Vec2::new(380.0, 340.0))
            .show(ctx, |ui| {
                let legend = ui.available_width();
                let size = Vec2::new(legend, (ui.available_height() - 22.0).max(200.0));
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                jump = draw_map(ui, &p, rect, &item.label, &links);
                ui.small("solid: stated · dashed: from position · dotted: ambiguous or not found");
            });
        if !open {
            self.structure.map_open = false;
        }
        if let Some((page, bounds)) = jump {
            self.jump_to_bounds(page, bounds);
        }
    }

    pub(super) fn jump_to_bounds(&mut self, page: usize, bounds: [f32; 4]) {
        let [x0, y0, x1, _] = bounds;
        self.structure.highlight = Some((page, bounds));
        self.go_to_page_at(page, (x0 + x1) * 0.5, y0);
    }
}

fn status_tag(p: &Palette, status: Status) -> Option<(&'static str, Color32)> {
    match status {
        Status::Plain => None,
        Status::Written => Some(("stated", p.text_muted)),
        Status::Inferred => Some(("inferred", p.accent)),
        Status::Ambiguous => Some(("ambiguous", p.accent)),
        Status::Unresolved => Some(("not found", p.danger)),
    }
}

/// Draws the chosen item in the middle and its links around it. Returns the
/// target of a clicked node.
fn draw_map(
    ui: &mut egui::Ui,
    p: &Palette,
    rect: Rect,
    centre_label: &str,
    links: &[Link],
) -> Option<(usize, [f32; 4])> {
    let painter = ui.painter_at(rect);
    let centre = rect.center();
    let shown = &links[..links.len().min(MAX_MAP_NODES)];
    let radius =
        Vec2::new(rect.width() * 0.5 - 60.0, rect.height() * 0.5 - 22.0).max(Vec2::splat(40.0));
    let node_size = Vec2::new(112.0, 26.0);
    let mut jump = None;
    let mut centre_rect = Rect::from_center_size(centre, node_size);
    centre_rect = centre_rect.expand2(Vec2::new(4.0, 2.0));
    for (index, link) in shown.iter().enumerate() {
        let angle =
            std::f32::consts::TAU * index as f32 / shown.len() as f32 - std::f32::consts::FRAC_PI_2;
        let at = centre + Vec2::new(angle.cos() * radius.x, angle.sin() * radius.y);
        let node = Rect::from_center_size(at, node_size);
        let (colour, dotted) = match link.status {
            Status::Ambiguous | Status::Unresolved => (p.text_muted, true),
            Status::Inferred => (p.accent, false),
            _ => (p.text_soft, false),
        };
        let stroke = egui::Stroke::new(1.2_f32, colour);
        // From the edge of one box to the edge of the other.
        let from = clip_to(centre_rect, centre, at);
        let to = clip_to(node, at, centre);
        let points = [from, to];
        if dotted {
            painter.extend(egui::Shape::dashed_line(&points, stroke, 2.0, 4.0));
        } else if link.status == Status::Inferred {
            painter.extend(egui::Shape::dashed_line(&points, stroke, 7.0, 4.0));
        } else {
            painter.line_segment(points, stroke);
        }
        // The arrow points from the one that refers to the one referred to.
        let (tail, head) = match link.group {
            Group::CitedBy | Group::ProvedBy | Group::Section => (to, from),
            Group::Cites | Group::Proves => (from, to),
        };
        let direction = (head - tail).normalized();
        painter.arrow(head - direction * 9.0, direction * 9.0, stroke);
        painter.text(
            from.lerp(to, 0.5) + Vec2::new(6.0, 0.0),
            egui::Align2::LEFT_CENTER,
            link.group.title().to_lowercase(),
            compact_font(p, 9.5),
            p.text_muted,
        );
        let response = ui
            .interact(
                node,
                ui.id().with(("map_node", index)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{}\n{}", link.title, link.note));
        painter.rect(
            node,
            p.control_rounding,
            if response.hovered() {
                p.hover
            } else {
                p.raised
            },
            egui::Stroke::new(1.0_f32, colour),
        );
        let title = match link.status {
            // The mention, which has no target to name.
            Status::Ambiguous | Status::Unresolved => link.title.split(" →").next(),
            _ => link.title.rsplit("→ ").next(),
        }
        .unwrap_or(&link.title);
        painter.text(
            node.center(),
            egui::Align2::CENTER_CENTER,
            shorten(title, 17),
            text_font(p, 11.0),
            p.text,
        );
        if response.clicked() {
            jump = Some(link.target);
        }
    }
    painter.rect(
        centre_rect,
        p.control_rounding,
        p.hover,
        egui::Stroke::new(1.5_f32, p.accent),
    );
    painter.text(
        centre,
        egui::Align2::CENTER_CENTER,
        shorten(centre_label, 17),
        text_font(p, 12.0),
        p.text,
    );
    if links.len() > shown.len() {
        painter.text(
            rect.right_bottom(),
            egui::Align2::RIGHT_BOTTOM,
            format!("+{} more in the list", links.len() - shown.len()),
            compact_font(p, 10.0),
            p.text_muted,
        );
    }
    jump
}

/// Where the line from `inside` (the middle of `rect`) to `outside` leaves it.
fn clip_to(rect: Rect, inside: egui::Pos2, outside: egui::Pos2) -> egui::Pos2 {
    let direction = outside - inside;
    if direction.length() < 1.0 {
        return inside;
    }
    let half = rect.size() * 0.5;
    let scale = (half.x / direction.x.abs().max(1e-3)).min(half.y / direction.y.abs().max(1e-3));
    inside + direction * scale.min(1.0)
}

fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        text.chars().take(limit - 1).collect::<String>() + "…"
    }
}
