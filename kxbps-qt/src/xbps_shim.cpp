// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

#include "xbps_shim.h"

#include <QtCore/QElapsedTimer>
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QJsonValue>
#include <QtCore/QProcess>
#include <QtCore/QStringList>

namespace {

// xbps prints package descriptions in UTF-8 regardless of the locale.
constexpr int DEFAULT_TIMEOUT_MS = 30000;

// How long a killed process gets to be reaped before the reply is built anyway.
constexpr int KILL_GRACE_MS = 2000;

// Short enough that a GUI cancel is noticed promptly, long enough to avoid a
// busy loop.
constexpr int POLL_MS = 250;

QString reply(int exitCode, const QString &out, const QString &err, bool timedOut,
              bool started = true, bool signalled = false)
{
    QJsonObject object;
    object.insert(QStringLiteral("exitCode"), exitCode);
    object.insert(QStringLiteral("stdout"), out);
    object.insert(QStringLiteral("stderr"), err);
    object.insert(QStringLiteral("timedOut"), timedOut);
    object.insert(QStringLiteral("started"), started);
    object.insert(QStringLiteral("signalled"), signalled);
    return QString::fromUtf8(QJsonDocument(object).toJson(QJsonDocument::Compact));
}

// A request that cannot become a process is still a reply, so Rust decodes one
// shape.
QString request_error(const QString &reason)
{
    return reply(-1, QString(), reason, false, false, false);
}

// Splits whatever arrived into whole lines and hands each one to `line`.
QString take_chunk(const char *data, qint64 size, QString &buffer,
                   KxbpsLineFn line, void *lineEnv, bool &initial)
{
    const QString text = QString::fromUtf8(data, static_cast<int>(size));
    buffer += text;

    int start = 0;
    int newline = buffer.indexOf(QLatin1Char('\n'), start);
    // A leading blank line is dropped, or it shows as an empty row at the log top.
    while (newline >= 0) {
        const QString piece = buffer.mid(start, newline - start);
        if (line) {
            if (!piece.isEmpty() || !initial) {
                line(piece, lineEnv);
            }
            initial = false;
        }
        start = newline + 1;
        newline = buffer.indexOf(QLatin1Char('\n'), start);
    }
    buffer.remove(0, start);
    return text;
}

} // namespace

