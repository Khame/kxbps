// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Szew między Rust i C++.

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

        // The reply shape is in `xbps_shim.h`.
        #[cxx_name = "kxbps_run_xbps"]
        fn run_xbps(argv_json: &QString, timeout_ms: i32) -> QString;

        // Streming variant: `line` and `spawned` fire live.
        #[cxx_name = "kxbps_run_xbps_streaming"]
        fn run_xbps_streaming(
            argv_json: &QString,
            timeout_ms: i32,
            cancel_json: &QString,
            line: fn(&QString),
            spawned: fn(),
            timed_out: fn(),
        ) -> QString;
    }
}

/// How a srteaming run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEnd {
    /// The process never existed.
    StartFailed { program: String },
    /// Deadline passed; later exit code.
    TimedOut { code: i32 },
    /// Died from a signal.
    Signalled { code: i32 },
    /// Exited on its own.
    Exited { code: i32 },
}

/// Hooks [`run_streaming`] installs for the shim.
struct Hooks {
    line: Box<dyn Fn(&str) + Send>,
    spawned: Box<dyn Fn() + Send>,
    timed_out: Box<dyn Fn() + Send>,
}

thread_local! {
    /// Streaming hooks on this thread, if any.
    static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
}

/// Shim poitner; runs the line hook.
fn line_trampoline(text: &QString) {
    let line = text.to_string();
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks.as_ref() {
            (hooks.line)(&line);
        }
    });
}

/// Pointer for the shim's spawn notification.
fn spawned_trampoline() {
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks.as_ref() {
            (hooks.spawned)();
        }
    });
}

/// Deadline hook for the shim.
fn timed_out_trampoline() {
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks.as_ref() {
            (hooks.timed_out)();
        }
    });
}

/// Clear the slot on drop.
/// No exit leaves a stale hook.
struct HooksGuard;

impl Drop for HooksGuard {
    fn drop(&mut self) {
        HOOKS.with_borrow_mut(Option::take);
    }
}

/// The application's shim-backed transport.
/// Timeouts clamp below `i32::MAX`.
pub fn production_invoke() -> SharedInvoke {
    std::sync::Arc::new(|request: &str, timeout_ms: u32| {
        let timeout = i32::try_from(timeout_ms).unwrap_or(i32::MAX);
        qobject::run_xbps(&QString::from(request), timeout).to_string()
    })
}

/// Transport for one privileged transaction.
/// `may_start` can abort before the run.
/// `line` gets output; `timed_out` fires once.
pub fn run_streaming(
    argv: &[String],
    may_start: impl Fn() -> bool + 'static,
    spawned: impl Fn() + Send + 'static,
    timed_out: impl Fn() + Send + 'static,
    line: impl Fn(&str) + Send + 'static,
) -> StreamEnd {
    run_streaming_at(
        crate::xbps_runner::TRANSACTION_TIMEOUT_MS,
        argv,
        may_start,
        spawned,
        timed_out,
        line,
    )
}

