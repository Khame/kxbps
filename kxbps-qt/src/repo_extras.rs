// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The official Void repositories, as packages.
//!
//! `non-free`, `multilib`, `multilib/nonfree` and `debug` are not files to
//! edit: each is a `void-repo-*` package that drops one `.conf` into
//! `/usr/share/xbps.d`. Turning one on installs the package, turning it off
//! removes it. A file of the same name in `/etc/xbps.d` shadows the packaged
//! one, so it has to go with the package or the switch would lie.
//!
//! A switch is offered only when the page can keep that promise: a repository
//! xbps reads without the package installed, or one kept alive by a file the
//! package does not own, is reported with the reason instead of a switch.

use serde::{Deserialize, Serialize};

use kxbps_core::repository_edit::{CONFIG_DIR, SYSTEM_CONFIG_DIR};

/// The four extras, in the order the page shows them: id, package, tail.
const EXTRAS: [(&str, &str, &str); 4] = [
    ("debug", "void-repo-debug", "debug"),
    ("multilib", "void-repo-multilib", "multilib"),
    (
        "multilib-nonfree",
        "void-repo-multilib-nonfree",
        "multilib/nonfree",
    ),
    ("nonfree", "void-repo-nonfree", "nonfree"),
];

/// One official repository, as the page needs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoExtra {
    /// The token QML sends back to the backend.
    pub id: String,
    /// The package that installs the repository.
    pub package: String,
    /// The path after `/current` xbps lists the repository under.
    pub tail: String,
    /// xbps lists it, so it is in use.
    pub in_use: bool,
    /// The URL xbps resolved for it; empty when it is not in use.
    pub url: String,
    /// The listing says the repository is signed.
    pub signed: bool,
    /// The `/etc/xbps.d` file that keeps the repository configured; empty when
    /// none does.
    pub shadow: String,
    /// The shadow is the file the package itself ships.
    pub shadow_is_packaged: bool,
    /// Why the page must not offer a switch; empty when it may.
    pub blocked_key: String,
    /// The arguments of [`Self::blocked_key`], in `%1…` order.
    pub blocked_args: Vec<String>,
}

/// The signature xbps reports for one URL: `signed`, `maybe` or `unsigned`.
///
/// `-L` prints `(RSA signed)`, `(RSA maybe-signed)` or `(unsigned)`; the badge
/// names all three, because "no badge" for a maybe-signed repository reads as
/// "signed" to anyone who does not know the difference.
pub fn signature_of(listing: &str, url: &str) -> &'static str {
    let Some(line) = listing
        .lines()
        .find(|line| line.split_whitespace().nth(1) == Some(url))
    else {
        return "";
    };
    if line.contains("(RSA signed)") {
        "signed"
    } else if line.contains("maybe-signed") {
        "maybe"
    } else {
        "unsigned"
    }
}

/// Whether `file` is the `.conf` the main repository is read from.
///
/// That file is never removed from the app: xbps with no main repository
/// installs nothing, and the mirror page is where it changes. The page hides
/// the button; this is the rule behind it, so a call that skips the page is
/// refused too.
pub fn is_main_repository(config_path: &std::path::Path, file: &str) -> bool {
    config_path.file_name().and_then(|name| name.to_str()) == Some(file)
}

/// The part of a repository URL after `/current`, the part a mirror change
/// leaves alone.
pub fn tail_of(url: &str) -> Option<&str> {
    url.split("/current/").nth(1)
}

