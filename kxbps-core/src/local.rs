// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Staging local binary packages in a private repository under the state dir.
//!
//! xbps installs a package by name from a repository, never by file path, so a
//! `.xbps` is copied into `local-repo` and indexed with `xbps-rindex` first.

use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One staged binary package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPackage {
    /// The package name xbps installs by.
    pub name: String,
    /// The full `<name>-<version>_<revision>` xbps package version.
    pub pkgver: String,
    /// The copied file inside the local repository.
    pub file: PathBuf,
}

/// Why a file could not be staged or discarded.
#[derive(Debug)]
pub enum LocalError {
    /// The source path does not exist.
    Missing(PathBuf),
    /// The source path is not a regular file.
    NotFile(PathBuf),
    /// The file name is not an xbps binary package name.
    BadName(String),
    /// A filesystem operation failed.
    Io(PathBuf, io::Error),
}

impl fmt::Display for LocalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(f, "local package not found: {}", path.display()),
            Self::NotFile(path) => write!(f, "local package is not a file: {}", path.display()),
            Self::BadName(name) => write!(f, "not a binary package file name: {name}"),
            Self::Io(path, error) => write!(f, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for LocalError {}

/// Parses `<name>-<version>_<revision>.<arch>.xbps` into name and pkgver.
///
/// The architecture may contain hyphens (`x86_64-musl`), so the split is made
/// at the last dot before `.xbps` and then at the last hyphen before it.
pub fn parse_binpkg_file_name(file_name: &str) -> Option<(String, String)> {
    let stem = file_name.strip_suffix(".xbps")?;
    let (pkgver, arch) = stem.rsplit_once('.')?;
    if pkgver.is_empty() || arch.is_empty() {
        return None;
    }
    let (name, version) = pkgver.rsplit_once('-')?;
    if name.is_empty() || version.is_empty() {
        return None;
    }
    let (_, revision) = version.rsplit_once('_')?;
    if revision.is_empty() || !revision.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((name.to_owned(), pkgver.to_owned()))
}

/// The private repository directory under the application state directory.
pub fn local_repo_dir(store_dir: &Path) -> PathBuf {
    store_dir.join("local-repo")
}

/// Validates `source` as a binary package without copying it.
pub fn inspect(source: &Path) -> Result<LocalPackage, LocalError> {
    let metadata = fs::metadata(source).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            LocalError::Missing(source.to_path_buf())
        } else {
            LocalError::Io(source.to_path_buf(), error)
        }
    })?;
    if !metadata.is_file() {
        return Err(LocalError::NotFile(source.to_path_buf()));
    }
    let file_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| LocalError::BadName(source.display().to_string()))?;
    let (name, pkgver) = parse_binpkg_file_name(file_name)
        .ok_or_else(|| LocalError::BadName(file_name.to_owned()))?;
    Ok(LocalPackage {
        name,
        pkgver,
        file: source.to_path_buf(),
    })
}

/// Copies `source` into the private repository, creating it if needed.
pub fn stage(store_dir: &Path, source: &Path) -> Result<LocalPackage, LocalError> {
    let inspected = inspect(source)?;
    let repo_dir = local_repo_dir(store_dir);
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&repo_dir)
        .map_err(|error| LocalError::Io(repo_dir.clone(), error))?;
    let file_name = inspected
        .file
        .file_name()
        .ok_or_else(|| LocalError::BadName(inspected.file.display().to_string()))?
        .to_owned();
    let file = repo_dir.join(file_name);
    // A queue written by an older build named the copy itself as its source;
    // copying a file onto itself would truncate it.
    if fs::canonicalize(source).ok() == fs::canonicalize(&file).ok() {
        return Ok(LocalPackage { file, ..inspected });
    }
    fs::copy(source, &file).map_err(|error| LocalError::Io(file.clone(), error))?;

    Ok(LocalPackage { file, ..inspected })
}

/// A private temporary directory for one dry run.
///
/// The plan has to show the packages before anything is copied, so it reads
/// links to the user's files; the directory lives only for the dry run.
pub fn plan_repo_dir() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    base.join(format!("kxbps-plan-{}-{unique}", std::process::id()))
}

/// Links `source` into `dir` under its own file name.
///
/// A link is enough for `xbps-rindex` and the dry run to read the package, so
/// nothing is copied before the user approves the transaction.
pub fn link(source: &Path, dir: &Path) -> Result<LocalPackage, LocalError> {
    let inspected = inspect(source)?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|error| LocalError::Io(dir.to_path_buf(), error))?;
    let file_name = inspected
        .file
        .file_name()
        .ok_or_else(|| LocalError::BadName(inspected.file.display().to_string()))?
        .to_owned();
    let file = dir.join(file_name);
    let target =
        fs::canonicalize(source).map_err(|error| LocalError::Io(source.to_path_buf(), error))?;
    std::os::unix::fs::symlink(&target, &file)
        .map_err(|error| LocalError::Io(file.clone(), error))?;

    Ok(LocalPackage { file, ..inspected })
}

