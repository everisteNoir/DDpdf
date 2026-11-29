//! Per-window session snapshots and the locks that give each window ownership of one.

use super::*;

/// Internal command-line switch used when DDpdf recreates one of its saved windows.
/// It is deliberately namespaced so ordinary PDF paths are not confused with it.
pub const SESSION_WINDOW_ARGUMENT: &str = "--ddpdf-session-window";

/// One open document inside a saved application window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionTabState {
    pub path: String,
    pub page_index: usize,
    #[serde(default)]
    pub scroll_offset: [f32; 2],
    #[serde(default)]
    pub continuous_row_fraction: Option<f32>,
}

/// A window is persisted independently so several DDpdf processes cannot
/// overwrite one another's open-tab lists when they exit at different times.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionWindowState {
    pub id: String,
    pub tabs: Vec<SessionTabState>,
    #[serde(default)]
    pub active_path: Option<String>,
    #[serde(default)]
    pub updated_at_unix_ms: u64,
}

pub(super) static SESSION_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Generates a file-name-safe ID for a new DDpdf window session.
pub fn new_session_window_id() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let counter = SESSION_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{timestamp:x}-{:x}-{counter:x}", std::process::id())
}

/// Returns saved non-empty window sessions, newest first.
pub fn load_session_windows() -> Vec<SessionWindowState> {
    let Some(directory) = session_directory() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };

    let mut sessions = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let file_stem = path.file_stem()?.to_str()?.to_owned();
            let is_json = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
            if !is_json {
                return None;
            }
            let bytes = fs::read(path).ok()?;
            let session = serde_json::from_slice::<SessionWindowState>(&bytes).ok()?;
            (session.id == file_stem).then_some(session)
        })
        .filter(|session| {
            is_safe_session_id(&session.id)
                && !session.tabs.is_empty()
                && session
                    .tabs
                    .iter()
                    .any(|tab| PathBuf::from(&tab.path).is_file())
        })
        .collect::<Vec<_>>();

    sessions.sort_by(|left, right| {
        right
            .updated_at_unix_ms
            .cmp(&left.updated_at_unix_ms)
            .then_with(|| left.id.cmp(&right.id))
    });
    sessions
}

/// Loads one window by its internal session ID.
pub fn load_session_window(id: &str) -> Option<SessionWindowState> {
    let path = session_file_path(id)?;
    let bytes = fs::read(path).ok()?;
    let session = serde_json::from_slice::<SessionWindowState>(&bytes).ok()?;
    (session.id == id
        && session
            .tabs
            .iter()
            .any(|tab| PathBuf::from(&tab.path).is_file()))
    .then_some(session)
}

/// Saves a window snapshot with a temp-file/rename sequence. Empty windows are
/// removed so deliberately closing every tab does not resurrect old documents.
pub fn save_session_window(session: &mut SessionWindowState) -> Result<(), String> {
    if !is_safe_session_id(&session.id) {
        return Err("Invalid internal session ID".to_owned());
    }
    let path = session_file_path(&session.id)
        .ok_or_else(|| "Could not determine the session directory".to_owned())?;
    let Some(parent) = path.parent() else {
        return Err("Could not determine the session directory".to_owned());
    };
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create session directory: {error}"))?;

    if session.tabs.is_empty() {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Could not remove empty session: {error}")),
        };
    }

    session.updated_at_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64;

    let bytes = serde_json::to_vec_pretty(session)
        .map_err(|error| format!("Could not serialize session: {error}"))?;
    let temporary = parent.join(format!(".{}.{}.tmp", session.id, std::process::id()));
    fs::write(&temporary, bytes)
        .map_err(|error| format!("Could not write session snapshot: {error}"))?;

    // Windows does not replace an existing destination with std::fs::rename.
    // The temporary file is complete before the old snapshot is removed.
    #[cfg(windows)]
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|error| format!("Could not replace previous session snapshot: {error}"))?;
    }
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("Could not finalize session snapshot: {error}"));
    }
    Ok(())
}

/// Exclusive ownership of one saved window session, held for the life of the
/// window. A running DDpdf process keeps its session's lock file open without
/// sharing, so another process cannot adopt (and later overwrite) that session.
/// The operating system releases the lock when the process exits or crashes.
#[derive(Debug)]
pub struct SessionClaim {
    id: String,
    lock_path: PathBuf,
    lock: Option<fs::File>,
}

