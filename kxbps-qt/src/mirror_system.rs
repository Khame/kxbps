// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Lustra czytane z systemu.
// System half of the mirror view.

use std::path::{Path, PathBuf};

use kxbps_core::mirror_config::{
    ConfigError, SYSTEM_DEFAULT_PATH, SystemConfig, read_config_with_default,
};
use kxbps_core::repository_edit::SYSTEM_CONFIG_DIR;
use kxbps_core::xbps::{XbpsError, parse_repos};
use serde::{Deserialize, Serialize};

use crate::repo_extras::RepoExtra;
use crate::xbps_runner::{READ_TIMEOUT_MS, run};
use crate::xbps_snapshot::{Invoke, SharedInvoke};

/// Directories xbps reads, packaged first.
pub const CONFIG_DIRS: &[&str] = &[
    kxbps_core::repository_edit::CONFIG_DIR,
    kxbps_core::repository_edit::SYSTEM_CONFIG_DIR,
];

/// Wire value for `systemRepos`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemRepo {
    pub url: String,
    pub count: i64,
    pub signed: bool,
    pub file: String,
    pub system: bool,
}

/// Builds `systemRepos` from xbps.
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

/// Control a repository row carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoRowKind {
    /// Official repository; toggled by package.
    Extra,
    /// Removable `/etc` file.
    File,
    /// Packaged file; read-only here.
    System,
}

/// One row of the repositories page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoRow {
    pub kind: RepoRowKind,
    /// Resolved URL; empty if unused.
    pub url: String,
    /// Bare `.conf` file name.
    pub file: String,
    pub signed: bool,
    /// Signature; empty if unlisted.
    pub signature: String,
    /// Extra id; empty for files.
    pub extra_id: String,
    /// Package for the extra.
    pub package: String,
    /// Extra is installed and listed.
    pub in_use: bool,
    /// The `00-repoistory-main.conf` repository.
    /// Never removed: xbps needs it.
    pub main: bool,
    /// Removal runs the repository helper.
    pub needs_helper: bool,
    /// Other files naming the URL.
    pub duplicates: Vec<String>,
    /// Why no switch; empty if allowed.
    pub blocked_key: String,
    /// Arguments for [`blocked_key`], in `%1…` order.
    pub blocked_args: Vec<String>,
}

/// Rows of the reposiories page.
pub fn repo_rows_from(
    repos: &[SystemRepo],
    extras: &[RepoExtra],
    current_url: &str,
    listing: &str,
    files: &[(String, String)],
) -> Vec<RepoRow> {
    let mut rows: Vec<RepoRow> = repos
        .iter()
        .map(|repo| {
            // Switch also owns the package copy.
            let extra = extras.iter().find(|extra| {
                crate::repo_extras::tail_of(&repo.url) == Some(extra.tail.as_str())
                    && (repo.system || extra.shadow_is_official)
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
                    duplicates: Vec::new(),
                    // Extra removal runs repository helper.
                    needs_helper: true,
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
                    duplicates: crate::repo_extras::duplicates_for(&repo.url, files)
                        .into_iter()
                        .filter(|name| name != &repo.file)
                        .collect(),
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
                duplicates: Vec::new(),
                needs_helper: false,
                blocked_key: extra.blocked_key.clone(),
                blocked_args: extra.blocked_args.clone(),
            }),
    );
    rows
}

/// System half of the backend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemState {
    /// Base URL; empty if unreadable.
    pub system_mirror: String,
    /// Config error key.
    pub error_key: &'static str,
    /// Arguments for [`error_key`], in `%1…` order.
    pub error_args: Vec<String>,
    /// `systemRepos` JSON.
    pub repos_json: String,
    /// Official extras and their state.
    pub extras: Vec<crate::repo_extras::RepoExtra>,
    /// `repoRows` JSON, one row per repository.
    pub repo_rows_json: String,
    /// Count xbps reads; extras inluded.
    pub repo_count: usize,
    /// Full URL xbps resolves: `<base>current`.
    pub current_url: String,
    /// The main file has extra repository lines; no mirror switch.
    pub switch_blocked: bool,
}

