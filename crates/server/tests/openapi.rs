use serde_json::Value;

#[test]
fn matches_the_committed_document() {
    let committed: Value = serde_json::from_str(include_str!("../../../docs/api.json")).unwrap();

    let generated = serde_json::to_value(ig_server::openapi()).unwrap();

    assert_eq!(generated, committed, "run `make api`");
}
