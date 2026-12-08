// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The official Void repositories, as packages.
//!
//! `non-free`, `multilib`, `multilib/nonfree` and `debug` are not files to
//! edit: each is a `void-repo-*` package that drops one `.conf` into
//! `/usr/share/xbps.d`. Turning one on installs the package, turning it off
//! removes it. A file of the same name in `/etc/xbps.d` shadows the packaged
//! one, so it has to go with the package or the switch would lie.

use serde::{Deserialize, Serialize};

use kxbps_core::repository_edit::CONFIG_DIR;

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
    /// The `/etc/xbps.d` file that shadows the packaged one; empty when none.
    pub shadow: String,
}

/// The extras with their state, from `xbps-query -L` and the config files.
///
/// The tail is what identifies the repository: it survives a mirror change,
/// because it is the part after `/current` that belongs to the system.
pub fn extras_from(listing: &str, files: &[(String, String)]) -> Vec<RepoExtra> {
    let urls: Vec<&str> = listing
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect();
    EXTRAS
        .iter()
        .map(|(id, package, tail)| {
            let in_use = urls
                .iter()
                .any(|url| url.split("/current/").nth(1) == Some(*tail));
            let packaged = format!("10-repository-{id}.conf");
            let shadow = files
                .iter()
                .find(|(path, _)| {
                    path.starts_with(CONFIG_DIR) && path.ends_with(&format!("/{packaged}"))
                })
                .map(|(path, _)| {
                    std::path::Path::new(path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            RepoExtra {
                id: (*id).to_owned(),
                package: (*package).to_owned(),
                tail: (*tail).to_owned(),
                in_use,
                shadow,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = "5734 https://void.sakamoto.pl/current/multilib (RSA signed)\n\
                           67 https://void.sakamoto.pl/current/nonfree (RSA signed)\n";

    fn files() -> Vec<(String, String)> {
        vec![(
            String::from("/etc/xbps.d/10-repository-nonfree.conf"),
            String::from("repository=https://repo-de.voidlinux.org/current/nonfree\n"),
        )]
    }

    #[test]
    fn the_state_comes_from_the_listing_and_the_shadow_from_etc() {
        let extras = extras_from(LISTING, &files());
        let multilib = &extras[1];
        assert!(multilib.in_use);
        assert_eq!(multilib.package, "void-repo-multilib");
        assert!(multilib.shadow.is_empty(), "no /etc file shadows multilib");

        let nonfree = &extras[3];
        assert!(nonfree.in_use);
        assert_eq!(nonfree.shadow, "10-repository-nonfree.conf");

        assert!(!extras[0].in_use, "debug is not listed");
        assert!(!extras[2].in_use, "multilib/nonfree is not listed");
    }
}
