// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `roleNames` body the flat models share.

use cxx_qt_lib::QByteArray;
use cxx_qt_lib::QHash;
use cxx_qt_lib::QHashPair_i32_QByteArray;

/// Role widziane z QML.
/// Role ids and names for `roleNames`.
pub(crate) fn role_names(roles: &[(i32, &str)]) -> QHash<QHashPair_i32_QByteArray> {
    roles
        .iter()
        .map(|(id, name)| (*id, QByteArray::from(*name)))
        .collect()
}
