//! Two values from the linked libraries.

#[test]
fn the_qt_version_comes_from_the_runtime() {
    let version = super::qobject::system_qt_version().to_string();
    let major = version
        .split('.')
        .next()
        .and_then(|part| part.parse::<u32>().ok());
    assert!(
        major.is_some_and(|major| major >= 6),
        "unexpected Qt version: {version:?}"
    );
}

#[test]
fn the_frameworks_version_comes_from_the_build() {
    let version = super::qobject::system_kf_version().to_string();
    let parts: Vec<&str> = version.split('.').collect();
    assert!(
        parts.len() >= 2 && parts[0].parse::<u32>().is_ok() && parts[1].parse::<u32>().is_ok(),
        "unexpected KDE Frameworks version: {version:?}"
    );
}
