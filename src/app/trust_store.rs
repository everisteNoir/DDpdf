//! Which documents the reader has chosen to trust, kept outside the PDF.
//!
//! A document is **Untrusted** until the reader says otherwise. Trust is a
//! preference of the reader, not a statement that the file is safe: it only
//! decides whether the few actions that carry a document's own content out of
//! the reader (an external link, saving an attachment) are allowed.
//!
//! One small file per document in the `trust` directory of the configuration
//! directory, named after the document's fingerprint (its size and its first
//! and last 64 KiB, as for notes), so moving or renaming the file keeps its
//! trust. The file also records the size and the modification time the
//! document had when it was trusted: a document that has changed since, even in
//! the middle where the fingerprint does not look, is Untrusted again. A
//! missing, unreadable, damaged or foreign file is Untrusted. Nothing here
//! scans the document or runs in the background; opening a document reads
//! about 128 KiB of it, and a gated action reads one small file.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
/// A trust file is a few hundred bytes; larger is not ours.
const MAX_FILE_BYTES: u64 = 16 << 10;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) enum TrustState {
    /// The default: the document has not been trusted by the reader.
    #[default]
    Untrusted,
    /// The reader chose to trust this document, as it is now.
    Trusted,
}

impl TrustState {
    pub(in crate::app) fn label(self) -> &'static str {
        match self {
            Self::Untrusted => "Untrusted",
            Self::Trusted => "Trusted",
        }
    }
}

/// What tells one document, as it is now, from another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct Identity {
    fingerprint: String,
    length: u64,
    /// Seconds since 1970 (whole seconds: file systems differ below that).
    modified: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stored {
    version: u32,
    /// The file name when it was trusted, for a human reading the file.
    document: String,
    fingerprint: String,
    length: u64,
    modified: u64,
    /// Seconds since 1970.
    trusted_at: u64,
}

/// The identity of the document at `path`, or `None` if it cannot be read.
pub(in crate::app) fn identity(path: &Path) -> Option<Identity> {
    let fingerprint = super::notes_store::fingerprint(path)?;
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(Identity {
        fingerprint,
        length: metadata.len(),
        modified,
    })
}

/// Whether the reader trusts the document with this identity.
pub(in crate::app) fn state(identity: &Identity) -> TrustState {
    directory()
        .map(|directory| state_from(&directory, identity))
        .unwrap_or_default()
}

/// Records that the reader trusts the document. `false` if it could not be saved.
pub(in crate::app) fn trust(identity: &Identity, document: &Path) -> bool {
    directory().is_some_and(|directory| trust_to(&directory, identity, document).is_ok())
}

/// Takes the trust back.
pub(in crate::app) fn revoke(identity: &Identity) {
    if let Some(directory) = directory() {
        revoke_from(&directory, identity);
    }
}

fn directory() -> Option<PathBuf> {
    crate::settings::config_directory().map(|directory| directory.join("trust"))
}

fn file_for(directory: &Path, identity: &Identity) -> PathBuf {
    directory.join(format!("{}.json", identity.fingerprint))
}

/// Pure: what a stored record says about a document as it is now.
fn evaluate(stored: Option<&Stored>, identity: &Identity) -> TrustState {
    match stored {
        Some(stored)
            if stored.version == VERSION
                && stored.fingerprint == identity.fingerprint
                && stored.length == identity.length
                && stored.modified == identity.modified =>
        {
            TrustState::Trusted
        }
        _ => TrustState::Untrusted,
    }
}

fn state_from(directory: &Path, identity: &Identity) -> TrustState {
    let file = file_for(directory, identity);
    let Ok(metadata) = std::fs::metadata(&file) else {
        return TrustState::Untrusted;
    };
    let stored = (metadata.len() <= MAX_FILE_BYTES)
        .then(|| std::fs::read(&file).ok())
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok());
    if stored.is_none() {
        // Not ours to read: set it aside, and the document stays Untrusted.
        let _ = std::fs::rename(
            &file,
            directory.join(format!("{}.damaged.json", identity.fingerprint)),
        );
    }
    evaluate(stored.as_ref(), identity)
}

fn trust_to(directory: &Path, identity: &Identity, document: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let stored = Stored {
        version: VERSION,
        document: document
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        fingerprint: identity.fingerprint.clone(),
        length: identity.length,
        modified: identity.modified,
        trusted_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs()),
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    // Written beside the target and renamed, so a reader never sees half a file.
    let file = file_for(directory, identity);
    let temporary = directory.join(format!("{}.json.tmp", identity.fingerprint));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, file)
}

