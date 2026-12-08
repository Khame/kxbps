// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

// Bridge helpers.
#pragma once

#include <QtCore/QAbstractItemModel>
#include <QtCore/QModelIndex>
#include <QtCore/QObject>
#include <QtCore/QString>

// Full reset.
void kxbps_model_begin_reset(QAbstractItemModel &model);
void kxbps_model_end_reset(QAbstractItemModel &model);

// Valid index.
QModelIndex kxbps_model_create_index(const QAbstractItemModel &model, int row, int column);

// In-place row update.
void kxbps_model_data_changed(QAbstractItemModel &model, int first, int last);

// Empty package model.
QObject *kxbps_create_package_model(QObject *parent);

// One name per bridge.
void kxbps_queue_model_begin_reset(QAbstractItemModel &model);
void kxbps_queue_model_end_reset(QAbstractItemModel &model);
QModelIndex kxbps_queue_model_create_index(const QAbstractItemModel &model,
                                             int row,
                                             int column);

// Log clock helpers.
QString kxbps_log_date();
QString kxbps_log_time();

QModelIndex kxbps_log_model_create_index(const QAbstractItemModel &model,
                                           int row,
                                           int column);
void kxbps_log_model_begin_reset(QAbstractItemModel &model);
void kxbps_log_model_end_reset(QAbstractItemModel &model);
void kxbps_log_model_begin_insert_rows(QAbstractItemModel &model, int first, int last);
void kxbps_log_model_end_insert_rows(QAbstractItemModel &model);

// Mirror filter reset.
QModelIndex kxbps_mirror_model_create_index(const QAbstractItemModel &model,
                                              int row,
                                              int column);
void kxbps_mirror_model_begin_reset(QAbstractItemModel &model);
void kxbps_mirror_model_end_reset(QAbstractItemModel &model);
void kxbps_mirror_model_data_changed(QAbstractItemModel &model, int first, int last);
