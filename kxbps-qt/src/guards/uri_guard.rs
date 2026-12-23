/// The literal after `marker`.
fn quoted_after(source: &str, marker: &str) -> String {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("`{marker}` not found"))
        + marker.len();
    let end = start
        + source[start..]
            .find('"')
            .unwrap_or_else(|| panic!("unterminated literal after `{marker}`"));
    source[start..end].to_string()
}

#[test]
fn module_uri_is_the_same_in_every_literal() {
    let build_rs = include_str!("../../build.rs");
    let lib_rs = include_str!("../lib.rs");
    let main_rs = include_str!("../main.rs");
    let main_qml = include_str!("../../qml/Main.qml");

    let declared = quoted_after(build_rs, "QmlModule::new(\"");
    let registered = quoted_after(lib_rs, "init_qml_module!(\"");
    assert_eq!(declared, "org.kde.kxbps");
    assert_eq!(
        registered, declared,
        "the URI `init()` registers differs from the one `build.rs` declares"
    );

    // Resources sit beolw the dotted URI.
    let uri_path = declared.replace('.', "/");
    assert_eq!(
        quoted_after(main_rs, "QUrl::from(\""),
        format!("qrc:/qt/qml/{uri_path}/qml/Main.qml"),
        "the URL `main.rs` loads is not inside the registered module"
    );

    let import = main_qml
        .lines()
        .find(|line| line.trim_start().starts_with(&format!("import {declared}")))
        .unwrap_or_else(|| panic!("Main.qml does not import {declared}"));
    assert_eq!(
        import.trim(),
        format!("import {declared}"),
        "Main.qml imports a different module than the one `init()` registers"
    );
}
