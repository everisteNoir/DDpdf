//! The central document view: page rows, tiles, links and selection.

use crate::app::*;

/// How far one notch of the mouse wheel or touchpad scrolls the document,
/// as a multiple of egui's own step, at the usual scroll speed.
const WHEEL_SCROLL: Vec2 = Vec2::new(1.8, 2.35);
/// The same while Alt is held.
const ALT_WHEEL_SCROLL: Vec2 = Vec2::splat(3.2);

impl DdPdfApp {
    pub(in crate::app) fn document_area(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.page_count == 0 {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        self.paint_dragon_logo(ui, 96.0);
                        ui.add_space(10.0);
                        ui.heading("DDpdf");
                        ui.label("DarkDragon PDF · A lightweight reader written in Rust.");
                        ui.add_space(12.0);
                        if ui.button("Open a PDF  ·  Ctrl+O").clicked() {
                            self.open_dialog();
                        }
                        if let Some(error) = &self.last_error {
                            ui.add_space(8.0);
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }
                    });
                });
                return;
            }

            // Rows are separated by the page gap alone, not by egui's item
            // spacing on top of it.
            ui.spacing_mut().item_spacing.y = 0.0;
            self.update_page_height_ratio();
            let viewport_rect = ui.max_rect();
            let available = ui.available_size();
            let zoom_pointer_in_viewport = self
                .zoom_anchor_pointer
                .filter(|pointer| viewport_rect.contains(*pointer))
                .map(|pointer| pointer - viewport_rect.min)
                .unwrap_or_else(|| viewport_rect.size() * 0.5);
            let pages_now = self.pages_for_row(self.row_for_slot(self.current_slot()));
            let columns = pages_now.len().max(1) as f32;
            let fit_width =
                ((available.x - 48.0 - self.page_gap() * (columns - 1.0)) / columns).max(260.0);
            let page_aspect = pages_now
                .iter()
                .map(|slot| self.view_aspect_ratio(self.views.view(*slot)))
                .fold(f32::INFINITY, f32::min)
                .clamp(0.1, 5.0);
            let fit_height_width = (available.y - 90.0).max(180.0) * page_aspect;
            let fit_page_width = fit_width.min(fit_height_width);
            let slot_width = if self.settings.fit_page {
                fit_page_width
            } else if self.settings.fit_width {
                fit_width
            } else if self.settings.fit_height {
                fit_height_width
            } else {
                (BASE_DISPLAY_WIDTH * self.settings.zoom).clamp(240.0, 3600.0)
            };
            // 1.15× display resolution preserves clean text on high-DPI displays
            // while cutting roughly 15% of raster pixels versus the previous 1.25× path.
            // This reduces rendering work, temporary RGBA memory and GPU upload bandwidth.
            let display_pixels = slot_width * ctx.pixels_per_point().max(1.0);
            let target_width = ((display_pixels
                * render_oversample(self.settings.fine_stroke_preservation, display_pixels))
            .round() as i32)
                .clamp(420, 9600);
            if target_width != self.last_target_width {
                let has_cached_preview = pages_now.iter().copied().any(|slot| {
                    let key = self.texture_key(self.views.view(slot), target_width);
                    self.has_cached_preview(&key)
                });
                if has_cached_preview {
                    // Reuse the existing page bitmap immediately while the zoom is
                    // moving; render a sharper bitmap only once the gesture settles.
                    self.zoom_render_debounce_until =
                        Some(Instant::now() + Duration::from_millis(140));
                }
            }
            self.last_target_width = target_width;

            // Apply viewport-level Hand Tool movement to the scroll coordinates. This is
            // what lets the virtualized reader pan across page rows rather than translating
            // only the textures currently visible in one row.
            let pending_pan = std::mem::replace(&mut self.pending_hand_pan_delta, Vec2::ZERO);

            if self.settings.continuous {
                let row_count = self.page_row_count();
                let item_spacing = ui.spacing().item_spacing.y;
                // Row heights include egui's item spacing between rows.
                let rows_now = self.continuous_row_metrics(slot_width, item_spacing);
                let row_content_width = slot_width * columns + self.page_gap() * (columns - 1.0);
                let mut first_visible_page = None;
                let within = self.pending_scroll_within.take();
                let scroll_target = self.pending_scroll_to_slot.map(|slot| {
                    let row = self.row_for_slot(slot);
                    let shown = (rows_now.height(row) - item_spacing).max(0.0);
                    rows_now.top(row) + within.unwrap_or(0.0) * shown
                });
                let suppress_scroll = self.zoom_scroll_lock_active;
                let alt_scroll = ui.input(|input| input.modifiers.alt);
                let scroll_multiplier = if alt_scroll {
                    ALT_WHEEL_SCROLL * self.settings.scroll_speed
                } else {
                    WHEEL_SCROLL * self.settings.scroll_speed
                };
                if !suppress_scroll && ui.rect_contains_pointer(viewport_rect) {
                    ui.ctx().input_mut(|input| {
                        let delta = input.smooth_scroll_delta;
                        input.smooth_scroll_delta =
                            Vec2::new(delta.x * scroll_multiplier.x, delta.y * scroll_multiplier.y);
                    });
                }
                let mut scroll_area = egui::ScrollArea::both()
                    .id_salt(("pdf_continuous_scroll", self.scroll_area_epoch))
                    .auto_shrink([false, false])
                    .drag_to_scroll(false)
                    .enable_scrolling(!suppress_scroll);

                let restored_tab_offset = self.pending_tab_scroll_offset.take();
                let restored_row_fraction = self.pending_tab_scroll_fraction.take();
                let mut desired_offset = if let Some(mut offset) = restored_tab_offset {
                    if let Some(fraction) = restored_row_fraction {
                        offset = restored_continuous_scroll_offset(
                            offset.x,
                            self.row_for_slot(self.current_slot()),
                            &rows_now,
                            fraction,
                        );
                    }
                    Some(offset)
                } else if let Some(target_y) = scroll_target {
                    Some(Vec2::new(self.last_continuous_scroll_offset.x, target_y))
                } else if self.zoom_anchor_pending
                    && self.last_continuous_rows.is_valid()
                    && self.last_continuous_slot_width > 0.0
                    && self.last_continuous_content_width > 0.0
                {
                    Some(zoom_anchor_scroll_offset_at_pointer(
                        self.last_continuous_scroll_offset,
                        &self.last_continuous_rows,
                        &rows_now,
                        self.last_continuous_slot_width,
                        slot_width,
                        zoom_pointer_in_viewport,
                        self.page_pan_offset,
                        viewport_rect.width(),
                        self.last_continuous_content_width,
                        row_content_width,
                    ))
                } else if pending_pan != Vec2::ZERO || suppress_scroll {
                    // Preserve the continuous reader's own offset while pinch zoom
                    // or hand-pan temporarily suppresses ScrollArea input.
                    Some(self.last_continuous_scroll_offset)
                } else {
                    None
                };
                if let Some(offset) = desired_offset.as_mut() {
                    *offset = scroll_offset_after_hand_drag(*offset, pending_pan);
                    scroll_area = scroll_area.scroll_offset(*offset);
                }

                let scroll_output = scroll_area.show_viewport(ui, |ui, viewport| {
                    if row_count == 0 {
                        return;
                    }
                    ui.set_height((rows_now.total(row_count) - item_spacing).max(0.0));
                    let first_row = rows_now.row_at(viewport.min.y).0.min(row_count - 1);
                    let last_row = rows_now.row_at(viewport.max.y).0.min(row_count - 1);
                    ui.add_space(rows_now.top(first_row));
                    for row in first_row..=last_row {
                        let pages = self.pages_for_row(row);
                        if first_visible_page.is_none() {
                            first_visible_page = pages.iter().copied().min();
                        }
                        self.draw_row(
                            ui,
                            &pages,
                            slot_width,
                            target_width,
                            self.settings.layout == PageLayout::Book
                                && !self.settings.facing_step_one
                                && row == 0,
                        );
                    }
                });
                let scrolled = scroll_output.state.offset.y - self.last_continuous_scroll_offset.y;
                if scrolled > 8.0 && scroll_output.state.offset.y > 48.0 {
                    self.bars_hidden = true;
                } else if scrolled < -8.0 || scroll_output.state.offset.y <= 48.0 {
                    self.bars_hidden = false;
                }
                self.last_continuous_scroll_offset = scroll_output.state.offset;
                self.last_continuous_rows = rows_now;
                self.last_continuous_slot_width = slot_width;
                self.last_continuous_content_width = row_content_width;
                self.zoom_anchor_pending = false;
                self.zoom_anchor_pointer = None;
                if scroll_target.is_some() {
                    self.pending_scroll_to_slot = None;
                }
                let visible_slot = first_visible_page;
                if let Some(current_slot) = visible_slot {
                    if self.current_slot() != current_slot {
                        self.set_current_slot(current_slot);
                        let current_page = self.page_index;
                        if self
                            .text_selection
                            .is_some_and(|selection| selection.page_index != current_page)
                        {
                            self.text_selection = None;
                            self.text_selection_dragging = false;
                        }
                        self.save_active_page();
                    }
                }
            } else {
                let row = self.row_for_slot(self.current_slot());
                let pages = self.pages_for_row(row);
                let row_height = slot_width * self.slots_height_ratio(&pages) + self.row_gap();
                let row_stride = row_height + ui.spacing().item_spacing.y;
                let spread_rows = RowMetrics::uniform(row_stride);
                let row_content_width = slot_width * pages.len() as f32
                    + self.page_gap() * pages.len().saturating_sub(1) as f32;
                let suppress_scroll = self.zoom_scroll_lock_active;
                let alt_scroll = ui.input(|input| input.modifiers.alt);
                let scroll_multiplier = if alt_scroll {
                    ALT_WHEEL_SCROLL * self.settings.scroll_speed
                } else {
                    WHEEL_SCROLL * self.settings.scroll_speed
                };
                if !suppress_scroll && ui.rect_contains_pointer(viewport_rect) {
                    ui.ctx().input_mut(|input| {
                        let delta = input.smooth_scroll_delta;
                        input.smooth_scroll_delta =
                            Vec2::new(delta.x * scroll_multiplier.x, delta.y * scroll_multiplier.y);
                    });
                }

                let mut scroll_area = egui::ScrollArea::both()
                    .id_salt(("pdf_single_spread_scroll", self.scroll_area_epoch))
                    .auto_shrink([false, false])
                    .drag_to_scroll(false)
                    .enable_scrolling(!suppress_scroll);
                let restored_tab_offset = self.pending_tab_scroll_offset.take();
                self.pending_tab_scroll_fraction = None;
                let mut desired_offset = if let Some(offset) = restored_tab_offset {
                    Some(offset)
                } else if self.zoom_anchor_pending
                    && self.last_spread_row_stride > 0.0
                    && self.last_spread_slot_width > 0.0
                    && self.last_spread_content_width > 0.0
                {
                    Some(zoom_anchor_scroll_offset_at_pointer(
                        self.last_spread_scroll_offset,
                        &RowMetrics::uniform(self.last_spread_row_stride),
                        &spread_rows,
                        self.last_spread_slot_width,
                        slot_width,
                        zoom_pointer_in_viewport,
                        Vec2::new(self.page_pan_offset.x, 20.0 + self.page_pan_offset.y),
                        viewport_rect.width(),
                        self.last_spread_content_width,
                        row_content_width,
                    ))
                } else if pending_pan != Vec2::ZERO || suppress_scroll {
                    Some(self.last_spread_scroll_offset)
                } else {
                    None
                };
                if let Some(offset) = desired_offset.as_mut() {
                    *offset = scroll_offset_after_hand_drag(*offset, pending_pan);
                    scroll_area = scroll_area.scroll_offset(*offset);
                }
                let scroll_output = scroll_area.show(ui, |ui| {
                    ui.add_space(20.0);
                    self.draw_row(ui, &pages, slot_width, target_width, false);
                    ui.add_space(24.0);
                });
                self.last_spread_scroll_offset = scroll_output.state.offset;
                self.last_spread_row_stride = row_stride;
                self.last_spread_slot_width = slot_width;
                self.last_spread_content_width = row_content_width;
                self.zoom_anchor_pending = false;
                self.zoom_anchor_pointer = None;
            }

            // Record every frame in the tab model. Tab switches therefore use the
            // latest ScrollArea offset even when the top visible page did not change.
            self.record_active_position();

            // One drag surface spans the entire document viewport. This is deliberately
            // created after page/link hit targets so Hand Tool captures the drag even in
            // the gaps between pages and after the pointer leaves the page it started on.
            let (space_down, primary_down, pointer_position) = ctx.input(|input| {
                (
                    input.key_down(egui::Key::Space),
                    input.pointer.button_down(egui::PointerButton::Primary),
                    input.pointer.interact_pos(),
                )
            });
            let pan_mode = self.hand_tool || space_down || self.space_pan_used;
            if pan_mode {
                let pan_response = ui.interact(
                    viewport_rect,
                    egui::Id::new(("pdf_viewport_hand_pan", self.generation)),
                    // Drag-only sense leaves ordinary clicks available to PDF hyperlinks.
                    egui::Sense::drag(),
                );
                if pan_response.drag_started() && primary_down {
                    self.pan_dragging = true;
                    self.pan_last_pointer = pointer_position;
                    if space_down {
                        self.space_pan_used = true;
                    }
                }
                if self.pan_dragging && primary_down {
                    if let Some(position) = pointer_position {
                        if let Some(previous) = self.pan_last_pointer {
                            // Scroll offsets move opposite to pointer movement so the
                            // document follows the hand. Applied in the next frame before
                            // ScrollArea lays out the virtualized page rows.
                            self.pending_hand_pan_delta += position - previous;
                        }
                        self.pan_last_pointer = Some(position);
                    }
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    ctx.request_repaint();
                }
                if pan_response.hovered() && !self.pan_dragging {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
                if pan_response.drag_stopped() || !primary_down {
                    self.pan_dragging = false;
                    self.pan_last_pointer = None;
                }
            } else if !primary_down {
                self.pan_dragging = false;
                self.pan_last_pointer = None;
            }

            self.reading_dock(ctx, viewport_rect);
        });
    }

    pub(in crate::app) fn draw_row(
        &mut self,
        ui: &mut egui::Ui,
        page_indices: &[usize],
        slot_width: f32,
        target_width: i32,
        center_cover_right: bool,
    ) -> f32 {
        if page_indices.is_empty() {
            return 0.0;
        }
        let tile_mode = target_width > TILE_RENDER_THRESHOLD;
        let preview_width = if tile_mode {
            TILE_PREVIEW_WIDTH.min(target_width)
        } else {
            target_width
        };
        for slot in page_indices.iter().copied() {
            let key = self.texture_key(self.views.view(slot), preview_width);
            self.drawing.textures.insert(key.clone());
            self.request_texture(&key);
        }
        let columns = page_indices.len();
        let row_width =
            slot_width * columns as f32 + self.page_gap() * columns.saturating_sub(1) as f32;
        let available_width = ui.available_width();
        let page_room = slot_width * self.slots_height_ratio(page_indices);
        let row_height = page_room + self.row_gap();
        let (row_rect, _) = ui.allocate_exact_size(
            Vec2::new(row_width.max(available_width), row_height),
            egui::Sense::hover(),
        );
        let centered_left = row_rect.left()
            + ((available_width - row_width).max(0.0) * 0.5)
            + self.page_pan_offset.x;
        let start_x = if center_cover_right && self.settings.continuous && page_indices.len() == 1 {
            centered_left + slot_width + self.page_gap()
        } else {
            centered_left
        };

        for (column, slot) in page_indices.iter().copied().enumerate() {
            let view = self.views.view(slot);
            let page_index = view.page;
            let key = self.texture_key(view, preview_width);
            let texture = self.cached_texture_for_display(&key);
            let aspect = self.view_aspect_ratio(view).max(0.1);
            // A page taller than its row is shrunk to fit and centred in its slot.
            let display_height = (slot_width / aspect).min(page_room);
            let display_width = display_height * aspect;
            let display_size = Vec2::new(display_width, display_height);
            let image_rect = Rect::from_min_size(
                egui::pos2(
                    start_x
                        + column as f32 * (slot_width + self.page_gap())
                        + (slot_width - display_width) * 0.5,
                    row_rect.top() + self.page_pan_offset.y,
                ),
                display_size,
            );
            let palette = self.palette();
            if palette.classic {
                // The Classic reader uses a crisp page edge instead of a soft shadow.
                ui.painter().rect_stroke(
                    image_rect.expand(1.0),
                    0.0,
                    egui::Stroke::new(1.0_f32, palette.stroke_strong),
                );
            } else {
                ui.painter().rect_filled(
                    image_rect.expand(5.0),
                    2.0,
                    Color32::from_black_alpha(65),
                );
            }
            ui.painter().rect_filled(image_rect, 0.0, Color32::WHITE);
            if let Some(texture) = texture {
                ui.painter().image(
                    texture.id(),
                    image_rect,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                ui.painter()
                    .rect_filled(image_rect, 0.0, Color32::from_gray(48));
                ui.painter().text(
                    image_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("Rendering page {}…", self.view_label(slot)),
                    text_font(&palette, 14.0),
                    Color32::LIGHT_GRAY,
                );
            }

            if let Some(crop) = self.preview_crop_rect(page_index) {
                // Smart Margin preview: dim what would be trimmed, outline what is kept.
                let [x0, y0, x1, y1] = self.transform_pdf_bounds(view, crop);
                let kept = Rect::from_min_max(
                    egui::pos2(
                        image_rect.left() + x0 * image_rect.width(),
                        image_rect.top() + y0 * image_rect.height(),
                    ),
                    egui::pos2(
                        image_rect.left() + x1 * image_rect.width(),
                        image_rect.top() + y1 * image_rect.height(),
                    ),
                );
                let shade = Color32::from_black_alpha(110);
                let painter = ui.painter();
                painter.rect_filled(
                    Rect::from_min_max(image_rect.min, egui::pos2(image_rect.right(), kept.top())),
                    0.0,
                    shade,
                );
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(image_rect.left(), kept.bottom()),
                        image_rect.max,
                    ),
                    0.0,
                    shade,
                );
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(image_rect.left(), kept.top()),
                        egui::pos2(kept.left(), kept.bottom()),
                    ),
                    0.0,
                    shade,
                );
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(kept.right(), kept.top()),
                        egui::pos2(image_rect.right(), kept.bottom()),
                    ),
                    0.0,
                    shade,
                );
                painter.rect_stroke(
                    kept,
                    0.0,
                    egui::Stroke::new(1.5_f32, Color32::from_rgb(255, 190, 40)),
                );
            }
            if tile_mode {
                let (full_width, full_height) = tile_raster_dimensions(target_width, aspect);
                self.draw_visible_tiles(ui, view, image_rect, full_width, full_height);
            }
            for (hit_index, hit) in self.search_hits.iter().enumerate() {
                if hit.page_index != page_index {
                    continue;
                }
                let active = self.active_search_hit == Some(hit_index);
                for bounds in hit.bounds.iter().copied() {
                    if !self.view_shows(view, bounds) {
                        continue;
                    }
                    let [x0, y0, x1, y1] = self.transform_pdf_bounds(view, bounds);
                    let highlight = Rect::from_min_max(
                        egui::pos2(
                            image_rect.left() + x0 * image_rect.width(),
                            image_rect.top() + y0 * image_rect.height(),
                        ),
                        egui::pos2(
                            image_rect.left() + x1 * image_rect.width(),
                            image_rect.top() + y1 * image_rect.height(),
                        ),
                    );
                    let fill = if active { 112 } else { 48 };
                    let stroke = if active { 220 } else { 110 };
                    ui.painter().rect_filled(
                        highlight,
                        if palette.classic { 0.0 } else { 1.0 },
                        Color32::from_rgba_unmultiplied(255, 210, 55, fill),
                    );
                    if active {
                        ui.painter().rect_stroke(
                            highlight,
                            if palette.classic { 0.0 } else { 1.0 },
                            egui::Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(235, 145, 20, stroke),
                            ),
                        );
                    }
                }
            }

            // The item chosen in the Structure view, while that view is open.
            let highlighted: Vec<(usize, [f32; 4])> = self
                .structure
                .highlight
                .into_iter()
                .chain(self.structure.highlight_more.iter().copied())
                .collect();
            for (page, bounds) in highlighted {
                if page == page_index
                    && self.settings.sidebar_mode == SidebarMode::Structure
                    && self.view_shows(view, bounds)
                {
                    let [x0, y0, x1, y1] = self.transform_pdf_bounds(view, bounds);
                    let area = Rect::from_min_max(
                        egui::pos2(
                            image_rect.left() + x0 * image_rect.width(),
                            image_rect.top() + y0 * image_rect.height(),
                        ),
                        egui::pos2(
                            image_rect.left() + x1 * image_rect.width(),
                            image_rect.top() + y1 * image_rect.height(),
                        ),
                    );
                    let rounding = if palette.classic { 0.0 } else { 2.0 };
                    ui.painter().rect_filled(
                        area,
                        rounding,
                        Color32::from_rgba_unmultiplied(90, 160, 255, 36),
                    );
                    ui.painter().rect_stroke(
                        area,
                        rounding,
                        egui::Stroke::new(
                            1.5_f32,
                            Color32::from_rgba_unmultiplied(70, 140, 245, 200),
                        ),
                    );
                }
            }

            self.draw_note_markers(ui, view, page_index, image_rect);

            let (
                right_dragging,
                primary_down,
                space_down,
                pointer_delta,
                pointer_position,
                any_click,
            ) = ui.input(|input| {
                (
                    input.pointer.button_down(egui::PointerButton::Secondary),
                    input.pointer.button_down(egui::PointerButton::Primary),
                    input.key_down(egui::Key::Space),
                    input.pointer.delta(),
                    input.pointer.interact_pos(),
                    input.pointer.any_click(),
                )
            });
            if self.space_pan_used && !space_down && !primary_down {
                self.space_pan_used = false;
            }
            if !primary_down {
                self.magnifier_holding = false;
            }
            let pan_mode = self.hand_tool || space_down || self.space_pan_used;
            // Page-level drag is reserved for rectangular selection. Hand panning is
            // handled by one viewport-wide response in document_area(), so it keeps
            // working when the pointer crosses page edges or gaps between pages.
            let magnifier = self.magnifier_active();
            let page_response = ui.interact(
                image_rect,
                egui::Id::new(("pdf_page_selection", self.generation, slot)),
                if pan_mode || magnifier {
                    egui::Sense::click()
                } else {
                    egui::Sense::click_and_drag()
                },
            );

            // Clicking outside the active rectangle dismisses the old selection.
            // This is evaluated while the selected page is still part of the visible rows.
            if any_click {
                if let Some(selection) = self.text_selection {
                    if selection.slot == slot {
                        let selected_rect = Rect::from_min_max(
                            egui::pos2(
                                image_rect.left()
                                    + selection.bounds[0].min(selection.bounds[2])
                                        * image_rect.width(),
                                image_rect.top()
                                    + selection.bounds[1].min(selection.bounds[3])
                                        * image_rect.height(),
                            ),
                            egui::pos2(
                                image_rect.left()
                                    + selection.bounds[0].max(selection.bounds[2])
                                        * image_rect.width(),
                                image_rect.top()
                                    + selection.bounds[1].max(selection.bounds[3])
                                        * image_rect.height(),
                            ),
                        );
                        if pointer_position.is_none_or(|position| !selected_rect.contains(position))
                        {
                            self.text_selection = None;
                        }
                    } else if page_response.clicked() {
                        self.text_selection = None;
                    }
                }
            }

            // Right-button drag remains available as a secondary pan gesture.
            if page_response.hovered() && right_dragging {
                self.page_pan_offset += pointer_delta;
                let pan_limit = ui.clip_rect().size() * 0.70;
                self.page_pan_offset.x = self.page_pan_offset.x.clamp(-pan_limit.x, pan_limit.x);
                self.page_pan_offset.y = self.page_pan_offset.y.clamp(-pan_limit.y, pan_limit.y);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.ctx().request_repaint();
            }

            // Double click selects a word, triple click the line.
            if !pan_mode
                && !magnifier
                && (page_response.double_clicked() || page_response.triple_clicked())
            {
                if let Some(position) = page_response.interact_pointer_pos() {
                    let point = [
                        ((position.x - image_rect.left()) / image_rect.width().max(1.0))
                            .clamp(0.0, 1.0),
                        ((position.y - image_rect.top()) / image_rect.height().max(1.0))
                            .clamp(0.0, 1.0),
                    ];
                    let corner = self.display_rect_to_pdf_rect(
                        self.views.view(slot),
                        [point[0], point[1], point[0], point[1]],
                    );
                    let point = [corner[0], corner[1]];
                    if let Some(worker) = self.worker.as_ref() {
                        if worker
                            .text_unit(
                                self.generation,
                                page_index,
                                point,
                                page_response.triple_clicked(),
                            )
                            .is_ok()
                        {
                            self.pending_unit_slot = Some(slot);
                        }
                    }
                }
            }

            // Left drag creates an area selection only in selection mode.
            if page_response.drag_started() && !right_dragging && !pan_mode {
                if let Some(position) = page_response.interact_pointer_pos() {
                    let point = [
                        ((position.x - image_rect.left()) / image_rect.width().max(1.0))
                            .clamp(0.0, 1.0),
                        ((position.y - image_rect.top()) / image_rect.height().max(1.0))
                            .clamp(0.0, 1.0),
                    ];
                    self.text_selection = Some(TextSelection {
                        page_index,
                        slot,
                        bounds: [point[0], point[1], point[0], point[1]],
                    });
                    self.text_selection_dragging = true;
                }
            }

            // egui stops calling a press "down on" the page once the pointer has
            // moved (it is no longer a click), so the lens remembers its own press.
            if magnifier && primary_down && page_response.is_pointer_button_down_on() {
                self.magnifier_holding = true;
            }
            // The lens is drawn on the page the pointer is over, so it follows
            // the pointer from page to page and is not drawn in the gaps.
            let lens_held = magnifier
                && primary_down
                && self.magnifier_holding
                && pointer_position.is_some_and(|position| image_rect.contains(position));
            if lens_held {
                if let Some(position) = pointer_position {
                    self.draw_magnifier(ui, view, page_index, image_rect, position);
                }
            }

            if page_response.hovered() {
                if right_dragging {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if magnifier {
                    if !lens_held {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
                    }
                } else if pan_mode {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                } else {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                }
            }

            if self.text_selection_dragging
                && self
                    .text_selection
                    .is_some_and(|selection| selection.slot == slot)
            {
                if let Some(position) = page_response.interact_pointer_pos() {
                    let point = [
                        ((position.x - image_rect.left()) / image_rect.width().max(1.0))
                            .clamp(0.0, 1.0),
                        ((position.y - image_rect.top()) / image_rect.height().max(1.0))
                            .clamp(0.0, 1.0),
                    ];
                    if let Some(selection) = self.text_selection.as_mut() {
                        selection.bounds[2] = point[0];
                        selection.bounds[3] = point[1];
                    }
                }
                if page_response.drag_stopped() {
                    self.text_selection_dragging = false;
                    if let Some(selection) = self.text_selection {
                        let width = (selection.bounds[2] - selection.bounds[0]).abs();
                        let height = (selection.bounds[3] - selection.bounds[1]).abs();
                        if width > 0.002 || height > 0.002 {
                            self.copy_page_text();
                        } else {
                            self.text_selection = None;
                        }
                    }
                }
            }
            if let Some(selection) = self
                .text_selection
                .filter(|selection| selection.slot == slot)
            {
                let rect = Rect::from_min_max(
                    egui::pos2(
                        image_rect.left()
                            + selection.bounds[0].min(selection.bounds[2]) * image_rect.width(),
                        image_rect.top()
                            + selection.bounds[1].min(selection.bounds[3]) * image_rect.height(),
                    ),
                    egui::pos2(
                        image_rect.left()
                            + selection.bounds[0].max(selection.bounds[2]) * image_rect.width(),
                        image_rect.top()
                            + selection.bounds[1].max(selection.bounds[3]) * image_rect.height(),
                    ),
                );
                ui.painter().rect_filled(
                    rect,
                    if palette.classic { 0.0 } else { 1.0 },
                    Color32::from_rgba_unmultiplied(70, 135, 245, 72),
                );
                ui.painter().rect_stroke(
                    rect,
                    if palette.classic { 0.0 } else { 1.0 },
                    egui::Stroke::new(1.0_f32, Color32::from_rgb(90, 155, 255)),
                );

                // A compact close affordance stays attached to the selection geometry.
                if rect.width() >= 18.0 && rect.height() >= 18.0 {
                    let close_rect = Rect::from_center_size(
                        egui::pos2(rect.right() - 9.0, rect.top() + 9.0),
                        Vec2::splat(18.0),
                    );
                    let close_response = ui.interact(
                        close_rect,
                        egui::Id::new(("clear_text_selection", self.generation, slot)),
                        egui::Sense::click(),
                    );
                    let palette = self.palette();
                    if palette.classic {
                        paint_classic_control(
                            ui.painter(),
                            &palette,
                            close_rect,
                            close_response.hovered(),
                            close_response.is_pointer_button_down_on(),
                            false,
                        );
                    } else {
                        ui.painter()
                            .rect_filled(close_rect, 0.0, Color32::from_rgb(35, 82, 145));
                    }
                    ui.painter().text(
                        close_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "×",
                        text_font(&palette, 15.0),
                        Color32::WHITE,
                    );
                    if close_response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if close_response.clicked() {
                        self.text_selection = None;
                        self.text_selection_dragging = false;
                    }
                }
            }
            if page_response.secondary_clicked() {
                if let Some(position) = pointer_position {
                    let point = [
                        (position.x - image_rect.left()) / image_rect.width().max(1.0),
                        (position.y - image_rect.top()) / image_rect.height().max(1.0),
                    ];
                    let [x, y, ..] = self
                        .display_rect_to_pdf_rect(view, [point[0], point[1], point[0], point[1]]);
                    self.notes.menu_point = Some((slot, [x.clamp(0.0, 0.97), y.clamp(0.0, 0.98)]));
                }
            }
            page_response.context_menu(|ui| {
                if self
                    .text_selection
                    .is_some_and(|selection| selection.slot == slot)
                {
                    if ui.button("Add note to selection").clicked() {
                        self.add_note_to_selection();
                        ui.close_menu();
                    }
                } else if ui.button("Add note here").clicked() {
                    let point = self
                        .notes
                        .menu_point
                        .filter(|(menu_slot, _)| *menu_slot == slot)
                        .map_or([0.05, 0.05], |(_, point)| point);
                    self.add_note_at(page_index, point);
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Copy text from this page").clicked() {
                    self.text_selection = None;
                    self.set_current_slot(slot);
                    self.copy_page_text();
                    ui.close_menu();
                }
                if ui.button("Add / remove favorite").clicked() {
                    self.set_current_slot(slot);
                    self.toggle_favorite();
                    ui.close_menu();
                }
                if ui.button("Fit page").clicked() {
                    self.settings.fit_page = true;
                    self.settings.fit_width = false;
                    self.settings.fit_height = false;
                    ui.close_menu();
                }
                if ui.button("Document properties").clicked() {
                    self.show_properties = true;
                    ui.close_menu();
                }
            });

            let links = self
                .document_path
                .as_ref()
                .and_then(|path| self.page_links.get(path))
                .and_then(|pages| pages.get(&page_index))
                .cloned()
                .unwrap_or_default();
            for (link_index, mut link) in links.into_iter().enumerate() {
                if !self.view_shows(view, link.bounds) {
                    continue;
                }
                let mention = self.pdf_link_mention(page_index, link.bounds);
                if let Some((_, span)) = mention {
                    link.bounds = span;
                }
                // Reuse the exact same per-page transform as search highlights and
                // text selection. This also accounts for Auto-Rotate Wide Pages.
                let [x0, y0, x1, y1] = self.transform_pdf_bounds(view, link.bounds);
                let link_rect = Rect::from_min_max(
                    egui::pos2(
                        image_rect.left() + x0 * image_rect.width(),
                        image_rect.top() + y0 * image_rect.height(),
                    ),
                    egui::pos2(
                        image_rect.left() + x1 * image_rect.width(),
                        image_rect.top() + y1 * image_rect.height(),
                    ),
                );
                let response = ui.interact(
                    link_rect,
                    egui::Id::new(("pdf_link", self.generation, slot, link_index)),
                    egui::Sense::click(),
                );
                // The reader sees where the links are, whatever the PDF draws.
                if self.settings.reference_links {
                    let by_text = mention.is_some_and(|(citation, _)| citation);
                    let by_destination = match (&link.target, &self.document_path) {
                        (PdfLinkTarget::InternalPage(page), Some(path)) => {
                            self.structure.lands_on_entry(path, *page, link.top)
                        }
                        _ => false,
                    };
                    let citation = by_text || by_destination;
                    let ink = self.link_ink(citation, link.color);
                    super::references_view::link_box(ui, link_rect, ink, false, response.hovered());
                }
                if response.hovered() && !self.hand_tool {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                } else if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                let response = match &link.target {
                    PdfLinkTarget::InternalPage(target) if self.settings.reference_links => {
                        let (target, top) = (*target, link.top);
                        self.offer_peek(&response, |app| app.destination_peek(target, top));
                        response
                    }
                    PdfLinkTarget::PageAttachment { name, .. } => {
                        response.on_hover_text(format!("Attached file: {name}"))
                    }
                    _ => response,
                };
                let mut by_hint = false;
                if self.link_hints {
                    let label = hint_label(self.hint_counter);
                    self.hint_counter += 1;
                    if label.starts_with(self.hint_typed.as_str()) {
                        let anchor = link_rect.left_top();
                        let galley = ui.painter().layout_no_wrap(
                            label.clone(),
                            egui::FontId::monospace(13.0),
                            Color32::BLACK,
                        );
                        let badge = Rect::from_min_size(anchor, galley.size() + Vec2::splat(4.0));
                        ui.painter()
                            .rect_filled(badge, 3.0, Color32::from_rgb(255, 214, 10));
                        ui.painter()
                            .galley(anchor + Vec2::splat(2.0), galley, Color32::BLACK);
                    }
                    by_hint = label == self.hint_typed;
                    if by_hint {
                        self.link_hints = false;
                        self.hint_typed.clear();
                    }
                }
                if response.clicked() || by_hint {
                    match link.target {
                        PdfLinkTarget::InternalPage(target) => {
                            self.follow_internal_link(target, link.top)
                        }
                        PdfLinkTarget::PageAttachment { annotation, name } => {
                            self.use_page_attachment(page_index, annotation, &name);
                        }
                        PdfLinkTarget::ExternalUri(uri) => {
                            // Untrusted documents do not open links outside the reader.
                            let shown: String = uri.chars().take(100).collect();
                            if self.allow_or_block(&format!("opening the link {shown}")) {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(uri));
                            }
                        }
                    }
                }
            }
            self.draw_mentions(ui, view, page_index, image_rect, slot);
        }
        row_height
    }

    pub(in crate::app) fn draw_visible_tiles(
        &mut self,
        ui: &mut egui::Ui,
        view: PageView,
        image_rect: Rect,
        full_width: i32,
        full_height: i32,
    ) {
        let specs = visible_tile_specs(
            image_rect,
            ui.clip_rect(),
            full_width,
            full_height,
            TILE_SIZE,
        );
        for tile in specs {
            let key = self.tile_texture_key(view, tile);
            self.drawing.tiles.insert(key.clone());
            self.request_tile_texture(&key);
            let Some(texture) = self.cached_tile_texture(&key) else {
                continue;
            };
            let left = image_rect.left() + image_rect.width() * tile.x as f32 / full_width as f32;
            let top = image_rect.top() + image_rect.height() * tile.y as f32 / full_height as f32;
            let right = image_rect.left()
                + image_rect.width() * (tile.x + tile.width) as f32 / full_width as f32;
            let bottom = image_rect.top()
                + image_rect.height() * (tile.y + tile.height) as f32 / full_height as f32;
            let tile_rect = Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom));
            ui.painter().image(
                texture.id(),
                tile_rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}

/// The two-letter hint of the nth link on screen: aa, ab, … zz.
fn hint_label(index: usize) -> String {
    let letter = |n: usize| char::from(b'a' + (n % 26) as u8);
    format!("{}{}", letter(index / 26), letter(index))
}

#[cfg(test)]
mod hint_tests {
    use super::hint_label;

    #[test]
    fn hints_are_two_letters_and_distinct() {
        assert_eq!(hint_label(0), "aa");
        assert_eq!(hint_label(1), "ab");
        assert_eq!(hint_label(26), "ba");
        assert_eq!(hint_label(675), "zz");
    }
}
