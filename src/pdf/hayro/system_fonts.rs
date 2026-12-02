//! Fonts a PDF names but does not embed, supplied from the operating system.
//!
//! Hayro asks the application for such fonts (`InterpreterSettings::font_resolver`).
//! Without an answer it falls back to its built-in Latin fonts, so non-embedded
//! CJK text disappears and families such as Verdana or Calibri are drawn with
//! the wrong shapes and widths. The lookup works like a viewer's font mapper:
//!
//! 1. an exact PostScript or full-name match among the installed fonts;
//! 2. the same family with the requested bold/italic style;
//! 3. for CJK character collections (Japan1, GB1, CNS1, Korea1), the first
//!    installed font from a short list of well-known families;
//! 4. otherwise the built-in substitute, exactly as before.
//!
//! Installed fonts are indexed once per process, lazily, by reading only the
//! `name` table of each font file.

use hayro::hayro_interpret::font::{FallbackFontQuery, FontData, FontQuery};
use hayro::hayro_interpret::hayro_cmap::CidFamily;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Upper bound on font files examined, for machines with huge font folders.
const MAX_FONT_FILES: usize = 6_000;
const MAX_DIRECTORY_DEPTH: usize = 5;

pub(super) type Resolver = Arc<dyn Fn(&FontQuery) -> Option<(FontData, u32)> + Send + Sync>;

pub(super) fn resolver() -> Resolver {
    Arc::new(|query| match query {
        FontQuery::Standard(font) => Some(font.get_font_data()),
        FontQuery::Fallback(fallback) => {
            system_font(fallback).or_else(|| Some(fallback.pick_standard_font().get_font_data()))
        }
    })
}

fn system_font(query: &FallbackFontQuery) -> Option<(FontData, u32)> {
    let index = font_index();
    let face = index.find(query).or_else(|| {
        let collection = query.character_collection.as_ref()?;
        index.find_cjk(&collection.family, query.is_bold)
    })?;
    Some((load(&face.path)?, face.ttc_index))
}

/// Reads a font file once per process; collections can be tens of megabytes.
fn load(path: &Path) -> Option<FontData> {
    static LOADED: OnceLock<Mutex<HashMap<PathBuf, FontData>>> = OnceLock::new();
    let mut loaded = LOADED.get_or_init(Mutex::default).lock().ok()?;
    if let Some(data) = loaded.get(path) {
        return Some(Arc::clone(data));
    }
    let data: FontData = Arc::new(std::fs::read(path).ok()?);
    loaded.insert(path.to_path_buf(), Arc::clone(&data));
    Some(data)
}

#[derive(Debug, Clone)]
pub(super) struct Face {
    pub path: PathBuf,
    pub ttc_index: u32,
    postscript: String,
    full: String,
    family: String,
    bold: bool,
    italic: bool,
    /// The plain "Regular" face of its family rather than Light, Medium, ...
    regular: bool,
}

#[derive(Default)]
pub(super) struct FontIndex {
    faces: Vec<Face>,
    by_postscript: HashMap<String, usize>,
    by_full_name: HashMap<String, usize>,
    by_family: HashMap<String, Vec<usize>>,
}

fn font_index() -> &'static FontIndex {
    static INDEX: OnceLock<FontIndex> = OnceLock::new();
    INDEX.get_or_init(|| FontIndex::from_faces(scan_system_fonts()))
}

