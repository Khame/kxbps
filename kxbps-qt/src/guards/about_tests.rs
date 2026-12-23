use super::about::{libraries_text, platform_label};

#[test]
fn the_platform_label_puts_the_qt_plugin_in_brackets() {
    assert_eq!(platform_label("Void Linux", "xcb"), "Void Linux (xcb)");
    assert_eq!(
        platform_label("Void Linux", "wayland"),
        "Void Linux (wayland)"
    );
}

#[test]
fn the_platform_label_drops_the_brackets_when_there_is_no_plugin() {
    assert_eq!(platform_label("Void Linux", ""), "Void Linux");
}

#[test]
fn the_copied_block_puts_every_library_on_its_own_line() {
    assert_eq!(
        libraries_text("0.10.1", "6.30.0", "6.11.2", "Void Linux (xcb)"),
        "KXbps 0.10.1\nKDE Frameworks 6.30.0\nQt 6.11.2\nVoid Linux (xcb)"
    );
}
