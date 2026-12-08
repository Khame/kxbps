// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rules for mirror latency probing: the plain-HTTP guard, the measurement and
//! the timeout. The request itself lives in `kxbps-qt` (no I/O, threads or
//! sockets here). Errors are translation keys, never text.

use std::time::{Duration, Instant};

/// Time a single probe may take before it counts as [`ProbeError::Timeout`];
/// the Qt side passes it to its timer.
pub const PROBE_TIMEOUT_MS: u64 = 6500;

/// [`PROBE_TIMEOUT_MS`] as a [`Duration`], for timers that want one.
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(PROBE_TIMEOUT_MS);

/// Why a probe could not produce a latency.
///
/// Carries no text: the Qt layer stores [`Self::key`] in `ProbeState::Fail`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProbeError {
    /// Served over plain HTTP, refused without sending a request (a browser
    /// blocks it on an HTTPS page).
    PlainHttp,
    /// No answer within [`PROBE_TIMEOUT_MS`].
    Timeout,
    /// The request failed for any other reason (DNS, TLS, connection refused).
    NoResponse,
}

impl ProbeError {
    /// Stable translation key for QML; never shown to the user as is.
    pub const fn key(self) -> &'static str {
        match self {
            Self::PlainHttp => "plainHttp",
            Self::Timeout => "timeout",
            Self::NoResponse => "noResponse",
        }
    }
}

/// Checks a mirror URL against the probe rules before any request is made.
///
/// An `http://` URL is rejected with [`ProbeError::PlainHttp`]; anything else
/// is left for the transport to try.
///
/// # Examples
///
/// ```
/// use kxbps_core::probe::{ProbeError, check_probe_url};
///
/// assert_eq!(check_probe_url("https://repo-default.voidlinux.org/"), Ok(()));
/// assert_eq!(check_probe_url("http://example.org/"), Err(ProbeError::PlainHttp));
/// ```
pub fn check_probe_url(url: &str) -> Result<(), ProbeError> {
    if url.starts_with("http://") {
        Err(ProbeError::PlainHttp)
    } else {
        Ok(())
    }
}

/// Milliseconds elapsed since `start`, rounded down and floored at 1.
///
/// Never `0`, so the UI never treats "0 ms" as a special case; saturates
/// instead of wrapping.
pub fn measure(start: Instant) -> u32 {
    let ms = u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX);
    ms.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_plain_http() {
        assert_eq!(
            check_probe_url("http://mirror.example/"),
            Err(ProbeError::PlainHttp)
        );
    }

    #[test]
    fn accepts_https() {
        assert_eq!(check_probe_url("https://mirror.example/"), Ok(()));
    }

    #[test]
    fn latency_is_at_least_one_ms() {
        assert_eq!(measure(Instant::now()), 1);
    }

    #[test]
    fn latency_rounds_down_to_whole_milliseconds() {
        let start = Instant::now() - Duration::from_millis(250);
        // The call itself costs microseconds, so allow slack instead of
        // pinning 250 exactly.
        let ms = measure(start);
        assert!((250..=260).contains(&ms), "expected ~250 ms, got {ms}");
    }

    #[test]
    fn timeout_is_6500_ms() {
        assert_eq!(PROBE_TIMEOUT_MS, 6500);
        assert_eq!(PROBE_TIMEOUT, Duration::from_millis(6500));
    }

    #[test]
    fn error_keys_are_stable_and_distinct() {
        let keys = [
            ProbeError::PlainHttp.key(),
            ProbeError::Timeout.key(),
            ProbeError::NoResponse.key(),
        ];
        assert_eq!(keys, ["plainHttp", "timeout", "noResponse"]);
        let mut sorted: Vec<&str> = keys.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len(), "keys must be unique");
    }

    #[test]
    fn non_http_schemes_pass_the_rule() {
        // Only the plain-HTTP guard is checked here; the transport decides
        // whether it can speak a scheme.
        assert_eq!(check_probe_url("ftp://mirror.example/"), Ok(()));
        assert_eq!(check_probe_url("mirror.example"), Ok(()));
    }
}
