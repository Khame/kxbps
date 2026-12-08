// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// C++ shims for the installed backend.
#pragma once

#include <cstdint>

#include <QtCore/QObject>
#include <QtCore/QString>

// Dynamic string property; empty when missing.
QString kxbps_object_string_property(QObject *object, const QString &name);

// Dynamic bool property; false when missing.
bool kxbps_object_bool_property(QObject *object, const QString &name);

// Replaces installed set and queue map.
void kxbps_package_model_set_state(QObject *model,
                                     const QString &installedJson,
                                     const QString &queueJson);

// Replaces the package model state.
void kxbps_package_model_set_snapshot(QObject *model,
                                        const QString &snapshotJson,
                                        const QString &queueJson);

// Search hits plus failure key.
void kxbps_package_model_set_search_results(QObject *model,
                                              const QString &hitsJson,
                                              const QString &errorKey,
                                              const QStringList &errorArgs);

// Queue rows: name and action.
QObject *kxbps_create_queue_model(QObject *parent, const QString &queueJson);
void kxbps_queue_model_set_state(QObject *model, const QString &queueJson);

// Log model helpers.
QObject *kxbps_create_log_model(QObject *parent);
void kxbps_log_model_append(QObject *model, const QString &line);
QString kxbps_log_date();
QString kxbps_log_time();

// Appends a line to the check log.
void kxbps_installed_check_log_append(QObject *owner, const QString &line);

// Shared session log, owned by store.
QObject *kxbps_installed_check_log(QObject *owner);

// Plan dialog model from JSON.
QObject *kxbps_create_plan_backend(QObject *parent, const QString &payloadJson);

// Whether a tray host exists.
bool kxbps_tray_available();

// Sends one desktop notification.
void kxbps_notify(const QString &summary,
                  const QString &body,
                  const QString &icon,
                  const QString &action,
                  QObject &owner);

// Publishes or clears the dock badge.
void kxbps_set_badge(int64_t count);

// Connects ActionInvoked once per process.
void kxbps_notification_watch_actions(QObject &owner);

// One job entry point; QML owns it.
QObject *kxbps_start_job(QObject *owner, const QString &payloadJson, QObject *logModel);

// Mirror job entry point, distinct name.
QObject *kxbps_start_mirror_job(QObject *owner, const QString &payloadJson, QObject *logModel);

// Applies a finished job on GUI thread.
void kxbps_installed_apply_plan(QObject *owner, const QString &itemsJson);

// Tells owner a hold job ended.
void kxbps_installed_hold_landed(QObject *owner);

// Tells owner an official-extra removal ended.
void kxbps_installed_repo_extra_landed(QObject *owner);

// Tells owner the index sync ended.
void kxbps_installed_sync_landed(QObject *owner);
void kxbps_installed_history_landed(QObject *owner);

// Marks cache numbers stale.
void kxbps_installed_cache_stale(QObject *owner);

// Transaction started; take the job slot.
bool kxbps_job_begin(QObject *job);

// Process exists; job no longer cancellable.
void kxbps_job_spawned(QObject *job);

// Records waiting mirror backend by address.
void kxbps_installed_watch_mirror_job(QObject *owner, QObject *backend);

// Clears raw address before teardown; null-safe.
void kxbps_installed_unwatch_mirror_job(QObject *owner);

// Apply job ended; clear busy flag.
void kxbps_mirror_apply_landed(QObject *backend);

// Mirror apply ended; refresh state.
void kxbps_installed_mirror_job_landed(QObject *owner);


// Pushes snapshot into query façade.
void kxbps_query_backend_set_state(QObject *backend,
                                   const QString &installedJson,
                                   const QString &queueJson,
                                   const QString &updatesJson,
                                   const QString &orphansJson);

// Deletes object next event-loop pass.
void kxbps_release_object(QObject *object);

// Selected mirror, stored in mirror.json.
QString kxbps_installed_mirror(QObject *owner);
void kxbps_installed_set_mirror(QObject *owner, const QString &url);

// Preference block, stored in prefs.json.
QString kxbps_installed_prefs(QObject *owner);
void kxbps_installed_set_pref_bool(QObject *owner, const QString &key, bool value);
void kxbps_installed_set_pref_string(QObject *owner,
                                       const QString &key,
                                       const QString &value);
void kxbps_installed_set_pref_int(QObject *owner, const QString &key, int value);
