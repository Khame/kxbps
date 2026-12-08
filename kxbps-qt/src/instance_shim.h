// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// One instance per user.

#pragma once

#include <QString>

class QQmlEngine;

/// Acquired=0, held=1, failed=2.
int kxbps_acquire_instance(const QString &base, bool test_hooks, QString &error);

/// Installs instanceBackend.
void kxbps_install_instance(QQmlEngine &engine);

/// Starts the socket.
void kxbps_start_instance();

/// 0 means handled.
int kxbps_request_activation(
    const QString &base,
    const QString &request,
    int timeout_ms,
    QString &error
);

/// Test builds only.
void kxbps_test_quit_after(int delay_ms);
