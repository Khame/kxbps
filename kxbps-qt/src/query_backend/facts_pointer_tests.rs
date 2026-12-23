use super::*;

fn facts() -> PackageFacts {
    PackageFacts {
        installed: true,
        ..PackageFacts::default()
    }
}

#[test]
fn a_cached_answer_is_visible_again_when_the_selection_returns() {
    let mut backend = QueryBackendRust::default();
    // Two reads, pointer on the second one.
    backend.begin_facts("asusctl-1_1");
    backend.finish_facts(String::from("asusctl-1_1"), Ok(facts()));
    backend.begin_facts("asusctl-plasma-1_1");
    backend.finish_facts(String::from("asusctl-plasma-1_1"), Ok(facts()));
    assert_eq!(backend.facts_pkgver.to_string(), "asusctl-plasma-1_1");

    // Going back hits the cache; nothing reads,
    // but the pointer must still move.
    assert!(
        backend.begin_facts("asusctl-1_1").is_none(),
        "cached: nothing to read"
    );
    assert_eq!(
        backend.facts_pkgver.to_string(),
        "asusctl-1_1",
        "the pointer follows the selection, not the last read"
    );
    assert!(backend.facts_of("asusctl-1_1").is_some());
}
