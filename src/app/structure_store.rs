//! Remembering the structure found in a document, and the reader's
//! corrections of it, between sessions.
//!
//! Two files per document, in the `math` directory of the configuration
//! directory. The index (what the detector found) is named after the path,
//! size and modification time of the document and the detector's version, so a
//! changed file or a better detector simply finds nothing and the pages are
//! read again. The corrections are named without the detector's version: they
//! are the reader's work and must survive a new detector.

use crate::math::structure::{Kind, MathItem, PageReferences};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Bump when the detector changes what it reports for a page.
pub(super) const DETECTOR_VERSION: u32 = 25;
/// Files of each sort kept; the least recently written go first.
const KEPT_FILES: usize = 200;
/// Larger files are not read (a damaged or foreign file).
const MAX_FILE_BYTES: u64 = 16 << 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum StoredPage {
    Unknown,
    /// The page has no text to read (a scan, a blank or a damaged page).
    Unreadable,
    Items(Vec<MathItem>),
}

#[derive(Serialize, Deserialize)]
struct StoredIndex {
    version: u32,
    pages: Vec<StoredPage>,
    /// What each page refers to, page by page.
    references: Vec<PageReferences>,
}

/// What the reader decided about one item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(in crate::app) struct Correction {
    /// The reader's kind, when the detector was wrong.
    pub kind: Option<Kind>,
    /// Not an item after all.
    pub hidden: bool,
    /// The reader checked it.
    pub confirmed: bool,
}

pub(in crate::app) type Corrections = HashMap<String, Correction>;

/// A link the reader added or removed by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::app) enum ManualLink {
    /// The item `from` mentions the item `to` (ids of items).
    Added { from: String, to: String },
    /// The mention the key names is no link (see `mention_key`).
    Removed { mention: String },
}

#[derive(Serialize, Deserialize, Default)]
struct StoredLinks {
    links: Vec<ManualLink>,
}

#[derive(Serialize, Deserialize, Default)]
struct StoredCorrections {
    items: Corrections,
}

pub(super) type StoredIndexPages = (Vec<StoredPage>, Vec<PageReferences>);

pub(super) fn load_index(document: &Path, page_count: usize) -> Option<StoredIndexPages> {
    load_index_from(&directory()?, document, page_count)
}

pub(super) fn save_index(document: &Path, pages: &[StoredPage], references: &[PageReferences]) {
    if let Some(directory) = directory() {
        // A failed write only means the pages are read again next time.
        let _ = save_index_to(&directory, document, pages, references);
    }
}

pub(super) fn load_corrections(document: &Path) -> Corrections {
    directory()
        .map(|directory| load_corrections_from(&directory, document))
        .unwrap_or_default()
}

pub(super) fn load_links(document: &Path) -> Vec<ManualLink> {
    directory()
        .and_then(|directory| {
            let name = file_name("lnk", document, None)?;
            read_json::<StoredLinks>(&directory.join(name))
        })
        .map(|stored| stored.links)
        .unwrap_or_default()
}

pub(super) fn save_links(document: &Path, links: &[ManualLink]) {
    let Some(directory) = directory() else {
        return;
    };
    let Some(name) = file_name("lnk", document, None) else {
        return;
    };
    // A failed write only means the links are lost with the session.
    let _ = write_json(
        &directory,
        &name,
        &StoredLinks {
            links: links.to_vec(),
        },
    );
}

pub(super) fn save_corrections(document: &Path, corrections: &Corrections) {
    if let Some(directory) = directory() {
        let _ = save_corrections_to(&directory, document, corrections);
    }
}

fn directory() -> Option<PathBuf> {
    crate::settings::config_directory().map(|directory| directory.join("math"))
}

/// A name for the document as it is now, hashed (FNV-1a, so the name does not
/// depend on the Rust version). `version` is mixed in only for the index.
fn file_name(prefix: &str, document: &Path, version: Option<u32>) -> Option<String> {
    let metadata = std::fs::metadata(document).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(document.to_string_lossy().as_bytes());
    feed(&metadata.len().to_le_bytes());
    feed(&modified.as_secs().to_le_bytes());
    feed(&modified.subsec_nanos().to_le_bytes());
    if let Some(version) = version {
        feed(&version.to_le_bytes());
    }
    Some(format!("{prefix}-{hash:016x}.json"))
}

fn read_json<T: for<'de> Deserialize<'de>>(file: &Path) -> Option<T> {
    if std::fs::metadata(file).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Written beside the target and renamed, so a reader never sees half a file.
fn write_json<T: Serialize>(directory: &Path, name: &str, value: &T) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let bytes = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    let temporary = directory.join(format!("{name}.tmp"));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, directory.join(name))?;
    prune(directory, name.split('-').next().unwrap_or_default());
    Ok(())
}

