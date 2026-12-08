// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

    // The one desktop notification KXbps sends; whether to announce and the
    // reminder bookkeeping live in Rust.

import QtQuick
import org.kde.ki18n 1.0

QtObject {
    id: notifier

    property var installedBackend
    property var appBackend

    // Offers one announcement, if the backend decides one is due; `visible` is the window's
    // visibility, `startup` gates the start offer.
    function consider(visible, startup) {
        if (installedBackend === null || appBackend === null) {
            return ""
        }
        const raw = installedBackend.takeAnnouncement(visible, startup)
        if (raw.length === 0) {
            return ""
        }
        const offer = JSON.parse(raw)
        const count = Number(offer.count)
        // The sentences are written here, not in Rust; only `i18nd`/`i18ndp`
        // reach the catalogs.
        const body = offer.kind === "reminder"
            ? i18ndp("kxbps", "%1 package is still waiting to be installed.",
                     "%1 packages are still waiting to be installed.", count)
            : i18ndp("kxbps", "%1 package can be updated.",
                     "%1 packages can be updated.", count)
        appBackend.notify(i18nd("kxbps", "Updates available"),
                          body,
                          "kxbps-updates",
                          i18nd("kxbps", "Show KXbps"))
        return offer.kind
    }
}
