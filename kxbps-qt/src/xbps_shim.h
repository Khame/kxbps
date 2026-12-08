// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// Synchronous runner for one xbps process.
#pragma once

#include <QtCore/QString>

#include "rust/cxx.h"

    // Run `argvJson`; return the exit and streams.
    // `-1` means it could not strat.
QString kxbps_run_xbps(const QString &argvJson, int timeoutMs);

// Hooks: plain function pointers plus env.
// `rust::Fn` carries a trampoline.
typedef void (*KxbpsLineFn)(const QString &line, void *env);
typedef void (*KxbpsSpawnedFn)(void *env);
typedef void (*KxbpsTimeoutFn)(void *env);

// Run `argvJson` with hooks.
// `line`: every output line, in order.
// `spawned`: once the process exists.
// `timedOut`: once the deadline passes.
// Without `killAtDeadline`, the process runs on.
// With it, a read-only call is killed.
QString kxbps_run_xbps_streaming_hooks(const QString &argvJson,
                                       int timeoutMs,
                                       const QString &cancelJson,
                                       KxbpsLineFn line,
                                       void *lineEnv,
                                       KxbpsSpawnedFn spawned,
                                       void *spawnedEnv,
                                       KxbpsTimeoutFn timedOut,
                                       void *timedOutEnv,
                                       bool killAtDeadline);

// Bridge form: `rust::Fn` to the hooks above.
// Not `inline`: the bridge takes its address.
QString kxbps_run_xbps_streaming(const QString &argvJson,
                                 int timeoutMs,
                                 const QString &cancelJson,
                                 rust::Fn<void(const QString &)> line,
                                 rust::Fn<void()> spawned,
                                 rust::Fn<void()> timedOut);
