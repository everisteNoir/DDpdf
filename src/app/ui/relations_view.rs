//! What the item chosen in the Structure list is related to: its section,
//! its proof or statement, what it mentions and what mentions it, with the
//! way each link was found, and a small map of them.

use crate::app::structure::{mention_key, Chapter, ItemRef, MapView};
use crate::app::structure_store::ManualLink;
use crate::app::*;
use crate::math::structure::{Basis, Loc, MathItem, Resolution, Spot, Target};
use std::path::Path;

/// Links listed per group; a hub such as a basic lemma may be cited hundreds
/// of times.
const MAX_PER_GROUP: usize = 40;
/// Nodes on the map besides the chosen item.
const MAX_MAP_NODES: usize = 12;
pub(super) const PANEL_HEIGHT: f32 = 170.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Group {
    Section,
    Proves,
    ProvedBy,
    Cites,
    CitedBy,
    /// Links the reader removed, to bring back.
    Removed,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Section => "In",
            Self::Proves => "Proof of",
            Self::ProvedBy => "Proved by",
            Self::Cites => "Mentions",
            Self::CitedBy => "Mentioned by",
            Self::Removed => "Removed by you",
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
    /// Added by the reader.
    Added,
    /// Taken away by the reader.
    Removed,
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
    /// What the reader may do to the link.
    pub edit: Option<LinkEdit>,
}

