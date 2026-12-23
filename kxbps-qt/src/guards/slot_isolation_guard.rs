const SOURCE: &str = include_str!("../job_backend.rs");

const TOUCHES: [&str; 7] = [
    "claim_slot()",
    "release_slot()",
    "claim_for_job(",
    ".claim()",
    ".release()",
    "slot_free()",
    "start_repository_write(",
];

fn test_bodies() -> Vec<&'static str> {
    SOURCE
        .split("\n    #[test]\n")
        .skip(1)
        .map(|chunk| &chunk[..chunk.find("\n    }").unwrap_or(chunk.len())])
        .collect()
}

#[test]
fn every_slot_touching_test_takes_the_shared_lock() {
    let mut seen = 0;
    for body in test_bodies() {
        if !TOUCHES.iter().any(|touch| body.contains(touch)) {
            continue;
        }
        seen += 1;
        assert!(
            body.contains("slot_test_guard()"),
            "a test that touches the process-wide slot must take `slot_test_guard()`:\n{body}"
        );
    }
    assert!(seen >= 7, "only {seen} slot tests were found");
}
