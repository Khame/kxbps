// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Nettwork reachability, as `QNetworkInformation` reports it.
#pragma once

// Wartości osiągalności jak w Qt.
// 0 Unknown, 1 Disconnected, 2 Local.
// 3 Site, 4 Online.
int kxbps_network_reachability();