impl SessionClaim {
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for SessionClaim {
    fn drop(&mut self) {
        // Close the handle first; Windows cannot delete a file that is open.
        drop(self.lock.take());
        let _ = fs::remove_file(&self.lock_path);
    }
}

/// Claims `id` for this process. Returns `None` when another running DDpdf
/// window already owns it, or when the session directory is unavailable.
/// Exclusivity is enforced on Windows, the only platform DDpdf ships for;
/// elsewhere the claim is advisory and always succeeds.
pub fn claim_session_window(id: &str) -> Option<SessionClaim> {
    claim_lock_file(id, session_lock_path(id)?)
}

pub(super) fn claim_lock_file(id: &str, path: PathBuf) -> Option<SessionClaim> {
    fs::create_dir_all(path.parent()?).ok()?;
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // No sharing: a second open fails with a sharing violation.
        options.share_mode(0);
    }
    let lock = options.open(&path).ok()?;
    Some(SessionClaim {
        id: id.to_owned(),
        lock_path: path,
        lock: Some(lock),
    })
}

/// True when any running DDpdf window holds a session claim, including a
/// window with no open tabs (which has a lock file but no snapshot).
pub fn any_session_window_in_use() -> bool {
    let Some(directory) = session_directory() else {
        return false;
    };
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let path = entry.path();
        let is_lock = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lock"));
        is_lock
            && path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|id| is_safe_session_id(id) && claim_session_window(id).is_none())
    })
}

/// Removes one saved window snapshot.
pub fn remove_session_window(id: &str) {
    if let Some(path) = session_file_path(id) {
        let _ = fs::remove_file(path);
    }
}

pub(super) fn is_safe_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

pub(super) fn session_directory() -> Option<PathBuf> {
    ProjectDirs::from("com", "DarkDragon", "DDpdf")
        .map(|directories| directories.config_dir().join("sessions"))
}

pub(super) fn session_file_path(id: &str) -> Option<PathBuf> {
    if !is_safe_session_id(id) {
        return None;
    }
    session_directory().map(|directory| directory.join(format!("{id}.json")))
}

pub(super) fn session_lock_path(id: &str) -> Option<PathBuf> {
    if !is_safe_session_id(id) {
        return None;
    }
    session_directory().map(|directory| directory.join(format!("{id}.lock")))
}

#[cfg(test)]
mod tests {

    #[test]
    fn session_window_snapshot_round_trips_tabs_and_active_document() {
        let snapshot = super::SessionWindowState {
            id: "test-window-01".to_owned(),
            tabs: vec![super::SessionTabState {
                path: "C:/docs/one.pdf".to_owned(),
                page_index: 12,
                scroll_offset: [5.0, 640.0],
                continuous_row_fraction: Some(0.25),
            }],
            active_path: Some("C:/docs/one.pdf".to_owned()),
            updated_at_unix_ms: 1234,
        };
        let encoded = serde_json::to_string(&snapshot).expect("session should serialize");
        let decoded: super::SessionWindowState =
            serde_json::from_str(&encoded).expect("session should deserialize");

        assert_eq!(decoded.id, snapshot.id);
        assert_eq!(decoded.tabs.len(), 1);
        assert_eq!(decoded.tabs[0].page_index, 12);
        assert_eq!(decoded.tabs[0].scroll_offset, [5.0, 640.0]);
        assert_eq!(decoded.active_path, snapshot.active_path);
    }

    #[test]
    #[cfg(windows)]
    fn session_claim_is_exclusive_until_released() {
        let directory = std::env::temp_dir().join(format!(
            "ddpdf-claim-test-{}",
            super::new_session_window_id()
        ));
        let lock_path = directory.join("window-a.lock");

        let first = super::claim_lock_file("window-a", lock_path.clone())
            .expect("first claim should succeed");
        assert_eq!(first.id(), "window-a");
        assert!(
            super::claim_lock_file("window-a", lock_path.clone()).is_none(),
            "a second window must not adopt a session that is in use"
        );

        drop(first);
        assert!(
            !lock_path.exists(),
            "releasing a claim removes its lock file"
        );
        let again = super::claim_lock_file("window-a", lock_path.clone())
            .expect("a released session can be claimed again");
        drop(again);
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn session_ids_are_generated_in_a_path_safe_format() {
        let first = super::new_session_window_id();
        let second = super::new_session_window_id();
        assert_ne!(first, second);
        assert!(super::is_safe_session_id(&first));
        assert!(!super::is_safe_session_id("../settings"));
    }
}
