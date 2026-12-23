// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Repository file add and remove.

use std::collections::BTreeSet;
use std::fs;
use std::io;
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

mod repos;

#[cfg(test)]
use repos::MAX_SLUG;
use repos::is_one_repository;
pub use repos::{
    AddOutcome, AddSyncError, add, add_tracked, add_with_sync, add_with_sync_using, check_url,
    content, file_name, remove, remove_keeping,
};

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