fn load_index_from(
    directory: &Path,
    document: &Path,
    page_count: usize,
) -> Option<StoredIndexPages> {
    let name = file_name("idx", document, Some(DETECTOR_VERSION))?;
    let stored: StoredIndex = read_json(&directory.join(name))?;
    (stored.version == DETECTOR_VERSION
        && stored.pages.len() == page_count
        && stored.references.len() == page_count)
        .then_some((stored.pages, stored.references))
}

fn save_index_to(
    directory: &Path,
    document: &Path,
    pages: &[StoredPage],
    references: &[PageReferences],
) -> std::io::Result<()> {
    let Some(name) = file_name("idx", document, Some(DETECTOR_VERSION)) else {
        return Ok(());
    };
    let index = StoredIndex {
        version: DETECTOR_VERSION,
        pages: pages.to_vec(),
        references: references.to_vec(),
    };
    write_json(directory, &name, &index)
}

fn load_corrections_from(directory: &Path, document: &Path) -> Corrections {
    file_name("fix", document, None)
        .and_then(|name| read_json::<StoredCorrections>(&directory.join(name)))
        .map(|stored| stored.items)
        .unwrap_or_default()
}

fn save_corrections_to(
    directory: &Path,
    document: &Path,
    corrections: &Corrections,
) -> std::io::Result<()> {
    let Some(name) = file_name("fix", document, None) else {
        return Ok(());
    };
    write_json(
        directory,
        &name,
        &StoredCorrections {
            items: corrections.clone(),
        },
    )
}

/// Removes the oldest files of one sort beyond `KEPT_FILES`.
fn prune(directory: &Path, prefix: &str) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(prefix) && name.ends_with(".json")
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    if files.len() <= KEPT_FILES {
        return;
    }
    files.sort();
    for (_, path) in &files[..files.len() - KEPT_FILES] {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::structure::{Confidence, Method};

    fn scratch(name: &str) -> PathBuf {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("structure-store-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch directory");
        directory
    }

    fn item() -> MathItem {
        MathItem {
            kind: Kind::Theorem,
            label: "Theorem 2.1".to_owned(),
            number: Some("2.1".to_owned()),
            title: None,
            page: 3,
            bounds: [0.1, 0.2, 0.9, 0.3],
            confidence: Confidence::High,
            method: Method::ExplicitLabel,
            evidence: "Theorem 2.1. Every".to_owned(),
            depth: 0,
            open_end: false,
        }
    }

    #[test]
    fn an_index_comes_back_for_the_same_file_and_not_for_a_changed_one() {
        let directory = scratch("index");
        let document = directory.join("book.pdf");
        std::fs::write(&document, b"%PDF-1.4 one").expect("document");
        let pages = vec![
            StoredPage::Items(vec![item()]),
            StoredPage::Unreadable,
            StoredPage::Unknown,
        ];
        let references = vec![PageReferences::default(); 3];
        save_index_to(&directory, &document, &pages, &references).expect("saved");
        assert_eq!(
            load_index_from(&directory, &document, 3),
            Some((pages, references))
        );
        assert_eq!(load_index_from(&directory, &document, 4), None);
        std::fs::write(&document, b"%PDF-1.4 changed").expect("document");
        assert_eq!(load_index_from(&directory, &document, 3), None);
    }

    #[test]
    fn corrections_round_trip_and_damaged_files_are_ignored() {
        let directory = scratch("corrections");
        let document = directory.join("book.pdf");
        std::fs::write(&document, b"%PDF-1.4").expect("document");
        assert!(load_corrections_from(&directory, &document).is_empty());
        let mut corrections = Corrections::new();
        corrections.insert(
            item().id(),
            Correction {
                kind: Some(Kind::Lemma),
                hidden: false,
                confirmed: true,
            },
        );
        save_corrections_to(&directory, &document, &corrections).expect("saved");
        assert_eq!(load_corrections_from(&directory, &document), corrections);
        let name = file_name("fix", &document, None).expect("name");
        std::fs::write(directory.join(name), b"{ not json").expect("file");
        assert!(load_corrections_from(&directory, &document).is_empty());
    }

    #[test]
    fn the_oldest_files_are_pruned() {
        let directory = scratch("prune");
        for index in 0..KEPT_FILES + 5 {
            std::fs::write(directory.join(format!("idx-{index:04}.json")), b"{}").expect("file");
        }
        std::fs::write(directory.join("fix-0000.json"), b"{}").expect("file");
        prune(&directory, "idx");
        let left = std::fs::read_dir(&directory).expect("directory").count();
        assert_eq!(left, KEPT_FILES + 1);
    }
}
