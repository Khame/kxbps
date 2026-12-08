// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

.pragma library

// The one place a glyph of the KXbps icon set is named; `KxbpsIcon` turns a
// name into a `qrc:` path, so a view never spells one.

var log = "log"
var installed = "installed"
var updates = "updates"
var available = "available"
var selected = "selected"
var manual = "manual"
var orphaned = "orphaned"
var locked = "locked"
var mirrors = "mirrors"
var repositories = "repositories"
var help = "help"
var settings = "settings"
var coffee = "coffee"
var website = "website"
var remove = "remove"

// Theme glyphs, set through `icon.name`; they live here so a toolbar and a row
// cannot spell the same glyph differently.
var refresh = "view-refresh"
var history = "history"
var apply = "dialog-ok-apply"
var clear = "edit-clear"
var file = "document-open"