/// A change to a link, from its menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LinkEdit {
    /// Take the link away (or give it back).
    Set { link: ManualLink, on: bool },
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
        let mut push =
            |group, (title, page, bounds): (String, usize, [f32; 4]), status, note, edit| {
                links.push(Link {
                    group,
                    title,
                    page,
                    status,
                    note,
                    target: (page, bounds),
                    edit,
                });
            };
        if let Some(info) = relations.section.and_then(item_info) {
            push(
                Group::Section,
                info,
                Status::Plain,
                "The section above it".to_owned(),
                None,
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
                    None,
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
                    None,
                );
            }
        }
        let manual = state.links(path);
        let removal = |mention: &crate::math::structure::Reference| ManualLink::Removed {
            mention: mention_key(mention),
        };
        let mut removed = Vec::new();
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
            let link = removal(mention);
            if manual.contains(&link) {
                removed.push((mention.text.clone(), here, link));
                continue;
            }
            let take_away = Some(LinkEdit::Set { link, on: false });
            let context = format!("…{}…", mention.context.trim());
            match &citation.resolution {
                Resolution::Resolved(spot) => {
                    if let Some((label, page, bounds)) = spot_info(*spot) {
                        let position = citation.by_context || citation.relative;
                        push(
                            Group::Cites,
                            (format!("{} → {label}", mention.text), page, bounds),
                            if position {
                                Status::Inferred
                            } else {
                                Status::Plain
                            },
                            if citation.relative {
                                format!(
                                    "Named by where it stands: the nearest one of that kind in that direction. {context}"
                                )
                            } else if citation.by_context {
                                format!(
                                    "The number is used more than once; this one was chosen by position (same section or chapter, or the next list of references). {context}"
                                )
                            } else {
                                context
                            },
                            take_away,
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
                        take_away,
                    );
                }
                // "The previous lemma" with none near says nothing worth a row.
                Resolution::Unresolved if citation.relative => {}
                Resolution::Unresolved => push(
                    Group::Cites,
                    (format!("{} → not found", mention.text), here.0, here.1),
                    Status::Unresolved,
                    "No object with this number was found; its page may not be read yet".to_owned(),
                    take_away,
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
            let link = removal(mention);
            if manual.contains(&link) {
                removed.push((mention.text.clone(), (citation.page, mention.bounds), link));
                continue;
            }
            let title = citation
                .source
                .and_then(item_info)
                .map_or_else(|| "Text".to_owned(), |(label, _, _)| label);
            push(
                Group::CitedBy,
                (title, citation.page, mention.bounds),
                if citation.by_context || citation.relative {
                    Status::Inferred
                } else {
                    Status::Plain
                },
                format!("…{}…", mention.context.trim()),
                Some(LinkEdit::Set { link, on: false }),
            );
        }
        // Links the reader drew between two items.
        let this = state.item(path, at).map(MathItem::id);
        let place = |id: &str| {
            state.item_by_id(path, id).and_then(|found| {
                item_info(Loc {
                    page: found.page,
                    index: found.index,
                })
            })
        };
        for link in manual {
            let ManualLink::Added { from, to } = link else {
                continue;
            };
            let take_away = Some(LinkEdit::Set {
                link: link.clone(),
                on: false,
            });
            if this.as_deref() == Some(from.as_str()) {
                if let Some(info) = place(to) {
                    let title = format!("→ {}", info.0);
                    push(
                        Group::Cites,
                        (title, info.1, info.2),
                        Status::Added,
                        "A link you added by hand".to_owned(),
                        take_away.clone(),
                    );
                }
            }
            if this.as_deref() == Some(to.as_str()) {
                if let Some(info) = place(from) {
                    push(
                        Group::CitedBy,
                        info,
                        Status::Added,
                        "A link you added by hand".to_owned(),
                        take_away,
                    );
                }
            }
        }
        for (text, (page, bounds), link) in removed {
            push(
                Group::Removed,
                (text, page, bounds),
                Status::Removed,
                "You removed this link; it is not drawn on the page".to_owned(),
                Some(LinkEdit::Set { link, on: true }),
            );
        }
        links.sort_by_key(|link| link.group);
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
        let mut change: Option<(ManualLink, bool)> = None;
        ui.separator();
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.structure.map_open {
                    "Close map"
                } else {
                    "Map"
                };
                if ui.small_button(label).clicked() {
                    self.structure.map_open = !self.structure.map_open;
                }
                // The name gives way to the button when it is long.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&item.label).strong()).truncate());
                });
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
                        // The page and the tag stay in view; the title gives way.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some((tag, color)) = status_tag(&p, link.status) {
                                ui.label(egui::RichText::new(tag).small().italics().color(color));
                            }
                            ui.small(format!("p. {page}"));
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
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
                                    response.context_menu(|ui| {
                                        if let Some(LinkEdit::Set { link: manual, on }) = &link.edit
                                        {
                                            let label = if *on {
                                                "Bring this link back"
                                            } else {
                                                "Remove this link"
                                            };
                                            if ui.button(label).clicked() {
                                                change = Some((manual.clone(), *on));
                                                ui.close_menu();
                                            }
                                        }
                                    });
                                },
                            );
                        });
                    });
                }
            });
        if let Some((link, on)) = change {
            self.structure.change_link(path, link, on);
        }
        jump
    }

    /// The map window: the chosen item's neighbourhood, its chapter's, or the
    /// whole document's, drawn or as a list.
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
        let links: Vec<Link> = self
            .relation_links(&path, at)
            .into_iter()
            .filter(|link| link.group != Group::Removed)
            .collect();
        let chapters = self.chapter_links(&path);
        let p = self.palette();
        let mut open = true;
        let mut jump = None;
        let mut page_jump = None;
        let (mut view, mut list) = (self.structure.map_view, self.structure.map_list);
        egui::Window::new(format!("Map · {}", item.label))
            .id(egui::Id::new("ddpdf_relations_map"))
            .open(&mut open)
            .collapsible(false)
            .default_size(Vec2::new(420.0, 380.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (choice, label) in [
                        (MapView::Local, "Item"),
                        (MapView::Chapter, "Chapter"),
                        (MapView::Document, "Document"),
                    ] {
                        ui.selectable_value(&mut view, choice, label);
                    }
                    ui.checkbox(&mut list, "List");
                });
                let here = chapters
                    .as_ref()
                    .and_then(|found| found.chapter_of(item.page as usize));
                let size = Vec2::new(ui.available_width(), (ui.available_height() - 22.0).max(200.0));
                match (view, list) {
                    (MapView::Local, false) => {
                        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        jump = draw_map(ui, &p, rect, &item.label, &links);
                        ui.small(
                            "solid: stated · dashed: from position · dotted: ambiguous or not found",
                        );
                    }
                    (MapView::Local, true) => {
                        jump = link_list(ui, &p, size, &links);
                    }
                    (MapView::Chapter, false) => match (&chapters, here) {
                        (Some(found), Some(chapter)) => {
                            let chapter_links = found.links_of(chapter);
                            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            jump = draw_map(ui, &p, rect, &found.label(chapter), &chapter_links);
                            ui.small("Mentions between this chapter and the others, with their number.");
                        }
                        _ => {
                            ui.label("This item is in no chapter found.");
                        }
                    },
                    (MapView::Chapter, true) => match (&chapters, here) {
                        (Some(found), Some(chapter)) => {
                            jump = link_list(ui, &p, size, &found.links_of(chapter));
                        }
                        _ => {
                            ui.label("This item is in no chapter found.");
                        }
                    },
                    (MapView::Document, false) => match &chapters {
                        Some(found) if found.chapters.len() > 1 => {
                            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            page_jump = draw_document_map(ui, &p, rect, found, here);
                            ui.small("Arrows run from the chapter that mentions to the one mentioned; thicker is more.");
                        }
                        _ => {
                            ui.label("Fewer than two chapters were found.");
                        }
                    },
                    (MapView::Document, true) => match &chapters {
                        Some(found) => page_jump = chapter_pair_list(ui, found, size),
                        None => {
                            ui.label("No chapters found.");
                        }
                    },
                }
            });
        self.structure.map_view = view;
        self.structure.map_list = list;
        if !open {
            self.structure.map_open = false;
        }
        if let Some((page, bounds)) = jump {
            self.jump_to_bounds(page, bounds);
        }
        if let Some(page) = page_jump {
            self.go_to_page_at(page, 0.5, 0.0);
        }
    }

    /// How many mentions go from each chapter to each other, from the
    /// relations read so far, leaving out the links the reader removed.
    fn chapter_links(&mut self, path: &Path) -> Option<ChapterLinks> {
        let chapters = self.structure.chapters(path);
        if chapters.is_empty() {
            return None;
        }
        let graph = self.structure.graph(path)?;
        let state = &self.structure;
        let mut found = ChapterLinks {
            chapters: chapters.to_vec(),
            counts: vec![vec![0; chapters.len()]; chapters.len()],
        };
        for citation in &graph.citations {
            let Resolution::Resolved(spot) = &citation.resolution else {
                continue;
            };
            let target_page = match spot {
                Spot::Item(loc) => loc.page,
                Spot::Equation { page, .. } | Spot::Caption { page, .. } => *page,
                // The list of references is not part of the argument.
                Spot::Entry { .. } => continue,
            };
            let Some(mention) = state
                .references(path, citation.page)
                .and_then(|references| references.mentions.get(citation.mention))
            else {
                continue;
            };
            if state.mention_removed(path, mention) {
                continue;
            }
            if let (Some(from), Some(to)) = (
                found.chapter_of(citation.page),
                found.chapter_of(target_page),
            ) {
                found.counts[from][to] += 1;
            }
        }
        Some(found)
    }

    pub(super) fn jump_to_bounds(&mut self, page: usize, bounds: [f32; 4]) {
        let [x0, y0, x1, _] = bounds;
        self.structure.highlight = Some((page, bounds));
        self.structure.highlight_more = self
            .document_path
            .as_deref()
            .map(|path| self.structure.more_at(path, page, bounds))
            .unwrap_or_default();
        self.go_to_page_at(page, (x0 + x1) * 0.5, y0);
    }
}

