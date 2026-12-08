// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// A click on the notification popup, delivered to the backend that sent it.

#pragma once

#include <QDBusConnection>
#include <QObject>
#include <QString>

class NotificationWatcher : public QObject
{
    Q_OBJECT

public:
    // `owner` is the CXX-Qt backend; the watcher is parented to it and never
    // outlives it.
    explicit NotificationWatcher(QObject &owner)
        : QObject(&owner)
        , m_owner(owner)
    {
    }

    // Subscribes to the signal once per process. False when the session bus
    // refused the connection, which the caller reports.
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
        // Queued: the handler shows and raises the window, which does not
        // belong inside the D-Bus dispatch.
        QMetaObject::invokeMethod(&m_owner,
                                  "onNotificationAction",
                                  Qt::QueuedConnection,
                                  Q_ARG(uint, id),
                                  Q_ARG(QString, key));
    }

private:
    QObject &m_owner;
};
