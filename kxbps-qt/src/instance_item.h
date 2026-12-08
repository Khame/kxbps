// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// One instance per user.

#pragma once

#include <QByteArray>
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
        HeldByParent,
    };

    explicit KxbpsInstance(const QString &base, bool test_hooks, QObject *parent = nullptr);

    Result acquire(QString *error);
    bool listen(QString *error);

    /// Test builds only.
    Q_INVOKABLE void recordNavigation(const QString &section, const QString &filter, bool visible);

Q_SIGNALS:
    /// A second launch asked.
    void navigationRequested(bool show, const QString &filter, const QString &section);

private:
    void onNewConnection();
    void readRequest(QLocalSocket *socket, QByteArray &buffer);
    bool dispatch(const QByteArray &line);

    QString m_base;
    QLockFile m_lock;
    QLocalServer m_server;
    QString m_socketName;
    bool m_test_hooks;
};
