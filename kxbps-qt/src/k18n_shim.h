// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com> SPDX-
// License-Identifier.

#pragma once

class QQmlEngine;

void kxbps_setup_i18n(QQmlEngine &engine);

/// Caps the application font at 10 pt.
void kxbps_set_compact_font();
