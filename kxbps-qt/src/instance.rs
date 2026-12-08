// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! State identity, instance paths and restart handover.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::Ownership;

/// Canonical state directory.
pub fn base(state_dir: &Path) -> PathBuf {
    if let Ok(path) = state_dir.canonicalize() {
        return path;
    }
    if let (Some(parent), Some(name)) = (state_dir.parent(), state_dir.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(name);
    }
    state_dir.to_path_buf()
}

/// Drugi start czeka.
/// Restart wait for the old instance.
pub const RESTART_WAIT: Duration = Duration::from_secs(5);

/// The pause between lock attempts.
pub const RESTART_PAUSE: Duration = Duration::from_millis(50);

/// Retries while another instance holds the lock.
pub fn wait_for_ownership(
    mut acquire: impl FnMut() -> (Ownership, String),
    timeout: Duration,
    pause: Duration,
) -> (Ownership, String) {
    let start = Instant::now();
    loop {
        let attempt = acquire();
        let waiting = matches!(attempt.0, Ownership::Held | Ownership::HeldByParent);
        if !waiting || start.elapsed() >= timeout {
            return attempt;
        }
        std::thread::sleep(pause);
    }
}

/// Filters the window accepts.
pub const FILTERS: &[&str] = &[
    "installed",
    "updates",
    "all",
    "queued",
    "explicit",
    "orphans",
    "held",
];

/// Sections the window accepts.
pub const SECTIONS: &[&str] = &[
    "packages",
    "mirrors",
    "repositories",
    "settings",
    "help",
    "history",
];

/// A second launch asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Navigation {
    /// Show the window.
    pub show: bool,
    /// Package filter.
    pub filter: Option<String>,
    /// Window section.
    pub section: Option<String>,
}

/// Reads supported navigation flags.
pub fn navigation(args: &[String]) -> Navigation {
    let show = !args.iter().any(|arg| arg == "--tray");
    let filter = value_after(args, "--filter").filter(|value| FILTERS.contains(&value.as_str()));
    let section = value_after(args, "--section").filter(|value| SECTIONS.contains(&value.as_str()));
    Navigation {
        show,
        filter,
        section,
    }
}

fn value_after(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.get(at + 1).cloned()
}

