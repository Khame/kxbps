use super::*;

use kxbps_core::test_support::TempDir;

#[test]
fn the_default_block_matches_the_store() {
    // The defaults must match the store.
    let store = Store::fresh();
    let backend = PrefsBackendRust::default();
    assert_eq!(backend.to_prefs(), store.prefs);
}

#[test]
fn the_store_json_maps_onto_the_four_properties() {
    let prefs = Prefs {
        notify_on_start: false,
        desktop: true,
        appearance: Appearance::System,
        dismissed: "sig-42".to_string(),
        start_with_session: false,
        update_check_minutes: 360,
        schedule: CheckSchedule::Interval,
        daily_at: 8 * 60,
        last_check_at: 0,
        last_attempt_at: 0,
        notified_at: 0,
        reminded: String::new(),
        offered_restart_version: String::new(),
        log_timestamps: false,
        schema: 5,
    };
    let json = serde_json::to_string(&prefs).expect("serialise");
    assert!(json.contains("\"notifyOnStart\""));
    assert!(json.contains("\"desktop\""));
    assert!(json.contains("\"dismissed\""));
    assert!(json.contains("\"startWithSession\""));
    assert!(json.contains("\"logTimestamps\":false"));

    let mut backend = PrefsBackendRust::default();
    backend.set_from_prefs(decode_prefs(&json).expect("decode"));
    assert!(!backend.notify_on_start);
    assert!(backend.desktop_notifications);
    assert_eq!(backend.dismissed_version.to_string(), "sig-42");
    assert!(!backend.start_with_session);
    assert_eq!(backend.to_prefs(), prefs);
}

#[test]
fn log_timestamps_round_trip_through_the_backend_block() {
    let mut prefs = Store::fresh().prefs;
    prefs.log_timestamps = true;
    let mut backend = PrefsBackendRust::default();
    backend.set_from_prefs(prefs);
    assert!(backend.log_timestamps);
    assert!(backend.to_prefs().log_timestamps);
}

#[test]
fn appearance_defaults_to_system_and_round_trips() {
    let backend = PrefsBackendRust::default();
    assert_eq!(backend.appearance.to_string(), "system");
    assert_eq!(backend.to_prefs().appearance, Appearance::System);

    let mut prefs = Store::fresh().prefs;
    prefs.appearance = Appearance::Dark;
    let mut backend = PrefsBackendRust::default();
    backend.set_from_prefs(prefs);
    assert_eq!(backend.appearance.to_string(), "dark");
    assert_eq!(backend.to_prefs().appearance, Appearance::Dark);
}

#[test]
fn an_unknown_stored_appearance_decodes_as_system() {
    let prefs = decode_prefs(
        r#"{"notifyOnStart":true,"desktop":true,"appearance":"sepia",
            "dismissed":"","startWithSession":true}"#,
    )
    .expect("decode");
    assert_eq!(prefs.appearance, Appearance::System);
    assert!(prefs.notify_on_start);
}

#[test]
fn an_appearance_key_accepts_only_the_three_modes() {
    for (value, expected) in [
        ("system", Appearance::System),
        ("light", Appearance::Light),
        ("dark", Appearance::Dark),
    ] {
        let write = string_write(keys::APPEARANCE, value).expect("known key");
        assert_eq!(write.key(), keys::APPEARANCE);
        let mut prefs = Store::fresh().prefs;
        write.apply(&mut prefs);
        assert_eq!(prefs.appearance, expected);
    }
    assert!(string_write(keys::APPEARANCE, "sepia").is_none());
    assert!(string_write(keys::APPEARANCE, "").is_none());
}

#[test]
fn changing_appearance_keeps_unrelated_preferences() {
    let mut prefs = Store::fresh().prefs;
    prefs.log_timestamps = true;
    let mut store = Store::fresh();
    store.prefs = prefs.clone();

    let write = string_write(keys::APPEARANCE, "light").expect("known key");
    assert!(apply_to_store_if_changed(&write, &mut store));
    assert_eq!(store.prefs.appearance, Appearance::Light);
    assert!(store.prefs.log_timestamps);
    assert_eq!(store.prefs.update_check_minutes, prefs.update_check_minutes);
    assert!(
        !apply_to_store_if_changed(&write, &mut store),
        "a second write changes nothing"
    );
}

#[test]
fn a_missing_scheme_names_the_mode() {
    assert_eq!(appearance_error(true, "dark"), ("", ""));
    assert_eq!(
        appearance_error(false, "dark"),
        ("errorAppearanceSchemeMissing", "dark")
    );
}

