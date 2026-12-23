// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settled history entries and command sequence runner.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use kxbps_core::history::HistoryEntry;

use super::{End, Job, JobBackendRust, Verdict, keys};
use crate::xbps_bridge::StreamEnd;

/// One settled history entry.
pub fn history_entry(
    started_at: i64,
    ended_at: i64,
    commands: &[Vec<String>],
    items_json: &str,
    verdict: &Verdict,
) -> HistoryEntry {
    HistoryEntry {
        started_at,
        duration_ms: ended_at.saturating_sub(started_at),
        commands: commands.to_vec(),
        items: serde_json::from_str(items_json).unwrap_or_default(),
        exit_code: verdict.exit_code,
        failed: verdict.failed,
        cancelled: verdict.cancelled,
        timed_out: verdict.key == keys::TIMED_OUT,
    }
}

/// Writes the settled job to history.
pub(super) fn record_history(job: &JobBackendRust, verdict: &Verdict) {
    if job.started_at == 0 {
        // Nothing ran; nothing to remember.
        return;
    }
    let Ok(dir) = kxbps_core::store::data_dir() else {
        return;
    };
    let entry = history_entry(
        job.started_at,
        crate::installed_backend::now_ms(),
        &job.commands,
        &job.items_json,
        verdict,
    );
    let _ = kxbps_core::history::record_at(&dir, entry);
}

/// End of the command sequence.
pub fn run_sequence<F>(commands: &[Vec<String>], mut run: F) -> End
where
    F: FnMut(&[String]) -> StreamEnd,
{
    let mut end = End::Exit { code: 0 };
    for argv in commands {
        let result = run(argv);
        // Timeout always ends.
        let keep_going = matches!(&result, StreamEnd::Exited { code: 0 });
        end = match result {
            StreamEnd::StartFailed { program } => End::StartFailed {
                missing_pkexec: program.ends_with("pkexec"),
            },
            StreamEnd::TimedOut { code } => End::TimedOut { code },
            StreamEnd::Signalled { code } => End::Signalled { code },
            StreamEnd::Exited { code } => End::Exit { code },
        };
        if !keep_going {
            break;
        }
    }
    end
}

/// Worker thread; runs commands in order.
pub fn pump<F>(job: Arc<Job>, commands: &[Vec<String>], mut run: F)
where
    F: FnMut(
        &[String],
        Box<dyn Fn() -> bool>,
        Box<dyn Fn() + Send>,
        Box<dyn Fn() + Send>,
        Box<dyn Fn(&str) + Send>,
    ) -> StreamEnd,
{
    // A pre-spawn cancel stops before polkit asks.
    if job.cancelled() {
        job.finish(End::Cancelled);
        return;
    }

    let end = run_sequence(commands, |argv| {
        // `cancellable` is true only before spawn.
        let may_start: Box<dyn Fn() -> bool> = {
            let job = Arc::clone(&job);
            Box::new(move || !job.cancelled())
        };
        let spawned: Box<dyn Fn() + Send> = {
            let job = Arc::clone(&job);
            Box::new(move || job.note_spawned())
        };
        let timed_out: Box<dyn Fn() + Send> = {
            let job = Arc::clone(&job);
            Box::new(move || job.note_timed_out())
        };
        let line: Box<dyn Fn(&str) + Send> = {
            let job = Arc::clone(&job);
            Box::new(move |line: &str| job.line(line))
        };
        run(argv, may_start, spawned, timed_out, line)
    });
    // A pre-spawn cancel reports -1.
    let end = if job.cancelled() && !job.spawned.load(Ordering::SeqCst) {
        End::Cancelled
    } else {
        end
    };
    // A slow GUI must not drop the finish.
    job.finish(end);
}
