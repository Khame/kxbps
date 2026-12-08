// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The system half of the mirror view: what xbps actually uses.
//
// Everything here is a plain function over values — the config file's text, the
// `xbps-query -L` listing and the `.conf` files — so the rules behind
// `systemMirror`, `systemRepos` and `pending` are testable without a QObject, a
// GUI or root. The backend only reads, starts the worker and stores the result.

use std::path::Path;

use kxbps_core::mirror_config::{
    ConfigError, SYSTEM_DEFAULT_PATH, SystemConfig, read_config_with_default,
};
use kxbps_core::repository_edit::SYSTEM_CONFIG_DIR;
use kxbps_core::xbps::{XbpsError, parse_repos};
use serde::{Deserialize, Serialize};

use crate::repo_extras::RepoExtra;
use crate::xbps_runner::{READ_TIMEOUT_MS, run};
use crate::xbps_snapshot::{Invoke, SharedInvoke};

/// The two directories xbps reads its repository files from, in its own order.
/// The paths come from the core, which writes into the first one.
pub const CONFIG_DIRS: &[&str] = &[
    kxbps_core::repository_edit::CONFIG_DIR,
    kxbps_core::repository_edit::SYSTEM_CONFIG_DIR,
];

/// The `systemRepos` wire value: a JSON array of
/// `{url, count, signed, file, system}`.
///
/// `file` is the bare name of the `.conf` file that defines the repository,
/// empty when no file names the URL; `system` says the file lives in
/// `/usr/share/xbps.d` and belongs to a package. The array is camelCase, like
/// every other snapshot that crosses a shim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemRepo {
    pub url: String,
    pub count: i64,
    pub signed: bool,
    pub file: String,
    pub system: bool,
}

/// Builds `systemRepos` from `xbps-query -L` and the config files.
///
/// The listing is the authority for what xbps uses and in what order; the files
/// only add the path that defines the URL, because `-L` prints URLs and not
/// paths. A URL no file claims keeps an empty `file` rather than an invented
/// one. A listing this version cannot read is an error, because a half-read
/// repository list is the one lie this layer must not tell.
pub fn repos_from_listing(
    listing: &str,
    files: &[(String, String)],
) -> Result<Vec<SystemRepo>, XbpsError> {
    let entries = parse_repos(listing)?;
    Ok(entries
        .into_iter()
        .map(|entry| {
            let needle = format!("repository={}", entry.url);
            let (file, system) = files
                .iter()
                .find(|(_, content)| content.lines().any(|line| line.trim() == needle))
                .map(|(path, _)| {
                    let name = std::path::Path::new(path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    (name, path.starts_with(SYSTEM_CONFIG_DIR))
                })
                .unwrap_or_default();
            SystemRepo {
                url: entry.url,
                count: entry.count,
                signed: entry.signed,
                file,
                system,
            }
        })
        .collect())
}

/// Which control a row of the repositories page carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoRowKind {
    /// An official repository, toggled by installing or removing its package.
    Extra,
    /// A file under `/etc/xbps.d`, removable through the helper.
    File,
    /// A file under `/usr/share/xbps.d`, owned by a package and read-only here.
    System,
}

/// One row of the repositories page.
///
/// The page shows one row per repository: an official extra stands for the row
/// its package writes, so the same URL never appears twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoRow {
    pub kind: RepoRowKind,
    /// The URL xbps resolved; empty for an extra that is not in use.
    pub url: String,
    /// The bare `.conf` file name; empty for an extra that is not in use.
    pub file: String,
    pub signed: bool,
    /// `signed`, `maybe`, `unsigned` or empty when xbps does not list it.
    pub signature: String,
    /// The extra's id; empty for a file row.
    pub extra_id: String,
    /// The package that installs the extra; empty for a file row.
    pub package: String,
    /// The extra is installed and xbps reads it.
    pub in_use: bool,
    /// The repository `00-repository-main.conf` names. It is never removed
    /// here: xbps without it installs nothing, and the mirror page changes it.
    pub main: bool,
    /// Removing it runs the repository helper, which may be missing.
    pub needs_helper: bool,
    /// Why the row carries no switch; empty when it may.
    pub blocked_key: String,
    /// The arguments of [`Self::blocked_key`], in `%1…` order.
    pub blocked_args: Vec<String>,
}

