// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

#include "font_shim.h"

#include <QFontDatabase>
#include <QQmlContext>
#include <QQmlEngine>
#include <QString>

void kxbps_install_fonts(QQmlEngine &engine)
{
    // The desktop fixed font.
    const QString family = QFontDatabase::systemFont(QFontDatabase::FixedFont).family();
    engine.rootContext()->setContextProperty(QStringLiteral("fixedFontFamily"), family);
}
