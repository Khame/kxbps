// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a finished transaction leaves behind, in `history.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::store::StoreError;
use crate::types::{PlanAction, PlanItem};

/// The file keeps the newest entries only; the cap is what stops it growing.
pub const LIMIT: usize = 200;
/// The file's own version; a later field is added with a default, not a rewrite.
pub const SCHEMA: u32 = 1;
pub const HISTORY_FILE: &str = "history.json";

/// One transaction that actually ran. A dry run leaves no entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryEntry {
    /// Epoch milliseconds when the job started.
    pub started_at: i64,
    /// How long the commands ran, in milliseconds.
    pub duration_ms: i64,
    /// The argv lists that ran, in order.
    pub commands: Vec<Vec<String>>,
    pub items: Vec<PlanItem>,
    pub exit_code: i32,
    pub failed: bool,
    pub cancelled: bool,
    /// The deadline passed before the process exited.
    pub timed_out: bool,
}

#[derive(Debug, Default)]
pub struct History {
    entries: Vec<HistoryEntry>,
}

impl History {
    /// Reads the file; the flag says it existed and could not be parsed, so the
    /// window can report it instead of pretending the history is new.
    pub fn load_at(dir: &Path) -> (Self, bool) {
        let Ok(bytes) = std::fs::read(dir.join(HISTORY_FILE)) else {
            return (Self::default(), false);
        };
        match serde_json::from_slice::<HistoryFile>(&bytes) {
            Ok(file) => (
                Self {
                    entries: file.entries,
                },
                false,
            ),
            Err(_) => (Self::default(), true),
        }
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// How many packages of each kind an entry touched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub installs: usize,
    pub updates: usize,
    pub removals: usize,
}

impl Summary {
    pub fn of(items: &[PlanItem]) -> Self {
        let mut summary = Self::default();
        for item in items {
            match item.action {
                PlanAction::Install | PlanAction::Reinstall => summary.installs += 1,
                PlanAction::Update => summary.updates += 1,
                PlanAction::Remove => summary.removals += 1,
            }
        }
        summary
    }
}

/// The command as the history shows it: the privilege wrapper is noise.
pub fn display_command(argv: &[String]) -> String {
    let argv = match argv.first().map(String::as_str) {
        Some("pkexec") if argv.len() > 1 => &argv[1..],
        _ => argv,
    };
    argv.join(" ")
}

/// Appends one entry, drops the oldest past [`LIMIT`] and writes the file.
pub fn record_at(dir: &Path, entry: HistoryEntry) -> Result<(), StoreError> {
    crate::store::ensure_dir(dir)?;
    let (mut history, _) = History::load_at(dir);
    history.entries.push(entry);
    let excess = history.entries.len().saturating_sub(LIMIT);
    history.entries.drain(..excess);
    crate::store::write_json(
        dir,
        HISTORY_FILE,
        &HistoryFile {
            schema: SCHEMA,
            entries: history.entries,
        },
    )
}

/// The file itself: one object, so a later field does not break older files.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct HistoryFile {
    schema: u32,
    entries: Vec<HistoryEntry>,
}

impl Default for HistoryFile {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            entries: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{TempDir, item};
    use crate::types::PlanAction;

    fn entry(started_at: i64) -> HistoryEntry {
        HistoryEntry {
            started_at,
            duration_ms: 4_200,
            commands: vec![
                vec!["xbps-install".to_owned(), "-S".to_owned(), "-y".to_owned()],
                vec!["xbps-remove".to_owned(), "-y".to_owned(), "vim".to_owned()],
            ],
            items: vec![
                item("vim", PlanAction::Install, None, Some("9.1_1")),
                item("nano", PlanAction::Remove, Some("8.0_1"), None),
            ],
            exit_code: 0,
            failed: false,
            cancelled: false,
            timed_out: false,
        }
    }

    #[test]
    fn a_recorded_entry_survives_a_round_trip() {
        let dir = TempDir::new("history-roundtrip");
        record_at(dir.path(), entry(1_700_000_000_000)).expect("record");

        let (history, broken) = History::load_at(dir.path());
        assert!(!broken, "a file this crate wrote is readable");
        assert_eq!(history.entries(), [entry(1_700_000_000_000)]);
    }

