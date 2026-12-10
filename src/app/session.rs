//! Saving and restoring window sessions between runs.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn restore_window_session(&mut self, snapshot: SessionWindowState) {
        self.restore_window_sessions(vec![snapshot]);
    }

    /// Restores several saved windows as the tabs of this one (a document open in
    /// more than one is a single tab). The first snapshot says which tab is active.
    pub(in crate::app) fn restore_window_sessions(&mut self, snapshots: Vec<SessionWindowState>) {
        let mut active_path = None;
        for (index, snapshot) in snapshots.into_iter().enumerate() {
            if index == 0 {
                active_path = snapshot.active_path.clone().map(|path| {
                    let path = PathBuf::from(path);
                    path.canonicalize().unwrap_or(path)
                });
            }
            self.add_session_tabs(snapshot);
        }
        if self.tabs.is_empty() {
            return;
        }
        let active = active_path
            .and_then(|path| self.tabs.iter().position(|tab| tab.path == path))
            .unwrap_or(0);
        self.activate_tab(active);
    }

    fn add_session_tabs(&mut self, snapshot: SessionWindowState) {
        for saved_tab in snapshot.tabs {
            let path = PathBuf::from(saved_tab.path);
            if !path.is_file() {
                continue;
            }
            let canonical = path.canonicalize().unwrap_or(path);
            if self.tabs.iter().any(|tab| tab.path == canonical) {
                continue;
            }

            let name = canonical
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "PDF document".to_owned());
            let scroll_offset = saved_tab.scroll_offset.map(|value| {
                if value.is_finite() {
                    value.max(0.0)
                } else {
                    0.0
                }
            });
            let continuous_row_fraction = saved_tab
                .continuous_row_fraction
                .filter(|fraction| fraction.is_finite())
                .map(|fraction| fraction.clamp(0.0, 1.0));

            self.tabs.push(OpenTab {
                path: canonical,
                name,
                last_page: saved_tab.page_index,
                page_count: 0,
                scroll_offset,
                continuous_row_fraction,
                page_sizes: Vec::new(),
                page_sizes_known: Vec::new(),
                password: None,
            });
        }
    }

    /// Opens the documents that another launch left for this window, as tabs.
    pub(in crate::app) fn open_requested_documents(&mut self, ctx: &egui::Context) {
        if self.last_inbox_check.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.last_inbox_check = Instant::now();
        let mut opened = 0;
        for path in take_open_requests() {
            if path.is_file() {
                self.open_path(path);
                opened += 1;
            }
        }
        if opened > 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    pub(in crate::app) fn adopt_session_claim(&mut self, claim: SessionClaim) {
        self.session_window_id = claim.id().to_owned();
        self.last_saved_session = None;
        self.session_claim = Some(claim);
    }

    pub(in crate::app) fn persist_session_snapshot(&mut self) {
        if !self.settings.restore_last_session || self.session_claim.is_none() {
            return;
        }
        if self.page_count > 0 {
            self.save_active_page();
        }

        let tabs = self
            .tabs
            .iter()
            .map(|tab| SessionTabState {
                path: tab.path.to_string_lossy().into_owned(),
                page_index: tab.last_page,
                scroll_offset: tab.scroll_offset.map(|value| {
                    if value.is_finite() {
                        value.max(0.0)
                    } else {
                        0.0
                    }
                }),
                continuous_row_fraction: tab
                    .continuous_row_fraction
                    .filter(|fraction| fraction.is_finite())
                    .map(|fraction| fraction.clamp(0.0, 1.0)),
            })
            .collect();
        let active_path = self
            .active_tab
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.path.to_string_lossy().into_owned());
        self.last_session_checkpoint = Instant::now();
        let state = (tabs, active_path);
        if self.last_saved_session.as_ref() == Some(&state) {
            return;
        }
        let mut snapshot = SessionWindowState {
            id: self.session_window_id.clone(),
            tabs: state.0.clone(),
            active_path: state.1.clone(),
            updated_at_unix_ms: 0,
        };
        match save_session_window(&mut snapshot) {
            Ok(()) => self.last_saved_session = Some(state),
            Err(error) => self.last_error = Some(error),
        }
    }

    pub(in crate::app) fn restore_legacy_session(&mut self) {
        let active_path = self.settings.active_session_file.clone();
        for path in self.settings.session_files.clone() {
            let path = PathBuf::from(path);
            if !path.exists() {
                continue;
            }
            let canonical = path.canonicalize().unwrap_or(path);
            if self.tabs.iter().any(|tab| tab.path == canonical) {
                continue;
            }
            let name = canonical
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "PDF document".to_owned());
            let path_string = canonical.to_string_lossy().into_owned();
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
                path: canonical,
                name,
                last_page,
                page_count: 0,
                scroll_offset,
                continuous_row_fraction,
                page_sizes: Vec::new(),
                page_sizes_known: Vec::new(),
                password: None,
            });
        }
        if self.tabs.is_empty() {
            return;
        }
        let active = active_path
            .and_then(|path| {
                self.tabs
                    .iter()
                    .position(|tab| tab.path.to_string_lossy() == path)
            })
            .unwrap_or(0);
        self.activate_tab(active);
    }
}
