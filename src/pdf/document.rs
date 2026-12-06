//! Engine-independent helpers for saving embedded attachments.

use std::path::PathBuf;

/// The longest external address that is kept; real links are far shorter.
const MAX_URI_LEN: usize = 2048;

/// An address from a PDF that may be handed to the system, or `None`.
///
/// Only `http`, `https` and `mailto` are accepted, in any letter case. An
/// address with a control, white-space or direction-changing character, longer
/// than 2048 bytes, or with a user name before the host
/// ("https://trusted.example@other.example", which goes to the host after the
/// `@`) is refused. The web reader has the same rules in `links.rs`.
pub fn safe_external_uri(raw: &str) -> Option<String> {
    let uri = raw.trim();
    if uri.len() > MAX_URI_LEN
        || uri.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || matches!(character, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    let (scheme, rest) = uri.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => {
            let authority = rest.strip_prefix("//")?;
            let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();
            (!authority.is_empty() && !authority.contains('@')).then(|| uri.to_owned())
        }
        "mailto" => (!rest.is_empty()).then(|| uri.to_owned()),
        _ => None,
    }
}

/// The most characters kept of an attachment name.
const MAX_NAME_CHARS: usize = 120;

/// Turns an attachment name from a PDF into a file name that is safe to save.
pub fn safe_attachment_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect();
    let sanitized: String = sanitized.chars().take(MAX_NAME_CHARS).collect();
    let sanitized = sanitized.trim().trim_matches('.').trim().to_owned();
    if sanitized.is_empty() {
        return "attachment.bin".to_owned();
    }
    let stem = sanitized
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if reserved {
        format!("_{sanitized}")
    } else {
        sanitized
    }
}

pub(super) fn unique_attachment_path(directory: &std::path::Path, name: &str) -> PathBuf {
    let original = directory.join(name);
    if !original.exists() {
        return original;
    }
    let path = std::path::Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("attachment");
    let extension = path.extension().and_then(|value| value.to_str());
    for suffix in 2..=99_999 {
        let filename = match extension {
            Some(extension) if !extension.is_empty() => format!("{stem} ({suffix}).{extension}"),
            _ => format!("{stem} ({suffix})"),
        };
        let candidate = directory.join(filename);
        if !candidate.exists() {
            return candidate;
        }
    }
    directory.join(format!("{stem}-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_and_mail_addresses_are_kept_in_any_letter_case() {
        for uri in [
            "https://example.org/a?b=c#d",
            "http://example.org",
            "HTTPS://Example.org/x",
            "mailto:someone@example.org",
            "MailTo:someone@example.org?subject=Hi",
            "https://example.org/path@with-at",
        ] {
            assert_eq!(safe_external_uri(uri).as_deref(), Some(uri), "{uri}");
        }
        assert_eq!(
            safe_external_uri("  https://example.org  ").as_deref(),
            Some("https://example.org")
        );
    }

    #[test]
    fn other_schemes_and_odd_addresses_are_refused() {
        for uri in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "file:///C:/Windows/System32/calc.exe",
            "data:text/html,<b>x</b>",
            "ftp://example.org",
            "vbscript:x",
            "https:example.org",
            "https://",
            "https:///path",
            "mailto:",
            "example.org",
            "",
            "https://trusted.example@other.example/",
            "https://exa mple.org",
            "https://example.org/\nsecond",
            "https://example.org/\u{202E}gpj.exe",
            "https://example.org/\u{0}",
        ] {
            assert_eq!(safe_external_uri(uri), None, "{uri:?}");
        }
    }

    #[test]
    fn a_very_long_address_is_refused() {
        let long = format!("https://example.org/{}", "a".repeat(MAX_URI_LEN));
        assert_eq!(safe_external_uri(&long), None);
        let fits = format!("https://example.org/{}", "a".repeat(MAX_URI_LEN - 20));
        assert!(safe_external_uri(&fits).is_some());
    }

    #[test]
    fn attachment_names_are_cut_to_a_sane_length() {
        let name = format!("{}.txt", "n".repeat(500));
        let safe = safe_attachment_filename(&name);
        assert_eq!(safe.chars().count(), MAX_NAME_CHARS);
        assert_eq!(safe_attachment_filename("report.pdf"), "report.pdf");
        assert_eq!(safe_attachment_filename("CON.txt"), "_CON.txt");
        assert_eq!(safe_attachment_filename("../../x:y.exe"), "_.._x_y.exe");
    }
}