#[test]
fn a_bool_key_dispatches_to_its_own_field() {
    let mut prefs = Prefs {
        notify_on_start: true,
        desktop: false,
        appearance: Appearance::System,
        dismissed: String::new(),
        start_with_session: true,
        update_check_minutes: 360,
        schedule: CheckSchedule::Interval,
        daily_at: 8 * 60,
        last_check_at: 0,
        last_attempt_at: 0,
        notified_at: 0,
        reminded: String::new(),
        offered_restart_version: String::new(),
        log_timestamps: false,
        schema: 5,
    };
    let write = bool_write(keys::NOTIFY_ON_START, false).expect("known key");
    assert_eq!(write.key(), keys::NOTIFY_ON_START);
    write.apply(&mut prefs);
    assert!(!prefs.notify_on_start);
    assert!(!prefs.desktop, "the sibling bool is untouched");
    assert_eq!(prefs.dismissed, "", "the string is untouched");

    let write = bool_write(keys::DESKTOP, true).expect("known key");
    assert_eq!(write.key(), keys::DESKTOP);
    write.apply(&mut prefs);
    assert!(prefs.desktop);
    assert!(!prefs.notify_on_start);

    let write = bool_write(keys::LOG_TIMESTAMPS, true).expect("known key");
    assert_eq!(write.key(), keys::LOG_TIMESTAMPS);
    write.apply(&mut prefs);
    assert!(prefs.log_timestamps);
    assert!(!prefs.notify_on_start);
}

#[test]
fn a_string_key_dispatches_to_its_own_field() {
    let mut prefs = Prefs {
        notify_on_start: true,
        desktop: false,
        appearance: Appearance::System,
        dismissed: String::new(),
        start_with_session: true,
        update_check_minutes: 360,
        schedule: CheckSchedule::Interval,
        daily_at: 8 * 60,
        last_check_at: 0,
        last_attempt_at: 0,
        notified_at: 0,
        reminded: String::new(),
        offered_restart_version: String::new(),
        log_timestamps: false,
        schema: 5,
    };
    let write = string_write(keys::DISMISSED, "sig-7").expect("known key");
    assert_eq!(write.key(), keys::DISMISSED);
    write.apply(&mut prefs);
    assert_eq!(prefs.dismissed, "sig-7");
    assert!(prefs.notify_on_start, "the bools are untouched");
    assert!(!prefs.desktop);
}

#[test]
fn an_unknown_key_is_ignored() {
    // An unknown key never saves.
    assert_eq!(bool_write("nope", true), None);
    assert_eq!(string_write("nope", "x"), None);
    // The two kinds are not interchangeable.
    assert_eq!(bool_write(keys::DISMISSED, true), None);
    assert_eq!(string_write(keys::NOTIFY_ON_START, "x"), None);
    assert_eq!(string_write(keys::DESKTOP, "x"), None);
}

#[test]
fn writing_the_current_value_is_a_noop() {
    let prefs = Prefs {
        notify_on_start: true,
        desktop: false,
        appearance: Appearance::System,
        dismissed: String::new(),
        start_with_session: true,
        update_check_minutes: 360,
        schedule: CheckSchedule::Interval,
        daily_at: 8 * 60,
        last_check_at: 0,
        last_attempt_at: 0,
        notified_at: 0,
        reminded: String::new(),
        offered_restart_version: String::new(),
        log_timestamps: false,
        schema: 5,
    };
    assert!(
        bool_write(keys::NOTIFY_ON_START, true)
            .unwrap()
            .is_noop(&prefs)
    );
    assert!(bool_write(keys::DESKTOP, false).unwrap().is_noop(&prefs));
    assert!(string_write(keys::DISMISSED, "").unwrap().is_noop(&prefs));
    assert!(
        !bool_write(keys::NOTIFY_ON_START, false)
            .unwrap()
            .is_noop(&prefs)
    );
    assert!(!bool_write(keys::DESKTOP, true).unwrap().is_noop(&prefs));
    assert!(
        !string_write(keys::DISMISSED, "sig")
            .unwrap()
            .is_noop(&prefs)
    );
}

/// A preference block, for the decision tests.
fn block(notify_on_start: bool, desktop: bool, dismissed: &str) -> Prefs {
    Prefs {
        notify_on_start,
        desktop,
        appearance: Appearance::System,
        dismissed: dismissed.to_string(),
        start_with_session: true,
        update_check_minutes: 360,
        schedule: CheckSchedule::Interval,
        daily_at: 8 * 60,
        last_check_at: 0,
        last_attempt_at: 0,
        notified_at: 0,
        reminded: String::new(),
        offered_restart_version: String::new(),
        log_timestamps: false,
        schema: 5,
    }
}

