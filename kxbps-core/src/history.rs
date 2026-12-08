// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a finished transaction leaves behind, in `history.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::store::StoreError;
use crate::types::PlanItem;

/// The file keeps the newest entries only; the cap is what stops it growing.
pub const LIMIT: usize = 200;
pub const HISTORY_FILE: &str = "history.json";

/// One transaction that actually ran. A dry run leaves no entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
            entries: history.entries,
        },
    )
}

/// The file itself: one object, so a later field does not break older files.
#[derive(Serialize, Deserialize)]
struct HistoryFile {
    entries: Vec<HistoryEntry>,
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
    fn a_broken_file_starts_empty_and_says_so() {
        let dir = TempDir::new("history-broken");
        std::fs::write(dir.path().join(HISTORY_FILE), b"{not json").expect("seed");

        let (history, broken) = History::load_at(dir.path());
        assert!(broken, "the window has to know the file was unreadable");
        assert!(history.is_empty());
    }
}
