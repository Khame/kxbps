// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fixtures for this crate's tests. The rest come from `kxbps_core::test_support`.

use cxx_qt_lib::{QMap, QMapPair_QString_QVariant, QString};

/// The string a `-p` answer holds under `key`, empty when the key is absent.
pub fn text_of(map: &QMap<QMapPair_QString_QVariant>, key: &str) -> String {
    map.get(&QString::from(key))
        .and_then(|value| value.value::<QString>())
        .map(|value| value.to_string())
        .unwrap_or_default()
}
