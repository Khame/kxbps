// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// Synchronous runner for one xbps process.
//
// argv list, never a shell string; blocks until exit or timeout. Called from a
// worker thread. Runs any program, including `pkexec … xbps-install -y`.
#pragma once

#include <QtCore/QString>

#include "rust/cxx.h"

// Runs `argvJson`, a JSON array of strings with the program first, and returns
// a JSON object:
//
//   {"exitCode": int, "stdout": string, "stderr": string, "timedOut": bool}
//
// `exitCode` is -1 when the program could not start or died from a signal. Never
// throws or returns an empty string: failures go through `exitCode`/`stderr`.
QString kxbps_run_xbps(const QString &argvJson, int timeoutMs);

// The two hooks as plain function pointers plus env, because `rust::Fn` cannot
// be stored or forwarded without the trampoline it carries.
typedef void (*KxbpsLineFn)(const QString &line, void *env);
typedef void (*KxbpsSpawnedFn)(void *env);

// Runs `argvJson` like `kxbps_run_xbps`, with hooks:
//
//   `line`     every whole output line (stdout and stderr, in written order,
//              empty lines except a leading one; a buffered tail arrives at
//              exit). A null callback drops every line.
//   `spawned`  once the process exists, before it is waited on: the moment a
//              transaction stops being cancellable.
//   `cancelJson` JSON text of the shared cancel flag; `"true"` before spawn kills
//              the process without running anything.
//
// The reply's `stdout`/`stderr` are the same text the callbacks saw.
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
