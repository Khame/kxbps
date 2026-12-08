// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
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

// Opisy są UTF-8 w każdym locale.
constexpr int DEFAULT_TIMEOUT_MS = 30000;

// najpierw zabij, potem czekaj
// Reap delay after a kill.
constexpr int KILL_GRACE_MS = 2000;

// Short enough for a prompt cancel.
// Long enough to avoid a busy loop.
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

// A failed start is still a reply.
// Rust decodes one shape.
QString request_error(const QString &reason)
{
    return reply(-1, QString(), reason, false, false, false);
}

// Split input; hand lines to `line`.
QString take_chunk(const char *data, qint64 size, QString &buffer,
                   KxbpsLineFn line, void *lineEnv, bool &initial)
{
    const QString text = QString::fromUtf8(data, static_cast<int>(size));
    buffer += text;

    int start = 0;
    int newline = buffer.indexOf(QLatin1Char('\n'), start);
    // Drop a leading blank line.
    // It would show at the log top.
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

    // 'true' means stop during start.
    // Once running, cancel does nothing.
    // A half-applied transaction is worse.
    const bool cancelled = cancelJson == QStringLiteral("true");

    QProcess process;
    // Explicit argv: no shell, no spliting.
    process.setProgram(argv.first());
    process.setArguments(argv.mid(1));
    // Separate channels: stdout progress, stderr failure.
    process.setProcessChannelMode(QProcess::SeparateChannels);
    // No null stdin; child inherits a pipe.
    // A trust prompt would block until timeout.
    process.setStandardInputFile(QProcess::nullDevice());

    const int timeout = timeoutMs > 0 ? timeoutMs : DEFAULT_TIMEOUT_MS;
    QElapsedTimer elapsed;
    elapsed.start();

    process.start();
    // pkexec writes diagnostics to stderr.
    // A missing program goes in the reply.
    if (!process.waitForStarted(timeout)) {
        return request_error(process.errorString());
    }
    if (spawned) {
        spawned(spawnedEnv);
    }
    if (cancelled) {
        // Cancelled before start: nothing to kill.
        // The system stays untouuched.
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
            // Reads die; transactions continue.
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

    // Output without a trailing newline.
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

// Adapters: `rust::Fn` to C callback.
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
    // Hooks arrive by value; adapters need addresses.
    // This function is that address.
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
    // Plain-runner callers want the whole text.
    // They read it when the command ends.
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