/// Lower-case alphanumerics only, so "Times New Roman", "TimesNewRoman" and
/// "times-new-roman" compare equal.
fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Splits a PDF font name such as `Arial-BoldMT`, `Arial,Bold` or
/// `TimesNewRomanPS-ItalicMT` into a normalized family and style flags.
fn split_style(name: &str) -> (String, bool, bool) {
    let lower = name.to_lowercase();
    let (family, style) = match lower.find(['-', ',']) {
        Some(at) => (&lower[..at], &lower[at + 1..]),
        None => (lower.as_str(), ""),
    };
    let mut family = normalize(family);
    let mut bold = style.contains("bold") || style.contains("black") || style.contains("heavy");
    let mut italic = style.contains("italic") || style.contains("oblique");
    // Styles glued to the family ("ArialBold", "VerdanaItalic") and the
    // PostScript decorations "PS" / "MT" / "PSMT".
    loop {
        let before = family.len();
        for suffix in ["bolditalic", "boldoblique"] {
            if let Some(stripped) = family.strip_suffix(suffix) {
                (bold, italic) = (true, true);
                family = stripped.to_owned();
            }
        }
        for (suffix, is_bold, is_italic) in [
            ("bold", true, false),
            ("italic", false, true),
            ("oblique", false, true),
            ("regular", false, false),
            ("psmt", false, false),
            ("mt", false, false),
            ("ps", false, false),
        ] {
            if let Some(stripped) = family.strip_suffix(suffix) {
                if !stripped.is_empty() {
                    bold |= is_bold;
                    italic |= is_italic;
                    family = stripped.to_owned();
                }
            }
        }
        if family.len() == before {
            break;
        }
    }
    (family, bold, italic)
}

impl FontIndex {
    pub(super) fn from_faces(faces: Vec<Face>) -> Self {
        let mut index = Self::default();
        for (position, face) in faces.iter().enumerate() {
            if !face.postscript.is_empty() {
                index
                    .by_postscript
                    .entry(face.postscript.clone())
                    .or_insert(position);
            }
            if !face.full.is_empty() {
                index
                    .by_full_name
                    .entry(face.full.clone())
                    .or_insert(position);
            }
            if !face.family.is_empty() {
                index
                    .by_family
                    .entry(face.family.clone())
                    .or_default()
                    .push(position);
            }
        }
        index.faces = faces;
        index
    }

    /// The installed face of `family` closest to the requested style.
    fn in_family(&self, family: &str, bold: bool, italic: bool) -> Option<&Face> {
        let candidates = self.by_family.get(family)?;
        candidates
            .iter()
            .map(|index| &self.faces[*index])
            .min_by_key(|face| {
                (
                    usize::from(face.bold != bold) * 2 + usize::from(face.italic != italic),
                    !face.regular,
                )
            })
    }

    pub(super) fn find(&self, query: &FallbackFontQuery) -> Option<&Face> {
        let names = [
            &query.post_script_name,
            &query.font_name,
            &query.font_family,
        ];
        for name in names.into_iter().flatten() {
            let key = normalize(name);
            if let Some(index) = self
                .by_postscript
                .get(&key)
                .or_else(|| self.by_full_name.get(&key))
            {
                return Some(&self.faces[*index]);
            }
        }
        for name in names.into_iter().flatten() {
            let (family, bold, italic) = split_style(name);
            // The family as written first ("Gill Sans MT"), then without
            // PostScript decorations ("TimesNewRomanPS" -> "TimesNewRoman").
            let written = normalize(name.split(['-', ',']).next().unwrap_or(name));
            for family in [written, family] {
                if let Some(face) =
                    self.in_family(&family, bold || query.is_bold, italic || query.is_italic)
                {
                    return Some(face);
                }
            }
        }
        None
    }

    /// A well-known CJK family installed on this system, for non-embedded
    /// fonts of an Adobe character collection.
    pub(super) fn find_cjk(&self, family: &CidFamily, bold: bool) -> Option<&Face> {
        let families: &[&str] = match family {
            CidFamily::AdobeJapan1 => &[
                "yugothic",
                "meiryo",
                "msgothic",
                "mspgothic",
                "hiraginosans",
                "hiraginokakugothicpron",
                "notosanscjkjp",
                "notosansjp",
                "sourcehansansjp",
                "ipagothic",
                "takaogothic",
            ],
            CidFamily::AdobeGB1 => &[
                "microsoftyahei",
                "simsun",
                "simhei",
                "pingfangsc",
                "notosanscjksc",
                "notosanssc",
                "sourcehansanssc",
                "wenquanyimicrohei",
                "wenquanyizenhei",
            ],
            CidFamily::AdobeCNS1 => &[
                "microsoftjhenghei",
                "mingliu",
                "pmingliu",
                "pingfangtc",
                "notosanscjktc",
                "notosanstc",
                "sourcehansanstc",
                "wenquanyimicrohei",
            ],
            CidFamily::AdobeKorea1 => &[
                "malgungothic",
                "gulim",
                "batang",
                "applesdgothicneo",
                "notosanscjkkr",
                "notosanskr",
                "sourcehansanskr",
                "nanumgothic",
            ],
            CidFamily::AdobeIdentity | CidFamily::Custom { .. } => return None,
        };
        families
            .iter()
            .find_map(|family| self.in_family(family, bold, false))
    }
}

