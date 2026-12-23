const MAIN: &str = include_str!("../../qml/Main.qml");
const HELP: &str = include_str!("../../qml/views/HelpView.qml");

/// One entry per row, joined.
fn rows(source: &str) -> Vec<String> {
    let mut rows = Vec::new();
    let mut current: Option<String> = None;
    for line in source.lines() {
        let trimmed = line.trim();
        match current.as_mut() {
            None => {
                if trimmed.starts_with("{ keys:") {
                    current = Some(trimmed.to_string());
                }
            }
            Some(row) => {
                row.push(' ');
                row.push_str(trimmed);
                if trimmed.trim_end_matches(',').ends_with('}') {
                    rows.push(current.take().unwrap());
                }
            }
        }
    }
    rows
}

/// The key a row binds.
fn key_of(row: &str) -> String {
    row.trim_start_matches("{ keys:")
        .split(',')
        .next()
        .unwrap()
        .trim()
        .to_string()
}

#[test]
fn the_table_keeps_its_rows() {
    let rows = rows(MAIN);
    assert!(
        rows.len() >= 10,
        "the shortcut table lost entries: {rows:#?}"
    );
}

#[test]
fn no_two_rows_share_a_key() {
    let mut keys: Vec<String> = rows(MAIN).iter().map(|row| key_of(row)).collect();
    let before = keys.len();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(before, keys.len(), "two actions share one key: {keys:#?}");
}

#[test]
fn every_description_goes_through_the_catalogs() {
    for row in rows(MAIN) {
        assert!(
            row.contains("i18nd(\"kxbps\","),
            "a shortcut description bypasses the catalogs: {row}"
        );
    }
}

#[test]
fn the_cheat_sheet_renders_the_window_table() {
    assert!(
        HELP.contains("shortcutTable"),
        "the help page stopped reading the window's table"
    );
    assert!(
        HELP.contains("i18nd(\"kxbps\", \"Keyboard shortcuts\")"),
        "the cheat sheet lost its heading"
    );
}

// Keys that change state yield.
fn is_state_changing(key: &str) -> bool {
    matches!(
        key,
        "StandardKey.Refresh" | "Ctrl+Return" | "StandardKey.Quit"
    )
}

#[test]
fn state_changing_keys_are_blocked_while_a_job_runs() {
    for row in rows(MAIN) {
        let key = key_of(&row);
        if is_state_changing(&key) {
            assert!(
                row.contains("busy: true"),
                "the key {key} starts a change the job must guard: {row}"
            );
        }
    }
}

#[test]
fn the_window_delegates_learn_the_job_state() {
    let enabled = MAIN
        .lines()
        .find(|line| line.contains("modelData.busy === true"))
        .expect("the window's `enabled` lost its busy guard");
    assert!(
        enabled.contains("operationRunning"),
        "the delegate reads the busy state without the job state: {enabled}"
    );
}

#[test]
fn no_row_binds_a_bare_character_key() {
    for row in rows(MAIN) {
        let key = key_of(&row);
        assert!(
            key.chars().count() > 1,
            "a bare character binds a single key: {key}"
        );
    }
}

#[test]
fn the_delete_key_guards_the_queue() {
    let view = include_str!("../../qml/views/PackagesView.qml");
    assert!(
        view.contains("if (view.job !== null && !view.job.done) {"),
        "the delete key lost its job guard"
    );
}
