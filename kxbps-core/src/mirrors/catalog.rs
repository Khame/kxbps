// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use thiserror::Error;

use super::{BUILTIN_MIRRORS, MirrorInfo, Region};

/// Built-in fallback catalogue.
pub fn builtin_mirrors() -> &'static [MirrorInfo] {
    &BUILTIN_MIRRORS
}

/// Catalogue file name in share dir.
pub const CATALOG_FILE: &str = "mirrors.txt";

/// Packaged catalogue; the helper trusts only this.
pub const PACKAGED_CATALOG_PATH: &str = "/usr/share/kxbps/mirrors.txt";

/// Catalogue read or parse failure.
#[derive(Debug, Error)]
pub enum CatalogError {
    /// Catalogue file cannot be read.
    #[error("cannot read the mirror catalogue: {0}")]
    Io(#[from] std::io::Error),
    /// Line is not a catalogue row.
    #[error("cannot parse the mirror catalogue: {0}")]
    Parse(String),
    /// The file held no rows at all.
    #[error("the mirror catalogue is empty")]
    Empty,
}

/// Reads and parses catalogue file.
pub fn load_catalog_at(path: &Path) -> Result<Vec<MirrorInfo>, CatalogError> {
    let text = std::fs::read_to_string(path)?;
    let mut catalog = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('|');
        let name = fields.next().unwrap_or_default().trim().to_owned();
        let url = fields.next().unwrap_or_default().trim().to_owned();
        let region = fields.next().unwrap_or_default().trim().to_owned();
        let country = fields.next().unwrap_or_default().trim().to_owned();
        let tier = fields.next().unwrap_or_default().trim().to_owned();
        if fields.next().is_some() {
            return Err(CatalogError::Parse(format!(
                "line {}: extra field",
                number + 1
            )));
        }
        if name.is_empty() || url.is_empty() {
            return Err(CatalogError::Parse(format!(
                "line {}: no name or url",
                number + 1
            )));
        }
        let region = Region::from_tag(&region)
            .ok_or_else(|| CatalogError::Parse(format!("line {}: unknown region", number + 1)))?;
        let tier = tier
            .parse::<u8>()
            .map_err(|_| CatalogError::Parse(format!("line {}: bad tier", number + 1)))?;
        if !(url.starts_with("https://") || url.starts_with("http://")) || !url.ends_with('/') {
            return Err(CatalogError::Parse(format!("line {}: bad url", number + 1)));
        }
        let mirror = MirrorInfo {
            name,
            url,
            region,
            country,
            tier,
        };
        // URL is identity; first row wins.
        if !catalog
            .iter()
            .any(|seen: &MirrorInfo| seen.url == mirror.url)
        {
            catalog.push(mirror);
        }
    }
    if catalog.is_empty() {
        return Err(CatalogError::Empty);
    }
    Ok(catalog)
}

/// Catalogue dirs: binary prefix, XDG.
pub fn catalog_dirs_from(exe: Option<&Path>, xdg_data_dirs: Option<&OsStr>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(exe) = exe
        && let Some(parent) = exe.parent().and_then(Path::parent)
    {
        dirs.push(parent.join("share").join("kxbps"));
    }
    let mut bases: Vec<PathBuf> = match xdg_data_dirs {
        Some(value) if !value.is_empty() => value
            .to_string_lossy()
            .split(':')
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .collect(),
        _ => Vec::new(),
    };
    if bases.is_empty() {
        bases = vec![
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ];
    }
    for base in bases {
        let dir = base.join("kxbps");
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Catalogue lookup directories, in order.
pub fn catalog_dirs() -> Vec<PathBuf> {
    let exe = std::env::current_exe().ok();
    let xdg = std::env::var_os("XDG_DATA_DIRS");
    catalog_dirs_from(exe.as_deref(), xdg.as_deref())
}

/// First parseable catalogue, else builtin.
pub fn load_catalog() -> Vec<MirrorInfo> {
    load_catalog_from(&catalog_dirs())
}

/// load_catalog with explicit lookup order.
pub fn load_catalog_from(dirs: &[PathBuf]) -> Vec<MirrorInfo> {
    dirs.iter()
        .map(|dir| dir.join(CATALOG_FILE))
        .find_map(|path| load_catalog_at(&path).ok())
        .unwrap_or_else(|| builtin_mirrors().to_vec())
}
