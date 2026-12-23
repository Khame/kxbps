// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Unknown key handling for the add sync.

use std::path::Path;
use std::process::{Command, Stdio};

use super::cli::{XBPS_INSTALL, command_path};
use crate::repository_edit::{KeyImport, valid_fingerprint};

/// xbps key directory.
pub const KEYS_DIR: &str = "/var/db/xbps/keys";

/// Reads the signing key from downloaded repodata.
pub fn key_from_repodata(dir: &Path, url: &str) -> Option<KeyImport> {
    let root = dir.join("key-root");
    let output = Command::new(command_path(XBPS_INSTALL))
        .arg("-S")
        .arg("-r")
        .arg(&root)
        .arg("-i")
        .arg("-R")
        .arg(dir)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let _ = std::fs::remove_dir_all(&root);
    let mut key = parse_key_imports(&String::from_utf8_lossy(&output.stdout))
        .into_iter()
        .next()?;
    key.url = url.to_owned();
    Some(key)
}

/// Whether xbps already stores the key.
pub fn key_known_in(dir: &Path, fingerprint: &str) -> bool {
    dir.join(format!("{fingerprint}.plist")).is_file()
}

/// Same, for the system key directory.
pub fn key_known(fingerprint: &str) -> bool {
    key_known_in(Path::new(KEYS_DIR), fingerprint)
}

/// Extracts key prompts from xbps stdout.
pub fn parse_key_imports(stdout: &str) -> Vec<KeyImport> {
    let mut keys = Vec::new();
    let mut pending: Option<(String, String)> = None;
    for line in stdout.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(pair) = parse_signed_line(line) {
            pending = Some(pair);
            continue;
        }
        let Some(fingerprint) = line.strip_prefix("Fingerprint: ") else {
            continue;
        };
        let Some((url, signed_by)) = pending.take() else {
            continue;
        };
        let fingerprint = fingerprint.trim();
        if valid_fingerprint(fingerprint) {
            keys.push(KeyImport {
                url,
                signed_by,
                fingerprint: fingerprint.to_owned(),
            });
        }
    }
    keys
}

/// URL and signer from the prompt line.
fn parse_signed_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix('`')?;
    let (url, rest) = rest.split_once("' repository has been RSA signed by \"")?;
    let signed_by = rest.strip_suffix('"')?;
    if url.is_empty() || signed_by.is_empty() {
        return None;
    }
    Some((url.to_owned(), signed_by.to_owned()))
}

/// Removes one imported key file.
pub fn remove_key_in(dir: &Path, fingerprint: &str) -> Result<(), String> {
    let path = dir.join(format!("{fingerprint}.plist"));
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}
