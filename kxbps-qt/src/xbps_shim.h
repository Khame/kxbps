// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// Synchronous runner for one xbps process.
#pragma once

#include <QtCore/QString>

#include "rust/cxx.h"

    // Runs `argvJson` (a JSON array, program first) and returns `{exitCode,
    // stdout, stderr, timedOut}`; `-1` means it could not start or died.
QString kxbps_run_xbps(const QString &argvJson, int timeoutMs);

// The two hooks as plain function pointers plus env, because `rust::Fn` cannot
// be stored or forwarded without the trampoline it carries.
typedef void (*KxbpsLineFn)(const QString &line, void *env);
typedef void (*KxbpsSpawnedFn)(void *env);

// Runs `argvJson` like `kxbps_run_xbps`, with hooks: `line` every whole output line (stdout
// and stderr, in written order, empty lines except a leading one.
QString kxbps_run_xbps_streaming_hooks(const QString &argvJson,
                                       int timeoutMs,
                                       const QString &cancelJson,
                                       KxbpsLineFn line,
                                       void *lineEnv,
                                       KxbpsSpawnedFn spawned,
                                       void *spawnedEnv);

// The bridge-facing form, adapting `rust::Fn` to the hooks above.
// Not `inline`: the generated bridge C++ takes the address of this function.
QString kxbps_run_xbps_streaming(const QString &argvJson,
                                 int timeoutMs,
                                 const QString &cancelJson,
                                 rust::Fn<void(const QString &)> line,
                                 rust::Fn<void()> spawned);
