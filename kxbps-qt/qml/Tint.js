// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

.pragma library

// The wash a flat row gets from the theme's highlight colour; one alpha serves
// selected and pointer, and a third value means drift.

/// The selected row.
var selection = 0.2

/// The row under the pointer.
var hover = 0.1

/// The wash at `base`/`alpha`; every caller goes through `Qt.rgba`, so it is never rebuilt.
function wash(base, alpha) {
    return Qt.rgba(base.r, base.g, base.b, alpha)
}
