// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com> SPDX-
// License-Identifier: GPL-3.0-or-later The tray icon, as a StatusNotifierItem.

#pragma once

class QQmlEngine;

/// Creates the tray and installs it as the `trayBackend` context property.
void kxbps_install_tray(QQmlEngine &engine);
