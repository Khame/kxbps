// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// C++ helpers the CXX-Qt bridge cannot express.
//
// Protected `QAbstractItemModel` members are unreachable from Rust, and CXX-Qt
// cannot construct a QObject, so the models are created here. No app logic.
#pragma once

#include <QtCore/QAbstractItemModel>
#include <QtCore/QModelIndex>
#include <QtCore/QObject>

// Full model reset for a changed visible row set (filter, search, category).
void kxbps_model_begin_reset(QAbstractItemModel &model);
void kxbps_model_end_reset(QAbstractItemModel &model);

// A valid index for `row`/`column`, via the model's own `createIndex`.
QModelIndex kxbps_model_create_index(const QAbstractItemModel &model, int row, int column);

// `dataChanged` for inclusive rows `[first, last]`, every role: in-place update
// keeps selection and scroll position.
void kxbps_model_data_changed(QAbstractItemModel &model, int first, int last);

// Creates the package model as a child of `parent`, empty until the first snapshot.
QObject *kxbps_create_package_model(QObject *parent);

// cxx cannot declare one extern function in two bridges, so each model has its
// own names.
void kxbps_queue_model_begin_reset(QAbstractItemModel &model);
void kxbps_queue_model_end_reset(QAbstractItemModel &model);
QModelIndex kxbps_queue_model_create_index(const QAbstractItemModel &model,
                                             int row,
                                             int column);

QModelIndex kxbps_log_model_create_index(const QAbstractItemModel &model,
                                           int row,
                                           int column);
void kxbps_log_model_begin_reset(QAbstractItemModel &model);
void kxbps_log_model_end_reset(QAbstractItemModel &model);
void kxbps_log_model_begin_insert_rows(QAbstractItemModel &model, int first, int last);
void kxbps_log_model_end_insert_rows(QAbstractItemModel &model);

// Mirror rows follow `sortDescending` and `filter`; a result that crosses the
// filter resets the model.
QModelIndex kxbps_mirror_model_create_index(const QAbstractItemModel &model,
                                              int row,
                                              int column);
void kxbps_mirror_model_begin_reset(QAbstractItemModel &model);
void kxbps_mirror_model_end_reset(QAbstractItemModel &model);
void kxbps_mirror_model_data_changed(QAbstractItemModel &model, int first, int last);
