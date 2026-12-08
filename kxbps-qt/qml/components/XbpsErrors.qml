// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// The sentence for a failed xbps read, shared by the table, the details pane and
// the files dialog. An unknown key returns "" so the caller adds its own.

import QtQml

QtObject {
    // Failed read sentence, table and search.
    function readText(key, args) {
        if (key === "errorXbpsEmpty") {
            return i18nd("kxbps", "%1 printed no packages.",
                         args.length > 0 ? args[0] : "")
        }
        const shared = text(key, args)
        if (shared.length > 0) {
            return shared
        }
        return i18nd("kxbps", "Could not read the installed packages: %1",
                     args.length > 0 ? args[0] : "")
    }

    function text(key, args) {
        const a = args.length > 0 ? args[0] : ""
        const b = args.length > 1 ? args[1] : ""
        const c = args.length > 2 ? args[2] : ""
        switch (key) {
        case "errorXbpsStart":
            return i18nd("kxbps", "Could not run %1: %2", a, b)
        case "errorXbpsTimeout":
            return i18nd("kxbps", "%1 did not answer within %2 seconds.", a, b)
        case "errorXbpsExit":
            // A dangling colon when xbps exits with an empty stderr.
            return c.length > 0
                   ? i18nd("kxbps", "%1 failed with exit code %2: %3", a, b, c)
                   : i18nd("kxbps", "%1 failed with exit code %2.", a, b)
        case "errorXbpsOutput":
            return i18nd("kxbps", "%1 printed a line this version does not understand (line %2): %3", a, b, c)
        case "errorXbpsEmpty":
            return i18nd("kxbps", "%1 printed nothing.", a)
        }
        return ""
    }
}
