// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// One instance per user.

#pragma once

#include <QLocalServer>
#include <QLockFile>
#include <QObject>
#include <QString>

class QLocalSocket;

/// Owns the lock and socket.
class KxbpsInstance : public QObject
{
    Q_OBJECT

public:
    enum Result {
        Acquired,
        Held,
        Failed,
    };

    explicit KxbpsInstance(const QString &base, QObject *parent = nullptr);

    Result acquire(QString *error);
    bool listen(QString *error);

Q_SIGNALS:
    /// A second launch asked.
    void showRequested();

private:
    void onNewConnection();
    void readRequest(QLocalSocket *socket);

    QLockFile m_lock;
    QLocalServer m_server;
    QString m_socketName;
};
