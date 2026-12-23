use super::VERSION;

#[test]
fn the_manual_page_header_carries_the_version() {
    let man = include_str!("../../../man/kxbps.1");
    assert!(
        man.contains(&format!("\"kxbps {VERSION}\"")),
        "man/kxbps.1 does not name kxbps {VERSION} in its .TH line"
    );
}

#[test]
fn the_metainfo_lists_the_version() {
    let metainfo = include_str!("../../../packaging/io.github.khame.kxbps.metainfo.xml");
    assert!(
        metainfo.contains(&format!("<release version=\"{VERSION}\"")),
        "the AppStream metadata has no release entry for {VERSION}"
    );
}
