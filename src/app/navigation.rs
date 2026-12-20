//! Page navigation, history, layout and view-mode toggles.

use crate::app::*;

/// A spot that is jumped to stands this share of the page below the top edge.
const SCROLL_ABOVE_SPOT: f32 = 0.03;

impl DdPdfApp {
    /// Goes to a page (its first view).
    pub(in crate::app) fn set_page(&mut self, page_index: usize, remember: bool) {
        if self.page_count == 0 {
            return;
        }
        let slot = self.views.first_slot(page_index.min(self.page_count - 1));
        self.set_slot(slot, remember);
    }

    /// Goes to a view: a page, or one column or band of it.
    pub(in crate::app) fn set_slot(&mut self, slot: usize, remember: bool) {
        if self.page_count == 0 || self.slot_count() == 0 {
            return;
        }
        let target = self.normalize_page_start(slot.min(self.slot_count() - 1));
        if target != self.current_slot() {
            if remember {
                self.back_history.push(self.current_slot());
                if self.back_history.len() > 100 {
                    self.back_history.remove(0);
                }
                self.forward_history.clear();
            }
            self.set_current_slot(target);
            if self
                .text_selection
                .is_some_and(|selection| selection.page_index != self.page_index)
            {
                self.text_selection = None;
                self.text_selection_dragging = false;
            }
            self.save_active_page();
        }
    }

    /// Spreads start on an even view (or the cover alone) in the facing
    /// layouts. The "pages" counted here are views.
    pub(in crate::app) fn normalize_page_start(&self, slot: usize) -> usize {
        match self.settings.layout {
            PageLayout::Single => slot,
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => slot,
            PageLayout::Facing => (slot / 2) * 2,
            PageLayout::Book => {
                if slot == 0 {
                    0
                } else {
                    1 + ((slot - 1) / 2) * 2
                }
            }
        }
    }

    /// Puts the current view on the start of its spread again (after the
    /// layout changed).
    pub(in crate::app) fn normalize_current_slot(&mut self) {
        let slot = self.normalize_page_start(self.current_slot());
        self.set_current_slot(slot);
    }

    pub(in crate::app) fn go_to_page(&mut self, page_index: usize) {
        self.set_page(page_index, true);
        self.scroll_to_current_slot();
    }

    /// Goes to the view of a page that holds a point of it (a search hit).
    pub(in crate::app) fn go_to_page_at(&mut self, page_index: usize, x: f32, y: f32) {
        if self.page_count == 0 {
            return;
        }
        let slot = self
            .views
            .slot_at(page_index.min(self.page_count - 1), x, y);
        self.go_to_slot(slot);
    }

    /// Goes to a place on a page, and in the continuous view scrolls to it
    /// (a little above it) instead of to the top of the page.
    pub(in crate::app) fn go_to_spot(&mut self, page_index: usize, x: f32, y: f32) {
        self.go_to_page_at(page_index, x, y);
        if self.page_count == 0 || !self.settings.continuous {
            return;
        }
        let view = self.views.view(self.current_slot());
        let [_, shown, _, _] = self.transform_pdf_bounds(view, [x, y, x, y]);
        self.pending_scroll_within = Some((shown - SCROLL_ABOVE_SPOT).clamp(0.0, 1.0));
    }

    pub(in crate::app) fn go_to_slot(&mut self, slot: usize) {
        self.set_slot(slot, true);
        self.scroll_to_current_slot();
    }

    fn scroll_to_current_slot(&mut self) {
        if self.settings.continuous && self.page_count > 0 {
            self.pending_scroll_to_slot = Some(self.current_slot());
        }
    }

    pub(in crate::app) fn next_page(&mut self) {
        if self.page_count == 0 {
            return;
        }
        let current = self.current_slot();
        let step = match self.settings.layout {
            PageLayout::Single => 1,
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => 1,
            PageLayout::Facing => 2,
            PageLayout::Book if current == 0 => 1,
            PageLayout::Book => 2,
        };
        self.go_to_slot((current + step).min(self.slot_count() - 1));
    }

    pub(in crate::app) fn previous_page(&mut self) {
        if self.page_count == 0 {
            return;
        }
        let current = self.current_slot();
        let target = match self.settings.layout {
            PageLayout::Single => current.saturating_sub(1),
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => {
                current.saturating_sub(1)
            }
            PageLayout::Facing => current.saturating_sub(2),
            PageLayout::Book if current <= 1 => 0,
            PageLayout::Book => current.saturating_sub(2),
        };
        self.go_to_slot(target);
    }

    pub(in crate::app) fn history_back(&mut self) {
        if let Some(target) = self.back_history.pop() {
            self.forward_history.push(self.current_slot());
            self.set_slot(target, false);
        }
    }

    pub(in crate::app) fn history_forward(&mut self) {
        if let Some(target) = self.forward_history.pop() {
            self.back_history.push(self.current_slot());
            self.set_slot(target, false);
        }
    }

    pub(in crate::app) fn set_layout(&mut self, layout: PageLayout) {
        if self.settings.layout != layout {
            self.settings.layout = layout;
            self.normalize_current_slot();
            self.save_active_page();
            self.invalidate_render_cache();
        }
    }

    pub(in crate::app) fn toggle_favorite(&mut self) {
        let Some(path) = self.document_path.as_ref() else {
            return;
        };
        let path_string = path.to_string_lossy().into_owned();
        if let Some(index) = self.settings.favorites.iter().position(|favorite| {
            favorite.path == path_string && favorite.page_index == self.page_index
        }) {
            self.settings.favorites.remove(index);
            self.status = "Favorite removed".to_owned();
        } else {
            self.settings.favorites.push(FavoritePage {
                path: path_string,
                page_index: self.page_index,
                label: format!(
                    "{} · page {}",
                    self.document_name,
                    self.page_label(self.page_index)
                ),
            });
            self.status = "Page added to favorites".to_owned();
        }
    }

    pub(in crate::app) fn toggle_fullscreen(&mut self) {
        self.fullscreen_mode = !self.fullscreen_mode;
    }

    pub(in crate::app) fn toggle_presentation(&mut self, _ctx: &egui::Context) {
        self.presentation_mode = !self.presentation_mode;
        self.presentation_blank = None;
        self.presentation_laser = false;
        self.fullscreen_mode = self.presentation_mode;
    }
}
