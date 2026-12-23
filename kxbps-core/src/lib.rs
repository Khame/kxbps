// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Core logic for KXbps.

pub mod engine;
pub mod file_actions;
pub mod format;
pub mod history;
pub mod local;
pub mod mirror_apply;
pub mod mirror_config;
pub mod mirrors;
pub mod official_repo;
pub mod plan;
pub mod probe;
pub mod repository_edit;
pub mod request;
pub mod restart;
pub mod search;
pub mod store;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_support;
pub mod transaction;
pub mod transaction_apply;
pub mod types;
pub mod update_check;
pub mod xbps;

pub use engine::{
    Plan, PlanTotals, apply_installed, drop_applied_updates, effective_updates, held_updates_in,
    pending_updates, plan_totals, repos_from_installed, update_signature_of,
};
pub use format::{ByteUnit, action_key, byte_decimals, format_bytes, reason_key};
pub use local::{
    LocalError, LocalPackage, clean_argv, discard, index_argv, inspect, link, local_repo_dir,
    parse_binpkg_file_name, plan_repo_dir, stage, staged_packages,
};
pub use mirror_apply::{
    ApplyRequest, ApplyResult, Cli, Exit, HELPER_PATH, XBPS_QUERY, apply, check_url, last_line,
    verify_argv, verify_repos,
};
pub use mirror_config::{
    BACKUP_SUFFIX, Backup, ConfigError, ParseReason, Previous, SYSTEM_CONFIG_PATH, SystemConfig,
    check_base_url, check_repository_value, parse_repository_conf, read_config, render_config,
    revert, snapshot_previous, write_config_atomic,
};
pub use mirrors::{
    CATALOG_FILE, CatalogError, DEFAULT_MIRROR, MirrorInfo, Region, builtin_mirrors, load_catalog,
    load_catalog_from,
};
pub use plan::{
    Breaker, DryRunOutcome, EXIT_BUSY, EXIT_NOT_INSTALLED, EXIT_UNRESOLVED,
    already_installed_names, is_already_installed, is_not_installed, is_only_already_installed,
    items_from, lock_waited_on, missing_package, parse_breakers, read_dry_run, xbps_outdated,
};
pub use probe::{
    FetchOutcome, FetchSignals, PROBE_TIMEOUT, PROBE_TIMEOUT_MS, ProbeError, REPO_MAX_BYTES,
    REPO_PROBE_TIMEOUT_MS, RepoApproval, RepoProbe, check_probe_url, measure, probe_dir,
    probe_target, start_approved_write, validate_repodata, verdict,
};
pub use request::{
    DryRun, PlanRequest, install_names, installs_as_updates, not_installed, reinstall_names,
    remove_names,
};
pub use search::{dedupe_search_hits, rank_search_hits};
pub use store::{Store, StoreError, data_dir, installed_map};
pub use transaction::{
    MIRROR_ACTION_ID, MIRROR_APPLY_PATH, Outcome, PKEXEC, Privileged, Transaction, TransactionPlan,
    XPBS_INSTALL_PATH, XPBS_REMOVE_PATH, mirror_argv, pkgvers,
};
pub use types::{
    Blocked, DEFAULT_UPDATE_CHECK_MINUTES, DialogState, Inst, InstalledMap, ListFilter, PlanAction,
    PlanItem, PlanReason, Prefs, ProbeState, QueueAction, QueueItem, Repos, UPDATE_INTERVALS,
    ViewId, normalize_interval,
};
pub use update_check::{
    AUTO_GAP_MS, CheckOutcome, CheckStatus, UpdatesOrigin, check_status, claims_up_to_date,
    daily_due, is_due, is_offline, local_replaces, offline_key,
};
pub use xbps::{
    InstallState, InstalledPackage, RepoEntry, SearchHit, SizeEntry, UpdateEntry, XbpsAction,
    XbpsError, parse_depends, parse_human_size, parse_installed, parse_pkgver_list,
    parse_properties, parse_search, parse_size_list, parse_updates, split_pkgver,
};
