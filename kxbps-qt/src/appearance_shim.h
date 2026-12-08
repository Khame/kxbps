// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QString>

/// Has a scheme file, or follows desktop.
bool kxbps_appearance_available(const QString &mode);

/// Applies the mode to the application.
void kxbps_apply_appearance(const QString &mode);
