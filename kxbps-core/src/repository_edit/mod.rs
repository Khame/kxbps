// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Repository file add and remove.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Extra repossitory definitions.
pub const CONFIG_DIR: &str = "/etc/xbps.d";

/// Packaged repoository definitions.
pub const SYSTEM_CONFIG_DIR: &str = "/usr/share/xbps.d";

/// Owned file prefix.
pub const FILE_PREFIX: &str = "20-kxbps-";

/// Index failed, state restored.
pub const SYNC_FAILED: i32 = 6;

/// Index failed, file stays.
pub const ROLLBACK_FAILED: i32 = 8;

/// Why an edit was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoError {
    /// Not an absolute `https://` URL.
    UrlRefused,
    /// File exists with other content.
    AlreadyPresent,
    /// Not one regular repository file.
    NotManaged,
    /// Would leave no repository.
    LastRepository,
    /// Write or removal failed.
    Io,
}

impl RepoError {
    /// The documented process exit status.
    pub const fn code(self) -> i32 {
        match self {
            Self::UrlRefused => 2,
            Self::AlreadyPresent => 3,
            Self::NotManaged => 4,
            Self::Io => 5,
            Self::LastRepository => 7,
        }
    }

    /// Reverse mapping; none if unknown.
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            2 => Some(Self::UrlRefused),
            3 => Some(Self::AlreadyPresent),
            4 => Some(Self::NotManaged),
            5 => Some(Self::Io),
            7 => Some(Self::LastRepository),
            _ => None,
        }
    }

    /// Key QML maps to a sentence.
    pub const fn key(self) -> &'static str {
        match self {
            Self::UrlRefused => "errorRepoUrl",
            Self::AlreadyPresent => "errorRepoPresent",
            Self::NotManaged => "errorRepoNotManaged",
            Self::LastRepository => "errorRepoLast",
            Self::Io => "errorRepoIo",
        }
    }
}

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
const MAX_SLUG: usize = 48;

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
    /// Index failed, file stays.
    RollbackFailed(String),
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
    sync: &dyn Fn(&str) -> Result<(), String>,
) -> Result<AddOutcome, AddSyncError> {
    add_with_sync_using(dir, url, sync, &|path| fs::remove_file(path))
}

