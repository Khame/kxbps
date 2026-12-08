// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com> SPDX-
// License-Identifier.

#include "tray_shim.h"

#include "tray_item.h"

#include <QQmlContext>
#include <QQmlEngine>
#include <QVariant>

void kxbps_install_tray(QQmlEngine &engine)
{
    auto *tray = new KxbpsTray(&engine);
    engine.rootContext()->setContextProperty(QStringLiteral("trayBackend"),
                                             QVariant::fromValue(tray));
}
