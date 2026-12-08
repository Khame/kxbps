// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Official repositories as packages.

/// One official extra repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfficialRepo {
    /// Token QML and the helper use.
    pub id: &'static str,
    /// Package that installs the repository.
    pub package: &'static str,
    /// Package file name; override uses it.
    pub file: &'static str,
    /// Path after `/current`.
    pub tail: &'static str,
}

/// The four extras, page order.
pub const OFFICIAL_REPOS: [OfficialRepo; 4] = [
    OfficialRepo {
        id: "debug",
        package: "void-repo-debug",
        file: "20-repository-debug.conf",
        tail: "debug",
    },
    OfficialRepo {
        id: "multilib",
        package: "void-repo-multilib",
        file: "10-repository-multilib.conf",
        tail: "multilib",
    },
    OfficialRepo {
        id: "multilib-nonfree",
        package: "void-repo-multilib-nonfree",
        file: "10-repository-multilib-nonfree.conf",
        tail: "multilib/nonfree",
    },
    OfficialRepo {
        id: "nonfree",
        package: "void-repo-nonfree",
        file: "10-repository-nonfree.conf",
        tail: "nonfree",
    },
];

/// Helper verb for one official extra.
pub const DISABLE_EXTRA_VERB: &str = "disable-extra";

/// One official extra by id.
pub fn official(id: &str) -> Option<&'static OfficialRepo> {
    OFFICIAL_REPOS.iter().find(|repo| repo.id == id)
}

/// URL part after `/current`.
pub fn tail_of(url: &str) -> Option<&str> {
    url.split("/current/").nth(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_official_extra_is_unique_and_named() {
        for (index, repo) in OFFICIAL_REPOS.iter().enumerate() {
            assert!(!repo.id.is_empty());
            assert!(!repo.package.is_empty());
            assert!(repo.file.ends_with(".conf"));
            assert!(!repo.file.contains('/') && !repo.file.contains('\\'));
            assert!(!repo.tail.is_empty());
            assert_eq!(official(repo.id), Some(repo));
            assert!(
                !OFFICIAL_REPOS[..index]
                    .iter()
                    .any(|other| other.id == repo.id),
                "{} appears twice",
                repo.id
            );
        }
    }

    #[test]
    fn an_unknown_id_is_refused() {
        for id in ["", "void-repo-multilib", "../multilib", "MULTILIB", "multi"] {
            assert_eq!(official(id), None, "{id}");
        }
    }

    #[test]
    fn the_tail_is_what_follows_current() {
        assert_eq!(
            tail_of("https://repo.example.org/current/multilib"),
            Some("multilib")
        );
        assert_eq!(
            tail_of("https://repo.example.org/current/multilib/nonfree"),
            Some("multilib/nonfree")
        );
        assert_eq!(tail_of("https://repo.example.org/current"), None);
        assert_eq!(tail_of("https://repo.example.org/"), None);
    }
}