/// Injected remover.
pub fn add_with_sync_using(
    dir: &Path,
    url: &str,
    sync: &dyn Fn(&str) -> Result<(), String>,
    remove: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<AddOutcome, AddSyncError> {
    let (path, outcome) = add_tracked(dir, url).map_err(AddSyncError::Refused)?;
    let Err(detail) = sync(url) else {
        return Ok(outcome);
    };
    if outcome == AddOutcome::AlreadyThere {
        // File predates: no undo.
        return Err(AddSyncError::SyncFailed(detail));
    }
    match remove(&path) {
        Ok(()) => Err(AddSyncError::SyncFailed(detail)),
        // Already gone.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Err(AddSyncError::SyncFailed(detail))
        }
        Err(error) => Err(AddSyncError::RollbackFailed(format!(
            "{detail}; removing {} failed: {error}",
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
fn is_one_repository(bytes: &[u8]) -> bool {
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

/// One package removal failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageFailure {
    /// Exit code; none if not run.
    pub code: Option<i32>,
    /// Last diagnostic line.
    pub detail: String,
}

/// What disabling one official extra did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisableOutcome {
    pub package_removed: bool,
    pub file_removed: bool,
}

/// Why disabling one official extra stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisableError {
    /// No official extra carries that id.
    UnknownExtra,
    /// Override is not one regular file.
    NotManaged,
    /// The override names another repository.
    WrongRepository,
    /// Would leave no repository.
    LastRepository,
    /// The override could not be read.
    Io,
    /// The installed state could not be read.
    PackageStateUnknown(String),
    /// xbps-remove failed; nothing else touched.
    PackageFailed(PackageFailure),
    /// The package went, the override stayed.
    FileFailed(String),
    /// Packaged catalogue could not be read.
    CatalogueUnavailable(String),
    /// Repository configuration could not be read.
    ConfigUnavailable(String),
}

/// Unknown official id.
pub const DISABLE_UNKNOWN_EXTRA: i32 = 9;

/// Override names another repository.
pub const DISABLE_WRONG_TARGET: i32 = 10;

/// Package state could not be read.
pub const DISABLE_PACKAGE_QUERY: i32 = 11;

/// Package removal faailed.
pub const DISABLE_PACKAGE_FAILED: i32 = 12;

/// Override removal failed.
pub const DISABLE_FILE_FAILED: i32 = 13;

/// Packaged catalogue unreadable.
pub const DISABLE_CATALOGUE_FAILED: i32 = 14;

/// Repository configuration unreadable.
pub const DISABLE_CONFIG_FAILED: i32 = 15;

impl DisableError {
    /// The documented process exit status.
    pub const fn code(&self) -> i32 {
        match self {
            Self::UnknownExtra => DISABLE_UNKNOWN_EXTRA,
            Self::NotManaged => 4,
            Self::WrongRepository => DISABLE_WRONG_TARGET,
            Self::LastRepository => 7,
            Self::Io => 5,
            Self::PackageStateUnknown(_) => DISABLE_PACKAGE_QUERY,
            Self::PackageFailed(_) => DISABLE_PACKAGE_FAILED,
            Self::FileFailed(_) => DISABLE_FILE_FAILED,
            Self::CatalogueUnavailable(_) => DISABLE_CATALOGUE_FAILED,
            Self::ConfigUnavailable(_) => DISABLE_CONFIG_FAILED,
        }
    }

    /// Reverse mapping; `None` if unknown.
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            DISABLE_UNKNOWN_EXTRA => Some(Self::UnknownExtra),
            4 => Some(Self::NotManaged),
            DISABLE_WRONG_TARGET => Some(Self::WrongRepository),
            7 => Some(Self::LastRepository),
            5 => Some(Self::Io),
            DISABLE_PACKAGE_QUERY => Some(Self::PackageStateUnknown(String::new())),
            DISABLE_PACKAGE_FAILED => Some(Self::PackageFailed(PackageFailure {
                code: None,
                detail: String::new(),
            })),
            DISABLE_FILE_FAILED => Some(Self::FileFailed(String::new())),
            DISABLE_CATALOGUE_FAILED => Some(Self::CatalogueUnavailable(String::new())),
            DISABLE_CONFIG_FAILED => Some(Self::ConfigUnavailable(String::new())),
            _ => None,
        }
    }

    /// Key QML maps to a sentence.
    pub const fn key(&self) -> &'static str {
        match self {
            Self::UnknownExtra => "errorRepoUnknownExtra",
            Self::NotManaged => "errorRepoNotManaged",
            Self::WrongRepository => "errorRepoWrongTarget",
            Self::LastRepository => "errorRepoLast",
            Self::Io => "errorRepoDisableIo",
            Self::PackageStateUnknown(_) => "errorRepoPackageQuery",
            Self::PackageFailed(_) => "errorRepoPackageRemove",
            Self::FileFailed(_) => "errorRepoFileRemove",
            Self::CatalogueUnavailable(_) => "errorRepoCatalogue",
            Self::ConfigUnavailable(_) => "errorRepoConfig",
        }
    }

    /// One line for the job log.
    pub fn detail(&self) -> String {
        match self {
            Self::UnknownExtra => String::from("unknown official repository"),
            Self::NotManaged => String::from("the override is not one regular repository file"),
            Self::WrongRepository => String::from("the override names another repository"),
            Self::LastRepository => String::from("removing it would leave no repository"),
            Self::Io => String::from("the override could not be read"),
            Self::PackageStateUnknown(detail) => detail.clone(),
            Self::PackageFailed(failure) => match failure.code {
                Some(code) => format!("xbps-remove exited with {code}: {}", failure.detail),
                None => failure.detail.clone(),
            },
            Self::FileFailed(detail) => detail.clone(),
            Self::CatalogueUnavailable(detail) => detail.clone(),
            Self::ConfigUnavailable(detail) => detail.clone(),
        }
    }
}

