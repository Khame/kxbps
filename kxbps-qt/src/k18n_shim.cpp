// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later
//
    // Tłumaczenia dla QML.
    // `setupLocalizedContext()` instals the `i18n*` functions.

#include <QQmlEngine>

#include <QFont>
#include <QGuiApplication>

#include <KLocalizedQmlContext>
#include <KLocalizedString>

void kxbps_setup_i18n(QQmlEngine &engine)
{
    KLocalizedString::setApplicationDomain("kxbps");
    KLocalization::setupLocalizedContext(&engine);
}

void kxbps_set_compact_font()
{
    QFont font = QGuiApplication::font();
    if (font.pointSize() > 10) {
        font.setPointSize(10);
        QGuiApplication::setFont(font);
    }
}
