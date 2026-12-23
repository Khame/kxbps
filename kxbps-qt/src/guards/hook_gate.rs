use super::hooks_enabled;
use std::ffi::OsStr;

#[test]
fn release_hooks_need_the_flag() {
    assert!(hooks_enabled(true, None));
    assert!(!hooks_enabled(false, None));
    assert!(hooks_enabled(false, Some(OsStr::new("1"))));
}
