// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Wspólne dane testowe.
//! Rest from `kxbps_core::test_support`.

use cxx_qt_lib::{QMap, QMapPair_QString_QVariant, QString};

/// `-p` answer for `key`; empty if absent.
pub fn text_of(map: &QMap<QMapPair_QString_QVariant>, key: &str) -> String {
    map.get(&QString::from(key))
        .and_then(|value| value.value::<QString>())
        .map(|value| value.to_string())
        .unwrap_or_default()
}