/// The argv that adds one staged file to the repository index.
pub fn index_argv(file: &Path) -> Vec<String> {
    vec![
        "xbps-rindex".to_owned(),
        "-a".to_owned(),
        file.display().to_string(),
    ]
}

/// The argv that drops missing files from the repository index.
pub fn clean_argv(dir: &Path) -> Vec<String> {
    vec![
        "xbps-rindex".to_owned(),
        "-c".to_owned(),
        dir.display().to_string(),
    ]
}

/// Removes every staged file of `pkgver`, whatever its architecture.
pub fn discard(repo_dir: &Path, pkgver: &str) -> Result<(), LocalError> {
    let entries = match fs::read_dir(repo_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(LocalError::Io(repo_dir.to_path_buf(), error)),
    };
    for entry in entries {
        let entry = entry.map_err(|error| LocalError::Io(repo_dir.to_path_buf(), error))?;
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if parse_binpkg_file_name(file_name).is_some_and(|(_, found)| found == pkgver) {
            fs::remove_file(&path).map_err(|error| LocalError::Io(path, error))?;
        }
    }
    Ok(())
}

/// Every staged file in `repo_dir`, sorted by package name and pkgver.
pub fn staged_packages(repo_dir: &Path) -> Vec<LocalPackage> {
    let Ok(entries) = fs::read_dir(repo_dir) else {
        return Vec::new();
    };
    let mut packages = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file_name = entry.file_name().into_string().ok()?;
            let (name, pkgver) = parse_binpkg_file_name(&file_name)?;
            Some(LocalPackage {
                name,
                pkgver,
                file: entry.path(),
            })
        })
        .collect::<Vec<_>>();
    packages.sort_by(|left, right| (&left.name, &left.pkgver).cmp(&(&right.name, &right.pkgver)));
    packages
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::test_support::TempDir;

    fn write_package(dir: &Path, file_name: &str) -> PathBuf {
        let path = dir.join(file_name);
        fs::write(&path, b"xbps").expect("write package");
        path
    }

    #[test]
    fn parse_binpkg_file_name_handles_x86_64() {
        assert_eq!(
            parse_binpkg_file_name("ark-24.02.2_1.x86_64.xbps"),
            Some(("ark".to_owned(), "ark-24.02.2_1".to_owned()))
        );
    }

    #[test]
    fn parse_binpkg_file_name_handles_noarch() {
        assert_eq!(
            parse_binpkg_file_name("hicolor-icon-theme-0.17_1.noarch.xbps"),
            Some((
                "hicolor-icon-theme".to_owned(),
                "hicolor-icon-theme-0.17_1".to_owned()
            ))
        );
    }

    #[test]
    fn parse_binpkg_file_name_handles_musl_arch() {
        assert_eq!(
            parse_binpkg_file_name("musl-utils-1.2.5_1.x86_64-musl.xbps"),
            Some(("musl-utils".to_owned(), "musl-utils-1.2.5_1".to_owned()))
        );
    }

    #[test]
    fn parse_binpkg_file_name_handles_hyphenated_name() {
        assert_eq!(
            parse_binpkg_file_name("python3-yaml-6.0.2_1.x86_64.xbps"),
            Some(("python3-yaml".to_owned(), "python3-yaml-6.0.2_1".to_owned()))
        );
    }

    #[test]
    fn parse_binpkg_file_name_rejects_bad_names() {
        for name in [
            "",
            "foo",
            "foo.xbps",
            "foo-1.0_1",
            "foo-1.0_1.x86_64.deb",
            "foo_1.x86_64.xbps",
            "foo-1.0.x86_64.xbps",
            "foo-1.0_x.x86_64.xbps",
            "foo-1.0_1..x86_64.xbps",
            "foo-1.0_1..xbps",
        ] {
            assert_eq!(parse_binpkg_file_name(name), None, "name: {name}");
        }
    }

    #[test]
    fn local_repo_dir_is_under_store_dir() {
        assert_eq!(
            local_repo_dir(Path::new("/state/kxbps")),
            PathBuf::from("/state/kxbps/local-repo")
        );
    }

    #[test]
    fn stage_copies_file_and_creates_private_repo_dir() {
        let store = TempDir::new("local-stage");
        let source = store.path().join("ark-24.02.2_1.x86_64.xbps");
        write_package(store.path(), "ark-24.02.2_1.x86_64.xbps");

        let staged = stage(store.path(), &source).expect("stage package");

        assert_eq!(staged.name, "ark");
        assert_eq!(staged.pkgver, "ark-24.02.2_1");
        assert_eq!(
            staged.file,
            local_repo_dir(store.path()).join("ark-24.02.2_1.x86_64.xbps")
        );
        assert_eq!(fs::read(&staged.file).expect("read staged"), b"xbps");
        let mode = fs::metadata(local_repo_dir(store.path()))
            .expect("repo dir")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn stage_rejects_missing_file() {
        let store = TempDir::new("local-missing");
        let error = stage(store.path(), &store.path().join("absent-1_1.noarch.xbps"))
            .expect_err("missing file");
        assert!(matches!(error, LocalError::Missing(_)), "{error}");
    }

    #[test]
    fn stage_rejects_a_directory() {
        let store = TempDir::new("local-directory");
        let error = stage(store.path(), store.path()).expect_err("directory");
        assert!(matches!(error, LocalError::NotFile(_)), "{error}");
    }

    #[test]
    fn stage_rejects_wrong_extension() {
        let store = TempDir::new("local-extension");
        let source = write_package(store.path(), "ark-24.02.2_1.x86_64.deb");
        let error = stage(store.path(), &source).expect_err("wrong extension");
        assert!(matches!(error, LocalError::BadName(_)), "{error}");
    }

    #[test]
    fn argv_helpers_name_rindex_modes() {
        assert_eq!(
            index_argv(Path::new("/state/local-repo/ark-1_1.x86_64.xbps")),
            ["xbps-rindex", "-a", "/state/local-repo/ark-1_1.x86_64.xbps"]
        );
        assert_eq!(
            clean_argv(Path::new("/state/local-repo")),
            ["xbps-rindex", "-c", "/state/local-repo"]
        );
    }

    #[test]
    fn discard_removes_only_named_pkgver() {
        let store = TempDir::new("local-discard");
        let repo = local_repo_dir(store.path());
        fs::create_dir_all(&repo).expect("repo dir");
        write_package(&repo, "ark-24.02.2_1.x86_64.xbps");
        write_package(&repo, "ark-24.02.2_1.noarch.xbps");
        write_package(&repo, "vim-9.1.0_1.x86_64.xbps");

        discard(&repo, "ark-24.02.2_1").expect("discard");

        assert!(!repo.join("ark-24.02.2_1.x86_64.xbps").exists());
        assert!(!repo.join("ark-24.02.2_1.noarch.xbps").exists());
        assert!(repo.join("vim-9.1.0_1.x86_64.xbps").exists());
    }

    #[test]
    fn discard_accepts_a_missing_repo_dir() {
        let store = TempDir::new("local-discard-missing");
        discard(&local_repo_dir(store.path()), "ark-1_1").expect("missing repo");
    }

    #[test]
    fn staged_packages_lists_name_pkgver_and_file() {
        let store = TempDir::new("local-packages");
        let repo = local_repo_dir(store.path());
        fs::create_dir_all(&repo).expect("repo dir");
        write_package(&repo, "vim-9.1.0_1.x86_64.xbps");
        write_package(&repo, "notes.txt");

        assert_eq!(
            staged_packages(&repo),
            vec![LocalPackage {
                name: "vim".to_owned(),
                pkgver: "vim-9.1.0_1".to_owned(),
                file: repo.join("vim-9.1.0_1.x86_64.xbps"),
            }]
        );
    }

    #[test]
    fn stage_accepts_a_source_already_in_the_repository() {
        let store = TempDir::new("local-stage-again");
        let repo = local_repo_dir(store.path());
        fs::create_dir_all(&repo).expect("repo dir");
        let source = write_package(&repo, "ark-24.02.2_1.x86_64.xbps");

        let staged = stage(store.path(), &source).expect("stage package");

        assert_eq!(staged.file, source);
        assert_eq!(fs::read(&source).expect("read staged"), b"xbps");
    }

    #[test]
    fn link_points_at_the_source_without_copying_it() {
        let store = TempDir::new("local-link");
        let source = write_package(store.path(), "ark-24.02.2_1.x86_64.xbps");
        let plan = store.path().join("plan-repo");

        let linked = link(&source, &plan).expect("link package");

        assert_eq!(linked.name, "ark");
        assert_eq!(linked.file, plan.join("ark-24.02.2_1.x86_64.xbps"));
        let target = fs::read_link(&linked.file).expect("read link");
        assert_eq!(target, fs::canonicalize(&source).expect("canonical source"));
    }

    #[test]
    fn plan_repo_dir_is_a_private_name_under_the_runtime_dir() {
        let dir = plan_repo_dir();
        let name = dir
            .file_name()
            .and_then(|name| name.to_str())
            .expect("directory name");
        assert!(name.starts_with("kxbps-plan-"), "{name}");
    }
}
