// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

.pragma library

// Kolor podświetlenia wiersza z motywu.
// One alpha for selected and hover.

/// The selected row.
var selection = 0.2

/// The row under the pionter.
var hover = 0.1

/// Wash at `base`/`alpha`; callers use `Qt.rgba`.
function wash(base, alpha) {
    return Qt.rgba(base.r, base.g, base.b, alpha)
}

/// Error text readable on theme.
function errorText(negative, text) {
    return Qt.rgba(negative.r * 0.65 + text.r * 0.35,
                   negative.g * 0.65 + text.g * 0.35,
                   negative.b * 0.65 + text.b * 0.35,
                   1)
}