impl SystemState {
    /// `pending` when the saved selection is unused.
    pub fn pending(&self, selected: &str) -> bool {
        if selected.is_empty() || self.switch_blocked {
            return false;
        }
        if self.system_mirror.is_empty() && self.current_url.is_empty() {
            return true;
        }
        let selected_current = format!("{selected}current");
        selected != self.system_mirror && selected_current != self.current_url
    }
}

/// Error key for an unreadable configuration.
pub fn config_error(error: &ConfigError) -> (&'static str, Vec<String>) {
    (error.key(), error.args())
}

/// One refresh's two answers to backend sate.
pub fn system_state(
    config: Result<SystemConfig, ConfigError>,
    listing: &str,
    files: &[(String, String)],
) -> SystemState {
    let (system_mirror, error_key, error_args, current_url, switch_blocked) = match config {
        Ok(config) if config.extra.is_empty() => (
            config.base.clone(),
            "",
            Vec::new(),
            config.current_url(),
            false,
        ),
        Ok(config) => (
            config.base.clone(),
            "errorMirrorExtraRepositories",
            Vec::new(),
            config.current_url(),
            true,
        ),
        Err(error) => {
            let (key, args) = config_error(&error);
            (String::new(), key, args, String::new(), false)
        }
    };
    let extras = crate::repo_extras::extras_from(listing, files);
    // One read feeds rows and count.
    // Count is xbps' list, before switches.
    let (repos_json, repo_rows_json, repo_count) = match repos_from_listing(listing, files) {
        Ok(repos) => (
            serde_json::to_string(&repos).unwrap_or_else(|_| String::from("[]")),
            serde_json::to_string(&repo_rows_from(
                &repos,
                &extras,
                &current_url,
                listing,
                files,
            ))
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
        switch_blocked,
    }
}

/// Every `.conf` under `dirs`, sorted by path; admin masks packaged.
pub fn read_config_files(dirs: &[&str]) -> Vec<(String, String)> {
    let mut files = Vec::new();
    let mut seen_paths: Vec<PathBuf> = Vec::new();
    let mut seen_names: Vec<std::ffi::OsString> = Vec::new();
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
            let Some(name) = path.file_name().map(std::ffi::OsStr::to_os_string) else {
                continue;
            };
            if seen_names.contains(&name) {
                continue;
            }
            seen_names.push(name);
            push_config_file(&path, false, &mut files, &mut seen_paths);
        }
    }
    files
}

fn push_config_file(
    path: &Path,
    nested: bool,
    files: &mut Vec<(String, String)>,
    seen_paths: &mut Vec<PathBuf>,
) {
    if seen_paths.iter().any(|seen| seen == path) {
        return;
    }
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) => {
            eprintln!("kxbps: {} unreadable: {error}", path.display());
            return;
        }
    };
    seen_paths.push(path.to_path_buf());
    files.push((path.display().to_string(), content.clone()));
    if nested {
        return;
    }
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "include" {
            continue;
        }
        let pattern =
            crate::cache_scan::config::include_pattern(Path::new("/"), path, value.trim());
        for included in crate::cache_scan::config::include_files(&pattern).unwrap_or_default() {
            push_config_file(&included, true, files, seen_paths);
        }
    }
}

/// Run `-L` through the read transport.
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

/// Production read; no root needed.
pub fn read_system_state(config_path: &Path, invoke: &Invoke) -> SystemState {
    read_system_state_with(config_path, Path::new(SYSTEM_DEFAULT_PATH), invoke)
}

/// Test read with the packaged default injected.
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

