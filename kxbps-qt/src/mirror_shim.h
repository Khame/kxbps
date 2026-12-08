// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// C++ side of the mirror view: the model factory and the latency transport.
#pragma once

#include <cstddef>
#include <cstdint>

#include <QtCore/QObject>
#include <QtCore/QString>

// Creates the mirror model as a child of `parent`, one row per core mirror.
QObject *kxbps_create_mirror_model(QObject *parent);

// Seeds rows from one snapshot.
void kxbps_mirror_model_set_catalog(QObject *model, const QString &rowsJson);

// Marks all rows running, no reset.
void kxbps_mirror_model_set_all_running(QObject *model);

// Same for the visible rows only: a hidden row must not stay on "probing".
void kxbps_mirror_model_set_visible_running(QObject *model);

// The visible source rows as a JSON array, so "check all" covers what is shown.
QString kxbps_mirror_model_visible_rows(QObject *model);

// Returns rows a cancelled batch left `running` to `idle`.
void kxbps_mirror_model_finish_running(QObject *model);

// Writes one row's probe result and emits `dataChanged` for that row, or a reset when the
// result moves it in the visible list.
void kxbps_mirror_model_set_result(QObject *model,
                                     int row,
                                     const QString &stateKey,
                                     std::uint32_t latencyMs,
                                     const QString &errorKey);

// Probe transport. `begin` creates the manager a batch reuses; it and `end`
// must run on the batch thread, `end` after the last `kxbps_probe_head`.
std::size_t kxbps_probe_batch_begin();
void kxbps_probe_batch_end(std::size_t handle);

// One `HEAD` request, blocked until the mirror answers or `timeoutMs` elapses.
int kxbps_probe_head(std::size_t handle, const QString &url, std::uint32_t timeoutMs);

// GET repodata into `sink`. 0 ok, 1 no reply, 2 sink failed.
// `flags`: 1 done, 2 timeout, 4 too large, 8 write failed, 16 quit.
int kxbps_probe_repodata(std::size_t handle, const QString &url, std::uint32_t timeoutMs,
                         const QString &sink, std::uint64_t maxBytes,
                         std::int32_t &status, std::int32_t &flags);

// True once the application is shutting down, polled between mirrors and inside
// a request so closing the window ends the sweep instead of waiting it out.
bool kxbps_probe_shutdown_requested();