/// Explicit deadline, for tests.
pub fn run_streaming_at(
    timeout_ms: u32,
    argv: &[String],
    may_start: impl Fn() -> bool + 'static,
    spawned: impl Fn() + Send + 'static,
    timed_out: impl Fn() + Send + 'static,
    line: impl Fn(&str) + Send + 'static,
) -> StreamEnd {
    let program = argv.first().cloned().unwrap_or_default();
    let Ok(request) = crate::xbps_runner::argv_json(argv) else {
        return StreamEnd::StartFailed { program };
    };
    let cancel_json = if may_start() { "false" } else { "true" };
    let hooks = Hooks {
        line: Box::new(line),
        spawned: Box::new(spawned),
        timed_out: Box::new(timed_out),
    };
    HOOKS.with_borrow_mut(|slot| *slot = Some(hooks));
    let _guard = HooksGuard;
    let timeout = i32::try_from(timeout_ms).unwrap_or(i32::MAX);
    let reply = qobject::run_xbps_streaming(
        &QString::from(request.as_str()),
        timeout,
        &QString::from(cancel_json),
        line_trampoline,
        spawned_trampoline,
        timed_out_trampoline,
    );
    match crate::xbps_runner::decode_reply(&reply.to_string()) {
        Ok(output) if !output.started => StreamEnd::StartFailed { program },
        Ok(output) if output.timed_out => StreamEnd::TimedOut {
            code: output.exit_code,
        },
        Ok(output) if output.signalled => StreamEnd::Signalled {
            code: output.exit_code,
        },
        Ok(output) => StreamEnd::Exited {
            code: output.exit_code,
        },
        Err(_) => StreamEnd::StartFailed { program },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::xbps_runner::decode_reply;

    /// Lock a mutex that never panics.
    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    #[test]
    fn the_shim_answers_a_well_formed_reply_for_a_missing_program() {
        // The process cannot exist.
        // Reply: documented object, `exitCode: -1`.
        let reply = production_invoke()(r#"["kxbps-no-such-program"]"#, 5_000);
        let output =
            decode_reply(&reply).expect("the shim always replies with the documented object");
        assert_eq!(output.exit_code, -1);
        assert!(!output.timed_out);
        assert!(!output.started);
        assert!(!output.signalled);
        assert!(!output.success());
    }

    #[test]
    fn a_real_streaming_run_hands_every_line_to_the_sink() {
        // `/bin/echo` prits one line; no xbps.
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let did_spawn = std::sync::Arc::new(AtomicBool::new(false));
        let sink = std::sync::Arc::clone(&seen);
        let spawn = std::sync::Arc::clone(&did_spawn);
        let end = run_streaming(
            &[
                String::from("/bin/echo"),
                String::from("kxbps streaming works"),
            ],
            || true,
            move || spawn.store(true, Ordering::SeqCst),
            || {},
            move |line: &str| lock(&sink).push(line.to_owned()),
        );
        assert_eq!(end, StreamEnd::Exited { code: 0 });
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
        let end = run_streaming(
            &[String::from("/bin/echo"), String::from("must not appear")],
            || false,
            || {},
            || {},
            move |line: &str| lock(&sink).push(line.to_owned()),
        );
        assert_eq!(
            end,
            StreamEnd::Signalled { code: -1 },
            "a process killed before it ran is signalled"
        );
        let seen = lock(&seen);
        assert!(seen.is_empty(), "nothing ran: {seen:?}");
    }

    #[test]
    fn stderr_lines_stream_too_and_the_exit_code_is_passed_through() {
        // Child writes stderr, exits 19; code passes.
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&seen);
        let end = run_streaming(
            &[
                String::from("/bin/sh"),
                String::from("-c"),
                String::from("echo out; echo err 1>&2; exit 19"),
            ],
            || true,
            || {},
            || {},
            move |line: &str| lock(&sink).push(line.to_owned()),
        );
        assert_eq!(
            end,
            StreamEnd::Exited { code: 19 },
            "an xbps code is never translated"
        );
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
            || {},
            |_: &str| {},
        );
        assert!(
            HOOKS.with_borrow(Option::is_none),
            "the slot must not outlive the call"
        );
        // No slot: no-op, not a panic.
        line_trampoline(&QString::from("ignored"));
        spawned_trampoline();
    }

    #[test]
    fn a_missing_program_is_a_start_failure() {
        let end = run_streaming(
            &[String::from("/kxbps-no-such-program")],
            || true,
            || {},
            || {},
            |_: &str| {},
        );
        assert_eq!(
            end,
            StreamEnd::StartFailed {
                program: String::from("/kxbps-no-such-program")
            }
        );
    }

    #[test]
    fn a_read_call_is_killed_at_its_deadline() {
        // Reads die at their deadline.
        let started = std::time::Instant::now();
        let reply = production_invoke()(r#"["/bin/sh","-c","sleep 5"]"#, 300);
        let elapsed = started.elapsed();
        let output = decode_reply(&reply).expect("the shim always replies");
        assert!(output.timed_out);
        assert_eq!(output.exit_code, -1);
        assert!(!output.success());
        assert!(
            elapsed < std::time::Duration::from_secs(4),
            "the deadline bounded the read: {elapsed:?}"
        );
    }

    #[test]
    fn a_signal_is_not_a_start_failure() {
        let end = run_streaming(
            &[
                String::from("/bin/sh"),
                String::from("-c"),
                String::from("kill -TERM $$"),
            ],
            || true,
            || {},
            || {},
            |_: &str| {},
        );
        assert_eq!(end, StreamEnd::Signalled { code: -1 });
    }

    /// Fixture child cleanup.
    struct ChildGuard {
        pid_file: std::path::PathBuf,
    }

    impl ChildGuard {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("kxbps-f3-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("temp dir");
            Self {
                pid_file: dir.join("child.pid"),
            }
        }

        fn pid(&self) -> Option<i32> {
            std::fs::read_to_string(&self.pid_file)
                .ok()?
                .trim()
                .parse()
                .ok()
        }
    }

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            if let Some(pid) = self.pid()
                && std::path::Path::new(&format!("/proc/{pid}")).exists()
            {
                let _ = std::process::Command::new("kill")
                    .arg("-9")
                    .arg(pid.to_string())
                    .status();
            }
            if let Some(dir) = self.pid_file.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    #[test]
    fn a_timeout_keeps_supervising_until_the_child_exits() {
        let guard = ChildGuard::new("timeout");
        let script = format!(
            "sleep 1 & child=$!; echo $child > {}; wait $child",
            guard.pid_file.display()
        );
        let fired = std::sync::Arc::new(AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&fired);
        let started = std::time::Instant::now();
        let end = run_streaming_at(
            300,
            &[String::from("/bin/sh"), String::from("-c"), script],
            || true,
            || {},
            move || flag.store(true, Ordering::SeqCst),
            |_: &str| {},
        );
        let elapsed = started.elapsed();
        assert!(fired.load(Ordering::SeqCst), "the deadline fired");
        assert_eq!(end, StreamEnd::TimedOut { code: 0 });
        assert!(
            elapsed >= std::time::Duration::from_millis(900),
            "the call waited for the child: {elapsed:?}"
        );
        let pid = guard.pid().expect("the fixture wrote the child pid");
        assert!(
            !std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "the child is gone after the parent exits"
        );
    }
}
