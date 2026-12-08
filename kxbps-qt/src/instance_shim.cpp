// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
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
#include <QStringList>
#include <QThread>
#include <QTimer>

#include <memory>
#include <unistd.h>

namespace
{
constexpr int MAX_REQUEST = 128;

const QStringList FILTERS = {
    QStringLiteral("installed"),
    QStringLiteral("updates"),
    QStringLiteral("all"),
    QStringLiteral("queued"),
    QStringLiteral("explicit"),
    QStringLiteral("orphans"),
    QStringLiteral("held"),
};

const QStringList SECTIONS = {
    QStringLiteral("packages"),
    QStringLiteral("mirrors"),
    QStringLiteral("repositories"),
    QStringLiteral("settings"),
    QStringLiteral("help"),
    QStringLiteral("history"),
};

KxbpsInstance *g_instance = nullptr;
} // namespace

KxbpsInstance::KxbpsInstance(const QString &base, bool test_hooks, QObject *parent)
    : QObject(parent)
    , m_base(base)
    , m_lock(base + QStringLiteral(".lock"))
    , m_server(this)
    , m_socketName(base + QStringLiteral(".sock"))
    , m_test_hooks(test_hooks)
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
        QFile::setPermissions(
            m_lock.fileName(),
            QFileDevice::ReadOwner | QFileDevice::WriteOwner);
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
        // The holder is the parent: a restart.
        qint64 holder = 0;
        if (m_lock.getLockInfo(&holder, nullptr, nullptr) && holder == ::getppid()) {
            return HeldByParent;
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
        auto buffer = std::make_shared<QByteArray>();
        connect(socket, &QLocalSocket::readyRead, socket, [this, socket, buffer] {
            readRequest(socket, *buffer);
        });
        readRequest(socket, *buffer);
    }
}

void KxbpsInstance::readRequest(QLocalSocket *socket, QByteArray &buffer)
{
    buffer.append(socket->readAll());
    if (buffer.size() > MAX_REQUEST + 1) {
        socket->write("?", 1);
        socket->flush();
        buffer.clear();
        return;
    }
    const int end = buffer.indexOf('\n');
    if (end < 0) {
        return;
    }
    if (end > MAX_REQUEST) {
        socket->write("?", 1);
        socket->flush();
        buffer.clear();
        return;
    }
    const QByteArray line = buffer.left(end);
    buffer.clear();
    const bool handled = dispatch(line);
    socket->write(handled ? "K" : "?", 1);
    socket->flush();
}

bool KxbpsInstance::dispatch(const QByteArray &line)
{
    const QList<QByteArray> parts = line.split(' ');
    if (parts.isEmpty() || parts.first().isEmpty()) {
        return false;
    }
    bool show = false;
    if (parts.first() == "show") {
        show = true;
    } else if (parts.first() != "tray") {
        return false;
    }

    QString filter;
    QString section;
    for (int index = 1; index < parts.size(); ++index) {
        const QByteArray &part = parts.at(index);
        if (part.startsWith("filter=")) {
            const QString value = QString::fromUtf8(part.mid(7));
            if (!filter.isEmpty() || !FILTERS.contains(value)) {
                return false;
            }
            filter = value;
        } else if (part.startsWith("section=")) {
            const QString value = QString::fromUtf8(part.mid(8));
            if (!section.isEmpty() || !SECTIONS.contains(value)) {
                return false;
            }
            section = value;
        } else {
            return false;
        }
    }

    Q_EMIT navigationRequested(show, filter, section);
    return true;
}

void KxbpsInstance::recordNavigation(const QString &section, const QString &filter, bool visible)
{
    if (!m_test_hooks || qEnvironmentVariableIsEmpty("KXBPS_TEST_NAVIGATION")) {
        return;
    }
    QFile file(m_base + QStringLiteral(".navigation-test.log"));
    if (!file.open(QIODevice::WriteOnly | QIODevice::Append | QIODevice::Text)) {
        return;
    }
    file.write(section.toUtf8());
    file.putChar('\t');
    file.write(filter.toUtf8());
    file.putChar('\t');
    file.write(visible ? "1\n" : "0\n");
}

int kxbps_acquire_instance(const QString &base, bool test_hooks, QString &error)
{
    if (base.isEmpty()) {
        error = QStringLiteral("no state directory");
        return 2;
    }
    if (!g_instance) {
        g_instance = new KxbpsInstance(base, test_hooks, QCoreApplication::instance());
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

int kxbps_request_activation(
    const QString &base,
    const QString &request,
    int timeout_ms,
    QString &error
)
{
    if (base.isEmpty()) {
        error = QStringLiteral("no state directory");
        return 1;
    }
    const QByteArray payload = request.toUtf8();
    if (payload.isEmpty() || payload.size() > MAX_REQUEST || payload.contains('\n')) {
        error = QStringLiteral("invalid activation request");
        return 5;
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

    socket.write(payload + '\n');
    if (!socket.waitForBytesWritten(1000)) {
        error = socket.errorString();
        return 2;
    }
    if (!socket.waitForReadyRead(1000)) {
        error = socket.errorString();
        return 3;
    }
    const QByteArray reply = socket.read(1);
    if (reply == "K") {
        socket.disconnectFromServer();
        return 0;
    }
    if (reply == "?") {
        error = QStringLiteral("the running instance rejected the request");
        return 4;
    }
    error = QStringLiteral("the running instance answered with %1")
                .arg(QString::fromLatin1(reply));
    return 4;
}

void kxbps_test_quit_after(int delay_ms)
{
    QTimer::singleShot(delay_ms, qApp, [] {
        QCoreApplication::quit();
    });
}
