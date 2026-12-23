// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::{FILE_PREFIX, KeyImport, RepoError, SyncFailure};

/// URL xbps should read.
pub fn check_url(url: &str) -> Result<&str, RepoError> {
    let trimmed = url.trim();
    if trimmed != url || url.is_empty() {
        return Err(RepoError::UrlRefused);
    }
    if !url.starts_with("https://") {
        return Err(RepoError::UrlRefused);
    }
    if url
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '?' || ch == '#')
    {
        return Err(RepoError::UrlRefused);
    }
    let rest = &url["https://".len()..];
    let host = rest.split('/').next().unwrap_or("");
    if !crate::mirror_config::valid_host(host) {
        return Err(RepoError::UrlRefused);
    }
    Ok(url)
}

/// Stable file name for the URL.
pub fn file_name(url: &str) -> String {
    let rest = url.trim_start_matches("https://");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));

    let mut slug = slugify(host);
    let tail = slugify(path);
    if !tail.is_empty() {
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&tail);
    }
    // ASCII only; byte cut is safe.
    slug.truncate(MAX_SLUG);
    let slug = slug.trim_matches('-');
    format!("{FILE_PREFIX}{slug}.conf")
}

/// Slug length cap.
pub(super) const MAX_SLUG: usize = 48;

/// Lowercase ASCII slug.
fn slugify(text: &str) -> String {
    let mut slug = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}

/// Repository file bytes.
pub fn content(url: &str) -> String {
    format!("# Written by kxbps.\nrepository={url}\n")
}

/// What add_tracked found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddOutcome {
    /// Written.
    Created,
    /// Already there.
    AlreadyThere,
}

/// Add + sync failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddSyncError {
    /// Refused before witing.
    Refused(RepoError),
    /// Index failed; sync reason.
    SyncFailed(String),
    /// Index failed; unknown key.
    KeyImport(KeyImport),
    /// Index failed, file stays.
    RollbackFailed(String),
}

/// Maps the sync failure to the add result.
fn sync_error(failure: SyncFailure) -> AddSyncError {
    match failure {
        SyncFailure::Detail(detail) => AddSyncError::SyncFailed(detail),
        SyncFailure::KeyImport(key) => AddSyncError::KeyImport(key),
    }
}

/// Najpierw plik tymczasowy.
/// Write the file for `url`; report failure.
pub fn add(dir: &Path, url: &str) -> Result<PathBuf, RepoError> {
    add_tracked(dir, url).map(|(path, _)| path)
}

/// Add with outcome.
pub fn add_tracked(dir: &Path, url: &str) -> Result<(PathBuf, AddOutcome), RepoError> {
    let url = check_url(url)?;
    let path = dir.join(file_name(url));
    match fs::read(&path) {
        Ok(existing) if existing == content(url).as_bytes() => {
            return Ok((path, AddOutcome::AlreadyThere));
        }
        Ok(_) => return Err(RepoError::AlreadyPresent),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(RepoError::Io),
    }
    fs::create_dir_all(dir).map_err(|_| RepoError::Io)?;
    // Same-dir temp file; atomic rename.
    let temporary = path.with_extension("conf.kxbps-tmp");
    write_temp_and_rename(&temporary, &path, content(url).as_bytes(), |from, to| {
        fs::rename(from, to)
    })?;
    Ok((path, AddOutcome::Created))
}

fn write_temp_and_rename(
    temporary: &Path,
    path: &Path,
    bytes: &[u8],
    rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), RepoError> {
    match fs::remove_file(temporary) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(RepoError::Io),
    }
    let result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(temporary)?;
        file.write_all(bytes)?;
        file.set_permissions(fs::Permissions::from_mode(0o644))?;
        file.sync_all()?;
        drop(file);
        rename(temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
        return Err(RepoError::Io);
    }
    if let Ok(dir_handle) = File::open(path.parent().unwrap_or_else(|| Path::new("."))) {
        let _ = dir_handle.sync_all();
    }
    Ok(())
}

/// Write, sync, restore.
pub fn add_with_sync(
    dir: &Path,
    url: &str,
    sync: &dyn Fn(&str) -> Result<(), SyncFailure>,
) -> Result<AddOutcome, AddSyncError> {
    add_with_sync_using(dir, url, sync, &|path| fs::remove_file(path))
}

