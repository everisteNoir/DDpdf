//! Page navigation, history, layout and view-mode toggles.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn set_page(&mut self, page_index: usize, remember: bool) {
        if self.page_count == 0 {
            return;
        }
        let target = self.normalize_page_start(page_index.min(self.page_count - 1));
        if target != self.page_index {
            if remember {
                self.back_history.push(self.page_index);
                if self.back_history.len() > 100 {
                    self.back_history.remove(0);
                }
                self.forward_history.clear();
            }
            self.page_index = target;
            if self
                .text_selection
                .is_some_and(|selection| selection.page_index != target)
            {
                self.text_selection = None;
                self.text_selection_dragging = false;
            }
            self.save_active_page();
        }
    }

    pub(in crate::app) fn normalize_page_start(&self, page_index: usize) -> usize {
        match self.settings.layout {
            PageLayout::Single => page_index,
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => page_index,
            PageLayout::Facing => (page_index / 2) * 2,
            PageLayout::Book => {
                if page_index == 0 {
                    0
                } else {
                    1 + ((page_index - 1) / 2) * 2
                }
            }
        }
    }

    pub(in crate::app) fn go_to_page(&mut self, page_index: usize) {
        self.set_page(page_index, true);
        if self.settings.continuous && self.page_count > 0 {
            self.pending_scroll_to_page = Some(self.page_index);
        }
    }

    pub(in crate::app) fn next_page(&mut self) {
        if self.page_count == 0 || self.step_column(true) {
            return;
        }
        let step = match self.settings.layout {
            PageLayout::Single => 1,
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => 1,
            PageLayout::Facing => 2,
            PageLayout::Book if self.page_index == 0 => 1,
            PageLayout::Book => 2,
        };
        self.go_to_page((self.page_index + step).min(self.page_count - 1));
    }

    pub(in crate::app) fn previous_page(&mut self) {
        if self.page_count == 0 || self.step_column(false) {
            return;
        }
        let target = match self.settings.layout {
            PageLayout::Single => self.page_index.saturating_sub(1),
            PageLayout::Facing | PageLayout::Book if self.settings.facing_step_one => {
                self.page_index.saturating_sub(1)
            }
            PageLayout::Facing => self.page_index.saturating_sub(2),
            PageLayout::Book if self.page_index <= 1 => 0,
            PageLayout::Book => self.page_index.saturating_sub(2),
        };
        self.go_to_page(target);
    }

    pub(in crate::app) fn history_back(&mut self) {
        if let Some(target) = self.back_history.pop() {
            self.forward_history.push(self.page_index);
            self.set_page(target, false);
        }
    }

    pub(in crate::app) fn history_forward(&mut self) {
        if let Some(target) = self.forward_history.pop() {
            self.back_history.push(self.page_index);
            self.set_page(target, false);
        }
    }

    pub(in crate::app) fn set_layout(&mut self, layout: PageLayout) {
        if self.settings.layout != layout {
            self.settings.layout = layout;
            self.page_index = self.normalize_page_start(self.page_index);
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
                label: format!("{} · page {}", self.document_name, self.page_index + 1),
            });
            self.status = "Page added to favorites".to_owned();
        }
    }

    pub(in crate::app) fn toggle_fullscreen(&mut self) {
        self.fullscreen_mode = !self.fullscreen_mode;
    }

    pub(in crate::app) fn toggle_presentation(&mut self, _ctx: &egui::Context) {
        self.presentation_mode = !self.presentation_mode;
        self.fullscreen_mode = self.presentation_mode;
    }
}