QString kxbps_run_xbps_streaming_hooks(const QString &argvJson,
                                       int timeoutMs,
                                       const QString &cancelJson,
                                       KxbpsLineFn line,
                                       void *lineEnv,
                                       KxbpsSpawnedFn spawned,
                                       void *spawnedEnv,
                                       KxbpsTimeoutFn timedOut,
                                       void *timedOutEnv,
                                       bool killAtDeadline)
{
    const QJsonDocument document = QJsonDocument::fromJson(argvJson.toUtf8());
    if (!document.isArray()) {
        return request_error(QStringLiteral("xbps request is not a JSON array"));
    }

    QStringList argv;
    const QJsonArray array = document.array();
    for (const QJsonValue &value : array) {
        if (!value.isString()) {
            return request_error(QStringLiteral("xbps argv contains a non-string"));
        }
        argv.append(value.toString());
    }
    if (argv.isEmpty() || argv.first().isEmpty()) {
        return request_error(QStringLiteral("xbps argv has no program"));
    }

    // `"true"` means the GUI asked to stop while the process was starting. Once
    // it exists a cancel stops nothing: a half-applied transaction is worse.
    const bool cancelled = cancelJson == QStringLiteral("true");

    QProcess process;
    // Explicit program and argument list: no shell, no word splitting.
    process.setProgram(argv.first());
    process.setArguments(argv.mid(1));
    // Separate channels: stdout is progress, stderr the failure reason.
    process.setProcessChannelMode(QProcess::SeparateChannels);
    // Without a null stdin the child inherits an open pipe the parent never
    // closes, so a key-trust prompt blocks until the timeout instead of seeing EOF.
    process.setStandardInputFile(QProcess::nullDevice());

    const int timeout = timeoutMs > 0 ? timeoutMs : DEFAULT_TIMEOUT_MS;
    QElapsedTimer elapsed;
    elapsed.start();

    process.start();
    // pkexec prints its diagnostics on stderr; nothing here interprets them. A
    // missing program is reported through the reply, never thrown.
    if (!process.waitForStarted(timeout)) {
        return request_error(process.errorString());
    }
    if (spawned) {
        spawned(spawnedEnv);
    }
    if (cancelled) {
        // Cancelled before the process existed: killing it cannot leave the
        // system half-configured.
        process.kill();
        process.waitForFinished(KILL_GRACE_MS);
        return reply(-1, QString(), process.readAllStandardError(), false, true, true);
    }

    QString out;
    QString err;
    QString outBuffer;
    QString errBuffer;
    bool outInitial = true;
    bool errInitial = true;
    bool deadlinePassed = false;

    while (process.state() != QProcess::NotRunning) {
        if (!deadlinePassed && elapsed.elapsed() >= timeout) {
            deadlinePassed = true;
            // Transactions keep running; reads die here.
            if (timedOut) {
                timedOut(timedOutEnv);
            }
            if (killAtDeadline) {
                process.kill();
                process.waitForFinished(KILL_GRACE_MS);
                break;
            }
        }
        process.waitForReadyRead(POLL_MS);
        const QByteArray chunkOut = process.readAllStandardOutput();
        out += take_chunk(chunkOut.constData(), chunkOut.size(), outBuffer, line, lineEnv, outInitial);
        const QByteArray chunkErr = process.readAllStandardError();
        err += take_chunk(chunkErr.constData(), chunkErr.size(), errBuffer, line, lineEnv, errInitial);
    }

    // Whatever the child wrote without a trailing newline.
    const QByteArray tailOut = process.readAllStandardOutput();
    out += take_chunk(tailOut.constData(), tailOut.size(), outBuffer, line, lineEnv, outInitial);
    const QByteArray tailErr = process.readAllStandardError();
    err += take_chunk(tailErr.constData(), tailErr.size(), errBuffer, line, lineEnv, errInitial);
    if (line) {
        if (!outBuffer.isEmpty()) {
            line(outBuffer, lineEnv);
        }
        if (!errBuffer.isEmpty()) {
            line(errBuffer, lineEnv);
        }
    }

    const bool signalled = process.exitStatus() != QProcess::NormalExit;
    const int exitCode = signalled ? -1 : process.exitCode();
    return reply(exitCode, out, err, deadlinePassed, true, signalled);
}

namespace {

// The two adapters that turn the bridge's `rust::Fn` back into a C callback.
void bridge_line(const QString &text, void *env)
{
    (*static_cast<rust::Fn<void(const QString &)> *>(env))(text);
}

void bridge_spawned(void *env)
{
    (*static_cast<rust::Fn<void()> *>(env))();
}

void bridge_timeout(void *env)
{
    (*static_cast<rust::Fn<void()> *>(env))();
}

} // namespace

QString kxbps_run_xbps_streaming(const QString &argvJson,
                                 int timeoutMs,
                                 const QString &cancelJson,
                                 rust::Fn<void(const QString &)> line,
                                 rust::Fn<void()> spawned,
                                 rust::Fn<void()> timedOut)
{
    // The bridge passes each hook by value; the adapters need a stable address,
    // which is this function.
    return kxbps_run_xbps_streaming_hooks(argvJson,
                                          timeoutMs,
                                          cancelJson,
                                          bridge_line,
                                          &line,
                                          bridge_spawned,
                                          &spawned,
                                          bridge_timeout,
                                          &timedOut,
                                          false);
}

QString kxbps_run_xbps(const QString &argvJson, int timeoutMs)
{
    // None of the callers of the plain runner consume output early: they want
    // the whole text once the command is done.
    return kxbps_run_xbps_streaming_hooks(argvJson,
                                          timeoutMs,
                                          QStringLiteral("false"),
                                          nullptr,
                                          nullptr,
                                          nullptr,
                                          nullptr,
                                          nullptr,
                                          nullptr,
                                          true);
}