/// The rows of the repositories page: one per repository xbps reads, in its
/// own order, then the official extras that are not installed.
///
/// A package-owned repository keeps its row and carries the switch that stands
/// for its package, so the same URL never appears twice. A row whose URL is
/// [`SystemState::current_url`] is the main repository: it has no control at
/// all, because removing it leaves xbps with nothing to install from.
pub fn repo_rows_from(
    repos: &[SystemRepo],
    extras: &[RepoExtra],
    current_url: &str,
    listing: &str,
) -> Vec<RepoRow> {
    let mut rows: Vec<RepoRow> = repos
        .iter()
        .map(|repo| {
            // The switch belongs to the row even when xbps resolved it from
            // the /etc copy of the package's own file: that copy is what the
            // switch removes along with the package.
            let extra = extras.iter().find(|extra| {
                crate::repo_extras::tail_of(&repo.url) == Some(extra.tail.as_str())
                    && (repo.system || extra.shadow_is_packaged)
            });
            match extra {
                Some(extra) => RepoRow {
                    kind: RepoRowKind::Extra,
                    url: repo.url.clone(),
                    file: repo.file.clone(),
                    signed: repo.signed,
                    signature: String::from(crate::repo_extras::signature_of(listing, &repo.url)),
                    extra_id: extra.id.clone(),
                    package: extra.package.clone(),
                    in_use: true,
                    main: false,
                    needs_helper: !extra.shadow.is_empty(),
                    blocked_key: extra.blocked_key.clone(),
                    blocked_args: extra.blocked_args.clone(),
                },
                None => RepoRow {
                    kind: if repo.system {
                        RepoRowKind::System
                    } else {
                        RepoRowKind::File
                    },
                    url: repo.url.clone(),
                    file: repo.file.clone(),
                    signed: repo.signed,
                    signature: String::from(crate::repo_extras::signature_of(listing, &repo.url)),
                    extra_id: String::new(),
                    package: String::new(),
                    in_use: true,
                    main: !current_url.is_empty() && repo.url == current_url,
                    needs_helper: false,
                    blocked_key: String::new(),
                    blocked_args: Vec::new(),
                },
            }
        })
        .collect();
    rows.extend(
        extras
            .iter()
            .filter(|extra| !extra.in_use)
            .map(|extra| RepoRow {
                kind: RepoRowKind::Extra,
                url: String::new(),
                file: String::new(),
                signed: false,
                signature: String::new(),
                extra_id: extra.id.clone(),
                package: extra.package.clone(),
                in_use: false,
                main: false,
                needs_helper: false,
                blocked_key: extra.blocked_key.clone(),
                blocked_args: extra.blocked_args.clone(),
            }),
    );
    rows
}

/// The whole system half of the backend: what xbps uses and what defines it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemState {
    /// The base URL of `00-repository-main.conf`; empty when unreadable.
    pub system_mirror: String,
    /// The `errorMirrorConfig*` key when the file could not be read or parsed.
    pub error_key: &'static str,
    /// The arguments of [`Self::error_key`], in `%1…` order.
    pub error_args: Vec<String>,
    /// `systemRepos` as JSON; `[]` when `-L` could not be read.
    pub repos_json: String,
    /// The four official extras, with the state each is in.
    pub extras: Vec<crate::repo_extras::RepoExtra>,
    /// `repoRows` as JSON: the repositories page, one row per repository.
    pub repo_rows_json: String,
    /// How many repositories xbps reads: the `-L` entries, extras included.
    pub repo_count: usize,
    /// The full URL of the mirror xbps resolves, `<base>current`.
    pub current_url: String,
}

