// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Klik w powiadomienie.
// Ppup click, delivered to the sending backend.

#pragma once

#include <QDBusConnection>
#include <QObject>
#include <QString>

class NotificationWatcher : public QObject
{
    Q_OBJECT

public:
    // `owner` is the CXX-Qt backend.
    // The watcher never outlives it.
    explicit NotificationWatcher(QObject &owner)
        : QObject(&owner)
        , m_owner(owner)
    {
    }

    // Subscribe once per process.
    // False if the session bus refuses.
    bool watch()
    {
        return QDBusConnection::sessionBus().connect(
            QStringLiteral("org.freedesktop.Notifications"),
            QStringLiteral("/org/freedesktop/Notifications"),
            QStringLiteral("org.freedesktop.Notifications"),
            QStringLiteral("ActionInvoked"),
            QStringLiteral("us"),
            this,
            SLOT(onActionInvoked(uint, QString)));
    }

private Q_SLOTS:
    void onActionInvoked(uint id, const QString &key)
    {
        // Queued: raise the window, not in D-Bus.
        QMetaObject::invokeMethod(&m_owner,
                                  "onNotificationAction",
                                  Qt::QueuedConnection,
                                  Q_ARG(uint, id),
                                  Q_ARG(QString, key));
    }

private:
    QObject &m_owner;
};
