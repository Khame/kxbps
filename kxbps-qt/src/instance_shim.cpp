// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

#include "instance_item.h"
#include "instance_shim.h"

#include <QCoreApplication>
#include <QDebug>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QLocalSocket>
#include <QQmlContext>
#include <QQmlEngine>
#include <QStandardPaths>
#include <QThread>
#include <QTimer>

#include <unistd.h>

namespace
{
QString instance_dir()
{
    const QString runtime = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
    if (!runtime.isEmpty()) {
        return runtime;
    }
    const QString fallback = QDir::tempPath() + QStringLiteral("/kxbps-%1").arg(::getuid());
    const QFileInfo info(fallback);
    if (info.exists()) {
        if (!info.isDir() || info.ownerId() != ::getuid()) {
            return QString();
        }
        QFile::setPermissions(fallback,
                              QFileDevice::ReadOwner | QFileDevice::WriteOwner
                                  | QFileDevice::ExeOwner);
        return fallback;
    }
    if (!QDir().mkpath(fallback)) {
        return QString();
    }
    QFile::setPermissions(fallback,
                          QFileDevice::ReadOwner | QFileDevice::WriteOwner | QFileDevice::ExeOwner);
    return fallback;
}

QString instance_path(const QString &suffix)
{
    const QString dir = instance_dir();
    if (dir.isEmpty()) {
        return QString();
    }
    return dir + QStringLiteral("/kxbps") + suffix;
}

KxbpsInstance *g_instance = nullptr;
} // namespace

KxbpsInstance::KxbpsInstance(QObject *parent)
    : QObject(parent)
    , m_lock(instance_path(QStringLiteral(".lock")))
    , m_server(this)
{
}

KxbpsInstance::Result KxbpsInstance::acquire(QString *error)
{
    if (m_lock.fileName().isEmpty()) {
        *error = QStringLiteral("no per-user runtime directory");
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
    m_socketName = instance_path(QStringLiteral(".sock"));
    if (m_socketName.isEmpty()) {
        *error = QStringLiteral("no per-user runtime directory");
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

int kxbps_acquire_instance(QString &error)
{
    if (!g_instance) {
        g_instance = new KxbpsInstance(QCoreApplication::instance());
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

int kxbps_request_activation(bool show, int timeout_ms, QString &error)
{
    const QString name = instance_path(QStringLiteral(".sock"));
    if (name.isEmpty()) {
        error = QStringLiteral("no per-user runtime directory");
        return 1;
    }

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
