// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

.pragma library

// JSON z backendu.
// Lists arrive as JSON strings.
// Fallback lives here, not per view.

/// `json` as an array; `[]` otherwise.
/// A missing payload means no rows.
function array(json) {
    try {
        const parsed = JSON.parse(json)
        return Array.isArray(parsed) ? parsed : []
    } catch (error) {
        return []
    }
}