fn revoke_from(directory: &Path, identity: &Identity) {
    let _ = std::fs::remove_file(file_for(directory, identity));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("trust-store-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch directory");
        directory
    }

    fn document(directory: &Path, name: &str, content: &[u8]) -> PathBuf {
        let path = directory.join(name);
        std::fs::write(&path, content).expect("document");
        path
    }

    #[test]
    fn a_document_nobody_trusted_is_untrusted() {
        let directory = scratch("default");
        let path = document(&directory, "book.pdf", &[1; 1000]);
        let identity = identity(&path).expect("identity");
        assert_eq!(TrustState::default(), TrustState::Untrusted);
        assert_eq!(
            state_from(&directory.join("trust"), &identity),
            TrustState::Untrusted
        );
    }

    #[test]
    fn trust_is_given_kept_and_taken_back() {
        let directory = scratch("round-trip");
        let trust_directory = directory.join("trust");
        let path = document(&directory, "book.pdf", &[1; 1000]);
        let identity = identity(&path).expect("identity");
        trust_to(&trust_directory, &identity, &path).expect("saved");
        // A fresh reading of the directory (a restart) still trusts it.
        assert_eq!(state_from(&trust_directory, &identity), TrustState::Trusted);
        revoke_from(&trust_directory, &identity);
        assert_eq!(
            state_from(&trust_directory, &identity),
            TrustState::Untrusted
        );
    }

    #[test]
    fn a_missing_damaged_or_foreign_file_is_untrusted() {
        let directory = scratch("bad-files");
        let path = document(&directory, "book.pdf", &[1; 1000]);
        let identity = identity(&path).expect("identity");
        let file = file_for(&directory, &identity);

        std::fs::write(&file, b"{ not json").expect("file");
        assert_eq!(state_from(&directory, &identity), TrustState::Untrusted);
        assert!(directory
            .join(format!("{}.damaged.json", identity.fingerprint))
            .exists());

        // Another version of the format, or a record of another document.
        for edit in [
            |stored: &mut Stored| stored.version = VERSION + 1,
            |stored: &mut Stored| stored.fingerprint = "0000000000000000".to_owned(),
        ] {
            trust_to(&directory, &identity, &path).expect("saved");
            let mut stored: Stored =
                serde_json::from_slice(&std::fs::read(&file).expect("read")).expect("parse");
            edit(&mut stored);
            std::fs::write(&file, serde_json::to_vec(&stored).expect("json")).expect("write");
            assert_eq!(state_from(&directory, &identity), TrustState::Untrusted);
        }

        // A file far larger than a record is not read at all.
        std::fs::write(&file, vec![b' '; (MAX_FILE_BYTES + 1) as usize]).expect("file");
        assert_eq!(state_from(&directory, &identity), TrustState::Untrusted);
    }

    #[test]
    fn a_changed_document_does_not_inherit_trust() {
        let directory = scratch("changed");
        let trust_directory = directory.join("trust");
        let mut content = vec![7_u8; 400_000];
        let path = document(&directory, "book.pdf", &content);
        let original = identity(&path).expect("identity");
        trust_to(&trust_directory, &original, &path).expect("saved");

        // Changed at the end: another fingerprint, so another file.
        content[399_999] = 8;
        std::fs::write(&path, &content).expect("write");
        let at_end = identity(&path).expect("identity");
        assert_eq!(state_from(&trust_directory, &at_end), TrustState::Untrusted);

        // Changed in the middle, where the fingerprint does not look: same
        // fingerprint and size, but a later modification time.
        content[399_999] = 7;
        content[200_000] = 9;
        std::fs::write(&path, &content).expect("write");
        let mut in_middle = identity(&path).expect("identity");
        assert_eq!(in_middle.fingerprint, original.fingerprint);
        in_middle.modified = original.modified + 5;
        assert_eq!(
            state_from(&trust_directory, &in_middle),
            TrustState::Untrusted
        );
        // And a different size is never the same document.
        let mut longer = original.clone();
        longer.length += 1;
        assert_eq!(evaluate(None, &longer), TrustState::Untrusted);
    }

    #[test]
    fn a_renamed_or_moved_document_keeps_its_trust() {
        let directory = scratch("moved");
        let trust_directory = directory.join("trust");
        let path = document(&directory, "book.pdf", &[3; 5000]);
        let before = identity(&path).expect("identity");
        trust_to(&trust_directory, &before, &path).expect("saved");
        let moved = directory.join("renamed.pdf");
        std::fs::rename(&path, &moved).expect("rename");
        let after = identity(&moved).expect("identity");
        assert_eq!(state_from(&trust_directory, &after), TrustState::Trusted);
    }

    #[test]
    fn an_unreadable_document_has_no_identity() {
        let directory = scratch("missing");
        assert!(identity(&directory.join("nothing.pdf")).is_none());
    }
}
