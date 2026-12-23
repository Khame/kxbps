use super::*;
use kxbps_core::{DEFAULT_MIRROR, Region, builtin_mirrors};

fn mirrors() -> Vec<MirrorInfo> {
    vec![
        MirrorInfo {
            name: String::from("Default redirect"),
            url: String::from(DEFAULT_MIRROR),
            region: Region::World,
            country: String::from(""),
            tier: 1,
        },
        MirrorInfo {
            name: String::from("Denmark"),
            url: String::from("http://ftp.dk.xemacs.org/voidlinux/"),
            region: Region::Eu,
            country: String::from("Denmark"),
            tier: 2,
        },
    ]
}

#[test]
fn a_region_filter_keeps_only_that_region() {
    let mut model = MirrorModelRust::with_mirrors(&mirrors());
    assert_eq!(model.visible_rows(), [0, 1], "both rows at first");

    assert!(model.set_region_filter("EU"));
    assert_eq!(model.visible_rows(), [1], "only Denmark is in Europe");
    assert_eq!(model.region_filter_value(), "EU");

    // Repeated write must not reset.
    assert!(!model.set_region_filter("EU"));

    // Unknown code means no filter.
    assert!(model.set_region_filter("Atlantis"));
    assert_eq!(model.visible_rows(), [0, 1]);
    assert_eq!(model.region_filter_value(), "");
}

#[test]
fn the_region_and_state_filters_apply_together() {
    let mut model = MirrorModelRust::with_mirrors(&mirrors());
    model.assign(
        1,
        ProbeState::Fail {
            error: "timeout".into(),
        },
    );
    model.set_region_filter("EU");
    model.set_filter(FILTER_OK);
    assert_eq!(
        model.visible_rows(),
        Vec::<usize>::new(),
        "Denmark is the only European row and it failed"
    );

    model.set_filter(FILTER_FAILED);
    assert_eq!(model.visible_rows(), [1]);
}

#[test]
fn role_table_starts_at_user_role() {
    assert_eq!(
        ROLES,
        [
            (256, "name"),
            (257, "url"),
            (258, "region"),
            (259, "country"),
            (260, "latencyMs"),
            (261, "state"),
            (262, "errorKey"),
            (263, "tier"),
        ]
    );
}

#[test]
fn rows_follow_the_core_mirror_list() {
    let model = MirrorModelRust::with_mirrors(builtin_mirrors());
    assert_eq!(
        model.count,
        i32::try_from(builtin_mirrors().len()).unwrap(),
        "every core mirror is a row"
    );
    for (row, mirror) in builtin_mirrors().iter().enumerate() {
        let entry = model.row_at(i32::try_from(row).unwrap()).unwrap();
        assert_eq!(entry.info, *mirror, "row {row} is builtin_mirrors[{row}]");
        assert_eq!(entry.state, ProbeState::Idle);
    }
}

#[test]
fn an_unprobed_list_sorts_by_name() {
    // Idle rows sort by name.
    let model = MirrorModelRust::with_mirrors(builtin_mirrors());
    let names: Vec<String> = model
        .visible_rows()
        .into_iter()
        .map(|row| {
            model
                .row_at(i32::try_from(row).unwrap())
                .unwrap()
                .info
                .name
                .clone()
        })
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    assert!(
        model.visible_rows().iter().any(|row| *row != 0),
        "the visible order is not the source order"
    );
}

#[test]
fn a_probe_result_only_touches_its_row() {
    let mut model = MirrorModelRust::with_mirrors(builtin_mirrors());
    assert_eq!(
        model.assign(3, ProbeState::Ok { ms: 42 }),
        AssignOutcome::Reset,
        "the first latency moves the row in the name-sorted list"
    );
    assert_eq!(model.row_at(3).unwrap().state, ProbeState::Ok { ms: 42 });
    assert_eq!(model.row_at(2).unwrap().state, ProbeState::Idle);
    assert_eq!(model.row_at(4).unwrap().state, ProbeState::Idle);
    assert_eq!(
        model.assign(3, ProbeState::Ok { ms: 42 }),
        AssignOutcome::Unchanged,
        "the same result is not a change"
    );
    assert_eq!(
        model.assign(3, ProbeState::Running),
        AssignOutcome::Reset,
        "the latency is gone, so the row moves back into the name order"
    );
}

