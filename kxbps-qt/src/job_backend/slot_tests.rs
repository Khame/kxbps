use super::*;

/// Runs one waiting test.
fn waiting_test(report: std::sync::mpsc::Sender<bool>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let could_lock = SLOT_LOCK.try_lock().is_ok();
        report.send(could_lock).ok();
        if could_lock {
            return;
        }
        let _guard = slot_test_guard();
        let slot = JobSlotState::default();
        slot.claim();
        assert!(slot.release(), "the test releases what it claimed");
        assert!(slot_free(), "the release frees the slot");
    })
}

#[test]
fn a_repository_edit_waits_for_the_slot() {
    let _guard = slot_test_guard();
    assert!(repo_edit_allowed(false));
    assert!(!repo_edit_allowed(true));
    let slot = JobSlotState::default();
    assert!(claim_for_job(&slot));
    assert!(!repo_edit_allowed(false));
    release_slot();
    assert!(repo_edit_allowed(false));
}

#[test]
fn a_starting_job_owns_the_slot() {
    let _guard = slot_test_guard();
    let first = JobSlotState::default();
    assert!(claim_for_job(&first));
    assert!(first.claimed());
    let second = JobSlotState::default();
    assert!(!claim_for_job(&second));
    assert!(!second.claimed());
    release_slot();
    assert!(slot_free());
}

#[test]
fn a_timeout_notification_keeps_the_slot_until_the_end() {
    let _guard = slot_test_guard();
    let mut data = JobBackendRust::new(&JobPayload::default());
    assert!(claim_for_job(&data.slot));
    mark_timeout_data(&mut data);
    assert!(!data.done, "the notification does not finish");
    assert_eq!(data.label_key.to_string(), keys::STILL_RUNNING);
    assert!(data.slot.claimed(), "the slot stays owned");
    apply_verdict(&mut data, &Verdict::of(End::TimedOut { code: 0 }));
    assert!(data.done && data.failed);
    assert!(!data.slot.claimed(), "the end releases the slot");
}

#[test]
fn a_repository_write_waits_for_another_job() {
    let _guard = slot_test_guard();
    assert!(claim_slot());
    let mut approval = kxbps_core::RepoApproval::default();
    approval.grant("https://repo.example/current");
    let mut starts = 0;
    assert!(!start_repository_write(
        &mut approval,
        "https://repo.example/current",
        |_| {
            starts += 1;
            true
        }
    ));
    assert_eq!(starts, 0);
    assert!(approval.granted());
    release_slot();
}

#[test]
fn a_repository_write_starts_once_the_slot_is_free() {
    let _guard = slot_test_guard();
    let mut approval = kxbps_core::RepoApproval::default();
    approval.grant("https://repo.example/current");
    let mut starts = 0;
    assert!(start_repository_write(
        &mut approval,
        "https://repo.example/current",
        |_| {
            starts += 1;
            true
        }
    ));
    assert_eq!(starts, 1);
    assert!(!approval.granted());
    assert!(!start_repository_write(
        &mut approval,
        "https://repo.example/current",
        |_| {
            starts += 1;
            true
        }
    ));
    assert_eq!(starts, 1);
}

#[test]
fn the_guard_is_exclusive() {
    let guard = slot_test_guard();
    let (report, blocked) = std::sync::mpsc::channel();
    let other = std::thread::spawn(move || {
        report.send(SLOT_LOCK.try_lock().is_err()).ok();
    });
    assert!(
        blocked.recv().expect("the other test reports"),
        "a second test cannot take the lock"
    );
    drop(guard);
    other.join().expect("the other test finishes");
}

#[test]
fn another_test_cannot_clear_a_held_slot() {
    let guard = slot_test_guard();
    assert!(claim_slot());
    let (report, blocked) = std::sync::mpsc::channel();
    let second = waiting_test(report.clone());
    let third = waiting_test(report.clone());
    for _ in 0..2 {
        assert!(
            !blocked.recv().expect("a waiting test reports"),
            "a waiting test cannot take the lock"
        );
    }
    assert!(!slot_free(), "a waiting test cannot clear the slot");
    drop(guard);
    second.join().expect("the second test finishes");
    third.join().expect("the third test finishes");
}
