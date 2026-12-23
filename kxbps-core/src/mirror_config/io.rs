// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::{
    Backup, ConfigError, HEADER, SystemConfig, check_repository_value, current_url,
    parse_repository_conf, repository_path,
};

/// Exact bytes; base normalised by check_base_url.
pub fn render_config(base: &str, tail: &str, extra: &[String]) -> String {
    let mut text = format!("{HEADER}\nrepository={}\n", repository_path(base, tail));
    for value in extra {
        text.push_str("repository=");
        text.push_str(value);
        text.push('\n');
    }
    text
}

/// Rewriten text and its URLs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewrittenFile {
    pub text: String,
    pub urls: Vec<String>,
}

/// Void repository tails the helper rewrites.
const VOID_TAILS: &[&str] = &[
    "",
    "musl",
    "musl/nonfree",
    "multilib",
    "multilib/nonfree",
    "nonfree",
    "debug",
];

/// Whether a tail names a Void repository.
fn supported_tail(tail: &str) -> bool {
    VOID_TAILS.contains(&tail)
}

/// Official `/current` repository with a supported tail.
pub fn official_repository(url: &str, official: &BTreeSet<String>) -> Option<SystemConfig> {
    let config = check_repository_value(url).ok()?;
    (config.already_adapted && official.contains(&config.base) && supported_tail(&config.tail))
        .then_some(config)
}

/// Rewrites official `/current` repositories, keeping tails.
///
/// Third-party repositories stay; None if unchanged.
pub fn rewrite_adapted_repositories(
    input: &str,
    base: &str,
    official: &BTreeSet<String>,
) -> Option<RewrittenFile> {
    let mut text = String::with_capacity(input.len());
    let mut urls = Vec::new();
    let mut changed = false;
    for raw in input.split_inclusive('\n') {
        let content = raw.trim_end_matches(['\n', '\r']);
        let ending = &raw[content.len()..];
        let trimmed = content.trim();
        let mut rewritten = None;
        if !trimmed.starts_with('#')
            && let Some((key, value)) = trimmed.split_once('=')
            && key.trim() == "repository"
        {
            let value = value.trim();
            if let Some(config) = official_repository(value, official) {
                let url = current_url(base, &config.tail);
                if url != config.current_url() {
                    rewritten = Some(url);
                }
            }
        }
        match rewritten {
            Some(url) => {
                text.push_str("repository=");
                text.push_str(&url);
                text.push_str(ending);
                urls.push(url);
                changed = true;
            }
            None => text.push_str(raw),
        }
    }
    changed.then_some(RewrittenFile { text, urls })
}

fn read_error(path: &Path, error: &io::Error) -> ConfigError {
    ConfigError::Read {
        path: path.to_path_buf(),
        reason: error.to_string(),
    }
}

fn write_error(path: &Path, error: &io::Error) -> ConfigError {
    ConfigError::Write {
        path: path.to_path_buf(),
        reason: error.to_string(),
    }
}

/// Reads config; missing or symlink errors.
pub fn read_config(path: &Path) -> Result<SystemConfig, ConfigError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(ConfigError::Missing {
                path: path.to_path_buf(),
            });
        }
        Err(error) => return Err(read_error(path, &error)),
    };
    if meta.file_type().is_symlink() {
        return Err(ConfigError::Symlink {
            path: path.to_path_buf(),
        });
    }
    let text = fs::read_to_string(path).map_err(|error| read_error(path, &error))?;
    parse_repository_conf(&text)
}

/// Reads admn file, falling back to default.
pub fn read_config_with_default(path: &Path, default: &Path) -> Result<SystemConfig, ConfigError> {
    match read_config(path) {
        Err(error @ ConfigError::Missing { .. }) => match read_config(default) {
            // Both missing: report the admin path.
            Err(ConfigError::Missing { .. }) => Err(error),
            other => other,
        },
        other => other,
    }
}

/// Previous bytes for a revert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Previous {
    /// File existed with exactly these bytes.
    Bytes { path: PathBuf, bytes: Vec<u8> },
    /// File did not exist; revert removes it.
    Absent { path: PathBuf },
}