    #[test]
    fn a_missing_file_is_an_empty_history_and_not_a_broken_one() {
        let dir = TempDir::new("history-missing");
        let (history, broken) = History::load_at(dir.path());
        assert!(history.is_empty());
        assert!(!broken);
    }

    #[test]
    fn the_file_keeps_the_last_two_hundred_entries() {
        let dir = TempDir::new("history-cap");
        for started_at in 0..=(LIMIT as i64) {
            record_at(dir.path(), entry(started_at)).expect("record");
        }

        let (history, broken) = History::load_at(dir.path());
        assert!(!broken);
        assert_eq!(history.len(), LIMIT, "the cap holds");
        assert_eq!(
            history.entries().first().map(|entry| entry.started_at),
            Some(1),
            "the oldest entry is the one dropped"
        );
        assert_eq!(
            history.entries().last().map(|entry| entry.started_at),
            Some(LIMIT as i64),
            "the newest entry is the last one"
        );
    }

    #[test]
    fn the_summary_counts_installs_updates_and_removals() {
        let items = vec![
            item("vim", PlanAction::Install, None, Some("9.1_1")),
            item("nano", PlanAction::Update, Some("8.0_1"), Some("8.1_1")),
            item("sl", PlanAction::Remove, Some("5.0_1"), None),
            item("curl", PlanAction::Install, None, Some("8.0_1")),
        ];

        assert_eq!(
            Summary::of(&items),
            Summary {
                installs: 2,
                updates: 1,
                removals: 1,
            }
        );
    }

    #[test]
    fn a_reinstall_counts_as_an_install() {
        let items = vec![item(
            "vim",
            PlanAction::Reinstall,
            Some("9.1_1"),
            Some("9.1_1"),
        )];

        assert_eq!(Summary::of(&items).installs, 1);
    }

    #[test]
    fn an_entry_without_packages_has_a_zero_summary() {
        assert_eq!(Summary::of(&[]), Summary::default());
    }

    #[test]
    fn the_displayed_command_drops_the_privilege_wrapper() {
        assert_eq!(
            display_command(&[
                "pkexec".to_owned(),
                "/usr/bin/xbps-install".to_owned(),
                "-S".to_owned(),
            ]),
            "/usr/bin/xbps-install -S"
        );
        assert_eq!(
            display_command(&["xbps-remove".to_owned(), "-y".to_owned(), "vim".to_owned()]),
            "xbps-remove -y vim"
        );
        assert_eq!(display_command(&[]), "");
        assert_eq!(
            display_command(&["pkexec".to_owned()]),
            "pkexec",
            "a bare wrapper is still a command"
        );
    }

    #[test]
    fn an_entry_from_an_older_version_still_loads() {
        let dir = TempDir::new("history-older");
        // What 0.13 writes today, minus `durationMs` and `schema`.
        std::fs::write(
            dir.path().join(HISTORY_FILE),
            br#"{"entries":[{"startedAt":7,"commands":[["xbps-install","-S"]],"items":[],"exitCode":0,"failed":false,"cancelled":false}]}"#,
        )
        .expect("seed");

        let (history, broken) = History::load_at(dir.path());

        assert!(!broken, "a missing field must not invalidate the file");
        assert_eq!(history.len(), 1);
        assert_eq!(history.entries()[0].started_at, 7);
        assert_eq!(history.entries()[0].duration_ms, 0);
        assert_eq!(history.entries()[0].commands.len(), 1);
    }

    #[test]
    fn the_file_carries_its_schema() {
        let dir = TempDir::new("history-schema");
        record_at(dir.path(), entry(1)).expect("record");

        let raw = std::fs::read_to_string(dir.path().join(HISTORY_FILE)).expect("read");
        assert!(raw.contains(&format!("\"schema\": {SCHEMA}")), "{raw}");
    }

    #[test]
    fn a_broken_file_starts_empty_and_says_so() {
        let dir = TempDir::new("history-broken");
        std::fs::write(dir.path().join(HISTORY_FILE), b"{not json").expect("seed");

        let (history, broken) = History::load_at(dir.path());
        assert!(broken, "the window has to know the file was unreadable");
        assert!(history.is_empty());
    }
}
