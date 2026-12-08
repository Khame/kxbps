// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

#include "instance_item.h"
#include "instance_shim.h"

#include <QCoreApplication>
#include <QDebug>
#include <QDir>
#include <QElapsedTimer>
#include <QFileInfo>
#include <QLocalSocket>
#include <QQmlContext>
#include <QQmlEngine>
#include <QThread>
#include <QTimer>

namespace
{
KxbpsInstance *g_instance = nullptr;
} // namespace

KxbpsInstance::KxbpsInstance(const QString &base, QObject *parent)
    : QObject(parent)
    , m_lock(base + QStringLiteral(".lock"))
    , m_server(this)
    , m_socketName(base + QStringLiteral(".sock"))
{
}

KxbpsInstance::Result KxbpsInstance::acquire(QString *error)
{
    if (m_lock.fileName().isEmpty()) {
        *error = QStringLiteral("no state directory");
        return Failed;
    }
    const QString parent = QFileInfo(m_lock.fileName()).absolutePath();
    if (!QDir().mkpath(parent)) {
        *error = QStringLiteral("cannot create %1").arg(parent);
        return Failed;
    }
    if (m_lock.tryLock(0)) {
        return Acquired;
    }
    if (m_lock.error() == QLockFile::LockFailedError) {
        // A directory is no lock.
        const QFileInfo info(m_lock.fileName());
        if (info.exists() && !info.isFile()) {
            *error = QStringLiteral("the instance lock path is not usable: %1")
                        .arg(m_lock.fileName());
            return Failed;
        }
        return Held;
    }
    if (m_lock.error() == QLockFile::PermissionError) {
        *error = QStringLiteral("cannot create the instance lock: %1").arg(m_lock.fileName());
    } else {
        *error = QStringLiteral("cannot use the instance lock: %1").arg(m_lock.fileName());
    }
    return Failed;
}

bool KxbpsInstance::listen(QString *error)
{
    if (m_socketName.isEmpty()) {
        *error = QStringLiteral("no state directory");
        return false;
    }
    const QString parent = QFileInfo(m_socketName).absolutePath();
    if (!QDir().mkpath(parent)) {
        *error = QStringLiteral("cannot create %1").arg(parent);
        return false;
    }
    QLocalServer::removeServer(m_socketName);
    m_server.setSocketOptions(QLocalServer::UserAccessOption);
    if (!m_server.listen(m_socketName)) {
        *error = m_server.errorString();
        return false;
    }
    connect(&m_server, &QLocalServer::newConnection, this, &KxbpsInstance::onNewConnection);
    return true;
}

void KxbpsInstance::onNewConnection()
{
    while (QLocalSocket *socket = m_server.nextPendingConnection()) {
        connect(socket, &QLocalSocket::disconnected, socket, &QObject::deleteLater);
        connect(socket, &QLocalSocket::readyRead, socket, [this, socket] {
            readRequest(socket);
        });
        readRequest(socket);
    }
}

void KxbpsInstance::readRequest(QLocalSocket *socket)
{
    if (socket->bytesAvailable() <= 0) {
        return;
    }
    const QByteArray request = socket->read(1);
    if (request == "S") {
        Q_EMIT showRequested();
        socket->write("K", 1);
    } else if (request == "T") {
        socket->write("K", 1);
    } else {
        socket->write("?", 1);
    }
    socket->flush();
}

int kxbps_acquire_instance(const QString &base, QString &error)
{
    if (base.isEmpty()) {
        error = QStringLiteral("no state directory");
        return 2;
    }
    if (!g_instance) {
        g_instance = new KxbpsInstance(base, QCoreApplication::instance());
    }
    return g_instance->acquire(&error);
}

void kxbps_install_instance(QQmlEngine &engine)
{
    engine.rootContext()->setContextProperty(QStringLiteral("instanceBackend"), g_instance);
}

void kxbps_start_instance()
{
    if (!g_instance) {
        return;
    }
    QString error;
    if (!g_instance->listen(&error)) {
        qWarning("kxbps: a second launch cannot reach this instance: %s", qUtf8Printable(error));
    }
}

int kxbps_request_activation(const QString &base, bool show, int timeout_ms, QString &error)
{
    if (base.isEmpty()) {
        error = QStringLiteral("no state directory");
        return 1;
    }
    const QString name = base + QStringLiteral(".sock");

    QLocalSocket socket;
    QElapsedTimer timer;
    timer.start();
    forever {
        socket.connectToServer(name);
        const int remaining = timeout_ms - int(timer.elapsed());
        if (remaining <= 0) {
            error = socket.errorString();
            return 1;
        }
        if (socket.waitForConnected(qMin(remaining, 200))) {
            break;
        }
        socket.abort();
        QThread::msleep(50);
    }

    socket.write(show ? "S" : "T", 1);
    if (!socket.waitForBytesWritten(1000)) {
        error = socket.errorString();
        return 2;
    }
    if (!socket.waitForReadyRead(1000)) {
        error = socket.errorString();
        return 3;
    }
    const QByteArray reply = socket.read(1);
    if (reply != "K") {
        error = QStringLiteral("the running instance answered with %1")
                    .arg(QString::fromLatin1(reply));
        return 4;
    }
    socket.disconnectFromServer();
    return 0;
}

void kxbps_test_quit_after(int delay_ms)
{
    QTimer::singleShot(delay_ms, qApp, [] {
        QCoreApplication::quit();
    });
}