impl Previous {
    /// The target this previous state restores.
    pub fn path(&self) -> &Path {
        match self {
            Self::Bytes { path, .. } | Self::Absent { path } => path,
        }
    }
}

/// Captures revert state before writing.
pub fn snapshot_previous(path: &Path) -> Result<Previous, ConfigError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Previous::Absent {
                path: path.to_path_buf(),
            });
        }
        Err(error) => return Err(read_error(path, &error)),
    };
    if meta.file_type().is_symlink() {
        return Err(ConfigError::Symlink {
            path: path.to_path_buf(),
        });
    }
    let bytes = fs::read(path).map_err(|error| read_error(path, &error))?;
    Ok(Previous::Bytes {
        path: path.to_path_buf(),
        bytes,
    })
}

/// Atomic write: temp file, fsync, rename.
pub fn write_config_atomic(path: &Path, content: &[u8], backup: Backup) -> Result<(), ConfigError> {
    // Refuse symlink before creating anything.
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(ConfigError::Symlink {
                path: path.to_path_buf(),
            });
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(read_error(path, &error)),
    }

    if backup == Backup::Keep && path.exists() {
        let bytes = fs::read(path).map_err(|error| read_error(path, &error))?;
        backup_bytes(&Backup::path_for(path), &bytes)?;
    }

    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| ConfigError::Write {
            path: path.to_path_buf(),
            reason: String::from("the path has no file name"),
        })?
        .to_string_lossy()
        .into_owned();
    let temp_path = dir.join(format!(".{name}.kxbps-tmp"));
    let _ = fs::remove_file(&temp_path);

    {
        let mut temp = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc_no_follow())
            .mode(0o644)
            .open(&temp_path)
            .map_err(|error| write_error(&temp_path, &error))?;
        temp.write_all(content)
            .map_err(|error| write_error(&temp_path, &error))?;
        temp.set_permissions(fs::Permissions::from_mode(0o644))
            .map_err(|error| write_error(&temp_path, &error))?;
        chown_root(&temp);
        temp.sync_all()
            .map_err(|error| write_error(&temp_path, &error))?;
    }

    if let Err(error) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(write_error(path, &error));
    }
    if let Ok(dir_handle) = File::open(dir) {
        let _ = dir_handle.sync_all();
    }
    Ok(())
}

/// Restores snapshot; removes new file, never symlink.
pub fn revert(previous: &Previous) -> Result<(), ConfigError> {
    match previous {
        Previous::Bytes { path, bytes } => {
            write_config_atomic(path, bytes, Backup::Skip)?;
            Ok(())
        }
        Previous::Absent { path } => match fs::symlink_metadata(path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(ConfigError::Symlink {
                        path: path.to_path_buf(),
                    });
                }
                fs::remove_file(path).map_err(|error| write_error(path, &error))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(write_error(path, &error)),
        },
    }
}

/// Chowns to 0:0 when perrmitted; failures ignored.
fn chown_root(file: &File) {
    use std::os::unix::io::AsRawFd;
    // SAFETY: fchown touches only this fd.
    unsafe {
        fchown(file.as_raw_fd(), 0, 0);
    }
}

unsafe extern "C" {
    fn fchown(fd: i32, owner: u32, group: u32) -> i32;
}

fn backup_bytes(backup: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    match fs::symlink_metadata(backup) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(ConfigError::Symlink {
                path: backup.to_path_buf(),
            });
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(write_error(backup, &error)),
    }
    let mut file = open_backup(backup).map_err(|error| write_error(backup, &error))?;
    file.write_all(bytes)
        .map_err(|error| write_error(backup, &error))?;
    let _ = file.set_permissions(fs::Permissions::from_mode(0o644));
    let _ = file.sync_all();
    drop(file);
    Ok(())
}

pub(super) fn open_backup(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc_no_follow())
        .open(path)
}

/// O_NOFOLLOW from libc on Linux; zero elsewhere.
fn libc_no_follow() -> i32 {
    #[cfg(target_os = "linux")]
    {
        libc::O_NOFOLLOW
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}
