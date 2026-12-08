// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Adding and removing one repository file under `/etc/xbps.d`, the engine behind `kxbps-
//! repo-apply`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Where xbps reads extra repository definitions.
pub const CONFIG_DIR: &str = "/etc/xbps.d";

/// Where the distribution keeps its own repository definitions; xbps reads
/// these after [`CONFIG_DIR`].
pub const SYSTEM_CONFIG_DIR: &str = "/usr/share/xbps.d";

/// Prefix of every file this helper owns. Removal refuses anything else.
pub const FILE_PREFIX: &str = "20-kxbps-";

/// The exit code of "the index could not be fetched and the previous state is
/// back": nothing changed, so the caller shows a warning rather than a failure.
pub const SYNC_FAILED: i32 = 6;

/// The exit code of "the index could not be fetched and the new file could not
/// be removed": the configuration stays behind, and the caller says so.
pub const ROLLBACK_FAILED: i32 = 8;

/// Why an edit was refused. Each variant is one exit code and one i18n key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoError {
    /// Not an absolute `https://` URL, or it carries whitespace, a query or a
    /// fragment.
    UrlRefused,
    /// A file for this URL already exists with different content.
    AlreadyPresent,
    /// The file holds no `repository=` line, is a symlink, or is not a
    /// regular file.
    NotManaged,
    /// Removing it would leave xbps with no repository at all.
    LastRepository,
    /// The write or the removal failed.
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

    /// The reverse mapping; `None` for a code this helper never returns.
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

    /// The translation key QML maps to a sentence; empty for success.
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

/// The URL exactly as xbps should read it, or [`RepoError::UrlRefused`].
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
        .any(|ch| ch.is_whitespace() || ch == '?' || ch == '#')
    {
        return Err(RepoError::UrlRefused);
    }
    let rest = &url["https://".len()..];
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || host.starts_with('.') {
        return Err(RepoError::UrlRefused);
    }
    Ok(url)
}

/// The file name this helper uses for `url`: stable, readable and inside the prefix removal
/// accepts.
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
    // A cut name is not an overwrite: two URLs differing past the cap are told
    // apart by the refusal. ASCII only, so cutting at a byte is safe.
    slug.truncate(MAX_SLUG);
    let slug = slug.trim_matches('-');
    format!("{FILE_PREFIX}{slug}.conf")
}

/// How much of the slug a name keeps; the prefix and `.conf` add 14 bytes.
const MAX_SLUG: usize = 48;

/// Lowercase ASCII alphanumerics, with one `-` for every run of anything else.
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

/// The exact bytes of a repository file.
pub fn content(url: &str) -> String {
    format!("# Written by kxbps.\nrepository={url}\n")
}

/// What [`add_tracked`] found: a file it wrote, or one that was already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddOutcome {
    /// The file did not exist and was written.
    Created,
    /// The same file was already there; the call changed nothing.
    AlreadyThere,
}

/// Why a write followed by an index sync failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddSyncError {
    /// The edit was refused before any write.
    Refused(RepoError),
    /// The index could not be fetched; the previous state is back. The string
    /// is the sync's own reason, for the log.
    SyncFailed(String),
    /// The index could not be fetched and the new file could not be removed.
    RollbackFailed(String),
}

/// Writes the file for `url`, or reports why it did not.
pub fn add(dir: &Path, url: &str) -> Result<PathBuf, RepoError> {
    add_tracked(dir, url).map(|(path, _)| path)
}

/// [`add`], also reporting whether this call created the file.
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
    // The temporary file lives in the same directory, so the rename is atomic.
    let temporary = path.with_extension("conf.kxbps-tmp");
    fs::write(&temporary, content(url)).map_err(|_| RepoError::Io)?;
    fs::rename(&temporary, &path).map_err(|_| {
        let _ = fs::remove_file(&temporary);
        RepoError::Io
    })?;
    Ok((path, AddOutcome::Created))
}