/// The `repository=` line of a `.conf` file, trimmed; the first one wins,
/// which is the one xbps reads first.
fn repository_url(content: &str) -> Option<&str> {
    content
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("repository="))
        .map(str::trim)
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The extras with their state, from `xbps-query -L` and the config files.
///
/// The tail is what identifies the repository: it survives a mirror change,
/// because it is the part after `/current` that belongs to the system.
pub fn extras_from(listing: &str, files: &[(String, String)]) -> Vec<RepoExtra> {
    let urls: Vec<(&str, bool)> = listing
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            parts.next()?;
            let url = parts.next()?;
            Some((url, line.contains("(RSA signed)")))
        })
        .collect();

    EXTRAS
        .iter()
        .map(|(id, package, tail)| {
            // The package's file is found by the URL it names, not by its
            // name: `void-repo-debug` ships `20-repository-debug.conf`, the
            // others `10-repository-*.conf`, and a new package may choose
            // anything.
            let packaged_name = files
                .iter()
                .find(|(path, content)| {
                    path.starts_with(SYSTEM_CONFIG_DIR)
                        && repository_url(content).and_then(tail_of) == Some(*tail)
                })
                .map(|(path, _)| file_name(path))
                .unwrap_or_default();
            let packaged = !packaged_name.is_empty();
            let shadow = files
                .iter()
                .find_map(|(path, content)| {
                    if !path.starts_with(CONFIG_DIR) {
                        return None;
                    }
                    let url = repository_url(content)?;
                    (tail_of(url) == Some(*tail)).then(|| file_name(path))
                })
                .unwrap_or_default();
            let (url, signed) = urls
                .iter()
                .find(|(url, _)| tail_of(url) == Some(*tail))
                .map(|(url, signed)| ((*url).to_owned(), *signed))
                .unwrap_or_default();
            let in_use = !url.is_empty();
            let shadow_is_packaged = !shadow.is_empty() && shadow == packaged_name;
            let (blocked_key, blocked_args) = if !in_use {
                (String::new(), Vec::new())
            } else if !packaged {
                let args = (!shadow.is_empty()).then(|| vec![shadow.clone()]);
                (
                    String::from("extraBlockedUnpackaged"),
                    args.unwrap_or_default(),
                )
            } else if !shadow.is_empty() && !shadow_is_packaged {
                (String::from("extraBlockedShadow"), vec![shadow.clone()])
            } else {
                (String::new(), Vec::new())
            };
            RepoExtra {
                id: (*id).to_owned(),
                package: (*package).to_owned(),
                tail: (*tail).to_owned(),
                in_use,
                url,
                signed,
                shadow,
                shadow_is_packaged,
                blocked_key,
                blocked_args,
            }
        })
        .collect()
}

