//! The guard test of ADR-0142: a new spec field cannot reach a worker unclassified.

use std::collections::BTreeSet;

use ahornblatt_graph::Catalogs;
use ahornblatt_spec_model::{AgentSpec, STRUCTURAL_CONDITION_KINDS, STRUCTURAL_NODE_KINDS};

use super::rules::{ALLOWED_CONDITION_KINDS, ALLOWED_NODE_KINDS, RULES, class};
use super::schema::property_keys;

/// The properties of `schema` that `has_rule` does not know.
fn unclassified(schema: &serde_json::Value, has_rule: impl Fn(&str) -> bool) -> Vec<String> {
    property_keys(schema)
        .into_iter()
        .filter(|key| !has_rule(key))
        .collect()
}

#[test]
fn every_property_of_the_agent_spec_schema_has_an_admission_rule() {
    let missing = unclassified(&AgentSpec::json_schema(), |key| class(key).is_some());
    assert!(
        missing.is_empty(),
        "these AgentSpec properties have no admission rule for workers; add a row to \
         `RULES` in `crates/domain/ahornblatt-spec/src/worker/rules.rs` (Allow, Refuse, Unless, \
         Checked with a typed rule in admit.rs, Clamp or Covered): {missing:#?}"
    );
}

#[test]
fn the_rule_table_has_no_row_for_a_property_that_does_not_exist() {
    let keys = property_keys(&AgentSpec::json_schema());
    let stale: Vec<&str> = RULES
        .iter()
        .map(|(key, _)| *key)
        .filter(|key| !keys.contains(*key))
        .collect();
    assert!(stale.is_empty(), "rows without a property: {stale:?}");
}

#[test]
fn the_rule_table_names_every_property_once() {
    let mut seen = BTreeSet::new();
    for (key, _) in RULES {
        assert!(seen.insert(*key), "{key} is listed twice");
    }
}

#[test]
fn the_guard_catches_a_property_without_a_rule() {
    let mut schema = AgentSpec::json_schema();
    schema["properties"]["brand_new_field"] = serde_json::json!({ "type": "string" });
    schema["$defs"]["McpServerSpec"]["properties"]["new_mcp_option"] =
        serde_json::json!({ "type": "boolean" });
    let missing = unclassified(&schema, |key| class(key).is_some());
    assert_eq!(
        missing,
        ["AgentSpec.brand_new_field", "McpServerSpec.new_mcp_option"]
    );
}

#[test]
fn the_guard_catches_a_row_that_was_removed() {
    let missing = unclassified(&AgentSpec::json_schema(), |key| {
        key != "AgentToolSpec.timeout" && class(key).is_some()
    });
    assert_eq!(missing, ["AgentToolSpec.timeout"]);
}

#[test]
fn every_node_and_condition_kind_is_classified() {
    let catalogs = Catalogs::builtin();
    let nodes: BTreeSet<&str> = catalogs
        .nodes
        .kinds()
        .chain(STRUCTURAL_NODE_KINDS.iter().map(|kind| kind.kind))
        .filter(|kind| *kind != ahornblatt_spec_model::CODE_KIND)
        .collect();
    let known: BTreeSet<&str> = ALLOWED_NODE_KINDS.iter().copied().collect();
    assert_eq!(
        nodes.difference(&known).collect::<Vec<_>>(),
        Vec::<&&str>::new(),
        "node kinds without an admission decision: add them to ALLOWED_NODE_KINDS (or refuse them) in rules.rs"
    );
    assert_eq!(
        known.difference(&nodes).collect::<Vec<_>>(),
        Vec::<&&str>::new(),
        "ALLOWED_NODE_KINDS names kinds that do not exist"
    );
    let conditions: BTreeSet<&str> = catalogs
        .conditions
        .kinds()
        .chain(STRUCTURAL_CONDITION_KINDS.iter().map(|kind| kind.kind))
        .filter(|kind| *kind != ahornblatt_spec_model::ON_CODE_KIND)
        .collect();
    let known: BTreeSet<&str> = ALLOWED_CONDITION_KINDS.iter().copied().collect();
    assert_eq!(conditions, known);
}

#[test]
fn a_property_without_a_rule_is_refused_at_run_time() {
    use ahornblatt_spec_model::WorkerEnvelope;

    let mut schema = AgentSpec::json_schema();
    schema["properties"]["brand_new_field"] = serde_json::json!({ "type": "string" });
    let envelope = WorkerEnvelope::default();
    let spec =
        AgentSpec::parse(r#"{"spec_version":1,"name":"t","model":{"provider":"a","id":"b"}}"#)
            .unwrap();
    let mut document = serde_json::to_value(&spec).unwrap();
    document["brand_new_field"] = serde_json::json!("x");
    let mut check = super::admit::Check::new(&envelope, &spec);
    check.fields_in(&schema, &document);
    let violations = check.into_violations();
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].pointer, "/brand_new_field");
    assert!(violations[0].message.contains("no admission rule"));
}
