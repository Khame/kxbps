// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::StoreError;

/// Creates `dir` private, mode 0700.
pub(crate) fn ensure_dir(dir: &Path) -> Result<(), StoreError> {
    if !dir.is_dir() {
        fs::create_dir_all(dir).map_err(|source| StoreError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|source| StoreError::Io {
        path: dir.to_path_buf(),
        source,
    })
}

/// What one state file held.
pub(super) enum Read<T> {
    /// No file; the default applies.
    Missing,
    /// The file parsed.
    Value(T),
    /// The file was not usabe.
    Broken {
        /// Prblem for the window.
        problem: StoreError,
        /// Copy failure reason.
        unpreserved: Option<String>,
    },
}

/// Reads a state file.
pub(super) fn read_state<T: DeserializeOwned>(dir: &Path, file: &str) -> Read<T> {
    let path = dir.join(file);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Read::Missing,
        Err(source) => {
            let reason = source.to_string();
            return Read::Broken {
                problem: StoreError::Read { path, source },
                unpreserved: Some(reason),
            };
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Read::Value(value),
        Err(source) => Read::Broken {
            problem: StoreError::Json {
                path: path.clone(),
                source,
            },
            unpreserved: preserve(dir, file, &bytes).err(),
        },
    }
}

/// Copiees bytes aside.
fn preserve(dir: &Path, file: &str, bytes: &[u8]) -> Result<(), String> {
    #[cfg(test)]
    if preserve_fails() {
        return Err(String::from("injected recovery failure"));
    }
    let mut suffix = 0u32;
    loop {
        let name = match suffix {
            0 => format!("{file}.broken"),
            n => format!("{file}.broken.{n}"),
        };
        let path = dir.join(name);
        let opened = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);
        match opened {
            Ok(mut handle) => {
                return match handle.write_all(bytes).and_then(|()| handle.sync_all()) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        let _ = fs::remove_file(&path);
                        Err(error.to_string())
                    }
                };
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => suffix += 1,
            Err(error) => return Err(error.to_string()),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Forces the copy to fail.
    pub(super) static PRESERVE_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn preserve_fails() -> bool {
    PRESERVE_FAILS.with(std::cell::Cell::get)
}

pub(crate) fn write_json<T: Serialize>(
    dir: &Path,
    file: &str,
    value: &T,
) -> Result<(), StoreError> {
    let path = dir.join(file);
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|source| StoreError::Json {
        path: path.clone(),
        source,
    })?;
    bytes.push(b'\n');
    write_atomic(&path, &bytes)
}

/// Atomic write through a temporary file.
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);

    let result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        sync_dir(path.parent().unwrap_or_else(|| Path::new(".")))
    })();

    result.map_err(|source| {
        let _ = fs::remove_file(&tmp);
        StoreError::Io {
            path: path.to_path_buf(),
            source,
        }
    })
}

/// Makes renames survive a crash.
pub(super) fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}
