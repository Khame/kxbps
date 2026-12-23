use super::*;

#[test]
fn the_page_is_told_after_every_repository_job() {
    assert!(tells_the_page(JobKind::MirrorApply));
    assert!(tells_the_page(JobKind::RepoApply { remove: false }));
    assert!(tells_the_page(JobKind::RepoApply { remove: true }));
    assert!(tells_the_page(JobKind::RepoDisableExtra));
    assert!(tells_the_page(JobKind::Plan), "package plans too");
}

#[test]
fn only_a_failed_disable_reloads_installed_state() {
    assert!(reloads_after_failure(JobKind::RepoDisableExtra));
    assert!(!reloads_after_failure(JobKind::RepoApply { remove: true }));
    assert!(!reloads_after_failure(JobKind::Plan));
}

#[test]
fn a_disabled_extra_reloads_the_installed_set() {
    assert_eq!(reload_for(JobKind::RepoDisableExtra), Reload::Repository);
    assert_eq!(
        reload_for(JobKind::RepoApply { remove: true }),
        Reload::None
    );
    assert_eq!(reload_for(JobKind::HoldApply { held: true }), Reload::Hold);
    assert_eq!(reload_for(JobKind::Plan), Reload::Plan);
    assert_eq!(reload_for(JobKind::Sync), Reload::Sync);
}

#[test]
fn only_package_and_cache_jobs_mark_cache_stale() {
    assert!(marks_cache_stale(JobKind::Plan));
    assert!(marks_cache_stale(JobKind::CacheClean { deep: false }));
    assert!(marks_cache_stale(JobKind::RepoDisableExtra));
    assert!(!marks_cache_stale(JobKind::HoldApply { held: true }));
    assert!(!marks_cache_stale(JobKind::Sync));
    assert!(!marks_cache_stale(JobKind::MirrorApply));
    assert!(!marks_cache_stale(JobKind::RepoApply { remove: false }));
}

#[test]
fn a_refused_repository_edit_names_the_helper_error() {
    let repo = RepoRequest {
        verb: String::from("remove"),
        value: String::from("10-repository-nonfree.conf"),
        fingerprint: None,
    };
    let verdict = plan_repo_verdict(4, &repo).expect("code 4 is the helper's");
    assert_eq!(verdict.key, "errorRepoNotManaged");
    assert!(verdict.failed);
    assert_eq!(
        plan_repo_verdict(0, &repo),
        None,
        "success is not the helper's to name"
    );
    assert!(
        plan_repo_verdict(1, &repo).is_none(),
        "1 is xbps's own failure"
    );
}

#[test]
fn a_queue_job_keeps_its_own_path() {
    assert!(!tells_the_page(JobKind::HoldApply { held: true }));
    assert!(!tells_the_page(JobKind::Sync));
    assert!(!tells_the_page(JobKind::CacheClean { deep: false }));
}