#[test]
fn an_int_key_dispatches_to_its_own_field() {
    let write = int_write(keys::UPDATE_CHECK_MINUTES, 180).expect("known key");
    assert_eq!(write.key(), keys::UPDATE_CHECK_MINUTES);
    assert_eq!(write.field(), Field::UpdateCheckMinutes);

    let mut prefs = block(true, true, "");
    write.apply(&mut prefs);
    assert_eq!(prefs.update_check_minutes, 180);
    assert!(prefs.notify_on_start, "the sibling values are untouched");
    assert!(prefs.start_with_session);

    // A negative duration is refused.
    assert_eq!(int_write(keys::UPDATE_CHECK_MINUTES, -1), None);
    assert_eq!(int_write(keys::UPDATE_CHECK_MINUTES, i32::MIN), None);

    // Key types do not overlap.
    assert_eq!(bool_write(keys::UPDATE_CHECK_MINUTES, true), None);
    assert_eq!(string_write(keys::UPDATE_CHECK_MINUTES, "1"), None);
    assert_eq!(int_write(keys::NOTIFY_ON_START, 1), None);
}

#[test]
fn the_interval_write_follows_the_store() {
    let mut store = Store::fresh();
    let cache = store.prefs.clone();
    let write = int_write(keys::UPDATE_CHECK_MINUTES, 60).expect("known key");

    // Store holds 360, QML asks 60.
    assert_eq!(decide(&write, &cache, &store.prefs), Decision::Apply);
    assert!(apply_to_store_if_changed(&write, &mut store));
    assert_eq!(store.prefs.update_check_minutes, 60);

    // The same write changes nothing.
    assert_eq!(decide(&write, &cache, &store.prefs), Decision::Adopt);
    assert!(!apply_to_store_if_changed(&write, &mut store));

    // After a reset, write again.
    let stale = cache.clone();
    store.reset();
    assert_eq!(decide(&write, &stale, &store.prefs), Decision::Apply);
}

#[test]
fn every_property_maps_to_its_own_store_key() {
    // Keys decode back to their own field.
    let writes = [
        PrefWrite::NotifyOnStart(false),
        PrefWrite::Desktop(true),
        PrefWrite::LogTimestamps(true),
        PrefWrite::Appearance(Appearance::Dark),
        PrefWrite::Dismissed("sig".to_string()),
        PrefWrite::StartWithSession(false),
    ];
    assert_eq!(writes[0].key(), "notifyOnStart");
    assert_eq!(writes[1].key(), "desktop");
    assert_eq!(writes[2].key(), "logTimestamps");
    assert_eq!(writes[3].key(), "appearance");
    assert_eq!(writes[4].key(), "dismissed");
    assert_eq!(writes[5].key(), "startWithSession");

    assert_eq!(writes[0].field(), Field::NotifyOnStart);
    assert_eq!(writes[1].field(), Field::Desktop);
    assert_eq!(writes[2].field(), Field::LogTimestamps);
    assert_eq!(writes[3].field(), Field::Appearance);
    assert_eq!(writes[4].field(), Field::Dismissed);
    assert_eq!(writes[5].field(), Field::StartWithSession);

    assert_eq!(bool_write(writes[0].key(), false), Some(writes[0].clone()));
    assert_eq!(bool_write(writes[1].key(), true), Some(writes[1].clone()));
    assert_eq!(bool_write(writes[2].key(), true), Some(writes[2].clone()));
    assert_eq!(
        string_write(writes[3].key(), "dark"),
        Some(writes[3].clone())
    );
    assert_eq!(
        string_write(writes[4].key(), "sig"),
        Some(writes[4].clone())
    );
    assert_eq!(bool_write(writes[5].key(), false), Some(writes[5].clone()));
}

#[test]
fn a_failed_autostart_sync_keeps_the_requested_switch() {
    use std::fs;

    let dir = TempDir::new("autostart-pref");
    let path = dir.path().join(crate::autostart::ENTRY_NAME);
    fs::create_dir_all(&path).expect("block the entry");
    let mut store = Store::fresh();
    PrefWrite::StartWithSession(false).apply_to_store(&mut store);
    PrefWrite::StartWithSession(true).apply_to_store(&mut store);

    let (key, _) = crate::autostart::sync_error(true, Some(&path));
    assert_eq!(key, crate::autostart::ERROR_WRITE);
    assert!(
        store.prefs.start_with_session,
        "the request is kept when the file fails"
    );
}

