// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bridge to the C++ `QProcess` runner in `src/xbps_shim.cpp`.
//!
//! One synchronous call: JSON argv in, JSON reply out, with a hard timeout; the
//! transport wraps the shim and tests install a fake.

use std::cell::RefCell;

use cxx_qt_lib::QString;

use crate::xbps_snapshot::SharedInvoke;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "C++" {
        include!("xbps_shim.h");

        // `QString kxbps_run_xbps(const QString &argvJson, int timeoutMs)`;
        // the reply shape is documented in `xbps_shim.h`.
        #[cxx_name = "kxbps_run_xbps"]
        fn run_xbps(argv_json: &QString, timeout_ms: i32) -> QString;

        // The streaming variant of the same call: `line` and `spawned` fire while
        // the process runs.
        #[cxx_name = "kxbps_run_xbps_streaming"]
        fn run_xbps_streaming(
            argv_json: &QString,
            timeout_ms: i32,
            cancel_json: &QString,
            line: fn(&QString),
            spawned: fn(),
        ) -> QString;
    }
}

/// The hooks [`run_streaming`] installs for the shim call.
struct Hooks {
    line: Box<dyn Fn(&str) + Send>,
    spawned: Box<dyn Fn() + Send>,
}

thread_local! {
    /// The hooks of the streaming call running on this thread, if any.
    static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
}

/// The function pointer handed to the shim: runs the installed line hook.
///
/// An empty slot drops the line rather than panicking across the FFI.
fn line_trampoline(text: &QString) {
    let line = text.to_string();
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks.as_ref() {
            (hooks.line)(&line);
        }
    });
}

/// The function pointer handed to the shim for the spawn notification.
fn spawned_trampoline() {
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks.as_ref() {
            (hooks.spawned)();
        }
    });
}

/// Clears the slot on drop, so no exit path leaves a stale hook behind.
struct HooksGuard;

impl Drop for HooksGuard {
    fn drop(&mut self) {
        HOOKS.with_borrow_mut(Option::take);
    }
}

/// The shim-backed transport the application installs; a timeout above
/// `i32::MAX` ms is clamped so it cannot wrap negative.
pub fn production_invoke() -> SharedInvoke {
    std::sync::Arc::new(|request: &str, timeout_ms: u32| {
        let timeout = i32::try_from(timeout_ms).unwrap_or(i32::MAX);
        qobject::run_xbps(&QString::from(request), timeout).to_string()
    })
}

/// The transport of one privileged transaction; `may_start` may abort before the
/// process runs, `line` gets every output line, the answer is the raw exit code.
pub fn run_streaming(
    argv: &[String],
    may_start: impl Fn() -> bool + 'static,
    spawned: impl Fn() + Send + 'static,
    line: impl Fn(&str) + Send + 'static,
) -> i32 {
    let Ok(request) = crate::xbps_runner::argv_json(argv) else {
        return -1;
    };
    let cancel_json = if may_start() { "false" } else { "true" };
    let hooks = Hooks {
        line: Box::new(line),
        spawned: Box::new(spawned),
    };
    HOOKS.with_borrow_mut(|slot| *slot = Some(hooks));
    let _guard = HooksGuard;
    let reply = qobject::run_xbps_streaming(
        &QString::from(request.as_str()),
        crate::xbps_runner::TRANSACTION_TIMEOUT_MS as i32,
        &QString::from(cancel_json),
        line_trampoline,
        spawned_trampoline,
    );
    crate::xbps_runner::decode_reply(&reply.to_string())
        .map(|output| output.exit_code)
        .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::xbps_runner::decode_reply;

    /// Locks a mutex whose owner never panics mid-assertion.
    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    #[test]
    fn the_shim_answers_a_well_formed_reply_for_a_missing_program() {
        // The one process this test starts cannot exist; the reply is the
        // documented object with `exitCode: -1`.
        let reply = production_invoke()(r#"["kxbps-no-such-program"]"#, 5_000);
        let output =
            decode_reply(&reply).expect("the shim always replies with the documented object");
        assert_eq!(output.exit_code, -1);
        assert!(!output.timed_out);
        assert!(!output.success());
    }

    #[test]
    fn a_real_streaming_run_hands_every_line_to_the_sink() {
        // `/bin/echo` prints one line and exits 0; no root, no xbps involved.
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let did_spawn = std::sync::Arc::new(AtomicBool::new(false));
        let sink = std::sync::Arc::clone(&seen);
        let spawn = std::sync::Arc::clone(&did_spawn);
        let code = run_streaming(
            &[
                String::from("/bin/echo"),
                String::from("kxbps streaming works"),
            ],
            || true,
            move || spawn.store(true, Ordering::SeqCst),
            move |line: &str| lock(&sink).push(line.to_owned()),
        );
        assert_eq!(code, 0);
        assert!(
            did_spawn.load(Ordering::SeqCst),
            "the spawn notification fires once the process exists"
        );
        let seen = lock(&seen);
        assert!(
            seen.iter().any(|line| line == "kxbps streaming works"),
            "the line reached the sink: {seen:?}"
        );
    }

    #[test]
    fn a_cancelled_run_kills_the_process_before_it_prints() {
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&seen);
        let code = run_streaming(
            &[String::from("/bin/echo"), String::from("must not appear")],
            || false,
            || {},
            move |line: &str| lock(&sink).push(line.to_owned()),
        );
        assert_eq!(code, -1, "a process killed before it ran reports -1");
        let seen = lock(&seen);
        assert!(seen.is_empty(), "nothing ran: {seen:?}");
    }

    #[test]
    fn stderr_lines_stream_too_and_the_exit_code_is_passed_through() {
        // A child writes to stderr and exits 19; the code is passed through.
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&seen);
        let code = run_streaming(
            &[
                String::from("/bin/sh"),
                String::from("-c"),
                String::from("echo out; echo err 1>&2; exit 19"),
            ],
            || true,
            || {},
            move |line: &str| lock(&sink).push(line.to_owned()),
        );
        assert_eq!(code, 19, "an xbps code is never translated");
        let seen = lock(&seen);
        assert!(seen.iter().any(|line| line == "out"), "{seen:?}");
        assert!(seen.iter().any(|line| line == "err"), "{seen:?}");
    }

    #[test]
    fn the_hooks_are_unset_after_the_call() {
        let _ = run_streaming(
            &[String::from("/bin/echo"), String::from("one")],
            || true,
            || {},
            |_: &str| {},
        );
        assert!(
            HOOKS.with_borrow(Option::is_none),
            "the slot must not outlive the call"
        );
        // A trampoline with no slot is a no-op rather than a panic.
        line_trampoline(&QString::from("ignored"));
        spawned_trampoline();
    }
}
