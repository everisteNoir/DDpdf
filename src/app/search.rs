//! Running document search and stepping through its results.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn clear_search(&mut self) {
        // Invalidate any in-flight worker response so cleared highlights cannot reappear.
        self.search_id = self.search_id.wrapping_add(1);
        self.search_query.clear();
        self.last_search_query.clear();
        self.search_hits.clear();
        self.active_search_hit = None;
        self.search_pending = false;
        if self.settings.sidebar_mode == SidebarMode::Search {
            self.settings.sidebar_mode = SidebarMode::Thumbnails;
        }
        self.status = "Search cleared".to_owned();
    }

    pub(in crate::app) fn run_search(&mut self) {
        let query = self.search_query.trim().to_owned();
        if query.is_empty() || self.page_count == 0 {
            return;
        }
        self.search_id = self.search_id.wrapping_add(1);
        self.search_pending = true;
        self.search_hits.clear();
        self.active_search_hit = None;
        self.last_search_query = query.clone();
        self.settings.sidebar_mode = SidebarMode::Search;
        self.settings.show_sidebar = true;
        self.settings.sidebar_collapsed = false;
        self.status = "Searching document…".to_owned();
        if let Some(worker) = self.worker.as_ref() {
            if let Err(error) = worker.search(
                self.generation,
                self.search_id,
                query,
                self.search_match_case,
                self.search_whole_word,
            ) {
                self.search_pending = false;
                self.last_error = Some(error);
            }
        }
    }

    pub(in crate::app) fn next_search_hit(&mut self) {
        if self.search_hits.is_empty() {
            if !self.search_query.trim().is_empty() {
                self.run_search();
            }
            return;
        }
        let next = self
            .active_search_hit
            .map(|index| (index + 1) % self.search_hits.len())
            .unwrap_or_else(|| {
                self.search_hits
                    .iter()
                    .position(|hit| hit.page_index >= self.page_index)
                    .unwrap_or(0)
            });
        self.active_search_hit = Some(next);
        let page = self.search_hits[next].page_index;
        self.go_to_page(page);
        self.status = format!("Search result {} of {}", next + 1, self.search_hits.len());
    }

    pub(in crate::app) fn previous_search_hit(&mut self) {
        if self.search_hits.is_empty() {
            return;
        }
        let previous = self
            .active_search_hit
            .map(|index| index.checked_sub(1).unwrap_or(self.search_hits.len() - 1))
            .unwrap_or_else(|| {
                self.search_hits
                    .iter()
                    .rposition(|hit| hit.page_index <= self.page_index)
                    .unwrap_or(self.search_hits.len() - 1)
            });
        self.active_search_hit = Some(previous);
        let page = self.search_hits[previous].page_index;
        self.go_to_page(page);
        self.status = format!(
            "Search result {} of {}",
            previous + 1,
            self.search_hits.len()
        );
    }
}