#[test]
fn out_of_range_rows_are_ignored() {
    let mut model = MirrorModelRust::with_mirrors(builtin_mirrors());
    assert_eq!(
        model.assign(-1, ProbeState::Running),
        AssignOutcome::Unchanged
    );
    assert_eq!(
        model.assign(34, ProbeState::Running),
        AssignOutcome::Unchanged
    );
    assert_eq!(
        model.assign(i32::MAX, ProbeState::Running),
        AssignOutcome::Unchanged
    );
    assert!(model.row_at(-1).is_none());
}

#[test]
fn a_batch_marks_every_row_running_once() {
    let mut model = MirrorModelRust::with_mirrors(&mirrors());
    assert!(model.mark_all_running());
    assert!(
        model
            .rows
            .iter()
            .all(|row| row.state == ProbeState::Running)
    );
    assert!(
        !model.mark_all_running(),
        "a second pass changes nothing, so it emits nothing"
    );
}

#[test]
fn a_cancelled_batch_returns_the_running_rows_to_idle() {
    let mut model = MirrorModelRust::with_mirrors(&mirrors());
    assert!(model.mark_all_running());
    assert!(model.clear_running());
    assert!(
        model.rows.iter().all(|row| row.state == ProbeState::Idle),
        "no row is left running after a cancelled batch"
    );
    assert!(
        !model.clear_running(),
        "nothing is left running, so nothing changes"
    );
}

#[test]
fn finishing_a_batch_keeps_the_results_it_already_has() {
    let mut model = MirrorModelRust::with_mirrors(&mirrors());
    assert_eq!(
        model.assign(1, ProbeState::Ok { ms: 55 }),
        AssignOutcome::Reset,
        "the measured row moves to the top of a two-row list"
    );
    assert_eq!(
        model.assign(0, ProbeState::Running),
        AssignOutcome::RowChanged,
        "it had no latency and still has none, so its name keeps the place"
    );
    assert!(model.clear_running());
    assert_eq!(
        model.row_at(1).unwrap().state,
        ProbeState::Ok { ms: 55 },
        "a measured latency survives the cancellation"
    );
    assert_eq!(model.row_at(0).unwrap().state, ProbeState::Idle);
}

#[test]
fn state_names_and_latencies_match_the_roles() {
    assert_eq!(state_name(&ProbeState::Idle), "idle");
    assert_eq!(state_name(&ProbeState::Running), "running");
    assert_eq!(state_name(&ProbeState::Ok { ms: 7 }), "ok");
    assert_eq!(
        state_name(&ProbeState::Fail {
            error: "timeout".into()
        }),
        "fail"
    );
    assert_eq!(latency_of(&ProbeState::Ok { ms: 7 }), 7);
    assert_eq!(latency_of(&ProbeState::Idle), 0);
    assert_eq!(
        latency_of(&ProbeState::Fail {
            error: "timeout".into()
        }),
        0
    );
    assert_eq!(error_name(&ProbeState::Idle), "");
    assert_eq!(
        error_name(&ProbeState::Fail {
            error: "plainHttp".into()
        }),
        "plainHttp"
    );
}

#[test]
fn parse_state_round_trips_the_wire_values() {
    assert_eq!(parse_state("running", 0, ""), ProbeState::Running);
    assert_eq!(parse_state("ok", 123, ""), ProbeState::Ok { ms: 123 });
    assert_eq!(
        parse_state("fail", 0, "noResponse"),
        ProbeState::Fail {
            error: "noResponse".into()
        }
    );
    assert_eq!(parse_state("idle", 5, "ignored"), ProbeState::Idle);
    assert_eq!(parse_state("nonsense", 0, ""), ProbeState::Idle);
}