// ---------------------------------------------------------------------------
// Scanning the system's font folders
// ---------------------------------------------------------------------------

fn font_directories() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    if cfg!(target_os = "windows") {
        if let Some(windir) = std::env::var_os("WINDIR") {
            directories.push(PathBuf::from(windir).join("Fonts"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            directories.push(PathBuf::from(local).join("Microsoft/Windows/Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        directories.extend(
            [
                "/System/Library/Fonts",
                "/Library/Fonts",
                "/System/Library/AssetsV2",
            ]
            .map(PathBuf::from),
        );
        if let Some(home) = std::env::var_os("HOME") {
            directories.push(PathBuf::from(home).join("Library/Fonts"));
        }
    } else {
        directories.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
        if let Some(home) = std::env::var_os("HOME") {
            directories.push(PathBuf::from(&home).join(".fonts"));
            directories.push(PathBuf::from(home).join(".local/share/fonts"));
        }
    }
    directories
}

fn scan_system_fonts() -> Vec<Face> {
    let mut faces = Vec::new();
    let mut files = 0_usize;
    let mut pending: Vec<(PathBuf, usize)> = font_directories()
        .into_iter()
        .map(|path| (path, 0))
        .collect();
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if depth < MAX_DIRECTORY_DEPTH {
                    pending.push((path, depth + 1));
                }
                continue;
            }
            let is_font = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    ["ttf", "otf", "ttc", "otc"]
                        .iter()
                        .any(|known| extension.eq_ignore_ascii_case(known))
                });
            if !is_font {
                continue;
            }
            files += 1;
            if files > MAX_FONT_FILES {
                return faces;
            }
            faces.extend(read_faces(&path));
        }
    }
    // Deterministic order, so the same fonts win on every run.
    faces.sort_by(|a, b| (&a.path, a.ttc_index).cmp(&(&b.path, b.ttc_index)));
    faces
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(
        data.get(at..at + 2)?.try_into().ok()?,
    )))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Reads the faces of one font file (several for a collection) without loading it all.
fn read_faces(path: &Path) -> Vec<Face> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut header = [0_u8; 12];
    if file.read_exact(&mut header).is_err() {
        return Vec::new();
    }
    let offsets: Vec<usize> = if &header[..4] == b"ttcf" {
        let count = u32_at(&header, 8).unwrap_or(0).min(64);
        let mut table = vec![0_u8; count * 4];
        if file.seek(SeekFrom::Start(12)).is_err() || file.read_exact(&mut table).is_err() {
            return Vec::new();
        }
        (0..count).filter_map(|i| u32_at(&table, i * 4)).collect()
    } else {
        vec![0]
    };
    offsets
        .into_iter()
        .enumerate()
        .filter_map(|(index, offset)| {
            let names = read_name_table(&mut file, offset)?;
            Some(face_from_names(path, index as u32, &names))
        })
        .collect()
}

/// The `name` table of the font whose sfnt header is at `offset`.
fn read_name_table(file: &mut std::fs::File, offset: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset as u64)).ok()?;
    let mut header = [0_u8; 12];
    file.read_exact(&mut header).ok()?;
    let tables = u16_at(&header, 4)?;
    if tables == 0 || tables > 512 {
        return None;
    }
    let mut directory = vec![0_u8; tables * 16];
    file.read_exact(&mut directory).ok()?;
    let record = directory
        .as_chunks::<16>()
        .0
        .iter()
        .find(|record| &record[..4] == b"name")?;
    let (table_offset, length) = (u32_at(record, 8)?, u32_at(record, 12)?);
    if length == 0 || length > 1 << 20 {
        return None;
    }
    file.seek(SeekFrom::Start(table_offset as u64)).ok()?;
    let mut table = vec![0_u8; length];
    file.read_exact(&mut table).ok()?;
    Some(table)
}

