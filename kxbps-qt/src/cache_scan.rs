// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Co usunęłyby `xbps-remove -O` i `-OO`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::xbps_runner::{XPBS_REMOVE, run};
use crate::xbps_snapshot::Invoke;

/// The administrator's configuration directory.
pub const USER_CONFIG_DIR: &str = "/etc/xbps.d";
/// The packaged configuration directory.
pub const SYSTEM_CONFIG_DIR: &str = "/usr/share/xbps.d";
pub const DEFAULT_ROOT: &str = "/";
pub const CACHE_PATH: &str = "/var/cache/xbps";
/// Full hash pass over a large cache.
pub const CACHE_SCAN_TIMEOUT_MS: u32 = 120_000;

const REMOVED_PREFIX: &str = "Removed ";
const REMOVED_SUFFIX: &str = " from cachedir (obsolete)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheSizes {
    pub path: PathBuf,
    pub total: u64,
    pub outdated: u64,
    pub uninstalled: u64,
}

/// Last published cache numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheNumbers {
    pub path: Option<PathBuf>,
    pub total: u64,
    pub outdated: u64,
    pub uninstalled: u64,
    pub checked_at: i64,
}

/// Ready result or failed scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachePhase {
    Ready,
    Error,
}

/// One scan's published state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOutcome {
    pub numbers: CacheNumbers,
    pub state: CachePhase,
    pub error: Option<CacheError>,
    pub stale: bool,
}

/// Keeps numbers on failed refreh.
pub fn apply_scan_result(
    previous: &CacheNumbers,
    result: Result<CacheSizes, CacheError>,
    now: i64,
    raced: bool,
) -> ScanOutcome {
    match result {
        Ok(sizes) => ScanOutcome {
            numbers: CacheNumbers {
                path: Some(sizes.path),
                total: sizes.total,
                outdated: sizes.outdated,
                uninstalled: sizes.uninstalled,
                checked_at: now,
            },
            state: CachePhase::Ready,
            error: None,
            stale: raced,
        },
        Err(error) => {
            let numbers = if previous.checked_at > 0 {
                previous.clone()
            } else {
                CacheNumbers {
                    path: previous.path.clone(),
                    ..CacheNumbers::default()
                }
            };
            ScanOutcome {
                numbers,
                state: CachePhase::Error,
                error: Some(error),
                stale: raced || previous.checked_at > 0,
            }
        }
    }
}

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

fn include_pattern(rootdir: &Path, including: &Path, value: &str) -> String {
    if value.starts_with('/') {
        join(&rootdir.to_string_lossy(), value)
    } else {
        let dir = including.parent().unwrap_or_else(|| Path::new("."));
        format!("{}/{}", dir.display(), value)
    }
}

/// Include matches; unsupported refused.
fn include_files(pattern: &str) -> Result<Vec<PathBuf>, ConfigError> {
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
fn glob_match(pattern: &str, name: &str) -> bool {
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

/// What a finish decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanStep {
    /// Older request.
    Stale,
    /// Store this answer.
    Publish,
    /// Start this generation.
    Restart(u64),
}

/// Coalesces scan requests.
#[derive(Clone, Debug, Default)]
pub struct ScanQueue {
    generation: u64,
    running: bool,
    pending: bool,
    invalidation: u64,
    started_invalidation: u64,
}

impl ScanQueue {
    /// Start now, or record.
    pub fn request(&mut self) -> Option<u64> {
        if self.running {
            self.pending = true;
            return None;
        }
        self.running = true;
        self.generation += 1;
        self.started_invalidation = self.invalidation;
        Some(self.generation)
    }

    pub fn finish(&mut self, generation: u64) -> ScanStep {
        if !self.running || generation != self.generation {
            return ScanStep::Stale;
        }
        if self.pending {
            self.pending = false;
            self.generation += 1;
            self.started_invalidation = self.invalidation;
            return ScanStep::Restart(self.generation);
        }
        self.running = false;
        ScanStep::Publish
    }

    /// Records a package change.
    pub fn invalidate(&mut self) {
        self.invalidation += 1;
    }

    /// Whether the finished scan predates a change.
    pub fn result_is_stale(&self) -> bool {
        self.invalidation != self.started_invalidation
    }
}

/// Measures the cache and both cleanup sets.
pub fn scan(dir: &Path, invoke: &Invoke) -> Result<CacheSizes, CacheError> {
    let (total, files) = measure(dir)?;
    Ok(CacheSizes {
        path: dir.to_path_buf(),
        total,
        outdated: candidates(invoke, false, &files)?,
        uninstalled: candidates(invoke, true, &files)?,
    })
}

/// Dry run for one cleanup set.
pub fn cache_dry_argv(deep: bool) -> Vec<String> {
    let mut argv = vec![String::from(XPBS_REMOVE), String::from("-O")];
    if deep {
        argv.push(String::from("-O"));
    }
    argv.push(String::from("-n"));
    argv
}

/// The directory total and every entry size.
fn measure(dir: &Path) -> Result<(u64, HashMap<String, u64>), CacheError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(CacheError::Missing(dir.to_path_buf()));
        }
        Err(err) => {
            return Err(CacheError::Read {
                path: dir.to_path_buf(),
                reason: err.to_string(),
            });
        }
    };
    let mut total = 0u64;
    let mut files = HashMap::new();
    for entry in entries {
        let entry = entry.map_err(|err| CacheError::Read {
            path: dir.to_path_buf(),
            reason: err.to_string(),
        })?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path).map_err(|err| CacheError::Read {
            path: path.clone(),
            reason: err.to_string(),
        })?;
        let len = meta.len();
        total = total.saturating_add(len);
        if let Some(name) = entry.file_name().to_str() {
            files.insert(name.to_owned(), len);
        }
    }
    Ok((total, files))
}

/// One dry run's candidates and signatures.
fn candidates(
    invoke: &Invoke,
    deep: bool,
    files: &HashMap<String, u64>,
) -> Result<u64, CacheError> {
    let argv = cache_dry_argv(deep);
    let command = argv.join(" ");
    let output = run(&argv, CACHE_SCAN_TIMEOUT_MS, invoke).map_err(|err| CacheError::Xbps {
        command: command.clone(),
        reason: err.to_string(),
    })?;
    if output.timed_out {
        return Err(CacheError::Xbps {
            command,
            reason: String::from("timed out"),
        });
    }
    if output.exit_code != 0 {
        return Err(CacheError::Xbps {
            command,
            reason: detail(&output.stderr, output.exit_code),
        });
    }
    if !output.stderr.trim().is_empty() {
        return Err(CacheError::Xbps {
            command,
            reason: output.stderr.trim().to_owned(),
        });
    }
    let mut sum = 0u64;
    for line in output.stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let name = line
            .strip_prefix(REMOVED_PREFIX)
            .and_then(|rest| rest.strip_suffix(REMOVED_SUFFIX))
            .ok_or_else(|| CacheError::Output(line.to_owned()))?;
        let size = files
            .get(name)
            .ok_or_else(|| CacheError::Changed(name.to_owned()))?;
        sum = sum.saturating_add(*size);
        for suffix in [".sig", ".sig2"] {
            if let Some(extra) = files.get(&format!("{name}{suffix}")) {
                sum = sum.saturating_add(*extra);
            }
        }
    }
    Ok(sum)
}

/// Stderr line, or the code if silent.
fn detail(stderr: &str, code: i32) -> String {
    let text = stderr.trim();
    if text.is_empty() {
        format!("exit code {code}")
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
#[path = "cache_scan/tests.rs"]
mod tests;
