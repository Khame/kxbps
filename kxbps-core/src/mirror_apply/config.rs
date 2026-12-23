// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Config discovery and revert helpers for the mirror helper.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{ApplyResult, Exit, describe};
use crate::mirror_config::{ConfigError, Previous, check_base_url, revert};
use crate::mirrors::{PACKAGED_CATALOG_PATH, load_catalog_at};

/// One file to write.
pub(super) struct Target {
    pub(super) path: PathBuf,
    pub(super) content: String,
}

/// One config file, admin or packaged.
pub(crate) struct ConfigFile {
    pub(crate) path: PathBuf,
    pub(crate) admin: bool,
    pub(crate) reason: &'static str,
}

/// Reads `.conf` entries; missing dir is empty.
fn read_config_dir(
    dir: &Path,
    skip: Option<&std::ffi::OsStr>,
) -> Result<BTreeMap<OsString, ConfigFile>, ConfigError> {
    let mut files = BTreeMap::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(error) => {
            return Err(ConfigError::Read {
                path: dir.to_path_buf(),
                reason: error.to_string(),
            });
        }
    };
    for entry in entries {
        let entry = entry.map_err(|error| ConfigError::Read {
            path: dir.to_path_buf(),
            reason: error.to_string(),
        })?;
        let name = entry.file_name();
        if skip.is_some_and(|skip| skip == name.as_os_str()) {
            continue;
        }
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "conf") {
            continue;
        }
        let reason = match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => "is a symlink",
            Ok(meta) if !meta.is_file() => "is not a regular file",
            Ok(_) => "",
            Err(error) => {
                return Err(ConfigError::Read {
                    path: path.clone(),
                    reason: error.to_string(),
                });
            }
        };
        files.insert(
            name,
            ConfigFile {
                path,
                admin: false,
                reason,
            },
        );
    }
    Ok(files)
}

/// Admin files shadow packaged ones by name.
pub(crate) fn effective_config_files(
    admin_dir: &Path,
    packaged_dir: &Path,
    skip: Option<&std::ffi::OsStr>,
) -> Result<Vec<ConfigFile>, ConfigError> {
    let admin = read_config_dir(admin_dir, skip)?;
    let packaged = read_config_dir(packaged_dir, skip)?;
    let names: BTreeSet<_> = admin.keys().chain(packaged.keys()).cloned().collect();
    let mut files = Vec::with_capacity(names.len());
    for name in names {
        let entry = admin
            .get(&name)
            .or_else(|| packaged.get(&name))
            .expect("a name from one map");
        if !entry.reason.is_empty() {
            return Err(ConfigError::Unsupported {
                path: entry.path.clone(),
                reason: entry.reason,
            });
        }
        files.push(ConfigFile {
            path: entry.path.clone(),
            admin: admin.contains_key(&name),
            reason: "",
        });
    }
    Ok(files)
}

/// Official bases from the packaged catalogue.
pub(super) fn official_bases(path: &Path) -> Result<BTreeSet<String>, ConfigError> {
    let catalog = load_catalog_at(path).map_err(|error| ConfigError::Read {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    Ok(catalog
        .iter()
        .filter_map(|mirror| check_base_url(&mirror.url).ok())
        .collect())
}

/// Official bases from the packaged catalogue path.
pub fn packaged_official_bases() -> Result<BTreeSet<String>, ConfigError> {
    official_bases(Path::new(PACKAGED_CATALOG_PATH))
}

/// Cofa pliki od najnowszego; błąd to 5.
pub(super) fn revert_after(
    exit: Exit,
    previous: &[Previous],
    url: String,
    base: String,
    backup: PathBuf,
    detail: String,
) -> ApplyResult {
    let mut exit = exit;
    let mut detail = detail;
    for snapshot in previous.iter().rev() {
        if let Err(error) = revert(snapshot) {
            exit = Exit::VerifyAndRevertFailed;
            detail = format!("{detail}; revert failed: {}", describe(&error));
        }
    }
    ApplyResult {
        exit,
        url,
        base,
        backup,
        detail,
    }
}