/// What a click on the switch means: install the package, remove it, or
/// nothing at all.
pub fn action(extra: &RepoExtra) -> Option<bool> {
    if !extra.in_use {
        return Some(true);
    }
    if !extra.blocked_key.is_empty() {
        return None;
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = "5734 https://void.sakamoto.pl/current/multilib (RSA signed)\n\
                           67 https://void.sakamoto.pl/current/nonfree (RSA signed)\n";

    fn packaged(id: &str, url: &str) -> (String, String) {
        (
            format!("/usr/share/xbps.d/10-repository-{id}.conf"),
            format!("repository={url}\n"),
        )
    }

    #[test]
    fn a_repository_xbps_reads_is_in_use_and_carries_its_url() {
        let files = vec![packaged(
            "multilib",
            "https://void.sakamoto.pl/current/multilib",
        )];
        let extras = extras_from(LISTING, &files);
        assert!(extras[1].in_use);
        assert_eq!(extras[1].url, "https://void.sakamoto.pl/current/multilib");
        assert!(extras[1].signed);
        assert_eq!(action(&extras[1]), Some(false));
        assert_eq!(extras[0].url, "", "debug is not listed");
        assert_eq!(action(&extras[0]), Some(true), "debug is absent");
    }

    #[test]
    fn an_extra_without_its_package_is_blocked_by_the_file_that_configures_it() {
        let files = vec![(
            String::from("/etc/xbps.d/20-my-multilib.conf"),
            String::from("repository=https://void.sakamoto.pl/current/multilib\n"),
        )];
        let extras = extras_from(LISTING, &files);
        assert!(extras[1].in_use);
        assert_eq!(extras[1].shadow, "20-my-multilib.conf");
        assert!(!extras[1].shadow_is_packaged);
        assert_eq!(action(&extras[1]), None);
        assert_eq!(extras[1].blocked_key, "extraBlockedUnpackaged");
        assert_eq!(extras[1].blocked_args, ["20-my-multilib.conf"]);
    }

    #[test]
    fn a_foreign_shadow_file_blocks_removal() {
        let files = vec![
            packaged("multilib", "https://repo-de.voidlinux.org/current/multilib"),
            (
                String::from("/etc/xbps.d/20-mine.conf"),
                String::from("repository=https://void.sakamoto.pl/current/multilib\n"),
            ),
        ];
        let extras = extras_from(LISTING, &files);
        assert_eq!(extras[1].shadow, "20-mine.conf");
        assert!(!extras[1].shadow_is_packaged);
        assert_eq!(action(&extras[1]), None);
        assert_eq!(extras[1].blocked_key, "extraBlockedShadow");
        assert_eq!(extras[1].blocked_args, ["20-mine.conf"]);
    }

    #[test]
    fn the_packaged_shadow_is_removed_with_the_package() {
        let files = vec![
            packaged("multilib", "https://repo-de.voidlinux.org/current/multilib"),
            (
                String::from("/etc/xbps.d/10-repository-multilib.conf"),
                String::from("repository=https://void.sakamoto.pl/current/multilib\n"),
            ),
        ];
        let extras = extras_from(LISTING, &files);
        assert!(extras[1].shadow_is_packaged);
        assert_eq!(extras[1].blocked_key, "");
        assert_eq!(action(&extras[1]), Some(false));
    }

    #[test]
    fn the_packaged_file_is_found_by_the_url_it_names() {
        let listing = "-1 https://repo-default.voidlinux.org/current/debug (RSA maybe-signed)\n";
        let files = vec![(
            String::from("/usr/share/xbps.d/20-repository-debug.conf"),
            String::from("repository=https://repo-default.voidlinux.org/current/debug\n"),
        )];
        let extras = extras_from(listing, &files);
        assert!(extras[0].in_use);
        assert_eq!(extras[0].blocked_key, "");
        assert_eq!(
            action(&extras[0]),
            Some(false),
            "installed, so the switch is off"
        );
    }

    #[test]
    fn a_repository_says_how_well_it_is_signed() {
        let listing = "1 https://a.example/current (RSA signed)\n\
                       1 https://b.example/current (RSA maybe-signed)\n\
                       1 https://c.example/current (unsigned)\n";
        assert_eq!(signature_of(listing, "https://a.example/current"), "signed");
        assert_eq!(signature_of(listing, "https://b.example/current"), "maybe");
        assert_eq!(
            signature_of(listing, "https://c.example/current"),
            "unsigned"
        );
        assert_eq!(signature_of(listing, "https://d.example/current"), "");
    }

    #[test]
    fn the_main_configuration_is_never_removed() {
        let path = std::path::Path::new("/etc/xbps.d/00-repository-main.conf");
        assert!(is_main_repository(path, "00-repository-main.conf"));
        assert!(!is_main_repository(path, "10-khame.conf"));
        assert!(!is_main_repository(path, ""));
        assert!(!is_main_repository(
            path,
            "/etc/xbps.d/00-repository-main.conf"
        ));
    }

    #[test]
    fn a_file_naming_another_repository_is_not_a_shadow() {
        let files = vec![(
            String::from("/etc/xbps.d/20-mine.conf"),
            String::from("repository=https://void.sakamoto.pl/current/multilib/nonfree\n"),
        )];
        let extras = extras_from(LISTING, &files);
        assert_eq!(
            extras[1].shadow, "",
            "multilib is not shadowed by multilib/nonfree"
        );
        assert_eq!(extras[2].shadow, "20-mine.conf");
    }
}