/// Enccodes one activation request.
pub fn encode(navigation: &Navigation) -> String {
    let mut line = if navigation.show {
        String::from("show")
    } else {
        String::from("tray")
    };
    if let Some(filter) = &navigation.filter {
        line.push_str(" filter=");
        line.push_str(filter);
    }
    if let Some(section) = &navigation.section {
        line.push_str(" section=");
        line.push_str(section);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::{FILTERS, SECTIONS, base, encode, navigation, wait_for_ownership};
    use crate::Ownership;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::time::Duration;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| (*item).to_string()).collect()
    }

    fn root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kxbps-base-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        root
    }

    fn aliased(tag: &str, state: bool) -> (PathBuf, PathBuf, PathBuf) {
        let root = root(tag);
        let real = root.join("real");
        fs::create_dir_all(&real).expect("real");
        if state {
            fs::create_dir_all(real.join("kxbps")).expect("state");
        }
        let alias = root.join("alias");
        symlink(&real, &alias).expect("alias");
        (root, real, alias)
    }

    #[test]
    fn an_existing_state_directory_is_canonical() {
        let (root, real, alias) = aliased("existing", true);
        let expected = real.join("kxbps").canonicalize().expect("canonical");
        assert_eq!(base(&alias.join("kxbps")), expected);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_state_directory_uses_its_parent() {
        let (root, real, alias) = aliased("missing", false);
        let expected = real.canonicalize().expect("canonical").join("kxbps");
        assert_eq!(base(&alias.join("kxbps")), expected);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn two_textual_paths_share_one_base() {
        let (root, real, alias) = aliased("alias", true);
        assert_eq!(base(&real.join("kxbps")), base(&alias.join("kxbps")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_plain_launch_shows() {
        let nav = navigation(&args(&["kxbps"]));
        assert!(nav.show);
        assert_eq!(nav.filter, None);
        assert_eq!(nav.section, None);
        assert_eq!(encode(&nav), "show");
    }

    #[test]
    fn a_tray_launch_stays_hidden() {
        let nav = navigation(&args(&["kxbps", "--tray"]));
        assert!(!nav.show);
        assert_eq!(encode(&nav), "tray");
    }

    #[test]
    fn filter_and_section_are_encoded() {
        let nav = navigation(&args(&[
            "kxbps",
            "--filter",
            "updates",
            "--section",
            "settings",
        ]));
        assert!(nav.show);
        assert_eq!(nav.filter.as_deref(), Some("updates"));
        assert_eq!(nav.section.as_deref(), Some("settings"));
        assert_eq!(encode(&nav), "show filter=updates section=settings");
    }

    #[test]
    fn combined_tray_keeps_filter() {
        let nav = navigation(&args(&["kxbps", "--tray", "--filter", "updates"]));
        assert!(!nav.show);
        assert_eq!(encode(&nav), "tray filter=updates");
    }

    #[test]
    fn argument_order_does_not_change_encoding() {
        let first = navigation(&args(&[
            "kxbps",
            "--section",
            "settings",
            "--filter",
            "updates",
        ]));
        let second = navigation(&args(&[
            "kxbps",
            "--filter",
            "updates",
            "--section",
            "settings",
        ]));
        assert_eq!(encode(&first), encode(&second));
        assert_eq!(encode(&first), "show filter=updates section=settings");
    }

    #[test]
    fn invalid_values_are_dropped() {
        let nav = navigation(&args(&["kxbps", "--filter", "bogus", "--section", "root"]));
        assert_eq!(nav.filter, None);
        assert_eq!(nav.section, None);
        assert_eq!(encode(&nav), "show");
    }

    #[test]
    fn missing_values_are_dropped() {
        let nav = navigation(&args(&["kxbps", "--filter"]));
        assert_eq!(nav.filter, None);
        assert_eq!(encode(&nav), "show");
    }

    #[test]
    fn the_first_occurrence_wins() {
        let nav = navigation(&args(&[
            "kxbps",
            "--filter",
            "updates",
            "--filter",
            "installed",
        ]));
        assert_eq!(nav.filter.as_deref(), Some("updates"));
    }

    #[test]
    fn every_supported_choice_is_accepted() {
        for filter in FILTERS {
            let nav = navigation(&args(&["kxbps", "--filter", filter]));
            assert_eq!(nav.filter.as_deref(), Some(*filter));
        }
        for section in SECTIONS {
            let nav = navigation(&args(&["kxbps", "--section", section]));
            assert_eq!(nav.section.as_deref(), Some(*section));
        }
    }

    fn held(ownership: Ownership) -> (Ownership, String) {
        (ownership, String::new())
    }

    #[test]
    fn the_wait_retries_while_the_parent_holds_the_lock() {
        let mut calls = 0;
        let (ownership, _) = wait_for_ownership(
            || {
                calls += 1;
                held(if calls < 3 {
                    Ownership::HeldByParent
                } else {
                    Ownership::Acquired
                })
            },
            Duration::from_secs(1),
            Duration::from_millis(1),
        );
        assert_eq!(ownership, Ownership::Acquired);
        assert_eq!(calls, 3);
    }

    #[test]
    fn a_failed_lock_keeps_its_message() {
        let mut calls = 0;
        let (ownership, message) = wait_for_ownership(
            || {
                calls += 1;
                (Ownership::Failed, String::from("no lock"))
            },
            Duration::from_secs(1),
            Duration::from_millis(1),
        );
        assert_eq!(ownership, Ownership::Failed);
        assert_eq!(message, "no lock");
        assert_eq!(calls, 1);
    }

    #[test]
    fn the_wait_gives_up_at_the_deadline() {
        let mut calls = 0;
        let (ownership, _) = wait_for_ownership(
            || {
                calls += 1;
                held(Ownership::Held)
            },
            Duration::ZERO,
            Duration::from_millis(1),
        );
        assert_eq!(ownership, Ownership::Held);
        assert_eq!(calls, 1);
    }
}
