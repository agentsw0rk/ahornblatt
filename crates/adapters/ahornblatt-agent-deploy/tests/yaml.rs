//! The YAML of rendered objects.

use ahornblatt_agent_deploy::yaml::to_yaml;
use serde_json::json;

#[test]
fn documents_are_separated_by_dashes_with_the_identity_keys_first_and_the_rest_sorted() {
    let yaml = to_yaml(&[
        json!({"spec": {"b": 1, "a": [1, "x"]}, "kind": "A", "apiVersion": "v1", "metadata": {"name": "nm"}}),
        json!({"kind": "B", "apiVersion": "v1", "data": {}}),
    ]);
    assert_eq!(
        yaml,
        "---\napiVersion: v1\nkind: A\nmetadata:\n  name: nm\nspec:\n  a:\n  - 1\n  - x\n  b: 1\n---\napiVersion: v1\nkind: B\ndata: {}\n"
    );
}

#[test]
fn strings_that_yaml_would_read_as_something_else_or_that_span_lines_are_quoted() {
    let yaml = to_yaml(&[json!({"apiVersion": "v1", "kind": "K", "data": {
        "number": "8080", "bool": "true", "null": "null", "colon": "a: b", "empty": "",
        "lines": "one\ntwo\n", "quote": "say \"hi\"", "dash": "- x", "percent": "25%",
        "image": "ghcr.io/a/b@sha256:abc", "plain": "ahornblatt", "bool_value": true, "n": 3}})]);
    assert!(yaml.contains("  number: \"8080\"\n"), "{yaml}");
    assert!(yaml.contains("  bool: \"true\"\n"));
    assert!(yaml.contains("  \"null\": \"null\"\n"));
    assert!(yaml.contains("  colon: \"a: b\"\n"));
    assert!(yaml.contains("  empty: \"\"\n"));
    assert!(yaml.contains("  lines: \"one\\ntwo\\n\"\n"));
    assert!(yaml.contains("  quote: \"say \\\"hi\\\"\"\n"));
    assert!(yaml.contains("  dash: \"- x\"\n"));
    assert!(yaml.contains("  percent: \"25%\"\n"));
    assert!(
        yaml.contains("  image: ghcr.io/a/b@sha256:abc\n")
            || yaml.contains("  image: \"ghcr.io/a/b@sha256:abc\"\n")
    );
    assert!(yaml.contains("  plain: ahornblatt\n"));
    assert!(yaml.contains("  bool_value: true\n"));
    assert!(yaml.contains("  \"n\": 3\n"));
}