/// Production transport, same as the installed backend.
pub fn production_invoke() -> SharedInvoke {
    crate::xbps_bridge::production_invoke()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "repository=https://repo-de.voidlinux.org/current\n";
    /// Test repository: the bare URL [`parse`] wraps.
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
    fn extra_repository_lines_disable_the_mirror_switch_with_a_reason() {
        let config = kxbps_core::mirror_config::parse_repository_conf(
            "repository=https://repo-de.voidlinux.org/current\n\
             repository=https://khame.github.io/void-packages/\n",
        )
        .expect("valid configuration");
        let state = system_state(Ok(config), "", &[]);
        assert_eq!(state.system_mirror, "https://repo-de.voidlinux.org/");
        assert_eq!(state.error_key, "errorMirrorExtraRepositories");
        assert_eq!(state.error_args, Vec::<String>::new());
        assert!(state.switch_blocked);
        assert!(
            !state.pending("https://repo-default.voidlinux.org/"),
            "extra repository lines disable the mirror switch"
        );
    }

    #[test]
    fn a_single_repository_line_keeps_the_mirror_switch() {
        let state = system_state(Ok(parse(MAIN_URL)), "", &[]);
        assert_eq!(state.error_key, "");
        assert!(!state.switch_blocked);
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
        // Cofnig may hold a base URL.
        // Then only `-L` says what reoslves.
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
        // Unreadable config: base is empty.
        // Only `-L` says what resolves.
        // Equality means it is in use.
        let state = SystemState {
            system_mirror: String::new(),
            error_key: "errorMirrorConfigRead",
            error_args: vec![String::from("/etc/xbps.d/00-repository-main.conf")],
            repos_json: String::from("[]"),
            extras: Vec::new(),
            repo_rows_json: String::from("[]"),
            repo_count: 0,
            current_url: String::from("https://a.example/current"),
            switch_blocked: false,
        };
        assert!(
            !state.pending("https://a.example/"),
            "the listing names the selection's current URL"
        );
        assert!(
            state.pending("https://b.example/"),
            "another base is still a pending change"
        );
        // Not in the list: unused until stored.
        assert!(state.pending("https://a.example"));
    }

    /// Bare name; helper takes a file name.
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
    fn an_admin_file_masks_the_packaged_file_with_the_same_name() {
        let admin = tempdir("mask-admin");
        let packaged = tempdir("mask-packaged");
        std::fs::write(
            admin.join("00-repository-main.conf"),
            "repository=https://a.example/\n",
        )
        .expect("admin");
        std::fs::write(
            packaged.join("00-repository-main.conf"),
            "repository=https://b.example/\n",
        )
        .expect("packaged");
        std::fs::write(
            packaged.join("10-extra.conf"),
            "repository=https://c.example/\n",
        )
        .expect("extra");
        let admin_text = admin.display().to_string();
        let packaged_text = packaged.display().to_string();
        let files = read_config_files(&[&admin_text, &packaged_text]);
        let contents: Vec<&str> = files.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(
            contents,
            [
                "repository=https://a.example/\n",
                "repository=https://c.example/\n"
            ]
        );
        let _ = std::fs::remove_dir_all(&admin);
        let _ = std::fs::remove_dir_all(&packaged);
    }

    #[test]
    fn an_include_line_brings_the_included_file_in() {
        let dir = tempdir("include");
        std::fs::create_dir(dir.join("extra")).expect("subdir");
        std::fs::write(dir.join("10-a.conf"), "include=extra/20-b.conf\n").expect("a");
        std::fs::write(
            dir.join("extra/20-b.conf"),
            "repository=https://b.example/\n",
        )
        .expect("b");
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

    /// Test config from the named URL.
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
    fn a_repository_named_by_two_files_says_which_other_one() {
        let url = "https://khame.github.io/void-packages/";
        let listing = format!("6 {url} (RSA signed)\n");
        let files = vec![
            (
                String::from("/etc/xbps.d/10-khame.conf"),
                format!("repository={url}\n"),
            ),
            (
                String::from("/etc/xbps.d/20-kxbps-khame.conf"),
                format!("repository={url}\n"),
            ),
        ];
        let state = system_state(Ok(parse(MAIN_URL)), &listing, &files);
        let rows: Vec<RepoRow> = serde_json::from_str(&state.repo_rows_json).expect("json");
        let row = rows.iter().find(|row| row.url == url).expect("the row");
        assert_eq!(row.file, "10-khame.conf");
        assert_eq!(row.duplicates, ["20-kxbps-khame.conf"]);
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
