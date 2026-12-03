//! Keyboard, mouse and touchpad input handling.

use crate::app::ui::magnifier::{MAX_ZOOM, MIN_ZOOM};
use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn handle_input(&mut self, ctx: &egui::Context) {
        // Native Windows hook captures the MK_CONTROL flag before Winit drops it.
        // The accumulated delta is in WHEEL_DELTA units (120 per wheel detent).
        #[cfg(target_os = "windows")]
        let touchpad_zoom_wheel_delta = crate::windows_touchpad::take_zoom_wheel_delta();
        #[cfg(not(target_os = "windows"))]
        let touchpad_zoom_wheel_delta = 0_i32;

        let escape_pressed = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if escape_pressed {
            if self.text_selection.is_some() || self.text_selection_dragging {
                self.text_selection = None;
                self.text_selection_dragging = false;
                self.pan_dragging = false;
                self.pan_last_pointer = None;
                self.status = "Selection cleared".to_owned();
                return;
            }
            if self.show_search || !self.search_hits.is_empty() || !self.search_query.is_empty() {
                self.clear_search();
                self.show_search = false;
                return;
            }
        }

        // Handle pointer zoom before the keyboard-focus early return. A focused
        // Search/Go To text field must not cause a trackpad pinch over the PDF to
        // fall through to ScrollArea as an ordinary scroll gesture.
        let (
            zoom_delta,
            zoom_event,
            zoom_wheel_event,
            scroll_delta,
            smooth_scroll_delta,
            command,
            shift,
            secondary_down,
            pointer_position,
        ) = ctx.input(|input| {
            (
                input.zoom_delta(),
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Zoom(_))),
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::MouseWheel { modifiers, .. }
                            if modifiers.ctrl || modifiers.command || modifiers.mac_cmd
                    )
                }),
                input.raw_scroll_delta,
                input.smooth_scroll_delta,
                input.modifiers.command,
                input.modifiers.shift,
                input.pointer.button_down(egui::PointerButton::Secondary),
                input
                    .pointer
                    .hover_pos()
                    .or_else(|| input.pointer.interact_pos()),
            )
        });

        // While the lens is held, Ctrl + wheel (or a pinch) changes how much it
        // enlarges instead of zooming the document.
        let lens_held = self.magnifier_active()
            && ctx.input(|input| input.pointer.button_down(egui::PointerButton::Primary));
        let (zoom_delta, zoom_event, zoom_wheel_event, scroll_delta) =
            if lens_held && (zoom_event || zoom_wheel_event || (zoom_delta - 1.0).abs() > 0.0001) {
                let step = if scroll_delta.y.abs() > 0.0 {
                    -scroll_delta.y / 420.0
                } else {
                    zoom_delta.ln()
                };
                self.settings.magnifier_zoom =
                    (self.settings.magnifier_zoom * step.exp()).clamp(MIN_ZOOM, MAX_ZOOM);
                ctx.request_repaint();
                (1.0, false, false, Vec2::ZERO)
            } else {
                (zoom_delta, zoom_event, zoom_wheel_event, scroll_delta)
            };

        // egui 0.29.1 keeps an internal unprocessed scroll tail and emits it over
        // several later frames. It can also deliver a native Event::Zoom separately
        // from MouseWheel events. Treat either an explicit Zoom event or a changed
        // zoom factor as a pinch/zoom gesture and keep wheel scrolling locked until
        // the input stream has been quiet for a longer settling window.
        let zoom_gesture = zoom_event || zoom_wheel_event || (zoom_delta - 1.0).abs() > 0.0001;
        let native_windows_pinch = touchpad_zoom_wheel_delta != 0;
        let modified_wheel_zoom = !zoom_gesture
            && !native_windows_pinch
            && (command || secondary_down)
            && scroll_delta.y.abs() > 0.0;
        let zoom_input = zoom_gesture || native_windows_pinch || modified_wheel_zoom;
        if zoom_gesture {
            // egui already converted this event into its zoom factor.
            self.apply_zoom_factor(zoom_delta);
        } else if native_windows_pinch {
            // Winit 0.29 drops the synthetic MK_CONTROL flag, so use the original
            // native wheel delta captured by the Windows message observer.
            #[cfg(target_os = "windows")]
            self.apply_zoom_factor(crate::windows_touchpad::zoom_factor_from_delta(
                touchpad_zoom_wheel_delta,
            ));
        } else if modified_wheel_zoom {
            let factor = (-scroll_delta.y / 420.0).exp();
            self.apply_zoom_factor(factor);
        }

        if zoom_input {
            // Capture the cursor at the instant of the zoom gesture. The document
            // layout consumes this screen position after it knows the actual viewport.
            self.zoom_anchor_pointer = pointer_position;
            if !self.zoom_scroll_lock_active {
                // A fresh ScrollArea identity clears kinetic velocity from any earlier
                // scroll/fling. The offset is restored from the viewport anchor below.
                self.scroll_area_epoch = self.scroll_area_epoch.wrapping_add(1);
            }
            self.zoom_scroll_lock_active = true;
            self.zoom_scroll_quiet_frames = 0;
            self.zoom_anchor_pending = true;
        } else if self.zoom_scroll_lock_active {
            let has_scroll_tail =
                scroll_delta.length_sq() > 0.0001 || smooth_scroll_delta.length_sq() > 0.0001;
            if has_scroll_tail {
                self.zoom_scroll_quiet_frames = 0;
            } else {
                self.zoom_scroll_quiet_frames = self.zoom_scroll_quiet_frames.saturating_add(1);
            }
            if self.zoom_scroll_quiet_frames >= 15 {
                self.zoom_scroll_lock_active = false;
                self.zoom_scroll_quiet_frames = 0;
            }
        }

        if self.zoom_scroll_lock_active {
            // Clear both publicly exposed accumulators every locked frame. egui's
            // internal smoothing tail is allowed to decay, but ScrollArea cannot consume it.
            ctx.input_mut(|input| {
                input.raw_scroll_delta = Vec2::ZERO;
                input.smooth_scroll_delta = Vec2::ZERO;
            });
            ctx.request_repaint();
        }
        if shift && scroll_delta.y.abs() > 0.0 {
            ctx.request_repaint();
        }

        if ctx.wants_keyboard_input() {
            return;
        }

        let (
            open,
            find,
            go_to,
            favorite,
            copy,
            select_all,
            close_tab,
            save_as,
            print,
            new_window,
            reload,
            quit,
            close_shortcut,
            page_down,
            page_up,
            arrow_right,
            arrow_left,
            first_page,
            last_page,
            find_next,
            find_previous,
            fullscreen,
            presentation,
            toggle_sidebar,
            fit_page,
            actual_size,
            fit_width,
            fit_content,
            fit_height,
            properties,
            single_view,
            facing_view,
            book_view,
            continuous,
            zoom_cycle,
            command_palette,
            escape,
            space_pressed,
            space_released,
            history_back,
            history_forward,
            next_tab,
            previous_tab,
        ) = ctx.input(|input| {
            let pressed = |action| shortcut_pressed(input, &self.settings.shortcuts, action);
            (
                pressed(ShortcutAction::Open),
                pressed(ShortcutAction::Find),
                pressed(ShortcutAction::GoToPage),
                pressed(ShortcutAction::ToggleFavorite),
                pressed(ShortcutAction::CopyText),
                pressed(ShortcutAction::SelectAll),
                pressed(ShortcutAction::CloseTab)
                    || (input.key_pressed(egui::Key::F4) && input.modifiers.command),
                pressed(ShortcutAction::SaveAs),
                pressed(ShortcutAction::Print),
                pressed(ShortcutAction::NewWindow),
                pressed(ShortcutAction::Reload),
                pressed(ShortcutAction::Quit),
                pressed(ShortcutAction::QuickCloseTab),
                pressed(ShortcutAction::NextPage),
                pressed(ShortcutAction::PreviousPage),
                input.key_pressed(egui::Key::ArrowRight)
                    && !input.modifiers.alt
                    && !input.modifiers.command
                    && !self.settings.shortcuts.iter().any(|binding| {
                        binding.key == ShortcutKey::ArrowRight
                            && binding.ctrl == input.modifiers.command
                            && binding.shift == input.modifiers.shift
                            && binding.alt == input.modifiers.alt
                    }),
                input.key_pressed(egui::Key::ArrowLeft)
                    && !input.modifiers.alt
                    && !input.modifiers.command
                    && !self.settings.shortcuts.iter().any(|binding| {
                        binding.key == ShortcutKey::ArrowLeft
                            && binding.ctrl == input.modifiers.command
                            && binding.shift == input.modifiers.shift
                            && binding.alt == input.modifiers.alt
                    }),
                pressed(ShortcutAction::FirstPage),
                pressed(ShortcutAction::LastPage),
                pressed(ShortcutAction::FindNext),
                pressed(ShortcutAction::FindPrevious),
                pressed(ShortcutAction::Fullscreen),
                pressed(ShortcutAction::Presentation)
                    || (input.key_pressed(egui::Key::L) && input.modifiers.command),
                pressed(ShortcutAction::ToggleSidebar),
                pressed(ShortcutAction::FitPage),
                pressed(ShortcutAction::ActualSize),
                pressed(ShortcutAction::FitWidth),
                pressed(ShortcutAction::FitContent),
                pressed(ShortcutAction::FitHeight),
                pressed(ShortcutAction::Properties),
                pressed(ShortcutAction::SingleView),
                pressed(ShortcutAction::FacingView),
                pressed(ShortcutAction::BookView),
                pressed(ShortcutAction::ToggleContinuous),
                pressed(ShortcutAction::CycleZoom),
                pressed(ShortcutAction::CommandPalette),
                input.key_pressed(egui::Key::Escape),
                input.key_pressed(egui::Key::Space),
                input.key_released(egui::Key::Space),
                pressed(ShortcutAction::HistoryBack),
                pressed(ShortcutAction::HistoryForward),
                pressed(ShortcutAction::NextTab),
                pressed(ShortcutAction::PreviousTab),
            )
        });

        let open_new_tab = ctx.input(|input| {
            shortcut_pressed(input, &self.settings.shortcuts, ShortcutAction::NewTab)
        });
        let hand_tool_toggle = ctx.input(|input| {
            shortcut_pressed(
                input,
                &self.settings.shortcuts,
                ShortcutAction::ToggleHandTool,
            )
        });
        let magnifier_toggle = ctx.input(|input| {
            shortcut_pressed(
                input,
                &self.settings.shortcuts,
                ShortcutAction::ToggleMagnifier,
            )
        });
        let cycle_column = ctx.input(|input| {
            shortcut_pressed(
                input,
                &self.settings.shortcuts,
                ShortcutAction::SplitColumns,
            )
        });
        let quick_fullscreen = ctx.input(|input| {
            shortcut_pressed(
                input,
                &self.settings.shortcuts,
                ShortcutAction::QuickFullscreen,
            )
        });
        let show_outline_shortcut = ctx.input(|input| {
            shortcut_pressed(input, &self.settings.shortcuts, ShortcutAction::ShowOutline)
        });
        if open {
            self.open_dialog();
        }
        if open_new_tab {
            self.open_dialog();
        }
        if quick_fullscreen {
            self.toggle_fullscreen();
        }
        if cycle_column {
            self.toggle_split_columns();
        }
        if magnifier_toggle {
            self.magnifier_tool = !self.magnifier_tool;
            self.hand_tool = false;
            self.status = if self.magnifier_tool {
                "Magnifier enabled: hold the mouse button on the page"
            } else {
                "Selection tool enabled"
            }
            .to_owned();
        }
        if hand_tool_toggle {
            self.hand_tool = !self.hand_tool;
            self.magnifier_tool = false;
            self.status = if self.hand_tool {
                "Hand tool enabled"
            } else {
                "Selection tool enabled"
            }
            .to_owned();
        }
        if find {
            self.show_search = !self.show_search;
        }
        if go_to {
            self.goto_page_input = if self.page_count > 0 {
                (self.page_index + 1).to_string()
            } else {
                String::new()
            };
            self.show_goto_dialog = true;
        }
        if favorite {
            self.toggle_favorite();
        }
        if select_all && self.page_count > 0 {
            self.text_selection = Some(TextSelection {
                page_index: self.page_index,
                slot: self.current_slot(),
                bounds: [0.0, 0.0, 1.0, 1.0],
            });
            self.text_selection_dragging = false;
        }
        if copy {
            self.copy_page_text();
        }
        if close_tab {
            if let Some(index) = self.active_tab {
                self.close_tab(index);
            }
        }
        if save_as {
            self.save_as();
        }
        if print {
            self.print_current();
        }
        if new_window {
            self.open_new_window();
        }
        if reload {
            self.reload_active();
        }
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if close_shortcut {
            if let Some(index) = self.active_tab {
                self.close_tab(index);
            }
        }
        if page_down {
            self.next_page();
        }
        if page_up {
            self.previous_page();
        }
        if arrow_right {
            if self.settings.manga_mode {
                self.previous_page();
            } else {
                self.next_page();
            }
        }
        if arrow_left {
            if self.settings.manga_mode {
                self.next_page();
            } else {
                self.previous_page();
            }
        }
        if first_page {
            self.go_to_page(0);
        }
        if last_page && self.page_count > 0 {
            self.go_to_page(self.page_count - 1);
        }
        if find_next {
            self.next_search_hit();
        }
        if find_previous {
            self.previous_search_hit();
        }
        if fullscreen {
            self.toggle_fullscreen();
        }
        if presentation {
            self.toggle_presentation(ctx);
        }
        if toggle_sidebar {
            self.settings.show_sidebar = !self.settings.show_sidebar;
        }
        if show_outline_shortcut {
            self.settings.show_sidebar = true;
            self.settings.sidebar_collapsed = false;
            self.settings.sidebar_mode = SidebarMode::Outline;
        }
        if fit_page {
            self.settings.fit_page = true;
            self.settings.fit_width = false;
            self.settings.fit_height = false;
        }
        if actual_size {
            self.settings.zoom = 1.0;
            self.settings.fit_page = false;
            self.settings.fit_width = false;
            self.settings.fit_height = false;
        }
        if fit_width {
            self.settings.fit_width = true;
            self.settings.fit_page = false;
            self.settings.fit_height = false;
        }
        if fit_content {
            self.settings.fit_page = true;
            self.settings.fit_width = false;
            self.settings.fit_height = false;
        }
        if fit_height {
            self.settings.fit_height = true;
            self.settings.fit_page = false;
            self.settings.fit_width = false;
        }
        if properties {
            self.show_properties = true;
        }
        if single_view {
            self.set_layout(PageLayout::Single);
        }
        if facing_view {
            self.set_layout(PageLayout::Facing);
        }
        if book_view {
            self.set_layout(PageLayout::Book);
        }
        if continuous {
            self.settings.continuous = !self.settings.continuous;
        }
        if zoom_cycle {
            self.settings.zoom = if self.settings.zoom < 1.2 {
                1.5
            } else if self.settings.zoom < 1.8 {
                2.0
            } else {
                1.0
            };
            self.settings.fit_width = false;
            self.settings.fit_page = false;
            self.settings.fit_height = false;
        }
        if command_palette {
            self.show_command_palette = !self.show_command_palette;
        }
        if escape && self.show_command_palette {
            self.show_command_palette = false;
            self.command_query.clear();
        } else if escape && self.presentation_mode {
            self.toggle_presentation(ctx);
        }
        if space_pressed {
            self.space_pan_used = false;
        }
        if space_released {
            // Releasing Space while the primary mouse button is still held is part
            // of a Space+drag gesture, even if the drag threshold was not crossed yet.
            let primary_still_down =
                ctx.input(|input| input.pointer.button_down(egui::PointerButton::Primary));
            let was_pan = self.space_pan_used || primary_still_down;
            // If Space is released before the mouse, keep temporary hand mode latched
            // until the drag ends rather than falling back to area selection mid-drag.
            self.space_pan_used = primary_still_down;
            if !was_pan {
                if self.presentation_mode || !shift {
                    self.next_page();
                } else {
                    self.previous_page();
                }
            }
        }
        if history_back {
            self.history_back();
        }
        if history_forward {
            self.history_forward();
        }
        if next_tab {
            self.switch_tab(1);
        }
        if previous_tab {
            self.switch_tab(-1);
        }
        let numbered_tab = ctx.input(|input| {
            if !input.modifiers.alt {
                return None;
            }
            let keys = [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
                egui::Key::Num7,
                egui::Key::Num8,
                egui::Key::Num9,
            ];
            keys.iter()
                .position(|key| input.key_pressed(*key))
                .map(|index| index + 1)
        });
        if let Some(number) = numbered_tab {
            let index = if number == 9 {
                self.tabs.len().saturating_sub(1)
            } else {
                number - 1
            };
            if index < self.tabs.len() {
                self.activate_tab(index);
            }
        }

        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        for path in dropped.into_iter().filter_map(|file| file.path) {
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            {
                self.open_path(path);
            }
        }
    }

    pub(in crate::app) fn apply_zoom_factor(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.settings.zoom = (self.settings.zoom * factor).clamp(0.25, 8.0);
            self.settings.fit_width = false;
            self.settings.fit_page = false;
            self.settings.fit_height = false;
            self.status = format!("Zoom {:.0}%", self.settings.zoom * 100.0);
        }
    }
}
