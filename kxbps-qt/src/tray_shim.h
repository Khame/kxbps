// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev> SPDX-
// License-Identifier: GPL-3.0-or-later The tray icon, as a StatusNotifierItem.

#pragma once

class QQmlEngine;

/// Ikona w zasobniku.
/// Create tray; install `trayBackend` context property.
void kxbps_install_tray(QQmlEngine &engine);
