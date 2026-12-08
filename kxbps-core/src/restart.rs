// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether an updated KXbps should offer to restart itself.

use std::cmp::Ordering;
use std::path::Path;

use crate::xbps::split_pkgver;

pub const PACKAGE: &str = "kxbps";

pub const INSTALLED_BINARY: &str = "/usr/bin/kxbps";

pub fn query_argv() -> [&'static str; 4] {
    ["xbps-query", "-p", "pkgver", PACKAGE]
}

/// The version in that answer: `kxbps-0.13.1_1` gives `0.13.1_1`.
pub fn installed_version(output: &str) -> Option<&str> {
    let line = output.trim();
    if line.is_empty() || line.contains('\n') {
        return None;
    }
    match split_pkgver(line) {
        Some((name, version)) if name == PACKAGE => Some(version),
        _ => None,
    }
}

pub fn is_newer(installed: &str, running: &str) -> bool {
    let (installed_segments, installed_revision) = split(installed);
    let (running_segments, running_revision) = split(running);
    let count = installed_segments.len().max(running_segments.len());
    for index in 0..count {
        let left = installed_segments.get(index).copied().unwrap_or("0");
        let right = running_segments.get(index).copied().unwrap_or("0");
        match compare_segment(left, right) {
            Ordering::Less => return false,
            Ordering::Greater => return true,
            Ordering::Equal => {}
        }
    }
    installed_revision > running_revision
}

pub fn offer<'a>(running: &str, installed: &'a str, offered: &str) -> Option<&'a str> {
    if installed.is_empty() || installed == offered || !is_newer(installed, running) {
        return None;
    }
    Some(installed)
}

pub fn asks_from(exe: &Path) -> bool {
    exe == Path::new(INSTALLED_BINARY)
}

fn split(version: &str) -> (Vec<&str>, u64) {
    let (version, revision) = match version.rsplit_once('_') {
        Some((version, revision))
            if !revision.is_empty() && revision.bytes().all(|b| b.is_ascii_digit()) =>
        {
            (version, revision.parse().unwrap_or(0))
        }
        _ => (version, 0),
    };
    (version.split('.').collect(), revision)
}

fn compare_segment(left: &str, right: &str) -> Ordering {
    match (left.parse::<u64>(), right.parse::<u64>()) {
        (Ok(left), Ok(right)) => left.cmp(&right),
        _ => left.cmp(right),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_query_asks_xbps_for_the_installed_pkgver() {
        assert_eq!(
            query_argv(),
            ["xbps-query", "-p", "pkgver", "kxbps"],
            "xbps-query -p pkgver prints the installed pkgver"
        );
    }

    #[test]
    fn the_answer_yields_the_version() {
        assert_eq!(installed_version("kxbps-0.13.1_1\n"), Some("0.13.1_1"));
        assert_eq!(
            installed_version("kxbps-0.13.1_1\n\n"),
            Some("0.13.1_1"),
            "trailing blank lines are normal"
        );
    }

    #[test]
    fn an_answer_for_another_package_is_refused() {
        assert_eq!(installed_version("xbps-0.60.7_1\n"), None);
        assert_eq!(installed_version("kxbps\n"), None);
        assert_eq!(installed_version(""), None);
    }

    #[test]
    fn a_higher_version_is_newer() {
        assert!(is_newer("0.13.1_1", "0.13.0_1"));
        assert!(!is_newer("0.13.0_1", "0.13.1_1"));
        assert!(!is_newer("0.13.0_1", "0.13.0_1"));
    }

    #[test]
    fn a_revision_bump_is_newer() {
        assert!(is_newer("0.13.0_2", "0.13.0_1"));
        assert!(!is_newer("0.13.0_1", "0.13.0_2"));
    }

    #[test]
    fn segments_compare_as_numbers_and_missing_ones_as_zero() {
        assert!(is_newer("0.14_1", "0.13.9_1"), "14 is not below 9");
        assert!(!is_newer("1.0_1", "1.0.0_1"), "a missing segment is zero");
    }

    #[test]
    fn the_offer_needs_a_newer_install_that_was_not_offered() {
        assert_eq!(offer("0.13.0_1", "0.13.1_1", ""), Some("0.13.1_1"));
        assert_eq!(
            offer("0.13.0_1", "0.13.1_1", "0.13.1_1"),
            None,
            "the same version never asks twice"
        );
        assert_eq!(offer("0.13.0_1", "0.13.0_1", ""), None);
        assert_eq!(
            offer("0.13.1_1", "0.13.0_1", ""),
            None,
            "not on a downgrade"
        );
        assert_eq!(offer("0.13.0_1", "", ""), None);
    }

    #[test]
    fn only_the_installed_binary_offers_a_restart() {
        assert!(asks_from(Path::new("/usr/bin/kxbps")));
        assert!(!asks_from(Path::new("target/debug/kxbps")));
        assert!(!asks_from(Path::new("/usr/local/bin/kxbps")));
    }
}
