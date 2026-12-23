// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{CACHE_PATH, DEFAULT_ROOT, SYSTEM_CONFIG_DIR, USER_CONFIG_DIR};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError {
    pub path: PathBuf,
    pub reason: String,
}

/// Why measuring failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheError {
    /// Directory is missing.
    Missing(PathBuf),
    /// Directory or entry unreadable.
    Read { path: PathBuf, reason: String },
    /// Configuration could not be read.
    Config(ConfigError),
    /// Dry run failed.
    Xbps { command: String, reason: String },
    /// Unexpected dry-run line.
    Output(String),
    /// Cache changed during measurement.
    Changed(String),
}

impl CacheError {
    /// QML translation key.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Missing(_) => "errorCacheMissing",
            Self::Read { .. } => "errorCacheRead",
            Self::Config(_) => "errorCacheConfig",
            Self::Xbps { .. } => "errorCacheXbps",
            Self::Output(_) => "errorCacheOutput",
            Self::Changed(_) => "errorCacheChanged",
        }
    }

    /// The arguments for [`Self::key`].
    pub fn args(&self) -> Vec<String> {
        match self {
            Self::Missing(path) => vec![path.display().to_string()],
            Self::Read { path, reason } => vec![path.display().to_string(), reason.clone()],
            Self::Config(error) => vec![error.path.display().to_string(), error.reason.clone()],
            Self::Xbps { command, reason } => vec![command.clone(), reason.clone()],
            Self::Output(line) => vec![line.clone()],
            Self::Changed(name) => vec![name.clone()],
        }
    }
}

/// Effective cachedir (xbps 0.60.7).
pub fn cache_dir() -> Result<PathBuf, ConfigError> {
    cache_dir_from(
        Path::new(USER_CONFIG_DIR),
        Path::new(SYSTEM_CONFIG_DIR),
        Path::new(DEFAULT_ROOT),
    )
}

/// Resolution for explicit directories.
pub fn cache_dir_from(
    confdir: &Path,
    sysconfdir: &Path,
    rootdir: &Path,
) -> Result<PathBuf, ConfigError> {
    let mut state = ConfigState {
        rootdir: rootdir.to_path_buf(),
        cachedir: None,
    };
    let mut seen = HashSet::new();
    for dir in [confdir, sysconfdir] {
        for file in config_files(dir) {
            let Some(name) = file.file_name().map(|name| name.to_owned()) else {
                continue;
            };
            // Same name: /etc wins.
            if !seen.insert(name) {
                continue;
            }
            parse_file(&mut state, &file, false)?;
        }
    }
    Ok(state.effective_cachedir())
}

struct ConfigState {
    rootdir: PathBuf,
    cachedir: Option<String>,
}

impl ConfigState {
    fn effective_cachedir(&self) -> PathBuf {
        let root = self.rootdir.to_string_lossy();
        let raw = match self.cachedir.as_deref() {
            None | Some("") => join(&root, CACHE_PATH),
            Some(value) if value.starts_with('/') => value.to_owned(),
            Some(value) => prepend(&root, value),
        };
        PathBuf::from(clean(&raw))
    }
}

/// Sortted `*.conf` entries; errors empty.
fn config_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && name.ends_with(".conf")
        })
        .map(|entry| entry.path())
        .collect();
    files.sort();
    files
}

