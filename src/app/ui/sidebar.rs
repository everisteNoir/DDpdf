//! Sidebar: an icon rail, and beside it in the same card the panel for the
//! chosen view: thumbnails, outline, favorites, search results, attachments
//! and signatures. The first rail button collapses the card to the rail.

use super::settings_panel::width_grip;
use crate::app::*;

/// Width of the icon rail.
const RAIL_WIDTH: f32 = 52.0;
/// Thumbnails fit inside this box: landscape pages come out 150 wide, portrait
/// pages 128 tall.
const THUMBNAIL_MAX: Vec2 = Vec2::new(150.0, 128.0);
/// Selection frame around a thumbnail: 3 px padding and a 1.5 px border a side.
const THUMBNAIL_FRAME: f32 = 9.0;
/// Space between the thumbnail frame and the panel edge, on each side.
const THUMBNAIL_SIDE_MARGIN: f32 = 18.5;
/// Panel width for the text views (outline, search results, files…).
const TEXT_PANEL_WIDTH: f32 = 232.0;
/// Page number under each thumbnail, and the gap before the next one.
const THUMBNAIL_LABEL: f32 = 18.0;
const THUMBNAIL_GAP: f32 = 8.0;
/// Room above each thumbnail for the selection glow, which reaches 8.5 px
/// past the image; without it the scroll area clipped the top of the ring.
const THUMBNAIL_TOP: f32 = 6.0;

/// A page of `size` scaled to fit the thumbnail box.
fn fit_thumbnail(size: Vec2) -> Vec2 {
    if size.x <= 0.0 || size.y <= 0.0 {
        return THUMBNAIL_MAX;
    }
    size * (THUMBNAIL_MAX.x / size.x).min(THUMBNAIL_MAX.y / size.y)
}

/// Width kept free at the right of the Outline for the scroll bar.
const SCROLL_BAR_ROOM: f32 = 18.0;

