// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Log lines for jobs.

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt::casting::Upcast;
use cxx_qt_lib::{QString, QVariant};
use qobject::QHash_i32_QByteArray;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;

        include!("cxx-qt-lib/core/qhash/qhash_i32_QByteArray.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;

        include!("cxx-qt-lib/qobjectmutptr.h");
        type QObjectMutPtr = cxx_qt_lib::QObjectMutPtr;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;

        include!("model_shim.h");
        type QAbstractItemModel;

        #[cxx_name = "kxbps_log_date"]
        fn log_date() -> QString;

        #[cxx_name = "kxbps_log_time"]
        fn log_time() -> QString;

        #[cxx_name = "kxbps_log_model_begin_insert_rows"]
        fn log_model_begin_insert_rows(model: Pin<&mut QAbstractItemModel>, first: i32, last: i32);

        #[cxx_name = "kxbps_log_model_end_insert_rows"]
        fn log_model_end_insert_rows(model: Pin<&mut QAbstractItemModel>);

        #[cxx_name = "kxbps_log_model_create_index"]
        fn log_model_create_index(model: &QAbstractItemModel, row: i32, column: i32)
        -> QModelIndex;

        #[cxx_name = "kxbps_log_model_begin_reset"]
        fn log_model_begin_reset(model: Pin<&mut QAbstractItemModel>);

        #[cxx_name = "kxbps_log_model_end_reset"]
        fn log_model_end_reset(model: Pin<&mut QAbstractItemModel>);
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractItemModel]
        #[qml_element]
        #[qml_uncreatable]
        #[qproperty(i32, count, READ, NOTIFY)]
        #[qproperty(u32, failure_revision, READ, NOTIFY)]
        type LogModel = super::LogModelRust;

        #[qinvokable]
        #[cxx_override]
        fn row_count(self: &LogModel, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn column_count(self: &LogModel, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &LogModel, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        fn role_names(self: &LogModel) -> QHash_i32_QByteArray;

        #[qinvokable]
        #[cxx_override]
        fn index(self: &LogModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[qinvokable]
        #[cxx_override]
        fn parent(self: &LogModel, index: &QModelIndex) -> QModelIndex;

        #[qinvokable]
        fn append(self: Pin<&mut LogModel>, line: &QString);

        /// Failure event; the drawer opens once.
        #[qinvokable]
        fn append_failure(self: Pin<&mut LogModel>, summary: &QString);

        /// Clipboard text.
        #[qinvokable]
        fn joined_text(self: &LogModel, timestamps: bool) -> QString;

        /// Clears the page log.
        #[qinvokable]
        fn clear(self: Pin<&mut LogModel>);
    }

    impl cxx_qt::Constructor<()> for LogModel {}
}

/// Role ids for QML.
pub mod role {
    /// `Qt::UserRole` boundary.
    const USER_ROLE: i32 = 256;

    pub const LINE: i32 = USER_ROLE;
    pub const TIMESTAMP: i32 = USER_ROLE + 1;
}

/// Role names for QML.
pub const ROLES: [(i32, &str); 2] = [(role::LINE, "line"), (role::TIMESTAMP, "timestamp")];

impl cxx_qt::Constructor<()> for qobject::LogModel {
    type BaseArguments = ();
    type NewArguments = ();
    type InitializeArguments = ();

    fn route_arguments(
        _: (),
    ) -> (
        Self::NewArguments,
        Self::BaseArguments,
        Self::InitializeArguments,
    ) {
        ((), (), ())
    }

    fn new(_: Self::NewArguments) -> LogModelRust {
        LogModelRust::default()
    }
}

/// One log row.
struct LogRow {
    line: String,
    timestamp: String,
}

/// Rust state.
#[derive(Default)]
pub struct LogModelRust {
    rows: Vec<LogRow>,
    count: i32,
    last_date: String,
    failure_revision: u32,
}

/// Failure line, apart from raw xbps output.
fn failure_line(summary: &str) -> Option<String> {
    (!summary.is_empty()).then(|| format!("kxbps: {summary}"))
}

impl LogModelRust {
    /// Appends a stamped row.
    fn push_at(&mut self, line: &str, date: &str, time: &str) -> usize {
        let timestamp = if self.last_date == date {
            time.to_string()
        } else {
            self.last_date = date.to_string();
            format!("{date} {time}")
        };
        self.rows.push(LogRow {
            line: line.to_string(),
            timestamp,
        });
        self.count = i32::try_from(self.rows.len()).unwrap_or(i32::MAX);
        self.rows.len() - 1
    }

    fn row_at(&self, row: i32) -> Option<&LogRow> {
        usize::try_from(row).ok().and_then(|row| self.rows.get(row))
    }

    fn line_at(&self, row: i32) -> Option<&str> {
        self.row_at(row).map(|row| row.line.as_str())
    }

    fn stamp_at(&self, row: i32) -> Option<&str> {
        self.row_at(row).map(|row| row.timestamp.as_str())
    }

    /// Copied log text.
    fn joined(&self, timestamps: bool) -> String {
        self.rows
            .iter()
            .map(|row| {
                if timestamps {
                    format!("{} {}", row.timestamp, row.line)
                } else {
                    row.line.clone()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.count = 0;
        self.last_date.clear();
    }

    /// Records one failure; returns its row.
    fn push_failure(&mut self, summary: &str, date: &str, time: &str) -> Option<usize> {
        let line = failure_line(summary)?;
        let row = self.push_at(&line, date, time);
        self.failure_revision = self.failure_revision.wrapping_add(1);
        Some(row)
    }
}

impl qobject::LogModel {
    fn row_count(&self, parent: &cxx_qt_lib::QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { self.count }
    }

    fn column_count(&self, parent: &cxx_qt_lib::QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { 1 }
    }

    fn data(&self, index: &cxx_qt_lib::QModelIndex, role: i32) -> cxx_qt_lib::QVariant {
        let text = match role {
            role::LINE => self.line_at(index.row()),
            role::TIMESTAMP => self.stamp_at(index.row()),
            _ => None,
        };
        match text {
            Some(text) => QVariant::from(&QString::from(text)),
            None => QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash_i32_QByteArray {
        crate::model_roles::role_names(&ROLES)
    }

    fn index(
        &self,
        row: i32,
        column: i32,
        parent: &cxx_qt_lib::QModelIndex,
    ) -> cxx_qt_lib::QModelIndex {
        if parent.is_valid() || column != 0 || row < 0 || row >= self.count {
            return cxx_qt_lib::QModelIndex::default();
        }
        let base = <qobject::LogModel as Upcast<qobject::QAbstractItemModel>>::upcast(self);
        qobject::log_model_create_index(base, row, column)
    }

    fn parent(&self, _index: &cxx_qt_lib::QModelIndex) -> cxx_qt_lib::QModelIndex {
        cxx_qt_lib::QModelIndex::default()
    }

    fn joined_text(&self, timestamps: bool) -> cxx_qt_lib::QString {
        cxx_qt_lib::QString::from(&self.joined(timestamps))
    }

    fn clear(mut self: Pin<&mut Self>) {
        if self.count == 0 {
            return;
        }
        qobject::log_model_begin_reset(base(self.as_mut()));
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.clear();
        }
        qobject::log_model_end_reset(base(self.as_mut()));
        self.as_mut().count_changed();
    }

    fn append(mut self: Pin<&mut Self>, line: &cxx_qt_lib::QString) {
        let text = line.to_string();
        let date = qobject::log_date().to_string();
        let time = qobject::log_time().to_string();
        let row = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.count
        };
        qobject::log_model_begin_insert_rows(base(self.as_mut()), row, row);
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.push_at(&text, &date, &time);
        }
        qobject::log_model_end_insert_rows(base(self.as_mut()));
        self.as_mut().count_changed();
    }

    fn append_failure(mut self: Pin<&mut Self>, summary: &cxx_qt_lib::QString) {
        let text = summary.to_string();
        if failure_line(&text).is_none() {
            return;
        }
        let date = qobject::log_date().to_string();
        let time = qobject::log_time().to_string();
        let row = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.count
        };
        qobject::log_model_begin_insert_rows(base(self.as_mut()), row, row);
        {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            data.push_failure(&text, &date, &time);
        }
        qobject::log_model_end_insert_rows(base(self.as_mut()));
        self.as_mut().count_changed();
        self.as_mut().failure_revision_changed();
    }
}

fn base(model: Pin<&mut qobject::LogModel>) -> Pin<&mut qobject::QAbstractItemModel> {
    <qobject::LogModel as Upcast<qobject::QAbstractItemModel>>::upcast_pin(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_appends_and_counts() {
        let mut model = LogModelRust::default();
        assert_eq!(model.count, 0);
        assert_eq!(
            model.push_at(
                "[*] Verifying package integrity...",
                "2026-12-04",
                "13:45:01"
            ),
            0
        );
        assert_eq!(
            model.push_at(
                "vim-9.1.1700_1: installed successfully.",
                "2026-12-04",
                "13:45:02"
            ),
            1
        );
        assert_eq!(model.count, 2);
        assert_eq!(
            model.line_at(1),
            Some("vim-9.1.1700_1: installed successfully.")
        );
        assert_eq!(model.stamp_at(0), Some("2026-12-04 13:45:01"));
        assert_eq!(model.stamp_at(1), Some("13:45:02"));
        assert_eq!(model.line_at(2), None);
    }

    #[test]
    fn joined_text_carries_the_stamps_in_order() {
        let mut model = LogModelRust::default();
        assert_eq!(model.joined(true), "", "an empty log copies as nothing");
        model.push_at("$ xbps-install -Su", "2026-12-04", "13:45:01");
        assert_eq!(model.joined(true), "2026-12-04 13:45:01 $ xbps-install -Su");
        model.push_at("2 packages will be installed.", "2026-12-04", "13:45:02");
        assert_eq!(
            model.joined(true),
            "2026-12-04 13:45:01 $ xbps-install -Su\n13:45:02 2 packages will be installed."
        );
    }

    #[test]
    fn joined_text_without_stamps_is_plain_lines() {
        let mut model = LogModelRust::default();
        model.push_at("$ xbps-install -Su", "2026-12-04", "13:45:01");
        model.push_at("2 packages will be installed.", "2026-12-04", "13:45:02");
        assert_eq!(
            model.joined(false),
            "$ xbps-install -Su\n2 packages will be installed."
        );
        assert_eq!(model.stamp_at(0), Some("2026-12-04 13:45:01"));
    }

    #[test]
    fn the_date_appears_once_per_day() {
        let mut model = LogModelRust::default();
        model.push_at("first", "2026-12-04", "23:59:58");
        model.push_at("second", "2026-12-04", "23:59:59");
        model.push_at("third", "2026-12-05", "00:00:01");
        assert_eq!(model.stamp_at(0), Some("2026-12-04 23:59:58"));
        assert_eq!(model.stamp_at(1), Some("23:59:59"));
        assert_eq!(model.stamp_at(2), Some("2026-12-05 00:00:01"));
    }

    #[test]
    fn clear_drops_rows_and_the_day() {
        let mut model = LogModelRust::default();
        model.push_at("first", "2026-12-04", "13:45:01");
        model.clear();
        assert_eq!(model.count, 0);
        assert_eq!(model.joined(true), "");
        model.push_at("next", "2026-12-04", "13:46:00");
        assert_eq!(model.stamp_at(0), Some("2026-12-04 13:46:00"));
    }

    #[test]
    fn role_table_has_the_line_and_timestamp_roles() {
        assert_eq!(ROLES, [(256, "line"), (257, "timestamp")]);
    }

    #[test]
    fn a_failure_line_carries_the_product_prefix() {
        assert_eq!(
            failure_line("xbps failed with exit code 2"),
            Some("kxbps: xbps failed with exit code 2".to_owned())
        );
        assert_eq!(failure_line(""), None, "an empty summary adds no line");
    }

    #[test]
    fn a_failure_is_one_row_and_one_event() {
        let mut model = LogModelRust::default();
        assert_eq!(
            model.push_failure("first", "2026-12-04", "13:45:01"),
            Some(0)
        );
        assert_eq!(model.count, 1);
        assert_eq!(model.failure_revision, 1);
        assert_eq!(model.line_at(0), Some("kxbps: first"));
        assert_eq!(
            model.push_failure("", "2026-12-04", "13:45:02"),
            None,
            "an empty summary is not an event"
        );
        assert_eq!(model.count, 1);
        assert_eq!(model.failure_revision, 1);
    }

    #[test]
    fn two_identical_failures_are_two_events() {
        let mut model = LogModelRust::default();
        model.push_failure("xbps failed", "2026-12-04", "13:45:01");
        model.push_failure("xbps failed", "2026-12-04", "13:45:02");
        assert_eq!(model.count, 2);
        assert_eq!(model.failure_revision, 2);
        assert_eq!(model.line_at(0), model.line_at(1));
    }

    #[test]
    fn raw_output_and_failures_share_the_log_in_order() {
        let mut model = LogModelRust::default();
        model.push_at("$ xbps-install -Su", "2026-12-04", "13:45:01");
        model.push_failure("xbps failed with exit code 2", "2026-12-04", "13:45:02");
        model.push_at("ERROR: transaction failed", "2026-12-04", "13:45:03");
        assert_eq!(
            model.joined(false),
            "$ xbps-install -Su\nkxbps: xbps failed with exit code 2\nERROR: transaction failed"
        );
        assert_eq!(model.failure_revision, 1);
    }

    #[test]
    fn clearing_keeps_the_event_counter_monotonic() {
        let mut model = LogModelRust::default();
        model.push_failure("first", "2026-12-04", "13:45:01");
        model.clear();
        assert_eq!(model.failure_revision, 1);
        model.push_failure("second", "2026-12-04", "13:46:00");
        assert_eq!(model.failure_revision, 2, "a new event is a new revision");
    }
}