#[test]
fn a_store_that_moved_forces_the_write_through() {
    // Reset emptied the store; write again.
    let cache = block(true, false, "sig-A");
    let store = block(true, false, "");
    let write = string_write(keys::DISMISSED, "sig-A").expect("known key");
    assert!(write.is_noop(&cache), "the cache calls it a no-op");
    assert_eq!(decide(&write, &cache, &store), Decision::Apply);
}

#[test]
fn a_store_that_already_holds_the_value_is_adopted_without_a_save() {
    // Another writer moved the store; adopt.
    let cache = block(true, false, "");
    let store = block(true, false, "sig-A");
    let write = string_write(keys::DISMISSED, "sig-A").expect("known key");
    assert_eq!(decide(&write, &cache, &store), Decision::Adopt);
}

#[test]
fn a_write_both_sides_agree_on_is_skipped() {
    let prefs = block(true, false, "sig-A");
    let write = string_write(keys::DISMISSED, "sig-A").expect("known key");
    assert_eq!(decide(&write, &prefs, &prefs), Decision::Skip);
}

#[test]
fn a_store_that_already_holds_the_value_is_not_changed() {
    // Same rule as InstalledBackend setters.
    let mut store = Store::fresh();
    let same = bool_write(keys::NOTIFY_ON_START, true).expect("known key");
    assert!(!apply_to_store_if_changed(&same, &mut store), "no save");

    let change = bool_write(keys::NOTIFY_ON_START, false).expect("known key");
    assert!(apply_to_store_if_changed(&change, &mut store), "save");
    assert!(!store.prefs.notify_on_start);
    assert!(
        !apply_to_store_if_changed(&change, &mut store),
        "a repeat is a no-op"
    );
}

#[test]
fn four_writes_survive_a_store_round_trip() {
    let dir = TempDir::new("roundtrip");
    let mut store = Store::fresh();

    for write in [
        bool_write(keys::NOTIFY_ON_START, false).expect("known key"),
        bool_write(keys::DESKTOP, false).expect("known key"),
        string_write(keys::DISMISSED, "sig-42").expect("known key"),
        bool_write(keys::START_WITH_SESSION, false).expect("known key"),
    ] {
        assert!(
            !write.is_noop(&store.prefs),
            "the defaults hold another value"
        );
        write.apply_to_store(&mut store);
        assert!(write.is_noop(&store.prefs), "a repeat is a no-op");
    }
    store.save_at(dir.path()).expect("save");

    let loaded = Store::load_at(dir.path()).expect("load");
    let json = serde_json::to_string(&loaded.prefs).expect("serialise");
    let prefs = decode_prefs(&json).expect("decode");
    assert!(!prefs.notify_on_start);
    assert!(!prefs.desktop);
    assert_eq!(prefs.dismissed, "sig-42");
    assert!(!prefs.start_with_session);
}

#[test]
fn a_time_write_leaves_the_schedule_and_an_interval_keeps_the_time() {
    let dir = TempDir::new("schedule-daily");
    let mut store = Store::fresh();
    PrefWrite::CheckSchedule("daily".to_string()).apply_to_store(&mut store);
    PrefWrite::DailyAt(195).apply_to_store(&mut store);
    store.save_at(dir.path()).expect("save");

    let mut loaded = Store::load_at(dir.path()).expect("load");
    assert_eq!(loaded.prefs.schedule, CheckSchedule::Daily);
    assert_eq!(loaded.prefs.daily_at, 195);

    PrefWrite::DailyAt(255).apply_to_store(&mut loaded);
    assert_eq!(loaded.prefs.schedule, CheckSchedule::Daily);
    assert_eq!(loaded.prefs.daily_at, 255);

    PrefWrite::CheckSchedule("interval".to_string()).apply_to_store(&mut loaded);
    assert_eq!(loaded.prefs.schedule, CheckSchedule::Interval);
    assert_eq!(loaded.prefs.daily_at, 255);

    PrefWrite::CheckSchedule("daily".to_string()).apply_to_store(&mut loaded);
    assert_eq!(loaded.prefs.schedule, CheckSchedule::Daily);
    assert_eq!(loaded.prefs.daily_at, 255);
}

#[test]
fn a_broken_payload_is_not_a_preference_block() {
    assert_eq!(decode_prefs("not json"), None);
    assert_eq!(decode_prefs("{}"), None, "the stored fields are required");
    assert_eq!(decode_prefs("[]"), None);
}
