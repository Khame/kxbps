// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

class QQmlEngine;

/// Installs the `fixedFontFamily` context property.
void kxbps_install_fonts(QQmlEngine &engine);
