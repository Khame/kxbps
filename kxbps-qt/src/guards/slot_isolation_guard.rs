const SOURCE: &str = concat!(
    include_str!("../job_backend.rs"),
    "\n",
    include_str!("../job_backend/tests.rs"),
    "\n",
    include_str!("../job_backend/landing_tests.rs"),
    "\n",
    include_str!("../job_backend/slot_tests.rs")
);

const TOUCHES: [&str; 7] = [
    "claim_slot()",
    "release_slot()",
    "claim_for_job(",
    ".claim()",
    ".release()",
    "slot_free()",
    "start_repository_write(",
];

/// `#[test]` markers of inline and file-scope tests, with their body terminators.
const BODIES: [(&str, &str); 2] = [("\n    #[test]\n", "\n    }"), ("\n#[test]\n", "\n}")];

fn test_bodies() -> Vec<&'static str> {
    let mut bodies = Vec::new();
    for (marker, close) in BODIES {
        for chunk in SOURCE.split(marker).skip(1) {
            bodies.push(&chunk[..chunk.find(close).unwrap_or(chunk.len())]);
        }
    }
    bodies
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