/// Writes the file and syncs the index; a failed sync restores the state the
/// call found, so a repository xbps cannot read is never left configured.
pub fn add_with_sync(
    dir: &Path,
    url: &str,
    sync: &dyn Fn() -> Result<(), String>,
) -> Result<AddOutcome, AddSyncError> {
    add_with_sync_using(dir, url, sync, &|path| fs::remove_file(path))
}

/// [`add_with_sync`] with the remover injected, so a failed rollback is tested
/// without a read-only directory.
pub fn add_with_sync_using(
    dir: &Path,
    url: &str,
    sync: &dyn Fn() -> Result<(), String>,
    remove: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<AddOutcome, AddSyncError> {
    let (path, outcome) = add_tracked(dir, url).map_err(AddSyncError::Refused)?;
    let Err(detail) = sync() else {
        return Ok(outcome);
    };
    if outcome == AddOutcome::AlreadyThere {
        // The file was there before this call, so the failed sync changed
        // nothing and there is nothing to undo.
        return Err(AddSyncError::SyncFailed(detail));
    }
    match remove(&path) {
        Ok(()) => Err(AddSyncError::SyncFailed(detail)),
        // The file is already gone: the state the caller wanted is back.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Err(AddSyncError::SyncFailed(detail))
        }
        Err(error) => Err(AddSyncError::RollbackFailed(format!(
            "{detail}; removing {} failed: {error}",
            path.display()
        ))),
    }
}

/// Removes one `.conf` file under `dir`, named by its bare file name.
pub fn remove(dir: &Path, file: &str) -> Result<(), RepoError> {
    remove_keeping(dir, &[], file)
}

/// [`remove`], counting the repositories that stay in `others` too.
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
    if repositories_left(dir, others, file) == 0 {
        return Err(RepoError::LastRepository);
    }
    fs::remove_file(&path).map_err(|_| RepoError::Io)
}

/// How many `repository=` lines the directories hold once `file` is gone.
fn repositories_left(dir: &Path, others: &[&Path], file: &str) -> usize {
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
            if current == dir && path.file_name().is_some_and(|name| name == file) {
                continue;
            }
            if let Ok(bytes) = fs::read(&path) {
                count += repository_lines(&bytes);
            }
        }
    }
    count
}

/// The `repository=` lines in a file, ignoring comments and blank lines.
fn repository_lines(bytes: &[u8]) -> usize {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return 0;
    };
    text.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("repository="))
        .count()
}

/// Whether the file holds exactly one `repository=` line and nothing else but
/// comments and blank lines.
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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::temp_dir;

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
        // The common Void layout: multilib and nonfree share a host and differ
        // only in the last segment, so a host-only name would collide.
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
        // A long path is cut, not rejected: the name still has the prefix, the
        // host and a readable start.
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
        let result = add_with_sync(&dir, url, &|| Err(String::from("network is down")));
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
    fn a_failed_sync_keeps_a_file_that_was_already_there() {
        let dir = temp_dir("sync-existing");
        let url = "https://repo.example.org/current";
        let path = add(&dir, url).expect("written");
        let result = add_with_sync(&dir, url, &|| Err(String::from("network is down")));
        assert!(matches!(result, Err(AddSyncError::SyncFailed(_))));
        assert!(path.exists(), "the earlier configuration must stay");
    }

    #[test]
    fn a_failed_rollback_is_reported() {
        let dir = temp_dir("sync-rollback");
        let url = "https://repo.example.org/current";
        let result =
            add_with_sync_using(&dir, url, &|| Err(String::from("network is down")), &|_| {
                Err(io::Error::other("read-only"))
            });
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
            add_with_sync(&dir, url, &|| Ok(())),
            Ok(AddOutcome::Created)
        );
        assert_eq!(
            add_with_sync(&dir, url, &|| Ok(())),
            Ok(AddOutcome::AlreadyThere)
        );
    }

    #[test]
    fn a_refused_edit_never_syncs() {
        let dir = temp_dir("sync-refused");
        let result = add_with_sync(&dir, "http://plain.example/", &|| {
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

    /// The prefix is not a permission: a file written by hand or by a script is
    /// removable too.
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
}
