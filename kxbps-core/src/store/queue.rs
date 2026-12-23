// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use crate::types::{QueueAction, QueueItem};

use super::Store;

impl Store {
    /// Queues `action`, or removes the same one.
    pub fn toggle_queue(&mut self, name: &str, action: QueueAction) {
        let already = self
            .queue
            .iter()
            .any(|item| item.name == name && item.action == action);
        self.queue.retain(|item| item.name != name);
        if !already {
            self.queue.push(QueueItem {
                name: name.to_string(),
                action,
                source: None,
            });
        }
        self.dirty = true;
    }

    /// Queues a local file; copied on apply.
    pub fn queue_local_install(&mut self, name: &str, source: PathBuf) {
        self.queue.retain(|item| item.name != name);
        self.queue.push(QueueItem {
            name: name.to_owned(),
            action: QueueAction::Install,
            source: Some(source),
        });
        self.dirty = true;
    }

    /// Drops every queued operation.
    pub fn clear_queue(&mut self) {
        self.queue.clear();
        self.dirty = true;
    }

    /// Droops whatever is queued for `name`.
    pub fn remove_queued(&mut self, name: &str) {
        self.queue.retain(|item| item.name != name);
        self.dirty = true;
    }
}
