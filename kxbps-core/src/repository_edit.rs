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

    #[test]
    fn only_absolute_https_urls_are_accepted() {
        assert!(check_url("https://repo.example.org/current").is_ok());
        assert!(check_url("https://khame.github.io/void-packages/").is_ok());
        assert_eq!(
            check_url("http://repo.example.org/"),
            Err(RepoError::UrlRefused)
        );
        assert_eq!(
            check_url("https://repo.example.org/?x=1"),
            Err(RepoError::UrlRefused)
        );
        assert_eq!(
            check_url("https://repo.example.org/#top"),
            Err(RepoError::UrlRefused)
        );
        assert_eq!(
            check_url(" https://repo.example.org/"),
            Err(RepoError::UrlRefused)
        );
        assert_eq!(check_url("https://"), Err(RepoError::UrlRefused));
    }

    #[test]
    fn two_repositories_on_one_host_get_different_names() {
        // multilib and nonfree share a host.
        // They differ in the last segment.
        let multilib = file_name("https://repo-de.voidlinux.org/current/multilib");
        let nonfree = file_name("https://repo-de.voidlinux.org/current/nonfree");
        assert_ne!(multilib, nonfree, "{multilib} names both repositories");
        assert!(multilib.starts_with(FILE_PREFIX) && nonfree.starts_with(FILE_PREFIX));
    }

    #[test]
    fn the_file_name_is_stable_and_inside_the_prefix() {
        assert_eq!(
            file_name("https://repo.example.org/current"),
            "20-kxbps-repo-example-org-current.conf"
        );
        assert_eq!(
            file_name("https://khame.github.io/void-packages/"),
            "20-kxbps-khame-github-io-void-packages.conf"
        );
        assert_eq!(
            file_name("https://repo.example.org/"),
            "20-kxbps-repo-example-org.conf"
        );
        // Long path is cut, not rejected.
        // Prefix, host and start stay readable.
        let long = format!("https://repo.example.org/{}", "segment/".repeat(40));
        let name = file_name(&long);
        assert!(
            name.starts_with("20-kxbps-repo-example-org-segment"),
            "{name}"
        );
        assert!(name.len() <= FILE_PREFIX.len() + MAX_SLUG + ".conf".len());
    }

    #[test]
    fn adding_writes_one_repository_line() {
        let dir = temp_dir("add");
        let url = "https://repo.example.org/current";
        let path = add(&dir, url).expect("written");
        assert_eq!(path, dir.join(file_name(url)));
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.contains("repository=https://repo.example.org/current"));
        assert_eq!(fs::read_dir(&dir).expect("list").count(), 1, "no temp left");
    }

    #[test]
    fn adding_the_same_url_twice_is_not_an_error() {
        let dir = temp_dir("twice");
        let url = "https://repo.example.org/current";
        add(&dir, url).expect("first");
        add(&dir, url).expect("second");
    }

    #[test]
    fn a_failed_sync_removes_the_new_file() {
        let dir = temp_dir("sync-new");
        let url = "https://repo.example.org/current";
        let result = add_with_sync(&dir, url, &|_| Err(String::from("network is down")));
        assert_eq!(
            result,
            Err(AddSyncError::SyncFailed(String::from("network is down")))
        );
        assert_eq!(
            fs::read_dir(&dir).expect("list").count(),
            0,
            "a repository xbps cannot read must not stay configured"
        );
    }

    #[test]
    fn the_sync_check_receives_the_added_url() {
        let dir = temp_dir("sync-url");
        let url = "https://repo.example.org/current/musl";
        let result = add_with_sync(&dir, url, &|checked| {
            assert_eq!(checked, url);
            Err(String::from("no index"))
        });
        assert!(matches!(result, Err(AddSyncError::SyncFailed(_))));
        assert_eq!(fs::read_dir(&dir).expect("list").count(), 0);
    }

    #[test]
    fn a_failed_sync_keeps_a_file_that_was_already_there() {
        let dir = temp_dir("sync-existing");
        let url = "https://repo.example.org/current";
        let path = add(&dir, url).expect("written");
        let result = add_with_sync(&dir, url, &|_| Err(String::from("network is down")));
        assert!(matches!(result, Err(AddSyncError::SyncFailed(_))));
        assert!(path.exists(), "the earlier configuration must stay");
    }

    #[test]
    fn a_failed_rollback_is_reported() {
        let dir = temp_dir("sync-rollback");
        let url = "https://repo.example.org/current";
        let result = add_with_sync_using(
            &dir,
            url,
            &|_| Err(String::from("network is down")),
            &|_| Err(io::Error::other("read-only")),
        );
        match result {
            Err(AddSyncError::RollbackFailed(detail)) => {
                assert!(detail.contains("network is down"), "{detail}");
                assert!(detail.contains("read-only"), "{detail}");
            }
            other => panic!("expected a rollback failure, got {other:?}"),
        }
        assert_eq!(
            fs::read_dir(&dir).expect("list").count(),
            1,
            "the file the rollback could not remove stays"
        );
    }

    #[test]
    fn a_successful_sync_keeps_the_file_and_reports_the_outcome() {
        let dir = temp_dir("sync-ok");
        let url = "https://repo.example.org/current";
        assert_eq!(
            add_with_sync(&dir, url, &|_| Ok(())),
            Ok(AddOutcome::Created)
        );
        assert_eq!(
            add_with_sync(&dir, url, &|_| Ok(())),
            Ok(AddOutcome::AlreadyThere)
        );
    }

    #[test]
    fn a_refused_edit_never_syncs() {
        let dir = temp_dir("sync-refused");
        let result = add_with_sync(&dir, "http://plain.example/", &|_| {
            panic!("a refused URL must not reach the sync")
        });
        assert_eq!(result, Err(AddSyncError::Refused(RepoError::UrlRefused)));
        assert_eq!(fs::read_dir(&dir).expect("list").count(), 0);
    }

    #[test]
    fn a_foreign_file_at_the_same_name_is_left_alone() {
        let dir = temp_dir("foreign");
        let url = "https://repo.example.org/current";
        let path = dir.join(file_name(url));
        fs::write(&path, "repository=https://other.example.org/current\n").expect("write");
        assert_eq!(add(&dir, url), Err(RepoError::AlreadyPresent));
        assert!(path.exists());
    }

    /// Prefix is not a permission.
    /// Any repository file can be removed.
    #[test]
    fn removing_takes_any_single_repository_file() {
        let dir = temp_dir("remove");
        fs::write(dir.join("99-stays.conf"), "repository=https://stays/\n").expect("write");

        let path = add(&dir, "https://repo.example.org/current").expect("written");
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        remove(&dir, &name).expect("removed");
        assert!(!path.exists());

        fs::write(
            dir.join("00-repository-main.conf"),
            "repository=https://x/\n",
        )
        .expect("write");
        remove(&dir, "00-repository-main.conf").expect("removed");
        assert!(!dir.join("00-repository-main.conf").exists());

        assert_eq!(remove(&dir, "../etc/passwd"), Err(RepoError::NotManaged));
        assert_eq!(remove(&dir, "notes.txt"), Err(RepoError::NotManaged));
        assert_eq!(
            remove(&dir, "99-stays.conf"),
            Err(RepoError::LastRepository)
        );
        assert!(dir.join("99-stays.conf").exists());
    }

    #[test]
    fn a_repository_in_the_system_directory_counts_as_left() {
        let dir = temp_dir("last-system");
        let system = temp_dir("last-system-usr");
        fs::write(dir.join("10-mine.conf"), "repository=https://mine/\n").expect("write");
        fs::write(system.join("00-main.conf"), "repository=https://main/\n").expect("write");
        remove_keeping(&dir, &[&system], "10-mine.conf").expect("removed");
        assert!(!dir.join("10-mine.conf").exists());
    }

    #[test]
    fn a_symlink_is_not_removed() {
        let dir = temp_dir("symlink");
        fs::write(dir.join("99-stays.conf"), "repository=https://stays/\n").expect("write");
        fs::write(dir.join("real.conf"), "repository=https://a/\n").expect("write");
        std::os::unix::fs::symlink(dir.join("real.conf"), dir.join("link.conf")).expect("link");
        assert_eq!(remove(&dir, "link.conf"), Err(RepoError::NotManaged));
        assert!(dir.join("real.conf").exists());
    }

    #[test]
    fn a_file_with_two_repositories_is_not_removed() {
        let dir = temp_dir("two");
        let name = format!("{FILE_PREFIX}two.conf");
        fs::write(
            dir.join(&name),
            "repository=https://a/\nrepository=https://b/\n",
        )
        .expect("write");
        assert_eq!(remove(&dir, &name), Err(RepoError::NotManaged));
        assert!(dir.join(&name).exists());
    }

    fn official_file(dir: &Path, name: &str, tail: &str) {
        fs::write(
            dir.join(name),
            format!("repository=https://repo-fi.voidlinux.org/current/{tail}\n"),
        )
        .expect("write");
    }

    fn another_repository(dir: &Path) {
        fs::write(
            dir.join("00-repository-main.conf"),
            "repository=https://repo-fi.voidlinux.org/current\n",
        )
        .expect("write");
    }

    fn official() -> BTreeSet<String> {
        BTreeSet::from([String::from("https://repo-fi.voidlinux.org/")])
    }

    fn never_installed(_: &str) -> Result<bool, String> {
        panic!("the package query must not run")
    }

    fn never_removed(_: &str) -> Result<(), PackageFailure> {
        panic!("the package removal must not run")
    }

    fn never_file(_: &Path) -> io::Result<()> {
        panic!("the file removal must not run")
    }

    #[test]
    fn disabling_both_removes_the_package_then_the_file() {
        let etc = temp_dir("disable-both");
        let usr = temp_dir("disable-both-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        official_file(&usr, "10-repository-multilib.conf", "multilib");
        another_repository(&usr);
        let mut packages = Vec::new();
        let mut files = Vec::new();
        let outcome = disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(true),
            &mut |package| {
                packages.push(package.to_owned());
                Ok(())
            },
            &mut |path| {
                files.push(path.to_path_buf());
                fs::remove_file(path)
            },
        )
        .expect("disabled");
        assert_eq!(
            outcome,
            DisableOutcome {
                package_removed: true,
                file_removed: true
            }
        );
        assert_eq!(packages, ["void-repo-multilib"]);
        assert_eq!(files, [etc.join("10-repository-multilib.conf")]);
        assert!(!etc.join("10-repository-multilib.conf").exists());
    }

    #[test]
    fn disabling_an_override_only_removes_the_file() {
        let etc = temp_dir("disable-override");
        let usr = temp_dir("disable-override-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        another_repository(&usr);
        let outcome = disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut |path| fs::remove_file(path),
        )
        .expect("disabled");
        assert_eq!(
            outcome,
            DisableOutcome {
                package_removed: false,
                file_removed: true
            }
        );
        assert!(!etc.join("10-repository-multilib.conf").exists());
    }

    #[test]
    fn disabling_a_package_only_removes_the_package() {
        let etc = temp_dir("disable-package");
        let usr = temp_dir("disable-package-usr");
        official_file(&usr, "10-repository-multilib.conf", "multilib");
        another_repository(&etc);
        let mut packages = Vec::new();
        let outcome = disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(true),
            &mut |package| {
                packages.push(package.to_owned());
                Ok(())
            },
            &mut never_file,
        )
        .expect("disabled");
        assert_eq!(
            outcome,
            DisableOutcome {
                package_removed: true,
                file_removed: false
            }
        );
        assert_eq!(packages, ["void-repo-multilib"]);
    }

    #[test]
    fn disabling_nothing_is_already_done() {
        let etc = temp_dir("disable-none");
        let usr = temp_dir("disable-none-usr");
        let outcome = disable_official(
            "debug",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut never_file,
        )
        .expect("already disabled");
        assert_eq!(
            outcome,
            DisableOutcome {
                package_removed: false,
                file_removed: false
            }
        );
    }

    #[test]
    fn a_wrong_repository_in_the_override_is_refused_before_anything_runs() {
        let etc = temp_dir("disable-wrong");
        let usr = temp_dir("disable-wrong-usr");
        official_file(&etc, "10-repository-multilib.conf", "nonfree");
        assert_eq!(
            disable_official(
                "multilib",
                &etc,
                &usr,
                &official(),
                &mut never_installed,
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::WrongRepository)
        );
        assert!(etc.join("10-repository-multilib.conf").exists());
    }

    #[test]
    fn an_unknown_id_is_refused_before_anything_runs() {
        let etc = temp_dir("disable-unknown");
        let usr = temp_dir("disable-unknown-usr");
        for id in ["", "void-repo-multilib", "../multilib", "MULTILIB"] {
            assert_eq!(
                disable_official(
                    id,
                    &etc,
                    &usr,
                    &official(),
                    &mut never_installed,
                    &mut never_removed,
                    &mut never_file,
                ),
                Err(DisableError::UnknownExtra),
                "{id}"
            );
        }
    }

    #[test]
    fn a_symlink_override_is_refused_before_anything_runs() {
        let etc = temp_dir("disable-symlink");
        let usr = temp_dir("disable-symlink-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        std::os::unix::fs::symlink(
            etc.join("10-repository-multilib.conf"),
            etc.join("20-repository-debug.conf"),
        )
        .expect("link");
        assert_eq!(
            disable_official(
                "debug",
                &etc,
                &usr,
                &official(),
                &mut never_installed,
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::NotManaged)
        );
    }

    #[test]
    fn a_package_removal_failure_keeps_the_override() {
        let etc = temp_dir("disable-package-fails");
        let usr = temp_dir("disable-package-fails-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        another_repository(&usr);
        let failure = PackageFailure {
            code: Some(2),
            detail: String::from("package database is locked"),
        };
        assert_eq!(
            disable_official(
                "multilib",
                &etc,
                &usr,
                &official(),
                &mut |_| Ok(true),
                &mut |_| Err(failure.clone()),
                &mut never_file,
            ),
            Err(DisableError::PackageFailed(failure))
        );
        assert!(etc.join("10-repository-multilib.conf").exists());
    }

    #[test]
    fn a_file_removal_failure_reports_the_package_was_removed() {
        let etc = temp_dir("disable-file-fails");
        let usr = temp_dir("disable-file-fails-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        another_repository(&usr);
        match disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(true),
            &mut |_| Ok(()),
            &mut |_| Err(io::Error::other("read-only")),
        ) {
            Err(DisableError::FileFailed(detail)) => {
                assert!(detail.contains("read-only"), "{detail}");
            }
            other => panic!("expected a file failure, got {other:?}"),
        }
        assert!(etc.join("10-repository-multilib.conf").exists());
    }

    #[test]
    fn a_missing_file_at_removal_time_is_success() {
        let etc = temp_dir("disable-file-gone");
        let usr = temp_dir("disable-file-gone-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        another_repository(&usr);
        let outcome = disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(true),
            &mut |_| Ok(()),
            &mut |_| Err(io::Error::from(io::ErrorKind::NotFound)),
        )
        .expect("the target is gone");
        assert_eq!(
            outcome,
            DisableOutcome {
                package_removed: true,
                file_removed: false
            }
        );
    }

    #[test]
    fn a_package_query_failure_stops_before_any_change() {
        let etc = temp_dir("disable-query-fails");
        let usr = temp_dir("disable-query-fails-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        assert_eq!(
            disable_official(
                "multilib",
                &etc,
                &usr,
                &official(),
                &mut |_| Err(String::from("pkgdb is unreadable")),
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::PackageStateUnknown(String::from(
                "pkgdb is unreadable"
            )))
        );
        assert!(etc.join("10-repository-multilib.conf").exists());
    }

    #[test]
    fn the_last_repository_is_kept_when_both_targets_go() {
        let etc = temp_dir("disable-last-both");
        let usr = temp_dir("disable-last-both-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        official_file(&usr, "10-repository-multilib.conf", "multilib");
        assert_eq!(
            disable_official(
                "multilib",
                &etc,
                &usr,
                &official(),
                &mut |_| Ok(true),
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::LastRepository)
        );
    }

    #[test]
    fn the_last_repository_is_kept_for_an_override_only() {
        let etc = temp_dir("disable-last-override");
        let usr = temp_dir("disable-last-override-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        assert_eq!(
            disable_official(
                "multilib",
                &etc,
                &usr,
                &official(),
                &mut |_| Ok(false),
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::LastRepository)
        );
    }

    #[test]
    fn a_third_party_override_is_refused_before_any_side_effect() {
        for (id, tail) in [("debug", "debug"), ("nonfree", "nonfree")] {
            let etc = temp_dir("disable-third-party");
            let usr = temp_dir("disable-third-party-usr");
            let file = crate::official_repo::official(id).expect("mapping").file;
            fs::write(
                etc.join(file),
                format!("repository=https://vendor.example/current/{tail}\n"),
            )
            .expect("write");
            assert_eq!(
                disable_official(
                    id,
                    &etc,
                    &usr,
                    &official(),
                    &mut never_installed,
                    &mut never_removed,
                    &mut never_file,
                ),
                Err(DisableError::WrongRepository),
                "{id}"
            );
            assert!(etc.join(file).exists(), "{id}");
        }
    }

    #[test]
    fn a_third_party_override_is_not_deleted() {
        for (id, tail) in [("debug", "debug"), ("nonfree", "nonfree")] {
            let etc = temp_dir("disable-third-party-delete");
            let usr = temp_dir("disable-third-party-delete-usr");
            let file = crate::official_repo::official(id).expect("mapping").file;
            another_repository(&usr);
            fs::write(
                etc.join(file),
                format!("repository=https://vendor.example/current/{tail}\n"),
            )
            .expect("write");
            let result = disable_official(
                id,
                &etc,
                &usr,
                &official(),
                &mut |_| Ok(false),
                &mut never_removed,
                &mut |path| fs::remove_file(path),
            );
            assert_eq!(result, Err(DisableError::WrongRepository), "{id}");
            assert!(etc.join(file).exists(), "{id}");
        }
    }

    #[test]
    fn lookalike_official_hosts_and_paths_are_refused() {
        for url in [
            "https://repo-fi.voidlinux.org.evil/current/debug",
            "https://repo-fi.voidlinux.org/void/current/debug",
            "https://repo-fi.voidlinux.org/current/debug/",
        ] {
            let etc = temp_dir("disable-lookalike");
            let usr = temp_dir("disable-lookalike-usr");
            fs::write(
                etc.join("20-repository-debug.conf"),
                format!("repository={url}\n"),
            )
            .expect("write");
            assert_eq!(
                disable_official(
                    "debug",
                    &etc,
                    &usr,
                    &official(),
                    &mut never_installed,
                    &mut never_removed,
                    &mut never_file,
                ),
                Err(DisableError::WrongRepository),
                "{url}"
            );
            assert!(etc.join("20-repository-debug.conf").exists(), "{url}");
        }
    }

    #[test]
    fn an_official_base_with_the_wrong_tail_is_refused() {
        for (id, file, url) in [
            (
                "multilib",
                "10-repository-multilib.conf",
                "https://repo-fi.voidlinux.org/current/nonfree",
            ),
            (
                "debug",
                "20-repository-debug.conf",
                "https://repo-fi.voidlinux.org/current",
            ),
        ] {
            let etc = temp_dir("disable-wrong-tail");
            let usr = temp_dir("disable-wrong-tail-usr");
            fs::write(etc.join(file), format!("repository={url}\n")).expect("write");
            assert_eq!(
                disable_official(
                    id,
                    &etc,
                    &usr,
                    &official(),
                    &mut never_installed,
                    &mut never_removed,
                    &mut never_file,
                ),
                Err(DisableError::WrongRepository),
                "{id}"
            );
            assert!(etc.join(file).exists(), "{id}");
        }
    }

    #[test]
    fn the_exact_official_base_and_tail_is_accepted() {
        let etc = temp_dir("disable-official");
        let usr = temp_dir("disable-official-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        another_repository(&usr);
        let outcome = disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut |path| fs::remove_file(path),
        )
        .expect("official target");
        assert!(outcome.file_removed);
        assert!(!etc.join("10-repository-multilib.conf").exists());
    }

    #[test]
    fn a_comment_only_admin_file_masks_the_packaged_repository() {
        let etc = temp_dir("disable-masked");
        let usr = temp_dir("disable-masked-usr");
        fs::write(
            usr.join("00-repository-main.conf"),
            "repository=https://repo-fi.voidlinux.org/current\n",
        )
        .expect("write");
        fs::write(
            etc.join("00-repository-main.conf"),
            "# masks packaged main\n",
        )
        .expect("write");
        official_file(&etc, "20-repository-debug.conf", "debug");
        assert_eq!(
            disable_official(
                "debug",
                &etc,
                &usr,
                &official(),
                &mut |_| Ok(false),
                &mut never_removed,
                &mut |path| fs::remove_file(path),
            ),
            Err(DisableError::LastRepository)
        );
        assert!(etc.join("20-repository-debug.conf").exists());
    }

    #[test]
    fn the_effective_count_uses_admin_precedence() {
        let etc = temp_dir("disable-precedence");
        let usr = temp_dir("disable-precedence-usr");
        fs::write(
            usr.join("00-repository-main.conf"),
            "repository=https://repo-fi.voidlinux.org/current\n",
        )
        .expect("write");
        fs::write(
            etc.join("00-repository-main.conf"),
            "repository=https://repo-de.voidlinux.org/current\n",
        )
        .expect("write");
        assert_eq!(
            repositories_after(&etc, &usr, "20-repository-debug.conf", false, false)
                .expect("count"),
            1
        );
    }

    #[test]
    fn both_target_files_disappearing_is_refused() {
        let etc = temp_dir("disable-both-last");
        let usr = temp_dir("disable-both-last-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        official_file(&usr, "10-repository-multilib.conf", "multilib");
        assert_eq!(
            repositories_after(&etc, &usr, "10-repository-multilib.conf", true, true)
                .expect("count"),
            0
        );
        assert_eq!(
            disable_official(
                "multilib",
                &etc,
                &usr,
                &official(),
                &mut |_| Ok(true),
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::LastRepository)
        );
    }

    #[test]
    fn a_packaged_file_becoming_visible_counts() {
        let etc = temp_dir("disable-visible");
        let usr = temp_dir("disable-visible-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        official_file(&usr, "10-repository-multilib.conf", "multilib");
        assert_eq!(
            repositories_after(&etc, &usr, "10-repository-multilib.conf", false, true)
                .expect("count"),
            1
        );
    }

    #[test]
    fn a_visible_packaged_file_allows_the_override_removal() {
        let etc = temp_dir("disable-visible-allow");
        let usr = temp_dir("disable-visible-allow-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        official_file(&usr, "10-repository-multilib.conf", "multilib");
        let outcome = disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut |path| fs::remove_file(path),
        )
        .expect("packaged file remains");
        assert!(outcome.file_removed);
        assert!(!etc.join("10-repository-multilib.conf").exists());
    }

    #[test]
    fn a_symlink_effective_file_refuses_before_modification() {
        let etc = temp_dir("disable-symlink-config");
        let usr = temp_dir("disable-symlink-config-usr");
        official_file(&etc, "20-repository-debug.conf", "debug");
        fs::write(
            usr.join("real.conf"),
            "repository=https://repo-fi.voidlinux.org/current\n",
        )
        .expect("write");
        std::os::unix::fs::symlink(usr.join("real.conf"), etc.join("00-repository-main.conf"))
            .expect("link");
        assert!(matches!(
            disable_official(
                "debug",
                &etc,
                &usr,
                &official(),
                &mut |_| Ok(false),
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::ConfigUnavailable(_))
        ));
        assert!(etc.join("20-repository-debug.conf").exists());
    }

    #[test]
    fn a_non_utf8_effective_file_refuses_before_modification() {
        let etc = temp_dir("disable-non-utf8");
        let usr = temp_dir("disable-non-utf8-usr");
        official_file(&etc, "20-repository-debug.conf", "debug");
        fs::write(etc.join("00-repository-main.conf"), [0xff, 0xfe]).expect("write");
        assert!(matches!(
            disable_official(
                "debug",
                &etc,
                &usr,
                &official(),
                &mut |_| Ok(false),
                &mut never_removed,
                &mut never_file,
            ),
            Err(DisableError::ConfigUnavailable(_))
        ));
        assert!(etc.join("20-repository-debug.conf").exists());
    }

    #[test]
    fn every_disable_error_has_its_own_code_and_key() {
        let cases = [
            (DisableError::UnknownExtra, 9, "errorRepoUnknownExtra"),
            (DisableError::NotManaged, 4, "errorRepoNotManaged"),
            (DisableError::WrongRepository, 10, "errorRepoWrongTarget"),
            (DisableError::LastRepository, 7, "errorRepoLast"),
            (DisableError::Io, 5, "errorRepoDisableIo"),
            (
                DisableError::PackageStateUnknown(String::from("query failed")),
                11,
                "errorRepoPackageQuery",
            ),
            (
                DisableError::PackageFailed(PackageFailure {
                    code: Some(2),
                    detail: String::from("remove failed"),
                }),
                12,
                "errorRepoPackageRemove",
            ),
            (
                DisableError::FileFailed(String::from("file failed")),
                13,
                "errorRepoFileRemove",
            ),
            (
                DisableError::CatalogueUnavailable(String::from("catalogue failed")),
                14,
                "errorRepoCatalogue",
            ),
            (
                DisableError::ConfigUnavailable(String::from("config failed")),
                15,
                "errorRepoConfig",
            ),
        ];
        for (error, code, key) in cases {
            assert_eq!(error.code(), code, "{key}");
            assert_eq!(error.key(), key);
            assert!(!error.detail().is_empty(), "{key}");
        }
    }

    #[test]
    fn another_repository_allows_the_removal() {
        let etc = temp_dir("disable-other");
        let usr = temp_dir("disable-other-usr");
        official_file(&etc, "10-repository-multilib.conf", "multilib");
        official_file(&etc, "00-repository-main.conf", "");
        let outcome = disable_official(
            "multilib",
            &etc,
            &usr,
            &official(),
            &mut |_| Ok(false),
            &mut never_removed,
            &mut |path| fs::remove_file(path),
        )
        .expect("disabled");
        assert!(outcome.file_removed);
    }
}
