use std::path::{Path, PathBuf};

fn qml_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("qml")
}

#[test]
fn no_qml_file_hardcodes_monospace() {
    let root = qml_root();
    let files = crate::qml_stamp::qml_files(&root).expect("the QML tree is readable");
    for file in files {
        let text = std::fs::read_to_string(root.join(&file)).expect("read a QML file");
        assert!(
            !text.contains("\"monospace\""),
            "{} names the generic family",
            file.display()
        );
    }
}

#[test]
fn fixed_width_content_reads_the_desktop_fixed_font() {
    let root = qml_root();
    for name in [
        "components/LogView.qml",
        "components/PackageFilesDialog.qml",
        "views/HelpView.qml",
        "views/HistoryView.qml",
    ] {
        let text = std::fs::read_to_string(root.join(name)).expect("read a fixed-width view");
        assert!(
            text.contains("font.family: fixedFontFamily"),
            "{name} does not read the desktop fixed font"
        );
    }
}