impl DdPdfApp {
    pub(in crate::app) fn sidebar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_sidebar || self.presentation_mode {
            return;
        }
        let p = self.palette();
        let expanded = !self.settings.sidebar_collapsed;
        let panel_width = if !expanded {
            0.0
        } else if self.settings.sidebar_mode == SidebarMode::Thumbnails {
            self.thumbnail_cell().x + THUMBNAIL_FRAME + 2.0 * THUMBNAIL_SIDE_MARGIN
        } else {
            self.settings
                .sidebar_panel_width
                .clamp(TEXT_PANEL_WIDTH, 520.0)
        };
        // Rail, a 1 px divider and the panel, inside a 1 px card border.
        let content_width = RAIL_WIDTH + if expanded { 1.0 + panel_width } else { 0.0 };
        let gap = 12.0;
        // The card is painted here rather than by the panel frame, and the
        // panel keeps a few pixels of slack on the right: the panel clips at its
        // edge, so a card flush with it lost its right border.
        let slack = 4.0;
        egui::SidePanel::left("document_sidebar")
            .exact_width(gap + content_width + 2.0 + slack)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::none().inner_margin(egui::Margin {
                left: gap,
                right: slack,
                top: gap,
                bottom: gap,
            }))
            .show(ctx, |ui| {
                let card = Rect::from_min_size(
                    ui.max_rect().min,
                    Vec2::new(content_width + 2.0, ui.max_rect().height()),
                );
                ui.painter().rect(
                    card,
                    p.card_rounding,
                    p.card,
                    egui::Stroke::new(1.0_f32, p.stroke),
                );
                let area = card.shrink(1.0);
                let rail = Rect::from_min_size(area.min, Vec2::new(RAIL_WIDTH, area.height()));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rail), |ui| {
                    self.sidebar_rail(ui, &p);
                });
                if self.dock_in_sidebar() {
                    self.rail_page_controls(ui, &p, rail);
                }
                self.rail_tools(ui, &p, rail);
                if expanded {
                    let x = rail.right() + 0.5;
                    ui.painter()
                        .vline(x, area.y_range(), egui::Stroke::new(1.0_f32, p.stroke));
                    let panel = Rect::from_min_max(
                        egui::pos2(rail.right() + 1.0, area.top()),
                        egui::pos2(rail.right() + 1.0 + panel_width, area.bottom()),
                    );
                    let inner = if self.settings.sidebar_mode == SidebarMode::Thumbnails {
                        panel.shrink2(Vec2::new(0.0, 6.0))
                    } else {
                        panel.shrink(10.0)
                    };
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(inner), |ui| {
                        if self.settings.sidebar_mode != SidebarMode::Thumbnails {
                            sidebar_text_style(ui, &p, self.settings.sidebar_mode);
                        }
                        match self.settings.sidebar_mode {
                            SidebarMode::Thumbnails => self.thumbnail_sidebar(ui, ctx),
                            SidebarMode::Outline => self.outline_sidebar(ui),
                            SidebarMode::Favorites => self.favorites_sidebar(ui),
                            SidebarMode::Search => self.search_sidebar(ui),
                            SidebarMode::Attachments => self.attachments_sidebar(ui),
                            SidebarMode::Signatures => self.signatures_sidebar(ui),
                            SidebarMode::Structure => self.structure_sidebar(ui),
                            SidebarMode::Notes => self.notes_sidebar(ui),
                        }
                    });
                }
                if expanded && self.settings.sidebar_mode != SidebarMode::Thumbnails {
                    let grow = width_grip(ui, "sidebar_width_grip", card, &p);
                    if grow != 0.0 {
                        self.settings.sidebar_panel_width =
                            (panel_width + grow).clamp(TEXT_PANEL_WIDTH, 520.0);
                    }
                }
                ui.allocate_rect(card, egui::Sense::hover());
            });
    }

    /// The reading controls were moved into the sidebar, and the sidebar is
    /// there to hold them.
    pub(in crate::app) fn dock_in_sidebar(&self) -> bool {
        self.settings.dock_in_sidebar
            && self.settings.show_sidebar
            && !self.presentation_mode
            && self.page_count > 0
    }

    /// The last collapse level of the reading controls: previous / next page and
    /// the page position at the foot of the rail. Clicking the position brings
    /// the dock back.
    /// The pointer modes (select text, hand, magnifier) at the foot of the rail.
    fn rail_tools(&mut self, ui: &mut egui::Ui, p: &Palette, rail: Rect) {
        let size = Vec2::new(36.0, 36.0);
        let height = 3.0 * size.y + 2.0 * 4.0 + 10.0;
        // Above the page controls when they sit in the rail too.
        let lift = if self.dock_in_sidebar() {
            36.0 * 2.0 + 44.0 + 2.0 * 4.0 + 10.0 + 8.0
        } else {
            0.0
        };
        if self.page_count == 0 || rail.height() < 520.0 + lift {
            return;
        }
        let area = Rect::from_min_max(
            egui::pos2(rail.left(), rail.bottom() - lift - height),
            egui::pos2(rail.right(), rail.bottom() - lift),
        );
        let hand_hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::ToggleHandTool);
        let lens_hint = shortcut_hint(&self.settings.shortcuts, ShortcutAction::ToggleMagnifier);
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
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

    fn rail_page_controls(&mut self, ui: &mut egui::Ui, p: &Palette, rail: Rect) {
        let height = 36.0 * 2.0 + 44.0 + 2.0 * 4.0 + 10.0;
        let bottom = Rect::from_min_max(egui::pos2(rail.left(), rail.bottom() - height), rail.max);
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bottom), |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let size = Vec2::new(36.0, 36.0);
                let back = ui
                    .add_enabled_ui(self.page_index > 0, |ui| {
                        icon_button(ui, p, Icon::ChevronUp, size, false, "Previous page")
                    })
                    .inner;
                if back.clicked() {
                    self.previous_page();
                }
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(44.0, 44.0), egui::Sense::click());
                let fill = if response.hovered() {
                    p.raised
                } else {
                    p.page_field
                };
                ui.painter().rect(
                    rect,
                    p.control_rounding,
                    fill,
                    egui::Stroke::new(1.0_f32, p.stroke_strong),
                );
                ui.painter().text(
                    egui::pos2(rect.center().x, rect.top() + 15.0),
                    egui::Align2::CENTER_CENTER,
                    self.page_label(self.page_index),
                    compact_font(p, 13.0),
                    p.text,
                );
                ui.painter().text(
                    egui::pos2(rect.center().x, rect.bottom() - 12.0),
                    egui::Align2::CENTER_CENTER,
                    format!("/{}", self.page_count),
                    compact_font(p, 10.0),
                    p.text_muted,
                );
                if response
                    .on_hover_text("Bring back the reading controls")
                    .clicked()
                {
                    self.settings.dock_in_sidebar = false;
                }
                let forward = ui
                    .add_enabled_ui(self.page_index + 1 < self.page_count, |ui| {
                        icon_button(ui, p, Icon::ChevronDown, size, false, "Next page")
                    })
                    .inner;
                if forward.clicked() {
                    self.next_page();
                }
            });
        });
    }

    /// The icon rail: collapse/expand, then one button per view, and a "more"
    /// menu for the rarely used Files and Signatures views.
    fn sidebar_rail(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let size = Vec2::new(36.0, 36.0);
        let expanded = !self.settings.sidebar_collapsed;
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space(7.0);
            let (icon, tip) = if expanded {
                (Icon::PanelClose, "Collapse the sidebar")
            } else {
                (Icon::PanelOpen, "Expand the sidebar")
            };
            if icon_button(ui, p, icon, size, false, tip).clicked() {
                self.settings.sidebar_collapsed = expanded;
            }
            ui.add_space(3.0);
            let line = ui.available_rect_before_wrap();
            ui.painter().hline(
                (line.left() + 12.0)..=(line.right() - 12.0),
                line.top(),
                egui::Stroke::new(1.0_f32, p.stroke),
            );
            ui.add_space(7.0);
            let mode = self.settings.sidebar_mode;
            for (view, icon, tip) in [
                (SidebarMode::Thumbnails, Icon::Pages, "Pages"),
                (SidebarMode::Outline, Icon::Outline, "Outline"),
                (SidebarMode::Structure, Icon::Structure, "Structure"),
                (SidebarMode::Favorites, Icon::Star, "Favorites"),
                (SidebarMode::Search, Icon::Search, "Search results"),
                (SidebarMode::Notes, Icon::Note, "Notes"),
            ] {
                if icon_button(ui, p, icon, size, expanded && mode == view, tip).clicked() {
                    self.settings.sidebar_mode = view;
                    self.settings.sidebar_collapsed = false;
                }
            }
            let more_selected =
                expanded && matches!(mode, SidebarMode::Attachments | SidebarMode::Signatures);
            let more = icon_button(
                ui,
                p,
                Icon::More,
                size,
                more_selected,
                "More views: Files and Signatures",
            );
            let popup_id = egui::Id::new("sidebar_more_views");
            if more.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(popup_id));
            }
            egui::popup::popup_below_widget(
                ui,
                popup_id,
                &more,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(200.0);
                    let count =
                        |loaded: bool, n: usize| if loaded { n.to_string() } else { String::new() };
                    let files_count = count(
                        self.details_loaded_mask & DETAILS_ATTACHMENTS != 0,
                        self.attachments.len(),
                    );
                    let signatures_count = count(
                        self.details_loaded_mask & DETAILS_SIGNATURES != 0,
                        self.signatures.len(),
                    );
                    let files_selected = mode == SidebarMode::Attachments;
                    if sidebar_menu_item(
                        ui,
                        p,
                        Icon::Paperclip,
                        "Files",
                        &files_count,
                        files_selected,
                    )
                    .clicked()
                    {
                        self.settings.sidebar_mode = SidebarMode::Attachments;
                        self.settings.sidebar_collapsed = false;
                    }
                    let signatures_selected = mode == SidebarMode::Signatures;
                    if sidebar_menu_item(
                        ui,
                        p,
                        Icon::Signature,
                        "Signatures",
                        &signatures_count,
                        signatures_selected,
                    )
                    .clicked()
                    {
                        self.settings.sidebar_mode = SidebarMode::Signatures;
                        self.settings.sidebar_collapsed = false;
                    }
                    ui.separator();
                    if sidebar_menu_item(ui, p, Icon::Info, "Document properties", "", false)
                        .clicked()
                    {
                        self.show_properties = true;
                    }
                },
            );
        });
    }

    /// The thumbnail cell: every page fitted to the thumbnail box, widest and
    /// tallest of them, so a portrait document gets a narrower panel.
    fn thumbnail_cell(&self) -> Vec2 {
        let cell = self
            .page_sizes
            .iter()
            .map(|[width, height]| fit_thumbnail(Vec2::new(*width, *height)))
            .fold(Vec2::ZERO, |cell, size| cell.max(size));
        if cell.x <= 0.0 {
            fit_thumbnail(Vec2::new(612.0, 792.0))
        } else {
            cell
        }
    }

    pub(in crate::app) fn thumbnail_sidebar(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        if self.page_count == 0 {
            ui.add_space(8.0);
            ui.vertical_centered(|ui| ui.label("Open a PDF to see pages."));
            return;
        }
        let p = self.palette();
        let cell = self.thumbnail_cell();
        let row_height = THUMBNAIL_TOP + THUMBNAIL_FRAME + cell.y + THUMBNAIL_LABEL + THUMBNAIL_GAP;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut scroll = egui::ScrollArea::vertical()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
        // Follow the current page: when it changes (or a document opens) and
        // its thumbnail is not fully in view, centre it in the list.
        if self.thumbnail_followed != Some(self.page_index) {
            self.thumbnail_followed = Some(self.page_index);
            let rows = &self.thumbnail_rows;
            let fully_visible = rows.start < self.page_index && self.page_index + 1 < rows.end;
            if !fully_visible {
                let view = ui.available_height();
                let offset = row_height * self.page_index as f32 - (view - row_height) / 2.0;
                scroll = scroll.vertical_scroll_offset(offset.max(0.0));
            }
        }
        scroll.show_rows(ui, row_height, self.page_count, |ui, rows| {
            self.thumbnail_rows = rows.clone();
            for page_index in rows {
                let key = self.uncropped_texture_key(page_index, THUMBNAIL_TARGET_WIDTH);
                self.drawing.textures.insert(key.clone());
                // Sidebar thumbnails are speculative/background work. They must
                // never delay the full-resolution page currently in the viewport.
                self.request_prefetch_texture(&key);
                let texture = self.thumbnail_cache.get(&key).cloned();
                let selected = page_index == self.page_index;
                let (row, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), row_height),
                    egui::Sense::hover(),
                );
                let page_size = match &texture {
                    Some(texture) => texture.size_vec2(),
                    None => self
                        .page_sizes
                        .get(page_index)
                        .map(|[width, height]| Vec2::new(*width, *height))
                        .unwrap_or(cell),
                };
                let image_size = fit_thumbnail(page_size);
                let cell_center = egui::pos2(
                    row.center().x,
                    row.top() + THUMBNAIL_TOP + THUMBNAIL_FRAME / 2.0 + cell.y / 2.0,
                );
                let image_rect = Rect::from_center_size(cell_center, image_size);
                let response = ui.interact(
                    image_rect.expand(THUMBNAIL_FRAME / 2.0),
                    ui.id().with(("thumbnail", page_index)),
                    egui::Sense::click(),
                );
                if selected {
                    if p.classic {
                        // Flat one-pixel focus frame; no glow or rounded halo.
                        ui.painter().rect_stroke(
                            image_rect.expand(3.0),
                            0.0,
                            egui::Stroke::new(1.5_f32, p.accent),
                        );
                    } else {
                        ui.painter().rect_stroke(
                            image_rect.expand(6.0),
                            10.0,
                            egui::Stroke::new(5.0_f32, p.accent.gamma_multiply(0.18)),
                        );
                        ui.painter().rect_stroke(
                            image_rect.expand(3.75),
                            9.0,
                            egui::Stroke::new(1.5_f32, p.accent),
                        );
                    }
                } else if response.hovered() {
                    ui.painter().rect_stroke(
                        image_rect.expand(3.0),
                        if p.classic { 0.0 } else { 9.0 },
                        egui::Stroke::new(1.0_f32, p.stroke_strong),
                    );
                }
                if let Some(texture) = texture {
                    egui::Image::new((texture.id(), image_size))
                        .rounding(if p.classic { p.control_rounding } else { 6.0 })
                        .paint_at(ui, image_rect);
                } else {
                    ui.painter().rect_filled(
                        image_rect,
                        if p.classic { p.control_rounding } else { 6.0 },
                        p.raised,
                    );
                    ui.painter().text(
                        image_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "…",
                        text_font(&p, 18.0),
                        p.text_muted,
                    );
                }
                if response.clicked() {
                    self.go_to_page(page_index);
                }
                ui.painter().text(
                    egui::pos2(
                        row.center().x,
                        row.top()
                            + THUMBNAIL_TOP
                            + THUMBNAIL_FRAME
                            + cell.y
                            + THUMBNAIL_LABEL / 2.0
                            + 1.0,
                    ),
                    egui::Align2::CENTER_CENTER,
                    self.page_label(page_index),
                    compact_font(&p, 11.0),
                    if selected { p.accent } else { p.text_muted },
                );
            }
        });
    }

    pub(in crate::app) fn outline_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.outline.is_empty() {
            if self.details_loaded_mask & DETAILS_OUTLINE == 0 {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading outline…");
                });
            } else {
                self.contents_from_text(ui);
            }
            return;
        }
        let outline = self.outline.clone();
        let outline = match self.document_path.clone() {
            Some(path) => self.structure.fuller_outline(&path, &outline),
            None => outline,
        };
        let outline = self.repair_lossy_bookmarks(outline);
        self.outline_entries(ui, outline);
    }

    /// A document with no outline: the sections found in its text instead.
    fn contents_from_text(&mut self, ui: &mut egui::Ui) {
        let Some(path) = self.document_path.clone() else {
            ui.label("This document has no outline/bookmarks.");
            return;
        };
        ui.label(
            egui::RichText::new("No bookmarks in this file. Contents found in the text:")
                .small()
                .color(ui.visuals().weak_text_color()),
        );
        let (done, total) = self.structure.progress(&path);
        if done < total {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.small(format!("Reading pages… {done} of {total}"));
            });
        }
        let entries = self
            .printed_contents()
            .unwrap_or_else(|| self.structure.contents(&path));
        if entries.is_empty() {
            if done == total {
                ui.label("No numbered sections were found.");
            }
            return;
        }
        self.outline_entries(ui, entries);
    }

    fn outline_entries(&mut self, ui: &mut egui::Ui, entries: Vec<OutlineEntry>) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            // Room for the scroll bar, so it does not cover the page numbers.
            ui.set_max_width((ui.available_width() - SCROLL_BAR_ROOM).max(80.0));
            for (index, entry) in entries.iter().cloned().enumerate() {
                ui.horizontal(|ui| {
                    // The page as printed, at the right edge; the title takes
                    // the rest of the row.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(page) = entry.page_index {
                            ui.label(
                                egui::RichText::new(self.page_label(page))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add_space((entry.depth.min(8) as f32) * 12.0);
                            if entry.depth > 0 {
                                ui.label(egui::RichText::new("›").color(Color32::GRAY));
                            }
                            let label = egui::Button::new(entry.title).wrap();
                            let enabled = entry.page_index.is_some();
                            if ui.add_enabled(enabled, label).clicked() {
                                if let Some(page) = entry.page_index {
                                    self.go_to_page(page);
                                }
                            }
                        });
                    });
                });
                if let Some(next) = entries.get(index + 1) {
                    if next.depth < entry.depth {
                        ui.add_space(1.0);
                    }
                }
            }
        });
    }

    pub(in crate::app) fn favorites_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.settings.favorites.is_empty() {
            ui.label(
                "No favorites yet. Press Ctrl+B to save this page; right-click one to rename it.",
            );
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (index, favorite) in self.settings.favorites.clone().into_iter().enumerate() {
                ui.horizontal(|ui| {
                    if self
                        .renaming_favorite
                        .as_ref()
                        .is_some_and(|(renaming, _)| *renaming == index)
                    {
                        let mut finished = false;
                        if let Some((_, text)) = self.renaming_favorite.as_mut() {
                            let response =
                                ui.add(egui::TextEdit::singleline(text).desired_width(150.0));
                            response.request_focus();
                            finished = response.lost_focus();
                        }
                        if finished {
                            if let Some((_, text)) = self.renaming_favorite.take() {
                                let name = text.trim();
                                if !name.is_empty() {
                                    if let Some(item) = self.settings.favorites.get_mut(index) {
                                        item.label = name.to_owned();
                                    }
                                }
                            }
                        }
                        return;
                    }
                    let response = ui.selectable_label(
                        self.document_path
                            .as_ref()
                            .is_some_and(|path| path.to_string_lossy() == favorite.path)
                            && self.page_index == favorite.page_index,
                        &favorite.label,
                    );
                    if response.clicked() {
                        if self
                            .document_path
                            .as_ref()
                            .is_some_and(|path| path.to_string_lossy() == favorite.path)
                        {
                            self.go_to_page(favorite.page_index);
                        } else {
                            self.open_path(PathBuf::from(&favorite.path));
                            self.pending_favorite_page = Some(favorite.page_index);
                        }
                    }
                    response.context_menu(|ui| {
                        if ui.button("Rename").clicked() {
                            self.renaming_favorite = Some((index, favorite.label.clone()));
                            ui.close_menu();
                        }
                    });
                    if ui.small_button("×").clicked() {
                        self.settings.favorites.remove(index);
                    }
                });
            }
        });
    }

    pub(in crate::app) fn attachments_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.document_path.is_none() {
            ui.label("Open a PDF to inspect embedded files.");
            return;
        }
        if self.attachments.is_empty() {
            if self.details_loaded_mask & DETAILS_ATTACHMENTS == 0 {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading embedded files…");
                });
            } else {
                ui.label("This PDF has no document-level embedded attachments.");
                ui.small(
                    "A file-attachment icon placed on a page opens or saves its file when clicked.",
                );
            }
            return;
        }

        ui.horizontal(|ui| {
            ui.label(format!("{} embedded file(s)", self.attachments.len()));
            if ui.button("Save All…").clicked() && self.allow_or_block("saving the embedded files")
            {
                if let Some(directory) = rfd::FileDialog::new().pick_folder() {
                    if let Some(worker) = self.worker.as_ref() {
                        match worker.save_all_attachments(self.generation, directory) {
                            Ok(()) => {
                                self.pending_attachment_saves =
                                    self.pending_attachment_saves.saturating_add(1);
                                self.status = "Extracting embedded files…".to_owned();
                                self.last_error = None;
                            }
                            Err(message) => self.last_error = Some(message),
                        }
                    }
                }
            }
        });
        ui.separator();
        for attachment in self.attachments.clone() {
            ui.group(|ui| {
                ui.label(egui::RichText::new(&attachment.name).strong());
                ui.small(format_attachment_size(attachment.size_bytes));
                if attachment.name.to_ascii_lowercase().ends_with(".pdf")
                    && ui.button("Open in a tab").clicked()
                {
                    self.open_attachment_in_tab(attachment.index, &attachment.name);
                }
                if ui.button("Save attachment…").clicked()
                    && self.allow_or_block("saving an embedded file")
                {
                    let safe_name = safe_attachment_filename(&attachment.name);
                    if let Some(destination) =
                        rfd::FileDialog::new().set_file_name(&safe_name).save_file()
                    {
                        if let Some(worker) = self.worker.as_ref() {
                            match worker.save_attachment(
                                self.generation,
                                attachment.index,
                                destination,
                            ) {
                                Ok(()) => {
                                    self.pending_attachment_saves =
                                        self.pending_attachment_saves.saturating_add(1);
                                    self.status = format!("Saving '{}'…", attachment.name);
                                    self.last_error = None;
                                }
                                Err(message) => self.last_error = Some(message),
                            }
                        }
                    }
                }
            });
            ui.add_space(4.0);
        }
    }

    pub(in crate::app) fn signatures_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.document_path.is_none() {
            ui.label("Open a PDF to inspect digital signatures.");
            return;
        }
        if self.signatures.is_empty() {
            if self.details_loaded_mask & DETAILS_SIGNATURES == 0 {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Inspecting signatures…");
                });
            } else {
                ui.label("This document contains no digital signatures.");
            }
            return;
        }

        ui.heading(format!("{} signature(s)", self.signatures.len()));
        ui.colored_label(
            Color32::from_rgb(235, 180, 70),
            "Signature data is displayed for inspection only. DDpdf has not validated certificate trust, revocation, or document integrity.",
        );
        ui.separator();
        for signature in &self.signatures {
            ui.group(|ui| {
                ui.strong(format!("Signature {}", signature.index + 1));
                ui.label(format!(
                    "Signing date: {}",
                    signature.signing_date.as_deref().unwrap_or("Not provided")
                ));
                ui.label(format!(
                    "Reason: {}",
                    signature.reason.as_deref().unwrap_or("Not provided")
                ));
                ui.label(format!(
                    "Signature contents: {} bytes",
                    signature.contents_size
                ));
                ui.colored_label(
                    Color32::from_rgb(235, 180, 70),
                    "Not cryptographically validated",
                );
            });
        }
    }

    pub(in crate::app) fn search_sidebar(&mut self, ui: &mut egui::Ui) {
        if self.search_pending {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Searching…");
            });
            return;
        }
        if self.search_hits.is_empty() {
            ui.label("No matches yet.");
            if !self.search_query.trim().is_empty() && ui.button("Search again").clicked() {
                self.run_search();
            }
            return;
        }
        ui.label(format!("{} matches", self.search_hits.len()));
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (index, hit) in self.search_hits.clone().into_iter().enumerate() {
                let selected = self.active_search_hit == Some(index);
                let label = format!(
                    "p. {}  ·  {}",
                    self.page_label(hit.page_index),
                    crate::math::formula::readable(&hit.preview)
                );
                if ui
                    .add(egui::Button::new(label).selected(selected).wrap())
                    .clicked()
                {
                    self.active_search_hit = Some(index);
                    self.go_to_page(hit.page_index);
                    self.status =
                        format!("Search result {} of {}", index + 1, self.search_hits.len());
                }
            }
        });
    }
}

