// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Most do `QNetworkInformation`.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("network_shim.h");

        // `int kxbps_network_reachability();` — the value of
        // `QNetworkInformation::Reachability`, or `-1` with no backend.
        #[cxx_name = "kxbps_network_reachability"]
        fn network_reachability() -> i32;
    }
}

/// Reachability as `QNetworkInformation` numbers.
/// 0 Unknown, 1 Disconnected, 2 Local.
/// 3 Site, 4 Online.
pub type Reachability = dyn Fn() -> i32 + Send + Sync;

/// The shared, cloneable form the backend stores.
pub type ReachabilityFn = std::sync::Arc<Reachability>;

/// The shim-backed reading the application installs.
pub fn production_reachability() -> ReachabilityFn {
    std::sync::Arc::new(qobject::network_reachability)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `QNetworkInformation::Reachability::Disconnected`, as the shim spells it.
    const DISCONNECTED: i32 = 1;

    #[test]
    fn the_shim_answers_a_number_a_check_can_read() {
        // Depends on this machine's NetworkManager.
        // The call must return a known number.
        let reading = production_reachability()();
        assert!(
            (-1..=4).contains(&reading),
            "reachability out of range: {reading}"
        );
    }

    #[test]
    fn a_disconnected_reading_is_the_one_a_check_reads_as_offline() {
        // Core owns the mapping; this pins it.
        assert!(kxbps_core::update_check::is_offline(DISCONNECTED));
        assert!(!kxbps_core::update_check::is_offline(0), "unknown tries");
        assert!(
            !kxbps_core::update_check::is_offline(-1),
            "no backend tries"
        );
    }
}
