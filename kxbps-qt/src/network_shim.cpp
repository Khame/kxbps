// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

#include "network_shim.h"

#include <QtNetwork/QNetworkInformation>

// No backend loaded yet, or loading failed.
namespace {

enum : int { NOT_LOADED = -1, UNKNOWN = 0 };

int g_backend = NOT_LOADED;
bool g_loaded = false;

} // namespace

int kxbps_network_reachability()
{
    // `loadDefaultBackend` is documented to return true when a backend is already loaded,
    // so a repeated call is cheap.
    if (!g_loaded) {
        g_loaded = true;
        // On Linux the platform backend is NetworkManager.
        if (!QNetworkInformation::loadDefaultBackend()) {
            g_backend = NOT_LOADED;
            return g_backend;
        }
    }
    const QNetworkInformation *info = QNetworkInformation::instance();
    if (info == nullptr) {
        g_backend = UNKNOWN;
        return g_backend;
    }
    g_backend = static_cast<int>(info->reachability());
    return g_backend;
}