impl SystemState {
    /// `pending` for a saved selection: the selection is not what xbps uses.
    ///
    /// A base URL and its `current` URL are the same repository, so
    /// `https://x/` and a `-L` entry of `https://x/current` compare equal. An
    /// unreadable configuration counts as pending for a non-empty selection: the
    /// UI then offers the apply instead of claiming the selection is in use.
    ///
    /// `selected` is a value the mirror list offers or the store holds, and both
    /// end in exactly one `/` (`check_base_url` normalises it), so `<selection>`
    /// and `current` join without a separator.
    pub fn pending(&self, selected: &str) -> bool {
        if selected.is_empty() {
            return false;
        }
        if self.system_mirror.is_empty() && self.current_url.is_empty() {
            return true;
        }
        let selected_current = format!("{selected}current");
        selected != self.system_mirror && selected_current != self.current_url
    }
}

/// The error key and arguments of an unreadable configuration.
pub fn config_error(error: &ConfigError) -> (&'static str, Vec<String>) {
    (error.key(), error.args())
}

/// Turns one refresh's two answers into the backend's state.
pub fn system_state(
    config: Result<SystemConfig, ConfigError>,
    listing: &str,
    files: &[(String, String)],
) -> SystemState {
    let (system_mirror, error_key, error_args, current_url) = match config {
        Ok(config) => (config.base.clone(), "", Vec::new(), config.current_url()),
        Err(error) => {
            let (key, args) = config_error(&error);
            (String::new(), key, args, String::new())
        }
    };
    let extras = crate::repo_extras::extras_from(listing, files);
    // The rows and the count come from one read: the count is what xbps lists,
    // before a switch takes a row over, so it never disagrees with the page.
    let (repos_json, repo_rows_json, repo_count) = match repos_from_listing(listing, files) {
        Ok(repos) => (
            serde_json::to_string(&repos).unwrap_or_else(|_| String::from("[]")),
            serde_json::to_string(&repo_rows_from(&repos, &extras, &current_url, listing))
                .unwrap_or_else(|_| String::from("[]")),
            repos.len(),
        ),
        Err(error) => {
            eprintln!("kxbps: xbps-query -L was not understood: {error}");
            (String::from("[]"), String::from("[]"), 0)
        }
    };
    SystemState {
        system_mirror,
        error_key,
        error_args,
        repos_json,
        extras,
        repo_rows_json,
        repo_count,
        current_url,
    }
}

/// Every `.conf` file under `dirs`, as `(path, content)`, sorted by path.
///
/// Read as the invoking user: `/etc/xbps.d` is world-readable, which is exactly
/// why the repositories tab needs no root. An unreadable file is skipped with a
/// log line instead of failing the whole list.
pub fn read_config_files(dirs: &[&str]) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<_> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "conf"))
            .collect();
        paths.sort();
        for path in paths {
            match std::fs::read_to_string(&path) {
                Ok(content) => files.push((path.display().to_string(), content)),
                Err(error) => eprintln!("kxbps: {} unreadable: {error}", path.display()),
            }
        }
    }
    files
}

/// Runs `xbps-query -L` through the read transport and answers its stdout.
///
/// The listing is not parsed here: [`repos_from_listing`] does that once, so a
/// format this version does not know is reported next to the rows it would have
/// produced. A command that could not start, timed out or exited non-zero
/// answers an empty listing, which the caller renders as "no repositories" and
/// logs instead of inventing rows.
fn read_repo_listing(invoke: &Invoke) -> String {
    let argv = vec![
        String::from(crate::xbps_runner::XPBS_QUERY),
        String::from("-L"),
    ];
    let program = argv[0].clone();
    let output = match run(&argv, READ_TIMEOUT_MS, invoke) {
        Ok(output) => output,
        Err(error) => {
            eprintln!("kxbps: {program} failed: {error}");
            return String::new();
        }
    };
    if output.timed_out || output.exit_code != 0 {
        eprintln!(
            "kxbps: {program} -L exited {}: {}",
            output.exit_code,
            output.stderr.trim()
        );
        return String::new();
    }
    output.stdout
}