/// Looks up one name id in a `name` table, preferring Windows/Unicode strings.
fn name_string(table: &[u8], wanted: usize) -> Option<String> {
    let count = u16_at(table, 2)?;
    let strings = u16_at(table, 4)?;
    let mut best: Option<(u8, String)> = None;
    for record in 0..count {
        let at = 6 + record * 12;
        let (platform, encoding, language, id, length, offset) = (
            u16_at(table, at)?,
            u16_at(table, at + 2)?,
            u16_at(table, at + 4)?,
            u16_at(table, at + 6)?,
            u16_at(table, at + 8)?,
            u16_at(table, at + 10)?,
        );
        if id != wanted {
            continue;
        }
        let raw = table.get(strings + offset..strings + offset + length)?;
        let (rank, text) = match (platform, encoding) {
            (3, 1 | 10) | (0, _) => {
                let units = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_be_bytes(*pair));
                let text: String = char::decode_utf16(units)
                    .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                // English (0x409) first.
                (if language == 0x409 { 0 } else { 1 }, text)
            }
            (1, 0) => (2, raw.iter().map(|byte| char::from(*byte)).collect()),
            _ => continue,
        };
        if best.as_ref().is_none_or(|(current, _)| rank < *current) {
            best = Some((rank, text));
        }
    }
    best.map(|(_, text)| text)
}

