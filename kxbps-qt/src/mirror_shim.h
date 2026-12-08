// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// Mirror view C++ shims.
#pragma once

#include <cstddef>
#include <cstdint>

#include <QtCore/QObject>
#include <QtCore/QString>

// Creates mirror model as child.
QObject *kxbps_create_mirror_model(QObject *parent);

// Seeds rows from one snapshot.
void kxbps_mirror_model_set_catalog(QObject *model, const QString &rowsJson);

// Marks all rows running, no reset.
void kxbps_mirror_model_set_all_running(QObject *model);

// Marks visible rows running only.
void kxbps_mirror_model_set_visible_running(QObject *model);

// Visible source rows as JSON.
QString kxbps_mirror_model_visible_rows(QObject *model);

// Resets cancelled rows to idle.
void kxbps_mirror_model_finish_running(QObject *model);

// Writes one probe result; may reset.
void kxbps_mirror_model_set_result(QObject *model,
                                     int row,
                                     const QString &stateKey,
                                     std::uint32_t latencyMs,
                                     const QString &errorKey);

// Probe transport; begin/end on batch thread.
std::size_t kxbps_probe_batch_begin();
void kxbps_probe_batch_end(std::size_t handle);

// Blocking HEAD request with timeout.
int kxbps_probe_head(std::size_t handle, const QString &url, std::uint32_t timeoutMs);

// GET repodata; flags bitmask, 0 ok.
int kxbps_probe_repodata(std::size_t handle, const QString &url, std::uint32_t timeoutMs,
                         const QString &sink, std::uint64_t maxBytes,
                         std::int32_t &status, std::int32_t &flags);

// Shutdown flag, polled during requests.
bool kxbps_probe_shutdown_requested();