/// The production read of the system half: the config file, `xbps-query -L` and
/// the `.conf` files, all without root.
///
/// A missing `/etc` file is not an error: xbps falls back to the packaged
/// `/usr/share/xbps.d/00-repository-main.conf`, and so does this read.
pub fn read_system_state(config_path: &Path, invoke: &Invoke) -> SystemState {
    read_system_state_with(config_path, Path::new(SYSTEM_DEFAULT_PATH), invoke)
}

/// [`read_system_state`] with the packaged default injected, for tests.
pub fn read_system_state_with(
    config_path: &Path,
    default_path: &Path,
    invoke: &Invoke,
) -> SystemState {
    let config = read_config_with_default(config_path, default_path);
    let listing = read_repo_listing(invoke);
    let files = read_config_files(CONFIG_DIRS);
    system_state(config, &listing, &files)
}

/// The production transport, the same one the installed backend reads with.
pub fn production_invoke() -> SharedInvoke {
    crate::xbps_bridge::production_invoke()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "repository=https://repo-de.voidlinux.org/current\n";
    /// The same repository as a test asks for it: the bare URL [`parse`] wraps.
    const MAIN_URL: &str = "https://repo-de.voidlinux.org/current";
    const LISTING: &str = "14836 https://repo-de.voidlinux.org/current (RSA signed)\n\
     5 https://khame.github.io/void-packages/ (RSA signed)\n\
     -1 https://repo-fi.voidlinux.org/current (RSA maybe-signed)\n";

    fn files() -> Vec<(String, String)> {
        vec![
            (
                String::from("/etc/xbps.d/10-khame.conf"),
                String::from("repository=https://khame.github.io/void-packages/\n"),
            ),
            (
                String::from("/usr/share/xbps.d/xbps.conf"),
                String::from("# repository-lock=/var/lock/xbps\n"),
            ),
        ]
    }

    use kxbps_core::test_support::temp_dir as tempdir;

    #[test]
    fn system_mirror_is_read_from_the_config_file() {
        let dir = tempdir("read");
        let path = dir.join("00-repository-main.conf");
        std::fs::write(&path, MAIN).expect("fixture");
        let listing = "14836 https://repo-de.voidlinux.org/current (RSA signed)\n";
        let invoke: SharedInvoke = std::sync::Arc::new(move |_, _| {
            format!(
                r#"{{"exitCode":0,"stdout":{},"stderr":"","timedOut":false}}"#,
                serde_json::json!(listing)
            )
        });
        let state = read_system_state(&path, &*invoke);
        assert_eq!(state.system_mirror, "https://repo-de.voidlinux.org/");
        assert_eq!(state.current_url, "https://repo-de.voidlinux.org/current");
        assert_eq!(state.error_key, "");
        assert!(state.repos_json.contains("repo-de.voidlinux.org/current"));
        let repos: Vec<SystemRepo> = serde_json::from_str(&state.repos_json).expect("json");
        assert_eq!(repos[0].count, 14836);
        assert!(repos[0].signed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_config_is_a_key_and_pending() {
        let dir = tempdir("missing");
        let path = dir.join("00-repository-main.conf");
        let default = dir.join("00-repository-main.packaged.conf");
        let state = read_system_state_with(&path, &default, &|_, _| {
            String::from(r#"{"exitCode":1,"stdout":"","stderr":"","timedOut":false}"#)
        });
        assert_eq!(state.system_mirror, "");
        assert_eq!(state.error_key, "errorMirrorConfigRead");
        assert_eq!(state.error_args, [path.display().to_string()]);
        assert_eq!(state.repos_json, "[]", "a failed -L invents no rows");
        assert!(
            state.pending("https://repo-default.voidlinux.org/"),
            "an unreadable config offers the apply"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_local_config_falls_back_to_the_packaged_default() {
        let dir = tempdir("fallback");
        let path = dir.join("00-repository-main.conf");
        let default = dir.join("00-repository-main.packaged.conf");
        std::fs::write(
            &default,
            "repository=https://repo-de.voidlinux.org/current/musl\n",
        )
        .expect("packaged default");
        let state = read_system_state_with(&path, &default, &|_, _| {
            String::from(r#"{"exitCode":0,"stdout":"","stderr":"","timedOut":false}"#)
        });
        assert_eq!(state.system_mirror, "https://repo-de.voidlinux.org/");
        assert_eq!(
            state.current_url,
            "https://repo-de.voidlinux.org/current/musl"
        );
        assert_eq!(state.error_key, "", "a packaged default is not an error");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_musl_config_reports_the_musl_url_and_its_host_is_not_pending() {
        let state = system_state(
            Ok(parse("https://repo-de.voidlinux.org/current/musl")),
            "",
            &[],
        );
        assert_eq!(state.system_mirror, "https://repo-de.voidlinux.org/");
        assert_eq!(
            state.current_url,
            "https://repo-de.voidlinux.org/current/musl"
        );
        assert!(
            !state.pending("https://repo-de.voidlinux.org/"),
            "the same host is the same mirror, tail or not"
        );
        assert!(state.pending("https://repo-default.voidlinux.org/"));
    }

    #[test]
    fn pending_is_true_when_the_saved_mirror_differs_from_the_system() {
        let ok = |url: &str| system_state(Ok(parse(url)), "", &[]);
        assert!(
            !ok("https://repo-de.voidlinux.org/current").pending("https://repo-de.voidlinux.org/"),
            "the same mirror in its base spelling is not pending"
        );
        assert!(
            ok("https://repo-de.voidlinux.org/current")
                .pending("https://repo-default.voidlinux.org/")
        );
        assert!(
            !ok(MAIN_URL).pending(""),
            "no selection at all is not a pending change"
        );
        assert!(
            !ok("https://repo-de.voidlinux.org/").pending("https://repo-de.voidlinux.org/"),
            "a base in the file and a base in the selection agree"
        );
    }

    #[test]
    fn a_selection_compared_with_the_listing_also_clears_pending() {
        // The config file may be a base URL (`already_adapted == false`), and
        // then only the `-L` entry says what xbps resolves.
        let state = system_state(
            Ok(parse("https://repo-de.voidlinux.org/")),
            "14836 https://repo-de.voidlinux.org/current (RSA signed)\n",
            &[],
        );
        assert_eq!(state.system_mirror, "https://repo-de.voidlinux.org/");
        assert!(!state.pending("https://repo-de.voidlinux.org/"));
        assert!(state.pending("https://repo-default.voidlinux.org/"));
    }

    #[test]
    fn a_selection_whose_current_url_matches_the_listing_is_not_pending() {
        // The config file's base is empty in this state (a file this version
        // cannot read), so only the `-L` entry says what xbps resolves. A
        // selection whose base differs from `systemMirror` and whose
        // `<base>current` is exactly that entry is the repository xbps uses.
        let state = SystemState {
            system_mirror: String::new(),
            error_key: "errorMirrorConfigRead",
            error_args: vec![String::from("/etc/xbps.d/00-repository-main.conf")],
            repos_json: String::from("[]"),
            extras: Vec::new(),
            repo_rows_json: String::from("[]"),
            repo_count: 0,
            current_url: String::from("https://a.example/current"),
        };
        assert!(
            !state.pending("https://a.example/"),
            "the listing names the selection's current URL"
        );
        assert!(
            state.pending("https://b.example/"),
            "another base is still a pending change"
        );
        // The comparison is the selection as given: a value the list never
        // offers (no trailing `/`) is not what xbps uses until it is stored.
        assert!(state.pending("https://a.example"));
    }

    /// The name is bare, because the helper takes a file name and not a path,
    /// and `system` says whether the file belongs to a package.
    #[test]
    fn the_repositories_carry_the_file_that_defines_them() {
        let repos = repos_from_listing(LISTING, &files()).expect("the 0.60.7 listing parses");
        assert_eq!(repos.len(), 3);
        assert_eq!(repos[1].url, "https://khame.github.io/void-packages/");
        assert_eq!(repos[1].file, "10-khame.conf");
        assert!(!repos[1].system);
        assert_eq!(
            repos[0].file, "",
            "nothing defines repo-de in the config dir"
        );
        assert_eq!(repos[2].count, -1, "-1 is no index, not success");
        assert!(!repos[2].signed, "maybe-signed is not verified locally");

        let packaged = vec![(
            String::from("/usr/share/xbps.d/00-repository-main.conf"),
            String::from("repository=https://repo-de.voidlinux.org/current\n"),
        )];
        let repos = repos_from_listing(LISTING, &packaged).expect("parses");
        assert_eq!(repos[0].file, "00-repository-main.conf");
        assert!(
            repos[0].system,
            "a file under /usr/share belongs to a package"
        );
    }

    #[test]
    fn an_unreadable_listing_is_empty_and_logged_not_invented() {
        let state = system_state(Ok(parse(MAIN_URL)), "not a listing\n", &[]);
        assert_eq!(state.repos_json, "[]");
        assert_eq!(
            state.system_mirror, "https://repo-de.voidlinux.org/",
            "the config half still answers"
        );
    }

    #[test]
    fn a_comment_that_mentions_a_url_is_not_its_file() {
        let files = vec![(
            String::from("/etc/xbps.d/00-repository-main.conf"),
            String::from("# repository=https://repo-de.voidlinux.org/current\n"),
        )];
        let repos = repos_from_listing(
            "14836 https://repo-de.voidlinux.org/current (RSA signed)\n",
            &files,
        )
        .expect("parses");
        assert_eq!(repos[0].file, "", "a commented line claims nothing");
    }

    #[test]
    fn config_files_are_read_in_path_order_and_only_conf_files() {
        let dir = tempdir("files");
        std::fs::write(dir.join("20-b.conf"), "repository=https://b.example/\n").expect("b");
        std::fs::write(dir.join("10-a.conf"), "repository=https://a.example/\n").expect("a");
        std::fs::write(dir.join("notes.txt"), "not a config\n").expect("txt");
        let dir_text = dir.display().to_string();
        let files = read_config_files(&[&dir_text]);
        let names: Vec<&str> = files
            .iter()
            .map(|(path, _)| {
                Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(path.as_str())
            })
            .collect();
        assert_eq!(names, ["10-a.conf", "20-b.conf"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The config a test asks for, from the URL it names.
    fn parse(url: &str) -> SystemConfig {
        let text = format!("repository={url}\n");
        kxbps_core::mirror_config::parse_repository_conf(&text).expect("valid configuration")
    }

    #[test]
    fn a_package_owned_repository_is_one_row_not_two() {
        let listing = "14836 https://repo-de.voidlinux.org/current (RSA signed)\n\
                       5734 https://repo-de.voidlinux.org/current/multilib (RSA signed)\n";
        let files = vec![(
            String::from("/usr/share/xbps.d/10-repository-multilib.conf"),
            String::from("repository=https://repo-de.voidlinux.org/current/multilib\n"),
        )];
        let state = system_state(Ok(parse(MAIN_URL)), listing, &files);
        let rows: Vec<RepoRow> = serde_json::from_str(&state.repo_rows_json).expect("json");
        let multilib: Vec<&RepoRow> = rows
            .iter()
            .filter(|row| row.url.ends_with("/multilib"))
            .collect();
        assert_eq!(multilib.len(), 1, "the switch stands for the row");
        assert_eq!(multilib[0].kind, RepoRowKind::Extra);
        assert!(multilib[0].in_use);
        assert_eq!(state.repo_count, 2, "xbps still reads two repositories");
    }

    #[test]
    fn a_user_file_for_an_official_repository_keeps_its_row_and_no_switch() {
        let listing = "5734 https://void.sakamoto.pl/current/multilib (RSA signed)\n";
        let files = vec![(
            String::from("/etc/xbps.d/20-mine.conf"),
            String::from("repository=https://void.sakamoto.pl/current/multilib\n"),
        )];
        let state = system_state(Ok(parse(MAIN_URL)), listing, &files);
        let rows: Vec<RepoRow> = serde_json::from_str(&state.repo_rows_json).expect("json");
        assert!(
            rows.iter()
                .any(|row| row.kind == RepoRowKind::File && row.file == "20-mine.conf"),
            "the file that configures it stays on the page"
        );
        assert!(
            !rows.iter().any(|row| row.extra_id == "multilib"),
            "a switch next to a file it does not own would lie"
        );
        assert_eq!(state.repo_count, 1);
    }

    #[test]
    fn a_packaged_extra_kept_alive_by_a_foreign_file_has_a_blocked_switch() {
        let listing = "5734 https://repo-de.voidlinux.org/current/multilib (RSA signed)\n";
        let files = vec![
            (
                String::from("/usr/share/xbps.d/10-repository-multilib.conf"),
                String::from("repository=https://repo-de.voidlinux.org/current/multilib\n"),
            ),
            (
                String::from("/etc/xbps.d/20-mine.conf"),
                String::from("repository=https://void.sakamoto.pl/current/multilib\n"),
            ),
        ];
        let state = system_state(Ok(parse(MAIN_URL)), listing, &files);
        let rows: Vec<RepoRow> = serde_json::from_str(&state.repo_rows_json).expect("json");
        let row = rows
            .iter()
            .find(|row| row.extra_id == "multilib")
            .expect("the package-owned row");
        assert_eq!(row.kind, RepoRowKind::Extra);
        assert_eq!(row.blocked_key, "extraBlockedShadow");
        assert_eq!(row.blocked_args, ["20-mine.conf"]);
        assert!(row.needs_helper, "removal would run the repository helper");
        assert_eq!(state.repo_count, 1, "one repository, one row");
    }

    #[test]
    fn a_repository_xbps_calls_maybe_signed_says_so() {
        let state = system_state(Ok(parse(MAIN_URL)), LISTING, &files());
        let rows: Vec<RepoRow> = serde_json::from_str(&state.repo_rows_json).expect("json");
        let row = rows
            .iter()
            .find(|row| row.url.contains("repo-fi"))
            .expect("the maybe-signed row");
        assert_eq!(row.signature, "maybe");
        assert!(!row.signed, "the badge and the flag do not disagree");
    }

    #[test]
    fn an_extra_that_is_not_installed_is_a_row_of_its_own() {
        let state = system_state(Ok(parse(MAIN_URL)), LISTING, &files());
        let rows: Vec<RepoRow> = serde_json::from_str(&state.repo_rows_json).expect("json");
        let debug = rows
            .iter()
            .find(|row| row.extra_id == "debug")
            .expect("the absent extra keeps a row");
        assert!(!debug.in_use);
        assert_eq!(debug.url, "");
        assert_eq!(debug.package, "void-repo-debug");
        assert_eq!(debug.kind, RepoRowKind::Extra);
    }

    #[test]
    fn the_main_repository_is_flagged() {
        let state = system_state(Ok(parse(MAIN_URL)), LISTING, &files());
        let rows: Vec<RepoRow> = serde_json::from_str(&state.repo_rows_json).expect("json");
        let main = rows.iter().find(|row| row.main).expect("the main row");
        assert_eq!(main.url, MAIN_URL);
        assert_eq!(main.kind, RepoRowKind::File);
        assert_eq!(main.signature, "signed");
        assert_eq!(
            rows.iter().filter(|row| row.main).count(),
            1,
            "one repository is the main one"
        );
    }

    #[test]
    fn a_failed_listing_leaves_no_rows() {
        let state = system_state(Ok(parse(MAIN_URL)), "not a listing", &[]);
        assert_eq!(state.repo_rows_json, "[]");
        assert_eq!(state.repo_count, 0);
    }
}