fn status_tag(p: &Palette, status: Status) -> Option<(&'static str, Color32)> {
    match status {
        Status::Plain => None,
        Status::Added => Some(("added", p.accent)),
        Status::Removed => Some(("removed", p.text_muted)),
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
            Status::Added => (p.accent, false),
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
            Group::Cites | Group::Proves | Group::Removed => (from, to),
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

/// The mentions between the chapters of a document.
struct ChapterLinks {
    chapters: Vec<Chapter>,
    /// `counts[a][b]`: mentions in chapter `a` of something in chapter `b`.
    counts: Vec<Vec<u32>>,
}

impl ChapterLinks {
    fn chapter_of(&self, page: usize) -> Option<usize> {
        self.chapters
            .iter()
            .position(|chapter| (chapter.from..chapter.to).contains(&page))
    }

    fn label(&self, chapter: usize) -> String {
        self.chapters[chapter].label.clone()
    }

    /// The chapters `chapter` mentions and those that mention it, as links
    /// for the map and the list.
    fn links_of(&self, chapter: usize) -> Vec<Link> {
        let mut links = Vec::new();
        for other in (0..self.chapters.len()).filter(|other| *other != chapter) {
            for (group, count) in [
                (Group::Cites, self.counts[chapter][other]),
                (Group::CitedBy, self.counts[other][chapter]),
            ] {
                if count == 0 {
                    continue;
                }
                let target = &self.chapters[other];
                links.push(Link {
                    group,
                    title: format!("{} ({count})", target.label),
                    page: target.from,
                    status: Status::Plain,
                    note: format!("{count} mentions"),
                    target: (target.from, [0.0, 0.0, 1.0, 0.08]),
                    edit: None,
                });
            }
        }
        links.sort_by(|a, b| (a.group, &a.title).cmp(&(b.group, &b.title)));
        links
    }
}

/// The links of a map as rows. Returns where the reader asked to go.
fn link_list(
    ui: &mut egui::Ui,
    p: &Palette,
    size: Vec2,
    links: &[Link],
) -> Option<(usize, [f32; 4])> {
    let mut jump = None;
    egui::ScrollArea::vertical()
        .max_height(size.y)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if links.is_empty() {
                ui.small("No relations found.");
            }
            for link in links {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some((tag, color)) = status_tag(p, link.status) {
                            ui.label(egui::RichText::new(tag).small().italics().color(color));
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(link.group.title()).small().weak());
                            let response = ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(&link.title).color(p.text),
                                    )
                                    .truncate()
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(&link.note);
                            if response.clicked() {
                                jump = Some(link.target);
                            }
                        });
                    });
                });
            }
        });
    jump
}

