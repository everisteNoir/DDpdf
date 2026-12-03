//! The reader's notes, kept outside the PDF.
//!
//! One file per document in the `notes` directory of the configuration
//! directory, named after a fingerprint of the document's content (its size
//! and its first and last 64 KiB), not its path: moving or renaming the file
//! keeps its notes. Notes are the reader's work: nothing here deletes them, a
//! file that cannot be read is set aside, never overwritten.

use crate::math::formula;
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
/// How much of each end of a document goes into its fingerprint.
const FINGERPRINT_BYTES: u64 = 64 << 10;
/// Larger files are not read (a damaged or foreign file).
const MAX_FILE_BYTES: u64 = 32 << 20;

/// What a note is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::app) enum AnchorKind {
    /// A page, at a point.
    Page,
    /// A rectangle of a page.
    Region,
    /// A rectangle with the text that was in it.
    Text,
    /// A recognised section or statement.
    Structure,
}

impl AnchorKind {
    pub(in crate::app) fn label(self) -> &'static str {
        match self {
            Self::Page => "Page",
            Self::Region => "Region",
            Self::Text => "Text",
            Self::Structure => "Structure",
        }
    }
}

/// Where a note belongs. More than a position: the text it was made on, so
/// a note whose text is no longer there can be told from one that is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(in crate::app) struct Anchor {
    pub kind: AnchorKind,
    pub page: u32,
    /// `[left, top, right, bottom]` as fractions of the page, in the PDF's own
    /// orientation (not the rotated or cropped view).
    pub rect: [f32; 4],
    /// The text the note was made on (Text and Structure anchors).
    pub excerpt: String,
    /// Hash of the excerpt as `formula::fold` reads it.
    pub excerpt_hash: u64,
    /// The recognised object, for a Structure anchor.
    pub structure_id: Option<String>,
    pub structure_label: Option<String>,
}

impl Anchor {
    pub(in crate::app) fn new(kind: AnchorKind, page: u32, rect: [f32; 4], excerpt: &str) -> Self {
        let excerpt: String = excerpt.split_whitespace().collect::<Vec<_>>().join(" ");
        let excerpt: String = excerpt.chars().take(MAX_EXCERPT_CHARS).collect();
        Self {
            kind,
            page,
            rect,
            excerpt_hash: hash_text(&excerpt),
            excerpt,
            structure_id: None,
            structure_label: None,
        }
    }

    /// Whether `found`, the text now inside the anchor's rectangle, still
    /// holds the excerpt. An anchor with no excerpt cannot be checked.
    pub(in crate::app) fn holds(&self, found: &str) -> Option<bool> {
        if self.excerpt.is_empty() {
            return None;
        }
        let wanted = folded(&self.excerpt);
        let found = folded(found);
        Some(found.windows(wanted.len()).any(|window| window == wanted))
    }
}

/// The excerpt kept of a selection.
const MAX_EXCERPT_CHARS: usize = 300;

fn folded(text: &str) -> Vec<char> {
    let chars: Vec<char> = text.chars().collect();
    formula::fold_with_origin(&chars, false).0
}

fn hash_text(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for c in folded(text) {
        for byte in c.to_string().bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(in crate::app) struct Note {
    pub id: u64,
    pub anchor: Anchor,
    pub text: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    /// Seconds since the Unix epoch.
    pub created: u64,
    pub modified: u64,
}

#[derive(Serialize, Deserialize)]
struct StoredNotes {
    version: u32,
    /// For the reader who opens the file: the document's name when saved.
    document: String,
    notes: Vec<Note>,
}

pub(in crate::app) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// A name for a note that is not used by another: the time in microseconds.
pub(in crate::app) fn new_id(taken: impl Fn(u64) -> bool) -> u64 {
    let mut id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |elapsed| elapsed.as_micros() as u64);
    while taken(id) {
        id += 1;
    }
    id
}

/// The content fingerprint of a document: FNV-1a over its size and both ends.
pub(in crate::app) fn fingerprint(document: &Path) -> Option<String> {
    let mut file = std::fs::File::open(document).ok()?;
    let length = file.metadata().ok()?.len();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(&length.to_le_bytes());
    let mut buffer = Vec::new();
    (&mut file)
        .take(FINGERPRINT_BYTES)
        .read_to_end(&mut buffer)
        .ok()?;
    feed(&buffer);
    if length > FINGERPRINT_BYTES {
        buffer.clear();
        file.seek(SeekFrom::Start(
            length
                .saturating_sub(FINGERPRINT_BYTES)
                .max(FINGERPRINT_BYTES),
        ))
        .ok()?;
        file.read_to_end(&mut buffer).ok()?;
        feed(&buffer);
    }
    Some(format!("{hash:016x}"))
}

pub(in crate::app) fn load(fingerprint: &str) -> Vec<Note> {
    directory()
        .map(|directory| load_from(&directory, fingerprint))
        .unwrap_or_default()
}

/// Saves the notes of a document; with no notes left, the file goes.
pub(in crate::app) fn save(fingerprint: &str, document: &Path, notes: &[Note]) {
    if let Some(directory) = directory() {
        // A failed write leaves the last saved file in place.
        let _ = save_to(&directory, fingerprint, document, notes);
    }
}

fn directory() -> Option<PathBuf> {
    crate::settings::config_directory().map(|directory| directory.join("notes"))
}

fn load_from(directory: &Path, fingerprint: &str) -> Vec<Note> {
    let file = directory.join(format!("{fingerprint}.json"));
    let Ok(metadata) = std::fs::metadata(&file) else {
        return Vec::new();
    };
    let stored = (metadata.len() <= MAX_FILE_BYTES)
        .then(|| std::fs::read(&file).ok())
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<StoredNotes>(&bytes).ok());
    match stored {
        Some(stored) => stored.notes,
        None => {
            // Not ours to overwrite: set it aside so the next save keeps it.
            let _ = std::fs::rename(&file, directory.join(format!("{fingerprint}.damaged.json")));
            Vec::new()
        }
    }
}