pub(in crate::app) fn format_attachment_size(size_bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let size = size_bytes as f64;
    if size >= MB {
        format!("{:.2} MB", size / MB)
    } else if size >= KB {
        format!("{:.1} KB", size / KB)
    } else {
        format!("{} bytes", size_bytes)
    }
}

/// A row in the sidebar's "more views" menu: icon, label and an optional count.
fn sidebar_menu_item(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    count: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width().max(190.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), egui::Sense::click());
    let fill = if selected {
        p.hover
    } else if response.hovered() {
        p.raised
    } else {
        Color32::TRANSPARENT
    };
    if p.classic {
        paint_classic_control(
            ui.painter(),
            p,
            rect,
            response.hovered(),
            response.is_pointer_button_down_on(),
            selected,
        );
        if selected {
            ui.painter().vline(
                rect.left() + 1.0,
                rect.y_range().shrink(1.0),
                egui::Stroke::new(2.0_f32, p.accent),
            );
        }
    } else {
        ui.painter().rect_filled(rect, p.control_rounding, fill);
    }
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 18.0, rect.center().y),
            Vec2::splat(15.0),
        ),
        icon,
        p.text_muted,
        p.classic,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        text_font(p, 13.0),
        p.text,
    );
    if !count.is_empty() {
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count,
            compact_font(p, 11.0),
            p.text_muted,
        );
    }
    response
}

/// The look of the text panels: a title, then plain rows that light up under the
/// pointer instead of a framed button for each entry.
fn sidebar_text_style(ui: &mut egui::Ui, p: &Palette, mode: SidebarMode) {
    let title = match mode {
        SidebarMode::Thumbnails => "Pages",
        SidebarMode::Outline => "Contents",
        SidebarMode::Structure => "Structure",
        SidebarMode::Favorites => "Favorites",
        SidebarMode::Search => "Search results",
        SidebarMode::Notes => "Notes",
        SidebarMode::Attachments => "Attached files",
        SidebarMode::Signatures => "Signatures",
    };
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = egui::Stroke::NONE;
    widgets.hovered.weak_bg_fill = p.raised;
    widgets.hovered.bg_stroke = egui::Stroke::NONE;
    widgets.active.weak_bg_fill = p.hover;
    widgets.active.bg_stroke = egui::Stroke::NONE;
    ui.label(
        egui::RichText::new(title)
            .font(text_font(p, 14.0))
            .strong()
            .color(p.text),
    );
    ui.add_space(6.0);
}