/// Reads one file; errors fatal.
fn parse_file(state: &mut ConfigState, path: &Path, nested: bool) -> Result<(), ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        // xbps reads nothing from directories.
        Err(error) if error.kind() == std::io::ErrorKind::IsADirectory => return Ok(()),
        Err(error) => {
            return Err(ConfigError {
                path: path.to_path_buf(),
                reason: error.to_string(),
            });
        }
    };
    for line in text.split('\n') {
        let line = line.trim_start_matches([' ', '\t']);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = split_option(line) else {
            continue;
        };
        match key {
            "cachedir" => state.cachedir = Some(value.to_owned()),
            "rootdir" => state.rootdir = PathBuf::from(value),
            // Includes do not nest.
            "include" if !nested => {
                let pattern = include_pattern(&state.rootdir, path, value);
                for included in include_files(&pattern)? {
                    parse_file(state, &included, true)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// xbps `key = value` split.
fn split_option(line: &str) -> Option<(&str, &str)> {
    let end = line.find([' ', '\t', '='])?;
    let key = &line[..end];
    let rest = line[end..].trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix('=')?;
    let value = rest
        .trim_start_matches([' ', '\t'])
        .trim_end_matches([' ', '\t']);
    Some((key, value))
}

pub(crate) fn include_pattern(rootdir: &Path, including: &Path, value: &str) -> String {
    if value.starts_with('/') {
        join(&rootdir.to_string_lossy(), value)
    } else {
        let dir = including.parent().unwrap_or_else(|| Path::new("."));
        format!("{}/{}", dir.display(), value)
    }
}

/// Include matches; unsupported refused.
pub(crate) fn include_files(pattern: &str) -> Result<Vec<PathBuf>, ConfigError> {
    let (dir, name) = match pattern.rsplit_once('/') {
        Some((dir, name)) => (dir, name),
        None => (".", pattern),
    };
    if pattern.contains(['[', '\\']) || dir.contains('*') || dir.contains('?') {
        return Err(ConfigError {
            path: PathBuf::from(pattern),
            reason: String::from("unsupported include pattern"),
        });
    }
    let mut files = Vec::new();
    if name.contains('*') || name.contains('?') {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Ok(files);
        };
        let explicit_dot = name.starts_with('.');
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if file_name.starts_with('.') && !explicit_dot {
                continue;
            }
            if !glob_match(name, &file_name) {
                continue;
            }
            files.push(entry.path());
        }
        files.sort();
    } else if std::fs::symlink_metadata(pattern).is_ok() {
        files.push(PathBuf::from(pattern));
    }
    Ok(files)
}

/// Minimal `*`/`?` mather.
pub(super) fn glob_match(pattern: &str, name: &str) -> bool {
    let pattern = pattern.as_bytes();
    let name = name.as_bytes();
    let (mut p, mut n) = (0, 0);
    let mut star = None;
    let mut mark = 0;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            mark = n;
            p += 1;
        } else if let Some(at) = star {
            p = at + 1;
            mark += 1;
            n = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

/// `xbps_path_join` with two parts.
fn join(root: &str, path: &str) -> String {
    let mut out = String::from(root);
    if !out.is_empty() && !out.ends_with('/') {
        out.push('/');
    }
    out.push_str(path.trim_start_matches('/'));
    out
}

/// `xbps_path_prepend`.
fn prepend(prefix: &str, path: &str) -> String {
    if prefix.is_empty() {
        return path.to_owned();
    }
    if path.is_empty() {
        return prefix.to_owned();
    }
    let prefix = prefix.strip_suffix('/').unwrap_or(prefix);
    let path = path.strip_prefix('/').unwrap_or(path);
    if prefix.is_empty() {
        format!("/{path}")
    } else {
        format!("{prefix}/{path}")
    }
}

/// `xbps_path_clean`.
fn clean(path: &str) -> String {
    let rooted = path.starts_with('/');
    let mut out = String::new();
    if rooted {
        out.push('/');
    }
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if out.len() > usize::from(rooted) {
                    match out.rfind('/') {
                        Some(0) if rooted => out.truncate(1),
                        Some(at) => out.truncate(at),
                        None => out.clear(),
                    }
                } else if !rooted {
                    if !out.is_empty() {
                        out.push('/');
                    }
                    out.push_str("..");
                }
            }
            part => {
                if !out.is_empty() && !out.ends_with('/') {
                    out.push('/');
                }
                out.push_str(part);
            }
        }
    }
    if out.is_empty() {
        out.push('.');
    }
    out
}
