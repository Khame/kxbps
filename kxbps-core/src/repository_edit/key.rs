// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Repository signing key confirmation.

/// Unknown key, import awaits confirmation.
pub const KEY_IMPORT: i32 = 16;

/// Confirmed add helper verb.
pub const ADD_KEY_VERB: &str = "add-key";

/// Helper line prefix.
const KEY_LINE_PREFIX: &str = "kxbps-repo-apply: key-import ";

/// A signing key xbps asks to import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyImport {
    pub url: String,
    pub signed_by: String,
    pub fingerprint: String,
}

/// Why the index sync failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncFailure {
    /// One-line reason.
    Detail(String),
    /// xbps wants an unknown key.
    KeyImport(KeyImport),
}

impl SyncFailure {
    /// Sentence for rollback errors.
    pub fn detail(&self) -> String {
        match self {
            Self::Detail(detail) => detail.clone(),
            Self::KeyImport(key) => {
                format!("the repository key {} is not imported", key.fingerprint)
            }
        }
    }
}

/// Lowercase colon-separated hex pairs.
pub fn valid_fingerprint(fingerprint: &str) -> bool {
    let pairs: Vec<&str> = fingerprint.split(':').collect();
    pairs.len() >= 4
        && pairs.iter().all(|pair| {
            pair.len() == 2
                && pair
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
}

/// Helper line carrying the key.
pub fn key_import_line(key: &KeyImport) -> String {
    let signed_by: String = key
        .signed_by
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    format!(
        "{KEY_LINE_PREFIX}{} {} {}",
        key.url,
        key.fingerprint,
        signed_by.trim()
    )
}

/// Reads the helper line back.
pub fn parse_key_import_line(line: &str) -> Option<KeyImport> {
    let rest = line.trim().strip_prefix(KEY_LINE_PREFIX)?;
    let mut parts = rest.splitn(3, ' ');
    let url = parts.next()?;
    let fingerprint = parts.next()?;
    let signed_by = parts.next()?;
    if url.is_empty() || signed_by.trim().is_empty() || !valid_fingerprint(fingerprint) {
        return None;
    }
    Some(KeyImport {
        url: url.to_owned(),
        signed_by: signed_by.trim().to_owned(),
        fingerprint: fingerprint.to_owned(),
    })
}
