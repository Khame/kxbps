// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

#include "appearance_shim.h"

#include <QCoreApplication>
#include <QEvent>
#include <QGuiApplication>
#include <QStandardPaths>
#include <QVariant>

namespace {

// Scheme files; empty follows desktop.
QString schemePath(const QString &mode)
{
    if (mode != QLatin1String("light") && mode != QLatin1String("dark")) {
        return {};
    }
    const QString file = mode == QLatin1String("light")
        ? QStringLiteral("BreezeLight.colors")
        : QStringLiteral("BreezeDark.colors");
    return QStandardPaths::locate(QStandardPaths::GenericDataLocation,
                                  QStringLiteral("color-schemes/") + file);
}

} // namespace

bool kxbps_appearance_available(const QString &mode)
{
    if (mode != QLatin1String("light") && mode != QLatin1String("dark")) {
        return true;
    }
    return !schemePath(mode).isEmpty();
}

void kxbps_apply_appearance(const QString &mode)
{
    if (!qApp || !kxbps_appearance_available(mode)) {
        return;
    }
    const QString path = schemePath(mode);
    // Kirigami reads this; empty means desktop.
    qApp->setProperty("KDE_COLOR_SCHEME_PATH", QVariant(path));
    QEvent event(QEvent::ApplicationPaletteChange);
    QCoreApplication::sendEvent(qApp, &event);
}