fn face_from_names(path: &Path, ttc_index: u32, table: &[u8]) -> Face {
    // Name ids: 1 family, 2 subfamily, 4 full name, 6 PostScript name,
    // 16/17 typographic family and subfamily.
    let family = name_string(table, 16)
        .or_else(|| name_string(table, 1))
        .unwrap_or_default();
    let style = name_string(table, 17)
        .or_else(|| name_string(table, 2))
        .unwrap_or_default()
        .to_lowercase();
    Face {
        path: path.to_path_buf(),
        ttc_index,
        postscript: normalize(&name_string(table, 6).unwrap_or_default()),
        full: normalize(&name_string(table, 4).unwrap_or_default()),
        family: normalize(&family),
        bold: style.contains("bold") || style.contains("black") || style.contains("heavy"),
        italic: style.contains("italic") || style.contains("oblique"),
        regular: matches!(style.trim(), "" | "regular" | "normal" | "roman" | "book"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(postscript: &str, full: &str, family: &str, bold: bool, italic: bool) -> Face {
        Face {
            path: PathBuf::from(format!("/fonts/{postscript}.ttf")),
            ttc_index: 0,
            postscript: normalize(postscript),
            full: normalize(full),
            family: normalize(family),
            bold,
            italic,
            regular: !bold && !italic,
        }
    }

    fn query(name: &str) -> FallbackFontQuery {
        FallbackFontQuery {
            post_script_name: Some(name.to_owned()),
            ..Default::default()
        }
    }

    fn sample_index() -> FontIndex {
        FontIndex::from_faces(vec![
            face("ArialMT", "Arial", "Arial", false, false),
            face("Arial-BoldMT", "Arial Bold", "Arial", true, false),
            face("Arial-ItalicMT", "Arial Italic", "Arial", false, true),
            face(
                "TimesNewRomanPSMT",
                "Times New Roman",
                "Times New Roman",
                false,
                false,
            ),
            face(
                "TimesNewRomanPS-BoldMT",
                "Times New Roman Bold",
                "Times New Roman",
                true,
                false,
            ),
            face("Verdana", "Verdana", "Verdana", false, false),
            face(
                "MicrosoftYaHei",
                "Microsoft YaHei",
                "Microsoft YaHei",
                false,
                false,
            ),
        ])
    }

    #[test]
    fn style_suffixes_and_postscript_decorations_are_split_off() {
        assert_eq!(
            split_style("Arial-BoldMT"),
            ("arial".to_owned(), true, false)
        );
        assert_eq!(split_style("Arial,Bold"), ("arial".to_owned(), true, false));
        assert_eq!(
            split_style("TimesNewRomanPS-BoldItalicMT"),
            ("timesnewroman".to_owned(), true, true)
        );
        assert_eq!(
            split_style("VerdanaBold"),
            ("verdana".to_owned(), true, false)
        );
        assert_eq!(split_style("Calibri"), ("calibri".to_owned(), false, false));
        // A family whose whole name is a suffix is kept intact.
        assert_eq!(split_style("Bold").0, "bold");
    }

    #[test]
    fn exact_postscript_and_full_names_win() {
        let index = sample_index();
        assert_eq!(
            index.find(&query("Arial-BoldMT")).unwrap().postscript,
            "arialboldmt"
        );
        assert_eq!(
            index.find(&query("Times New Roman")).unwrap().postscript,
            "timesnewromanpsmt"
        );
        assert_eq!(index.find(&query("Verdana")).unwrap().postscript, "verdana");
    }

    #[test]
    fn family_matching_honours_the_requested_style() {
        let index = sample_index();
        // No exact PostScript name, so the family is matched.
        assert_eq!(
            index.find(&query("Arial,Bold")).unwrap().postscript,
            "arialboldmt"
        );
        assert!(index.find(&query("Arial-BoldItalicMT")).unwrap().bold);
        let mut italic = query("Arial");
        italic.is_italic = true;
        italic.post_script_name = Some("Arial".to_owned());
        italic.font_family = Some("Arial".to_owned());
        // "Arial" exactly matches the regular face first, as a viewer would.
        assert_eq!(index.find(&italic).unwrap().postscript, "arialmt");
        assert!(index.find(&query("NoSuchFontAnywhere")).is_none());
    }

    #[test]
    fn cjk_collections_pick_an_installed_well_known_family() {
        let index = sample_index();
        assert_eq!(
            index
                .find_cjk(&CidFamily::AdobeGB1, false)
                .unwrap()
                .postscript,
            "microsoftyahei"
        );
        assert!(index.find_cjk(&CidFamily::AdobeJapan1, false).is_none());
        assert!(index.find_cjk(&CidFamily::AdobeIdentity, false).is_none());
    }

    /// A minimal TrueType file: header, one `name` table with Windows strings.
    fn tiny_font(family: &str, subfamily: &str, full: &str, postscript: &str) -> Vec<u8> {
        let utf16 =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_be_bytes).collect() };
        let strings = [(1_u16, family), (2, subfamily), (4, full), (6, postscript)];
        let mut storage = Vec::new();
        let mut records = Vec::new();
        for (id, text) in strings {
            let bytes = utf16(text);
            for value in [
                3_u16,
                1,
                0x409,
                id,
                bytes.len() as u16,
                storage.len() as u16,
            ] {
                records.extend(value.to_be_bytes());
            }
            storage.extend(bytes);
        }
        let mut table = Vec::new();
        for value in [0_u16, strings.len() as u16, (6 + records.len()) as u16] {
            table.extend(value.to_be_bytes());
        }
        table.extend(&records);
        table.extend(&storage);
        let mut font = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        font.extend(b"name");
        font.extend(0_u32.to_be_bytes());
        font.extend(28_u32.to_be_bytes());
        font.extend((table.len() as u32).to_be_bytes());
        font.extend(table);
        font
    }

    #[test]
    fn name_tables_are_read_from_font_files() {
        let path = std::env::temp_dir().join(format!("ddpdf-name-{}.ttf", std::process::id()));
        std::fs::write(
            &path,
            tiny_font(
                "Demo Sans",
                "Bold Italic",
                "Demo Sans Bold Italic",
                "DemoSans-BoldItalic",
            ),
        )
        .unwrap();
        let faces = read_faces(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(faces.len(), 1);
        let face = &faces[0];
        assert_eq!(face.family, "demosans");
        assert_eq!(face.postscript, "demosansbolditalic");
        assert!(face.bold && face.italic);
    }

    #[test]
    fn files_that_are_not_fonts_yield_no_faces() {
        let path = std::env::temp_dir().join(format!("ddpdf-notfont-{}.ttf", std::process::id()));
        std::fs::write(&path, b"definitely not a font file").unwrap();
        assert!(read_faces(&path).is_empty());
        let _ = std::fs::remove_file(&path);
        assert!(read_faces(Path::new("/no/such/font.ttf")).is_empty());
    }
}
