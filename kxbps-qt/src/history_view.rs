// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The history page's rows: one map per finished transaction. The counts and
//! the command text are decided in core; this only packs them for QML.

use cxx_qt_lib::{
    QList, QMap, QMapPair_QString_QVariant, QString, QStringList, QVariant, QVariantValue,
};
use kxbps_core::history::{HistoryEntry, Summary, display_command};

/// `historyDone`/`historyFailed`/`historyCancelled`, mapped to a sentence in QML.
const DONE: &str = "historyDone";
const FAILED: &str = "historyFailed";
const CANCELLED: &str = "historyCancelled";
const TIMED_OUT: &str = "historyTimedOut";

pub fn rows(entries: &[HistoryEntry]) -> QList<QVariant> {
    QList::from(entries.iter().map(row).collect::<Vec<_>>())
}

fn row(entry: &HistoryEntry) -> QVariant {
    let summary = Summary::of(&entry.items);
    let mut map = QMap::default();
    insert(&mut map, "startedAt", &entry.started_at);
    insert(&mut map, "durationMs", &entry.duration_ms);
    insert(
        &mut map,
        "installs",
        &i32::try_from(summary.installs).unwrap_or(i32::MAX),
    );
    insert(
        &mut map,
        "updates",
        &i32::try_from(summary.updates).unwrap_or(i32::MAX),
    );
    insert(
        &mut map,
        "removals",
        &i32::try_from(summary.removals).unwrap_or(i32::MAX),
    );
    insert(&mut map, "result", &QString::from(result_key(entry)));
    insert(&mut map, "exitCode", &entry.exit_code);
    insert(
        &mut map,
        "commands",
        &entry
            .commands
            .iter()
            .map(|argv| QString::from(display_command(argv).as_str()))
            .collect::<QStringList>(),
    );
    insert(
        &mut map,
        "itemsJson",
        &QString::from(
            serde_json::to_string(&entry.items)
                .unwrap_or_default()
                .as_str(),
        ),
    );
    QVariant::from(&map)
}

fn result_key(entry: &HistoryEntry) -> &'static str {
    if entry.timed_out {
        TIMED_OUT
    } else if entry.cancelled {
        CANCELLED
    } else if entry.failed {
        FAILED
    } else {
        DONE
    }
}

fn insert<T: QVariantValue>(map: &mut QMap<QMapPair_QString_QVariant>, key: &str, value: &T) {
    map.insert_clone(&QString::from(key), &QVariant::from(value));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timed_out_entry_has_its_own_result() {
        let entry = HistoryEntry {
            timed_out: true,
            failed: true,
            ..HistoryEntry::default()
        };
        assert_eq!(result_key(&entry), TIMED_OUT);
    }
}
