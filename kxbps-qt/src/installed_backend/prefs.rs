// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Preference reads and writes.

use std::pin::Pin;

use cxx_qt::CxxQtType;

use super::{json_of, qobject, save_store};

impl qobject::InstalledBackend {
    /// Whole preference block from prefs.json.
    pub(super) fn prefs_value(&self) -> cxx_qt_lib::QString {
        json_of(&self.store.prefs)
    }

    /// No-op writes nothing; bindings stay cheap.
    pub(super) fn set_pref_bool(mut self: Pin<&mut Self>, key: &cxx_qt_lib::QString, value: bool) {
        let Some(write) = crate::prefs_backend::bool_write(&key.to_string(), value) else {
            return;
        };
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            crate::prefs_backend::apply_to_store_if_changed(&write, &mut data.store)
        };
        if changed {
            save_store(self.as_mut());
        }
    }

    pub(super) fn set_pref_string(
        mut self: Pin<&mut Self>,
        key: &cxx_qt_lib::QString,
        value: &cxx_qt_lib::QString,
    ) {
        let Some(write) = crate::prefs_backend::string_write(&key.to_string(), &value.to_string())
        else {
            return;
        };
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            crate::prefs_backend::apply_to_store_if_changed(&write, &mut data.store)
        };
        if changed {
            save_store(self.as_mut());
        }
    }

    /// Invalid key or value changes nothing.
    pub(super) fn set_pref_int(mut self: Pin<&mut Self>, key: &cxx_qt_lib::QString, value: i32) {
        let Some(write) = crate::prefs_backend::int_write(&key.to_string(), value) else {
            return;
        };
        let changed = {
            let data = Pin::get_mut(self.as_mut().rust_mut());
            crate::prefs_backend::apply_to_store_if_changed(&write, &mut data.store)
        };
        if changed {
            save_store(self.as_mut());
        }
    }
}
