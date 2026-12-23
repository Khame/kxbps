const VIEW: &str = include_str!("../../qml/views/HistoryView.qml");
const MAIN: &str = include_str!("../../qml/Main.qml");

#[test]
fn escape_closes_the_history_detail_without_quitting() {
    assert!(VIEW.contains("function back()"));
    assert!(VIEW.contains("list.forceActiveFocus()"));
    assert!(VIEW.contains("sequence: \"Escape\""));
    assert!(VIEW.contains("enabled: view.active && view.current !== null"));
    assert!(VIEW.contains("onActivated: view.back()"));
    assert!(VIEW.contains("caption: i18nd(\"kxbps\", \"Back\")"));
    assert!(VIEW.contains("activeFocusOnTab: true"));
    assert!(MAIN.contains("id: historyView"));
    assert!(MAIN.contains("active: root.section === Sections.history"));
    assert!(
        MAIN.contains(
            "enabled: !(root.section === Sections.history && historyView.current !== null)"
        ),
        "the window Escape must yield while the detail is open"
    );
    assert!(
        MAIN.contains("modelData.enabled === undefined || modelData.enabled"),
        "the shortcut table must honour a row's enabled flag"
    );
}

#[test]
fn the_history_detail_scrolls() {
    assert!(VIEW.contains("id: detailScroll"));
    assert!(VIEW.contains("contentHeight: detailContent.implicitHeight"));
    assert!(VIEW.contains("QQC2.ScrollBar.vertical"));
    assert!(VIEW.contains("Keys.onPressed"));
    assert!(VIEW.contains("Qt.Key_Down"));
    assert!(VIEW.contains("sequence: \"End\""));
    assert!(VIEW.contains("onActivated: detailScroll.scrollBy"));
    assert!(VIEW.contains("wrapMode: Text.WrapAnywhere"));
    assert!(!VIEW.contains("elide: Text.ElideMiddle"));
}