/// Mirrors with known name order.
fn ordered() -> Vec<MirrorInfo> {
    vec![
        MirrorInfo {
            name: String::from("Alpha"),
            url: String::from("https://alpha.example/voidlinux/"),
            region: Region::Eu,
            country: String::from("Alpha"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Bravo"),
            url: String::from("https://bravo.example/voidlinux/"),
            region: Region::Eu,
            country: String::from("Bravo"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Charlie"),
            url: String::from("https://charlie.example/voidlinux/"),
            region: Region::Eu,
            country: String::from("Charlie"),
            tier: 2,
        },
    ]
}

/// Visible mirror names.
fn visible_names(model: &MirrorModelRust) -> Vec<&str> {
    model
        .visible_rows()
        .into_iter()
        .map(|row| {
            model
                .row_at(i32::try_from(row).unwrap())
                .unwrap()
                .info
                .name
                .as_str()
        })
        .collect()
}

#[test]
fn sorting_by_latency_puts_the_fastest_first_and_unknown_last() {
    let mut model = MirrorModelRust::with_mirrors(&ordered());
    model.assign(2, ProbeState::Ok { ms: 80 });
    model.assign(0, ProbeState::Ok { ms: 20 });
    // Row 1 unprobed, sorts last.
    assert_eq!(visible_names(&model), ["Alpha", "Charlie", "Bravo"]);
    assert_eq!(model.visible_rows(), [0, 2, 1]);
}

#[test]
fn unknown_latency_stays_last_in_both_directions() {
    let mut model = MirrorModelRust::with_mirrors(&ordered());
    model.assign(2, ProbeState::Ok { ms: 80 });
    model.assign(0, ProbeState::Ok { ms: 20 });
    model.set_sort_descending(true);
    assert_eq!(
        visible_names(&model),
        ["Charlie", "Alpha", "Bravo"],
        "the measured rows flip, the unmeasured one keeps its place at the end"
    );
    model.set_sort_descending(false);
    assert_eq!(visible_names(&model), ["Alpha", "Charlie", "Bravo"]);
}

#[test]
fn equal_latencies_fall_back_to_name_then_to_the_source_index() {
    let mirrors = vec![
        MirrorInfo {
            name: String::from("Zulu"),
            url: String::from("https://zulu.example/voidlinux/"),
            region: Region::Eu,
            country: String::from("Zulu"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Alpha"),
            url: String::from("https://alpha-2.example/voidlinux/"),
            region: Region::Eu,
            country: String::from("Alpha"),
            tier: 2,
        },
        MirrorInfo {
            name: String::from("Alpha"),
            url: String::from("https://alpha-1.example/voidlinux/"),
            region: Region::Eu,
            country: String::from("Alpha"),
            tier: 2,
        },
    ];
    let mut model = MirrorModelRust::with_mirrors(&mirrors);
    for row in 0..3 {
        model.assign(row, ProbeState::Ok { ms: 10 });
    }
    // Same latency keeps name order.
    assert_eq!(model.visible_rows(), [1, 2, 0]);
    model.set_sort_descending(true);
    assert_eq!(
        model.visible_rows(),
        [1, 2, 0],
        "a full tie is independent of the direction, name still wins"
    );
}

#[test]
fn the_state_filter_runs_after_the_sort() {
    let mut model = MirrorModelRust::with_mirrors(&ordered());
    model.assign(2, ProbeState::Ok { ms: 80 });
    model.assign(0, ProbeState::Ok { ms: 20 });
    model.assign(
        1,
        ProbeState::Fail {
            error: "timeout".into(),
        },
    );
    assert_eq!(
        model.visible_rows(),
        [0, 2, 1],
        "the two measured rows by latency, then the failed one by name"
    );

    model.set_filter(FILTER_OK);
    assert_eq!(
        model.visible_rows(),
        [0, 2],
        "only the answered rows, fastest first"
    );

    model.set_filter(FILTER_FAILED);
    assert_eq!(model.visible_rows(), [1]);

    model.set_filter(FILTER_ALL);
    assert_eq!(model.visible_rows(), [0, 2, 1]);
}

#[test]
fn a_filter_change_never_alters_a_stored_latency() {
    let mut model = MirrorModelRust::with_mirrors(&ordered());
    model.assign(0, ProbeState::Ok { ms: 20 });
    model.assign(2, ProbeState::Ok { ms: 80 });
    model.set_filter(FILTER_FAILED);
    assert_eq!(model.visible_rows(), Vec::<usize>::new());
    assert_eq!(
        model.row_at(0).unwrap().state,
        ProbeState::Ok { ms: 20 },
        "a hidden row keeps its measurement"
    );
    assert_eq!(model.row_at(2).unwrap().state, ProbeState::Ok { ms: 80 });
    model.set_filter(FILTER_ALL);
    assert_eq!(visible_names(&model), ["Alpha", "Charlie", "Bravo"]);
}

#[test]
fn a_source_row_below_is_the_same_mirror_after_a_permutation() {
    let mut model = MirrorModelRust::with_mirrors(&ordered());
    model.assign(2, ProbeState::Ok { ms: 80 });
    model.assign(0, ProbeState::Ok { ms: 20 });
    // Result must land in viible row.
    assert_eq!(model.visible_rows()[0], 0);
    assert_eq!(
        model.assign(2, ProbeState::Ok { ms: 5 }),
        AssignOutcome::Reset,
        "the latency order changed, so only a reset describes it"
    );
    assert_eq!(
        model.visible_rows(),
        [2, 0, 1],
        "Charlie is now the fastest"
    );
    assert_eq!(
        model.row_at(2).unwrap().info.name,
        "Charlie",
        "the source row is still Charlie"
    );
    assert_eq!(latency_of(&model.row_at(0).unwrap().state), 20);
}

#[test]
fn a_hidden_row_that_becomes_visible_changes_the_visible_set() {
    let mut model = MirrorModelRust::with_mirrors(&ordered());
    model.assign(
        1,
        ProbeState::Fail {
            error: "timeout".into(),
        },
    );
    model.set_filter(FILTER_OK);
    assert_eq!(
        model.visible_rows(),
        Vec::<usize>::new(),
        "no row answered yet, so the filter hides the whole list"
    );
    // Retried row enters filtered view.
    let before = model.visible_rows();
    assert_eq!(
        model.assign(1, ProbeState::Ok { ms: 10 }),
        AssignOutcome::Reset,
        "a hidden row that becomes visible changes the visible set"
    );
    assert_ne!(model.visible_rows(), before, "the visible set changed");
    assert_eq!(
        model.visible_rows(),
        [1],
        "the retried row is the only one that answered"
    );
}

#[test]
fn a_result_outside_the_active_filter_leaves_the_visible_set_alone() {
    let mut model = MirrorModelRust::with_mirrors(&ordered());
    // Two failed rows, both visible.
    model.assign(
        1,
        ProbeState::Fail {
            error: "timeout".into(),
        },
    );
    model.assign(
        2,
        ProbeState::Fail {
            error: "timeout".into(),
        },
    );
    model.set_filter(FILTER_FAILED);
    assert_eq!(model.visible_rows(), [1, 2]);
    // Hidden row fails again; nothing moes.
    assert_eq!(
        model.assign(0, ProbeState::Ok { ms: 40 }),
        AssignOutcome::RowChanged,
        "row 0 was hidden and stays hidden"
    );
    assert_eq!(model.visible_rows(), [1, 2]);
}

#[test]
fn the_visible_order_is_a_pure_function_of_states_sort_and_filter() {
    let mirrors = ordered();
    let states = [
        ProbeState::Ok { ms: 30 },
        ProbeState::Idle,
        ProbeState::Fail {
            error: "timeout".into(),
        },
    ];
    assert_eq!(
        visible_order(&states, &mirrors, false, FILTER_ALL, ""),
        [0, 1, 2]
    );
    assert_eq!(visible_order(&states, &mirrors, false, FILTER_OK, ""), [0]);
    assert_eq!(
        visible_order(&states, &mirrors, false, FILTER_FAILED, ""),
        [2],
        "only the failed row passes; an idle row is not a failure"
    );
    assert_eq!(
        visible_order(&states, &mirrors, true, FILTER_ALL, ""),
        [0, 1, 2],
        "one measured row, the two unmeasured ones by name"
    );
}

#[test]
fn the_filter_is_all_by_default_and_ignores_unknown_codes() {
    let mut model = MirrorModelRust::with_mirrors(&ordered());
    assert_eq!(model.filter_value(), FILTER_ALL);
    model.set_filter(9);
    assert_eq!(
        model.filter_value(),
        FILTER_ALL,
        "an unknown code means all"
    );
}

#[test]
fn a_row_keeps_the_core_fields_of_its_mirror() {
    let model = MirrorModelRust::with_mirrors(&mirrors());
    let entry = model.row_at(1).unwrap();
    assert_eq!(entry.info.name, "Denmark");
    assert_eq!(entry.info.region.as_str(), "EU");
    assert_eq!(entry.info.country, "Denmark");
    assert!(entry.info.url.starts_with("http://"));
    assert_eq!(model.row_at(2), None);
}
