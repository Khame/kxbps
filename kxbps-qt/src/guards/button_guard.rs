use std::path::{Path, PathBuf};

fn qml_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("qml")
}

#[test]
fn no_button_outside_the_shared_component() {
    let root = qml_root();
    let files = crate::qml_stamp::qml_files(&root).expect("the QML tree is readable");
    for file in files {
        let name = file.display().to_string();
        let text = std::fs::read_to_string(root.join(&file)).expect("read a QML file");
        assert!(
            !text.contains("DenseButton"),
            "{name} still names DenseButton"
        );
        assert!(
            !text.contains("PaneButton"),
            "{name} still names PaneButton"
        );
        assert!(
            !text.contains("standardButtons"),
            "{name} still uses standardButtons"
        );
        assert!(
            !text.contains("customFooterActions"),
            "{name} still uses customFooterActions"
        );
        assert!(
            !text.contains("footerLeadingComponent"),
            "{name} still uses footerLeadingComponent"
        );
        if name != "components/ActionButton.qml" {
            assert!(
                !text.contains("QQC2.Button"),
                "{name} builds a raw QQC2.Button"
            );
            assert!(
                !text.contains("QQC2.ToolButton"),
                "{name} builds a raw QQC2.ToolButton"
            );
        }
    }
}

#[test]
fn every_dialog_uses_the_shared_footer() {
    let root = qml_root();
    for name in [
        "components/AboutDialog.qml",
        "components/BlockedDialog.qml",
        "components/PackageFilesDialog.qml",
        "components/PlanDialog.qml",
        "components/RestartDialog.qml",
        "components/CacheSection.qml",
        "views/RepositoriesView.qml",
    ] {
        let text = std::fs::read_to_string(root.join(name)).expect("read a dialog");
        assert!(
            text.contains("footer: DialogFooter"),
            "{name} does not use the shared DialogFooter"
        );
    }
}

#[test]
fn the_shared_component_keeps_the_style_contract() {
    let path = qml_root().join("components/ActionButton.qml");
    let text = std::fs::read_to_string(path).expect("ActionButton.qml");
    assert!(
        text.contains("Kirigami.Theme.colorSet"),
        "the button lost the Button colour set"
    );
    assert!(
        !text.contains("background:"),
        "the button paints its own background"
    );
    assert!(
        text.contains("Kirigami.Theme.defaultFont"),
        "the button lost the body font"
    );
    assert!(text.contains("flat: false"), "the button must stay framed");
    assert!(
        !text.contains("ActionButton.Toolbar"),
        "the flat toolbar variant came back"
    );
}
