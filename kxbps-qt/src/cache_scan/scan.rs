// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::path::Path;

use crate::xbps_runner::{XPBS_REMOVE, run};
use crate::xbps_snapshot::Invoke;

use super::{CACHE_SCAN_TIMEOUT_MS, CacheError, CacheSizes, REMOVED_PREFIX, REMOVED_SUFFIX};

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