fn save_to(
    directory: &Path,
    fingerprint: &str,
    document: &Path,
    notes: &[Note],
) -> std::io::Result<()> {
    let file = directory.join(format!("{fingerprint}.json"));
    if notes.is_empty() {
        let _ = std::fs::remove_file(&file);
        return Ok(());
    }
    std::fs::create_dir_all(directory)?;
    let stored = StoredNotes {
        version: VERSION,
        document: document
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        notes: notes.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    // Written beside the target and renamed, so a reader never sees half a file.
    let temporary = directory.join(format!("{fingerprint}.json.tmp"));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("notes-store-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch directory");
        directory
    }

    fn note(id: u64, text: &str) -> Note {
        Note {
            id,
            anchor: Anchor::new(
                AnchorKind::Text,
                3,
                [0.1, 0.2, 0.5, 0.3],
                "Every  group of prime order",
            ),
            text: text.to_owned(),
            tags: vec!["Important".to_owned()],
            pinned: true,
            created: 1,
            modified: 2,
        }
    }

    #[test]
    fn notes_round_trip_and_the_last_one_removes_the_file() {
        let directory = scratch("round-trip");
        let document = directory.join("book.pdf");
        let notes = vec![note(1, "first"), note(2, "second")];
        save_to(&directory, "abc", &document, &notes).expect("saved");
        assert_eq!(load_from(&directory, "abc"), notes);
        assert!(load_from(&directory, "other").is_empty());
        save_to(&directory, "abc", &document, &[]).expect("saved");
        assert!(!directory.join("abc.json").exists());
    }

    #[test]
    fn a_damaged_file_is_set_aside_not_overwritten() {
        let directory = scratch("damaged");
        std::fs::write(directory.join("abc.json"), b"{ not json").expect("file");
        assert!(load_from(&directory, "abc").is_empty());
        assert!(directory.join("abc.damaged.json").exists());
        assert!(!directory.join("abc.json").exists());
    }

    #[test]
    fn the_fingerprint_follows_the_content_not_the_name() {
        let directory = scratch("fingerprint");
        let (one, two) = (directory.join("one.pdf"), directory.join("two.pdf"));
        let mut content = vec![7_u8; 300_000];
        std::fs::write(&one, &content).expect("file");
        std::fs::write(&two, &content).expect("file");
        assert_eq!(fingerprint(&one), fingerprint(&two));
        content[299_999] = 8;
        std::fs::write(&two, &content).expect("file");
        assert_ne!(fingerprint(&one), fingerprint(&two));
        assert!(fingerprint(&directory.join("missing.pdf")).is_none());
    }

    #[test]
    fn an_anchor_holds_its_text_however_it_is_spaced_and_styled() {
        let anchor = Anchor::new(AnchorKind::Text, 0, [0.0; 4], "Every  group of prime order");
        assert_eq!(
            anchor.holds("... every group of prime order is cyclic."),
            Some(true)
        );
        assert_eq!(anchor.holds("Every group of composite order"), Some(false));
        assert_eq!(
            Anchor::new(AnchorKind::Page, 0, [0.0; 4], "").holds("anything"),
            None
        );
        let formula = Anchor::new(AnchorKind::Text, 0, [0.0; 4], "x² + y² = 1");
        assert_eq!(formula.holds("so 𝑥2 + 𝑦2 = 1 holds"), Some(true));
    }

    #[test]
    fn new_ids_skip_the_taken_ones() {
        let first = new_id(|_| false);
        let second = new_id(|id| id == first);
        assert_ne!(first, second);
    }
}
