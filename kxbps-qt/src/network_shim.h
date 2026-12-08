// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// Network reachability, as `QNetworkInformation` reports it.
#pragma once

// The platform backend's reachability, as `QNetworkInformation::Reachability`: 0 Unknown, 1
// Disconnected, 2 Local, 3 Site, 4 Online.
int kxbps_network_reachability();