/// Remove package, then override.
pub fn disable_official(
    id: &str,
    dir: &Path,
    system_dir: &Path,
    official: &BTreeSet<String>,
    package_state: &mut dyn FnMut(&str) -> Result<bool, String>,
    remove_package: &mut dyn FnMut(&str) -> Result<(), PackageFailure>,
    remove_file: &mut dyn FnMut(&Path) -> io::Result<()>,
) -> Result<DisableOutcome, DisableError> {
    let repo = crate::official_repo::official(id).ok_or(DisableError::UnknownExtra)?;
    let override_path = check_override(dir, repo, official)?;
    let installed = package_state(repo.package).map_err(DisableError::PackageStateUnknown)?;

    let removes_package = installed;
    let removes_override = override_path.is_some();
    if (removes_package || removes_override)
        && repositories_after(
            dir,
            system_dir,
            repo.file,
            removes_package,
            removes_override,
        )? == 0
    {
        return Err(DisableError::LastRepository);
    }

    let mut outcome = DisableOutcome {
        package_removed: false,
        file_removed: false,
    };
    if installed {
        remove_package(repo.package).map_err(DisableError::PackageFailed)?;
        outcome.package_removed = true;
    }
    if let Some(path) = override_path {
        match remove_file(&path) {
            Ok(()) => outcome.file_removed = true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(DisableError::FileFailed(format!(
                    "removing {} failed: {error}",
                    path.display()
                )));
            }
        }
    }
    Ok(outcome)
}

/// Official overriide, if removable.
fn check_override(
    dir: &Path,
    repo: &crate::official_repo::OfficialRepo,
    official: &BTreeSet<String>,
) -> Result<Option<PathBuf>, DisableError> {
    let path = dir.join(repo.file);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(DisableError::Io),
    };
    if !metadata.file_type().is_file() {
        return Err(DisableError::NotManaged);
    }
    let bytes = fs::read(&path).map_err(|_| DisableError::Io)?;
    if !is_one_repository(&bytes) {
        return Err(DisableError::NotManaged);
    }
    let Some(url) = repository_url(&bytes) else {
        return Err(DisableError::NotManaged);
    };
    let Some(config) = crate::mirror_config::official_repository(url, official) else {
        return Err(DisableError::WrongRepository);
    };
    if config.tail != repo.tail {
        return Err(DisableError::WrongRepository);
    }
    Ok(Some(path))
}

/// The `repository=` line of a file, trimmed.
fn repository_url(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    text.lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("repository="))
        .map(str::trim)
}

/// Effective repository lines after the targets go.
fn repositories_after(
    admin_dir: &Path,
    packaged_dir: &Path,
    target_file: &str,
    package_removed: bool,
    override_removed: bool,
) -> Result<usize, DisableError> {
    let files = crate::mirror_apply::effective_config_files(admin_dir, packaged_dir, None)
        .map_err(|error| DisableError::ConfigUnavailable(error.to_string()))?;
    let mut count = 0;
    for file in files {
        let is_target = file.path.file_name().and_then(|name| name.to_str()) == Some(target_file);
        if !is_target {
            count += read_repository_lines(&file.path)?;
        } else if file.admin {
            if !override_removed {
                count += read_repository_lines(&file.path)?;
            } else if !package_removed {
                count += packaged_lines(packaged_dir, target_file)?;
            }
        } else if !package_removed {
            count += read_repository_lines(&file.path)?;
        }
    }
    Ok(count)
}

/// Packaged target lines, if it becomes visible.
fn packaged_lines(dir: &Path, file: &str) -> Result<usize, DisableError> {
    let path = dir.join(file);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(DisableError::ConfigUnavailable(format!(
                "{}: {error}",
                path.display()
            )));
        }
    };
    if !metadata.file_type().is_file() {
        return Err(DisableError::ConfigUnavailable(format!(
            "{}: not a regular file",
            path.display()
        )));
    }
    read_repository_lines(&path)
}

/// Strict repository lines from one file.
fn read_repository_lines(path: &Path) -> Result<usize, DisableError> {
    let bytes = fs::read(path)
        .map_err(|error| DisableError::ConfigUnavailable(format!("{}: {error}", path.display())))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| DisableError::ConfigUnavailable(format!("{}: not UTF-8", path.display())))?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("repository="))
        .count())
}

#[cfg(test)]
mod tests;