/// Injected remover.
pub fn add_with_sync_using(
    dir: &Path,
    url: &str,
    sync: &dyn Fn(&str) -> Result<(), SyncFailure>,
    remove: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<AddOutcome, AddSyncError> {
    let (path, outcome) = add_tracked(dir, url).map_err(AddSyncError::Refused)?;
    let Err(failure) = sync(url) else {
        return Ok(outcome);
    };
    if outcome == AddOutcome::AlreadyThere {
        // File predates: no undo.
        return Err(sync_error(failure));
    }
    match remove(&path) {
        Ok(()) => Err(sync_error(failure)),
        // Already gone.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(sync_error(failure)),
        Err(error) => Err(AddSyncError::RollbackFailed(format!(
            "{}; removing {} failed: {error}",
            failure.detail(),
            path.display()
        ))),
    }
}

/// Removes one `.conf` file.
pub fn remove(dir: &Path, file: &str) -> Result<(), RepoError> {
    remove_keeping(dir, &[], file)
}

/// Remove, counting other repositories.
pub fn remove_keeping(dir: &Path, others: &[&Path], file: &str) -> Result<(), RepoError> {
    if file.is_empty()
        || file == "."
        || file == ".."
        || file.contains('/')
        || file.contains('\\')
        || !file.ends_with(".conf")
    {
        return Err(RepoError::NotManaged);
    }
    let path = dir.join(file);
    let metadata = fs::symlink_metadata(&path).map_err(|_| RepoError::Io)?;
    if !metadata.file_type().is_file() {
        return Err(RepoError::NotManaged);
    }
    let bytes = fs::read(&path).map_err(|_| RepoError::Io)?;
    if !is_one_repository(&bytes) {
        return Err(RepoError::NotManaged);
    }
    if repositories_left(dir, others, &[&path]) == 0 {
        return Err(RepoError::LastRepository);
    }
    fs::remove_file(&path).map_err(|_| RepoError::Io)
}

/// Count lines after exclusions.
fn repositories_left(dir: &Path, others: &[&Path], excluded: &[&Path]) -> usize {
    let mut count = 0;
    for current in std::iter::once(dir).chain(others.iter().copied()) {
        let Ok(entries) = fs::read_dir(current) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "conf") {
                continue;
            }
            if excluded.iter().any(|excluded| *excluded == path) {
                continue;
            }
            if let Ok(bytes) = fs::read(&path) {
                count += repository_lines(&bytes);
            }
        }
    }
    count
}

/// Repository lines in a file.
fn repository_lines(bytes: &[u8]) -> usize {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return 0;
    };
    text.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("repository="))
        .count()
}

/// Exactly one repository line.
pub(super) fn is_one_repository(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut repositories = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("repository=") {
            repositories += 1;
            continue;
        }
        return false;
    }
    repositories == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    #[test]
    fn a_stale_temp_file_is_replaced() {
        let dir = temp_dir("repos-stale");
        let url = "https://repo.example.org/current";
        let path = dir.join(file_name(url));
        let temporary = path.with_extension("conf.kxbps-tmp");
        fs::write(&temporary, b"stale").expect("stale temp");

        let (written, outcome) = add_tracked(&dir, url).expect("written");
        assert_eq!(written, path);
        assert_eq!(outcome, AddOutcome::Created);
        assert_eq!(fs::read_to_string(&path).expect("read"), content(url));
        assert!(!temporary.exists());
        assert_eq!(fs::read_dir(&dir).expect("list").count(), 1);
        fs::remove_dir_all(&dir).expect("remove");
    }

    #[test]
    fn a_symlink_at_the_temp_path_is_not_followed() {
        let dir = temp_dir("repos-temp-symlink");
        let target = dir.join("target.txt");
        fs::write(&target, b"untouched").expect("target");
        let url = "https://repo.example.org/current";
        let path = dir.join(file_name(url));
        let temporary = path.with_extension("conf.kxbps-tmp");
        std::os::unix::fs::symlink(&target, &temporary).expect("symlink");

        let (written, outcome) = add_tracked(&dir, url).expect("written");
        assert_eq!(written, path);
        assert_eq!(outcome, AddOutcome::Created);
        assert_eq!(fs::read(&target).expect("target read"), b"untouched");
        assert!(!temporary.exists());
        assert_eq!(fs::read_to_string(&path).expect("read"), content(url));
        fs::remove_dir_all(&dir).expect("remove");
    }

    #[test]
    fn control_characters_are_refused_in_urls() {
        for ch in ['\0', '\n', '\r', '\t', '\x1b', '\x7f'] {
            let url = format!("https://repo.example.org/a{ch}b");
            assert_eq!(check_url(&url), Err(RepoError::UrlRefused), "{ch:?}");
        }
        for url in [
            "https://repo.example.org/current",
            "https://repo.example.org:8443/current",
            "https://khame.github.io/void-packages/",
        ] {
            assert!(check_url(url).is_ok(), "{url}");
        }
    }

    #[test]
    fn invalid_hosts_and_c1_controls_are_refused() {
        for url in [
            "https://user@repo.example.org/current",
            "https://[::1]/current",
        ] {
            assert_eq!(check_url(url), Err(RepoError::UrlRefused), "{url}");
        }
        for ch in ['\u{0090}', '\u{009b}'] {
            let url = format!("https://repo.example.org/a{ch}b");
            assert_eq!(check_url(&url), Err(RepoError::UrlRefused), "{ch:?}");
        }
    }

    #[test]
    fn a_temp_file_is_removed_on_error() {
        let dir = temp_dir("repos-temp-error");
        let url = "https://repo.example.org/current";
        let path = dir.join(file_name(url));
        let temporary = path.with_extension("conf.kxbps-tmp");

        let error = write_temp_and_rename(&temporary, &path, content(url).as_bytes(), |_, _| {
            Err(io::Error::other("rename failed"))
        })
        .expect_err("rename must fail");
        assert_eq!(error, RepoError::Io);
        assert!(!temporary.exists(), "temp must be removed");
        assert!(!path.exists());
        fs::remove_dir_all(&dir).expect("remove");
    }
}
