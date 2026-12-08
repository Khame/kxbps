// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// C++ factories and forwarding helpers for the installed backend.
//
// CXX-Qt 0.10 cannot construct a QObject from Rust or call a generated method
// through a bare `QObject*`, so child objects are created here and reached back
// through these forwarders. No app logic.
#pragma once

#include <cstdint>

#include <QtCore/QObject>
#include <QtCore/QString>

// Dynamic property `name` of `object` as a string ("" when missing or not a string).
QString kxbps_object_string_property(QObject *object, const QString &name);

// Dynamic property `name` of `object` as a bool (false when missing).
bool kxbps_object_bool_property(QObject *object, const QString &name);

// Replaces the package model's installed set and queue map: `dataChanged` for
// rows that moved, a full reset when the visible set changes.
void kxbps_package_model_set_state(QObject *model,
                                     const QString &installedJson,
                                     const QString &queueJson);

// Replaces the package model's whole state with a `Snapshot`.
void kxbps_package_model_set_snapshot(QObject *model,
                                        const QString &snapshotJson,
                                        const QString &queueJson);

// Shows the ranked search-field answer: hits as JSON plus the read failure
// (error key and args, empty on success).
void kxbps_package_model_set_search_results(QObject *model,
                                              const QString &hitsJson,
                                              const QString &errorKey,
                                              const QStringList &errorArgs);

// Queue model: one row per queued `{name, action}`.
QObject *kxbps_create_queue_model(QObject *parent, const QString &queueJson);
void kxbps_queue_model_set_state(QObject *model, const QString &queueJson);

// Log model: append-only lines shown by the job dialog.
QObject *kxbps_create_log_model(QObject *parent);
void kxbps_log_model_append(QObject *model, const QString &line);

// Appends one line to the store owner's check log, the single source the log
// drawer shows when no transaction has run.
void kxbps_installed_check_log_append(QObject *owner, const QString &line);

// The one session log, owned by the store owner; every job appends to it.
QObject *kxbps_installed_check_log(QObject *owner);

// A fully populated plan dialog model, built from one JSON payload.
QObject *kxbps_create_plan_backend(QObject *parent, const QString &payloadJson);

// Whether the session has a system tray host. `Qt.labs.platform`'s
// `SystemTrayIcon` wraps `QSystemTrayIcon`, which prints two Qt warnings when
// created without a tray, so QML asks first.
bool kxbps_tray_available();

// Hands one notification to the desktop's notification service.
//
// Calls `org.freedesktop.Notifications.Notify` directly: KNotification's
// `sendEvent()` silently drops events whose component it cannot resolve.
// `summary`, `body` and `action` arrive already translated from QML.
//
// One `default` action; the reply id is remembered and an `ActionInvoked` for it
// calls `owner`'s `notificationActivated`.
void kxbps_notify(const QString &summary,
                  const QString &body,
                  const QString &icon,
                  const QString &action,
                  QObject &owner);

// Publishes the update count as the dock badge, or clears it when `count` is zero.
//
// `QGuiApplication::setBadgeNumber` sends the Unity `LauncherEntry.Update`
// signal, which Plasma's task manager draws on the task button. A hidden
// `--tray` instance has no task button, so the tray icon stays its indicator.
//
// `int64_t`, not `qint64`: cxx declares the Rust `i64` as `::std::int64_t`,
// which is `long` on LP64.
void kxbps_set_badge(int64_t count);

// Connects `owner` to `ActionInvoked` once per process. Called right before the
// first popup; the Rust method filters ids this process sent.
void kxbps_notification_watch_actions(QObject &owner);

// The one entry point a job is created through; `owner` parents it and QML
// releases it when the dialog closes.
QObject *kxbps_start_job(QObject *owner, const QString &payloadJson, QObject *logModel);

// The mirror view's entry point; forwards to `kxbps_start_job` under a name of
// its own, because two Rust bridges cannot declare one C++ function.
QObject *kxbps_start_mirror_job(QObject *owner, const QString &payloadJson, QObject *logModel);

// Called on the GUI thread when a job finishes: applies the plan to the store,
// saves it and refreshes the models.
void kxbps_installed_apply_plan(QObject *owner, const QString &itemsJson);

// Tells the owner that a hold job ended, so it re-reads the installed set.
void kxbps_installed_hold_landed(QObject *owner);

// Tells the owner that the index sync ended, so the update list is recomputed
// against the indexes xbps just wrote.
void kxbps_installed_sync_landed(QObject *owner);

// The privileged transaction has started: ask the store owner to stop any other
// job, then take the single-transaction slot. Returns whether the process may be
// spawned; `false` means another job is running.
bool kxbps_job_begin(QObject *job);

// The process exists: the job is no longer cancellable.
void kxbps_job_spawned(QObject *job);

// Records the mirror backend waiting for the next job to end, right after
// `kxbps_start_job` created a mirror job. The owner keeps it by address.
void kxbps_installed_watch_mirror_job(QObject *owner, QObject *backend);

// Forgets the waiting mirror backend being destroyed: the owner holds it by raw
// address, so a page torn down while its job runs must clear the slot. Null-safe.
void kxbps_installed_unwatch_mirror_job(QObject *owner);

// One apply job ended: the mirror backend that started it clears its busy flag
// and re-reads the system state.
void kxbps_mirror_apply_landed(QObject *backend);

// One mirror apply ended, whatever its outcome: the store owner forwards it to
// the mirror backend, which clears its busy flag and re-reads the mirror state.
// A package transaction never calls this.
void kxbps_installed_mirror_job_landed(QObject *owner);


// Pushes the snapshot into the query façade, so `search()` and `get()` answer
// from the same state as the model.
void kxbps_query_backend_set_state(QObject *backend,
                                   const QString &installedJson,
                                   const QString &queueJson,
                                   const QString &updatesJson,
                                   const QString &orphansJson);

// Schedules `object` for deletion on the next event-loop pass; null-safe. The
// backend parents every child, but JavaScript never frees a QML-referenced one,
// so a closed dialog must call this or the object outlives it.
void kxbps_release_object(QObject *object);

// The selected mirror, persisted to `mirror.json` by the store owner.
QString kxbps_installed_mirror(QObject *owner);
void kxbps_installed_set_mirror(QObject *owner, const QString &url);

// The preference block (`prefs.json`): read whole once, written back by key, so
// no second copy of the store exists.
QString kxbps_installed_prefs(QObject *owner);
void kxbps_installed_set_pref_bool(QObject *owner, const QString &key, bool value);
void kxbps_installed_set_pref_string(QObject *owner,
                                       const QString &key,
                                       const QString &value);
void kxbps_installed_set_pref_int(QObject *owner, const QString &key, int value);
