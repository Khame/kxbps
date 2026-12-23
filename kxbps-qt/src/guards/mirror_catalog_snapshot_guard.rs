const BACKEND: &str = include_str!("../mirror_backend.rs");
const MODEL: &str = include_str!("../mirror_model.rs");

#[test]
fn initialize_loads_one_catalogue_and_seeds_the_model() {
    let init = BACKEND
        .split("fn initialize")
        .nth(1)
        .expect("mirror backend has no initialize");
    assert_eq!(
        init.matches("load_catalog()").count(),
        1,
        "initialize must read the catalogue once"
    );
    assert_eq!(
        init.matches("mirror_model_set_catalog").count(),
        1,
        "initialize must seed the model from that snapshot"
    );
    assert!(
        !MODEL.contains("load_catalog"),
        "the model must not read the catalogue"
    );
    assert!(MODEL.contains("fn empty()"));
    assert!(MODEL.contains("fn replace_catalog"));
}
