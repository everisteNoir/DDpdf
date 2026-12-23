//! Opening, switching, closing and reloading document tabs.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn open_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .pick_files()
        {
            for path in paths {
                self.open_path(path);
            }
        }
    }

    pub(in crate::app) fn open_path(&mut self, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        let existing = self.tabs.iter().position(|tab| tab.path == path);
        let index = if let Some(index) = existing {
            index
        } else {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "PDF document".to_owned());
            let path_string = path.to_string_lossy().into_owned();
            let saved_state = self
                .settings
                .page_states
                .iter()
                .find(|state| state.path == path_string);
            let last_page = saved_state.map(|state| state.page_index).unwrap_or(0);
            let scroll_offset = saved_state
                .map(|state| state.scroll_offset)
                .unwrap_or([0.0, 0.0]);
            let continuous_row_fraction = saved_state.and_then(|state| {
                state
                    .continuous_row_fraction
                    .map(|fraction| fraction.clamp(0.0, 1.0))
            });
            self.tabs.push(OpenTab {
                path: path.clone(),
                name,
                last_page,
                page_count: 0,
                scroll_offset,
                continuous_row_fraction,
                page_sizes: Vec::new(),
                page_sizes_known: Vec::new(),
                password: None,
            });
            self.tabs.len() - 1
        };

        self.settings.recent_files.retain(|item| *item != path);
        self.settings
            .recent_files
            .insert(0, path.to_string_lossy().into_owned());
        self.settings.recent_files.truncate(12);
        self.activate_tab(index);
    }

    /// The key a file's password is remembered under for this run: the file
    /// changing (size or modified time) forgets it.
    fn password_key(path: &std::path::Path) -> Option<(PathBuf, u64, std::time::SystemTime)> {
        let meta = std::fs::metadata(path).ok()?;
        Some((path.to_path_buf(), meta.len(), meta.modified().ok()?))
    }

    pub(in crate::app) fn session_password(&self, path: &std::path::Path) -> Option<Secret> {
        self.session_passwords
            .get(&Self::password_key(path)?)
            .cloned()
    }

    pub(in crate::app) fn remember_password(&mut self, path: &std::path::Path, password: Secret) {
        if let Some(key) = Self::password_key(path) {
            self.session_passwords.insert(key, password);
        }
    }

    pub(in crate::app) fn forget_password(&mut self, path: &std::path::Path) {
        self.session_passwords
            .retain(|(known, _, _), _| known != path);
    }

    pub(in crate::app) fn activate_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.active_tab == Some(index) && self.page_count > 0 {
            return;
        }
        // Persist the outgoing tab before changing active_tab; otherwise the old
        // page index and continuous scroll position are lost during a switch.
        if self.active_tab.is_some() && self.active_tab != Some(index) && self.page_count > 0 {
            self.save_active_page();
            let _ = self.settings.save();
        }
        let (
            tab_path,
            tab_name,
            tab_last_page,
            tab_page_count,
            tab_scroll_offset,
            tab_row_fraction,
            tab_password,
        ) = {
            let tab = &self.tabs[index];
            (
                tab.path.clone(),
                tab.name.clone(),
                tab.last_page,
                tab.page_count,
                tab.scroll_offset,
                tab.continuous_row_fraction,
                tab.password
                    .clone()
                    .or_else(|| self.session_password(&tab.path))
                    .map(|secret| secret.0),
            )
        };
        self.active_tab = Some(index);
        self.apply_document_profile(&tab_path);
        self.document_path = Some(tab_path.clone());
        self.document_name = tab_name;
        self.page_index = tab_last_page;
        self.page_pan_offset = Vec2::ZERO;
        self.page_count = tab_page_count;
        self.thumbnail_followed = None;
        self.document_ready = false;
        self.page_sizes = self.tabs[index].page_sizes.clone();
        self.page_sizes_known = self.tabs[index].page_sizes_known.clone();
        let restored_offset =
            Vec2::new(tab_scroll_offset[0].max(0.0), tab_scroll_offset[1].max(0.0));
        let row_fraction = tab_row_fraction.map(|fraction| fraction.clamp(0.0, 1.0));
        let needs_page_based_restore = self.settings.continuous
            && restored_offset == Vec2::ZERO
            && row_fraction.is_none()
            && tab_last_page > 0;
        self.pending_tab_scroll_offset = if needs_page_based_restore {
            None
        } else {
            Some(restored_offset)
        };
        self.pending_scroll_to_slot = needs_page_based_restore.then_some(tab_last_page);
        self.pending_tab_scroll_fraction = if self.settings.continuous && !needs_page_based_restore
        {
            row_fraction
        } else {
            None
        };
        self.generation = self.generation.wrapping_add(1);
        self.outline.clear();
        self.metadata.clear();
        self.attachments.clear();
        self.signatures.clear();
        self.details_requested_mask = 0;
        self.details_loaded_mask = 0;
        self.search_hits.clear();
        self.active_search_hit = None;
        self.search_pending = false;
        self.text_selection = None;
        self.text_selection_dragging = false;
        self.pan_dragging = false;
        self.pan_last_pointer = None;
        self.space_pan_used = false;
        self.last_continuous_scroll_offset = restored_offset;
        self.last_continuous_rows = RowMetrics::default();
        self.last_continuous_slot_width = 0.0;
        self.last_continuous_content_width = 0.0;
        self.last_spread_scroll_offset = restored_offset;
        self.last_spread_row_stride = 0.0;
        self.last_spread_slot_width = 0.0;
        self.last_spread_content_width = 0.0;
        self.zoom_anchor_pending = false;
        self.zoom_anchor_pointer = None;
        self.scroll_area_epoch = self.scroll_area_epoch.wrapping_add(1);
        self.zoom_scroll_lock_active = false;
        self.zoom_scroll_quiet_frames = 0;
        self.pending_hand_pan_delta = Vec2::ZERO;
        self.pending_attachment_saves = 0;
        self.pending_text_export = false;
        // Keep the bounded texture cache across tabs. Texture keys include the
        // document path, so returning to a PDF can display already-rendered pages.
        self.pending.clear();
        self.background_pending.clear();
        self.tile_pending.clear();
        self.last_error = None;
        self.password_prompt = None;
        self.back_history.clear();
        self.forward_history.clear();
        // The new document is Untrusted until its trust has been read.
        self.document_identity = None;
        self.document_trust = trust_store::TrustState::Untrusted;
        self.trust_prompt = None;
        self.status = format!("Opening {}…", self.document_name);

        if self.worker.is_none() {
            let ctx = self.egui_ctx.clone();
            self.worker = Some(PdfWorker::spawn(move || ctx.request_repaint()));
        }
        if let Some(worker) = self.worker.as_ref() {
            if let Err(error) = worker.open(self.generation, tab_path, tab_password) {
                self.last_error = Some(error);
            }
        }
        self.persist_session_snapshot();
    }

    pub(in crate::app) fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.page_count > 0 {
            self.save_active_page();
            let _ = self.settings.save();
        }
        let closed_path = self.tabs[index].path.clone();
        self.tabs.remove(index);
        self.texture_cache
            .retain(|key, _| key.document_path != closed_path);
        self.texture_order
            .retain(|key| key.document_path != closed_path);
        self.tile_texture_cache
            .retain(|key, _| key.document_path != closed_path);
        self.tile_texture_order
            .retain(|key| key.document_path != closed_path);
        self.thumbnail_cache
            .retain(|key, _| key.document_path != closed_path);
        self.thumbnail_order
            .retain(|key| key.document_path != closed_path);
        self.tile_pending
            .retain(|key| key.document_path != closed_path);
        self.background_pending
            .retain(|key| key.document_path != closed_path);
        self.pending.retain(|key| key.document_path != closed_path);
        self.page_links.remove(&closed_path);
        self.margins.forget_document(&closed_path);
        self.structure.forget_document(&closed_path);
        self.notes.forget_document(&closed_path);
        if self.tabs.is_empty() {
            self.active_tab = None;
            self.document_path = None;
            self.document_name = "No document open".to_owned();
            self.page_count = 0;
            self.document_ready = false;
            self.page_sizes.clear();
            self.page_sizes_known.clear();
            self.page_index = 0;
            self.page_pan_offset = Vec2::ZERO;
            self.pending_attachment_saves = 0;
            self.pending_text_export = false;
            self.outline.clear();
            self.metadata.clear();
            self.attachments.clear();
            self.signatures.clear();
            self.page_links.clear();
            self.pending_scroll_to_slot = None;
            self.generation = self.generation.wrapping_add(1);
            if let Some(worker) = self.worker.as_ref() {
                let _ = worker.close(self.generation);
            }
            self.texture_cache.clear();
            self.texture_order.clear();
            self.tile_texture_cache.clear();
            self.tile_texture_order.clear();
            self.thumbnail_cache.clear();
            self.thumbnail_order.clear();
            self.tile_pending.clear();
            self.pending.clear();
            self.background_pending.clear();
            self.page_links.clear();
            self.status = "Ready".to_owned();
            self.persist_session_snapshot();
        } else {
            let next = match self.active_tab {
                Some(active) if active > index => active - 1,
                Some(active) if active == index => index.min(self.tabs.len() - 1),
                Some(active) => active,
                None => 0,
            };
            self.active_tab = None;
            self.activate_tab(next);
        }
    }

    pub(in crate::app) fn switch_tab(&mut self, direction: isize) {
        if self.tabs.len() < 2 {
            return;
        }
        let current = self.active_tab.unwrap_or(0) as isize;
        let count = self.tabs.len() as isize;
        let next = (current + direction).rem_euclid(count) as usize;
        self.activate_tab(next);
    }

    pub(in crate::app) fn reload_active(&mut self) {
        let Some(index) = self.active_tab else {
            return;
        };
        self.save_active_page();
        let path = self.tabs[index].path.clone();
        self.texture_cache
            .retain(|key, _| key.document_path != path);
        self.texture_order.retain(|key| key.document_path != path);
        self.tile_texture_cache
            .retain(|key, _| key.document_path != path);
        self.tile_texture_order
            .retain(|key| key.document_path != path);
        self.thumbnail_cache
            .retain(|key, _| key.document_path != path);
        self.thumbnail_order.retain(|key| key.document_path != path);
        self.tile_pending.retain(|key| key.document_path != path);
        self.pending.retain(|key| key.document_path != path);
        self.background_pending
            .retain(|key| key.document_path != path);
        self.page_links.remove(&path);
        self.tabs[index].page_sizes.clear();
        self.tabs[index].page_sizes_known.clear();
        self.active_tab = None;
        self.activate_tab(index);
    }

    pub(in crate::app) fn sync_active_tab_page_geometry(&mut self, page_index: usize) {
        let Some(size) = self.page_sizes.get(page_index).copied() else {
            return;
        };
        let known = self
            .page_sizes_known
            .get(page_index)
            .copied()
            .unwrap_or(false);
        let page_count = self.page_sizes.len();
        let fallback = self.page_sizes.first().copied().unwrap_or([612.0, 792.0]);
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        if tab.page_sizes.len() != page_count {
            tab.page_sizes.resize(page_count, fallback);
        }
        if tab.page_sizes_known.len() != page_count {
            tab.page_sizes_known.resize(page_count, false);
        }
        tab.page_sizes[page_index] = size;
        tab.page_sizes_known[page_index] = known;
    }

    pub(in crate::app) fn record_active_position(&mut self) {
        let scroll = if self.settings.continuous {
            self.last_continuous_scroll_offset
        } else {
            self.last_spread_scroll_offset
        };
        if let Some(index) = self.active_tab {
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.last_page = self.page_index;
                tab.page_count = self.page_count;
                tab.scroll_offset = [scroll.x.max(0.0), scroll.y.max(0.0)];
                if self.settings.continuous && self.last_continuous_rows.is_valid() {
                    let (row, within) = self.last_continuous_rows.row_at(scroll.y);
                    let row_fraction =
                        (within / self.last_continuous_rows.height(row)).clamp(0.0, 1.0);
                    tab.continuous_row_fraction = Some(row_fraction);
                }
            }
        }
    }

    /// The newly shown document brings its own appearance choices, if it has any.
    fn apply_document_profile(&mut self, path: &std::path::Path) {
        if let Some(previous) = self.document_path.clone() {
            self.settings
                .sync_document_profile(&previous.to_string_lossy());
        }
        self.settings
            .switch_document_profile(&path.to_string_lossy());
    }

    pub(in crate::app) fn save_active_page(&mut self) {
        if let Some(path) = self.document_path.clone() {
            self.settings.sync_document_profile(&path.to_string_lossy());
        }
        self.record_active_position();
        let Some((path, page_index, scroll_offset, row_fraction)) = self
            .active_tab
            .and_then(|index| self.tabs.get(index))
            .map(|tab| {
                (
                    tab.path.to_string_lossy().into_owned(),
                    tab.last_page,
                    tab.scroll_offset,
                    tab.continuous_row_fraction,
                )
            })
        else {
            return;
        };

        if let Some(state) = self
            .settings
            .page_states
            .iter_mut()
            .find(|state| state.path == path)
        {
            state.page_index = page_index;
            state.scroll_offset = scroll_offset;
            state.continuous_row_fraction = row_fraction;
        } else {
            self.settings.page_states.push(DocumentPageState {
                path,
                page_index,
                scroll_offset,
                continuous_row_fraction: row_fraction,
            });
        }
    }
}
