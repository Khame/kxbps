// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Commit, row-change and size/format helpers.

use std::collections::HashMap;
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt::casting::Upcast;
use cxx_qt_lib::{QString, QVariant};
use kxbps_core::{QueueAction, UpdateEntry, byte_decimals, format_bytes};

use super::PackageModelRust;
use super::qobject;

/// Commits a snapshot change and notifies QML.
pub(super) fn commit(
    mut model: Pin<&mut qobject::PackageModel>,
    rows_changed: bool,
    rows: Vec<u32>,
    affected: Vec<i32>,
) {
    if rows_changed {
        qobject::model_begin_reset(base(model.as_mut()));
        {
            let data = Pin::get_mut(model.as_mut().rust_mut());
            data.assign_rows(rows);
        }
        qobject::model_end_reset(base(model.as_mut()));
        model.as_mut().count_changed();
        return;
    }
    for (first, last) in ranges(&affected) {
        qobject::model_data_changed(base(model.as_mut()), first, last);
    }
}

pub(super) fn ranges(rows: &[i32]) -> Vec<(i32, i32)> {
    let mut ranges: Vec<(i32, i32)> = Vec::new();
    for &row in rows {
        match ranges.last_mut() {
            Some((_, last)) if *last + 1 == row => *last = row,
            _ => ranges.push((row, row)),
        }
    }
    ranges
}

/// Applies a change; resets on row movement.
pub(super) fn apply_change(
    mut model: Pin<&mut qobject::PackageModel>,
    mutate: impl FnOnce(&mut PackageModelRust),
) {
    let rows = {
        let data = Pin::get_mut(model.as_mut().rust_mut());
        mutate(data);
        data.compute_rows()
    };
    let unchanged = {
        let data = Pin::get_mut(model.as_mut().rust_mut());
        data.rows == rows
    };
    // zmiana bez ruchu wierszy
    if unchanged {
        return;
    }

    qobject::model_begin_reset(base(model.as_mut()));
    {
        let data = Pin::get_mut(model.as_mut().rust_mut());
        data.assign_rows(rows);
    }
    qobject::model_end_reset(base(model.as_mut()));
    model.count_changed();
}

pub(super) fn base(
    model: Pin<&mut qobject::PackageModel>,
) -> Pin<&mut qobject::QAbstractItemModel> {
    <qobject::PackageModel as Upcast<qobject::QAbstractItemModel>>::upcast_pin(model)
}

pub(super) fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

pub(super) fn boolean(value: bool) -> QVariant {
    QVariant::from(&value)
}

/// Humanised size, empty when none was read;
/// a size-less row must not rendder zero.
pub(super) fn size_text(bytes: Option<u64>) -> QVariant {
    match bytes {
        // Zero bytes is real for transitional packages;
        // it must not render as `0 B`.
        Some(0) => text(""),
        Some(bytes) => text(&format_size(bytes)),
        // Unknown means an invalid variant, not zero.
        None => QVariant::default(),
    }
}

/// Raw bytes for sorting; unknown is invalid.
pub(super) fn size_bytes(bytes: Option<u64>) -> QVariant {
    match bytes {
        Some(bytes) => QVariant::from(&bytes),
        None => QVariant::default(),
    }
}

/// `4.0 MiB`, core thresholds and app decimals.
pub(crate) fn format_size(bytes: u64) -> String {
    let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
    let (value, unit) = format_bytes(bytes);
    format!(
        "{:.*} {}",
        usize::from(byte_decimals(bytes)),
        value,
        unit.symbol()
    )
}

/// Queue action wire key, the store's spelling.
pub(crate) fn queue_key(action: QueueAction) -> &'static str {
    match action {
        QueueAction::Install => "install",
        QueueAction::Remove => "remove",
        QueueAction::Update => "update",
        QueueAction::Reinstall => "reinstall",
    }
}

/// Sizes as a name -> bytes map;
/// names (broken answers) keep their first entry.
pub(super) fn sizes_of(entries: &[kxbps_core::SizeEntry]) -> HashMap<String, u64> {
    let mut sizes: HashMap<String, u64> = HashMap::with_capacity(entries.len());
    for entry in entries {
        sizes.entry(entry.name.clone()).or_insert(entry.bytes);
    }
    sizes
}

pub(super) fn update_sizes_of(updates: &[UpdateEntry]) -> HashMap<String, (u64, u64)> {
    updates
        .iter()
        .map(|update| {
            (
                update.name.clone(),
                (update.installed_size, update.download_size),
            )
        })
        .collect()
}