/// Every pair of chapters that mention each other, most first, and what each
/// chapter mentions within itself. Returns the page of the chapter clicked.
fn chapter_pair_list(ui: &mut egui::Ui, found: &ChapterLinks, size: Vec2) -> Option<usize> {
    let mut pairs: Vec<(usize, usize, u32)> = Vec::new();
    for (from, row) in found.counts.iter().enumerate() {
        for (to, count) in row.iter().enumerate() {
            if *count > 0 {
                pairs.push((from, to, *count));
            }
        }
    }
    pairs.sort_by(|a, b| b.2.cmp(&a.2).then((a.0, a.1).cmp(&(b.0, b.1))));
    let mut jump = None;
    egui::ScrollArea::vertical()
        .max_height(size.y)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if pairs.is_empty() {
                ui.small("No mention links one chapter to another.");
            }
            for (from, to, count) in pairs {
                let text = if from == to {
                    format!("{} · within itself · {count}", found.chapters[from].label)
                } else {
                    format!(
                        "{} → {} · {count}",
                        found.chapters[from].label, found.chapters[to].label
                    )
                };
                let response = ui
                    .add(
                        egui::Label::new(text)
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    jump = Some(found.chapters[to].from);
                }
            }
        });
    jump
}

/// The chapters around a circle with an arrow for each pair that mention each
/// other. Returns the page of the chapter clicked.
fn draw_document_map(
    ui: &mut egui::Ui,
    p: &Palette,
    rect: Rect,
    found: &ChapterLinks,
    current: Option<usize>,
) -> Option<usize> {
    let painter = ui.painter_at(rect);
    let count = found.chapters.len();
    let centre = rect.center();
    let node_size = Vec2::new(64.0, 22.0);
    let radius = Vec2::new(
        rect.width() * 0.5 - node_size.x * 0.5 - 6.0,
        rect.height() * 0.5 - node_size.y * 0.5 - 6.0,
    )
    .max(Vec2::splat(40.0));
    let place = |index: usize| {
        let angle =
            std::f32::consts::TAU * index as f32 / count as f32 - std::f32::consts::FRAC_PI_2;
        centre + Vec2::new(angle.cos() * radius.x, angle.sin() * radius.y)
    };
    let most = found
        .counts
        .iter()
        .flatten()
        .copied()
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    for (from, row) in found.counts.iter().enumerate() {
        for (to, &mentions) in row.iter().enumerate() {
            if from == to || mentions == 0 {
                continue;
            }
            let (start, end) = (place(from), place(to));
            let direction = (end - start).normalized();
            // The two directions of a pair run side by side.
            let side = Vec2::new(-direction.y, direction.x) * 3.0;
            let weight = mentions as f32 / most;
            let stroke = egui::Stroke::new(
                0.6 + 2.4 * weight.sqrt(),
                p.text_soft.gamma_multiply(0.35 + 0.65 * weight.sqrt()),
            );
            let from_edge = clip_to(Rect::from_center_size(start, node_size), start, end) + side;
            let to_edge = clip_to(Rect::from_center_size(end, node_size), end, start) + side;
            painter.line_segment([from_edge, to_edge], stroke);
            painter.arrow(to_edge - direction * 8.0, direction * 8.0, stroke);
        }
    }
    let mut jump = None;
    for (index, chapter) in found.chapters.iter().enumerate() {
        let node = Rect::from_center_size(place(index), node_size);
        let response = ui
            .interact(
                node,
                ui.id().with(("document_map_node", index)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&chapter.label);
        painter.rect(
            node,
            p.control_rounding,
            if current == Some(index) || response.hovered() {
                p.hover
            } else {
                p.raised
            },
            egui::Stroke::new(
                if current == Some(index) {
                    1.5_f32
                } else {
                    1.0_f32
                },
                if current == Some(index) {
                    p.accent
                } else {
                    p.text_muted
                },
            ),
        );
        painter.text(
            node.center(),
            egui::Align2::CENTER_CENTER,
            shorten(&chapter.label, 10),
            text_font(p, 10.5),
            p.text,
        );
        if response.clicked() {
            jump = Some(chapter.from);
        }
    }
    jump
}
