// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

.pragma library

// The backend publishes lists as JSON arrays in a string property (`QList` of
// structs does not cross the bridge), so the fallback lives here, not per view.

/// `json` as an array; `[]` when it is not one; a missing or unknown payload
/// means "no rows".
function array(json) {
    try {
        const parsed = JSON.parse(json)
        return Array.isArray(parsed) ? parsed : []
    } catch (error) {
        return []
    }
}
