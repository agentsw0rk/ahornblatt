//! Walking the JSON schema of `AgentSpec` (ADR-0142 "The guard test"). A property is named
//! `<Type>.<property>` after the schema definition it belongs to (`McpServerSpec.url`); the root
//! type is `AgentSpec`. The same walker lists every property of the schema (the guard test) and
//! finds the properties that are present in a concrete spec (the run time refusal of fields
//! without a rule).

use std::collections::BTreeSet;

use serde_json::Value;

/// A property found in a spec document.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seen<'a> {
    /// `<Type>.<property>`.
    pub key: String,
    /// JSON pointer of the property in the document.
    pub pointer: String,
    /// Its value.
    pub value: &'a Value,
}

/// The name of a `#/$defs/<Name>` reference.
fn ref_name(schema: &Value) -> Option<&str> {
    schema.get("$ref")?.as_str()?.strip_prefix("#/$defs/")
}

/// The object schemas a schema stands for, as (type name, schema): the schema itself, what it
/// references and what `anyOf`/`oneOf`/`allOf` combine. `owner` names anonymous schemas.
fn objects<'a>(
    root: &'a Value,
    schema: &'a Value,
    owner: &str,
    out: &mut Vec<(String, &'a Value)>,
    depth: usize,
) {
    if depth > 16 {
        return;
    }
    if let Some(name) = ref_name(schema) {
        if let Some(def) = root.get("$defs").and_then(|defs| defs.get(name)) {
            objects(root, def, name, out, depth + 1);
        }
        return;
    }
    if schema.get("properties").is_some_and(Value::is_object) {
        out.push((owner.to_owned(), schema));
    }
    for combinator in ["anyOf", "oneOf", "allOf"] {
        for variant in schema
            .get(combinator)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            objects(root, variant, owner, out, depth + 1);
        }
    }
}

/// The schemas of the elements and map values below a schema (`items`, `additionalProperties`,
/// and the same inside combinators).
fn children<'a>(root: &'a Value, schema: &'a Value, out: &mut Vec<&'a Value>, depth: usize) {
    if depth > 16 {
        return;
    }
    if let Some(name) = ref_name(schema) {
        if let Some(def) = root.get("$defs").and_then(|defs| defs.get(name)) {
            children(root, def, out, depth + 1);
        }
        return;
    }
    for key in ["items", "additionalProperties"] {
        if let Some(child) = schema.get(key).filter(|child| child.is_object()) {
            out.push(child);
        }
    }
    for combinator in ["anyOf", "oneOf", "allOf"] {
        for variant in schema
            .get(combinator)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            children(root, variant, out, depth + 1);
        }
    }
}

/// Every `<Type>.<property>` of the schema, nested types included.
#[cfg(test)]
pub(crate) fn property_keys(root: &Value) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut visited = BTreeSet::new();
    collect(root, root, "AgentSpec", &mut keys, &mut visited);
    keys
}

#[cfg(test)]
fn collect(
    root: &Value,
    schema: &Value,
    owner: &str,
    keys: &mut BTreeSet<String>,
    visited: &mut BTreeSet<String>,
) {
    let mut found = Vec::new();
    objects(root, schema, owner, &mut found, 0);
    for (name, object) in found {
        if !visited.insert(format!("{name}@{:p}", object)) {
            continue;
        }
        for (property, sub) in object["properties"].as_object().into_iter().flatten() {
            let key = format!("{name}.{property}");
            keys.insert(key.clone());
            collect(root, sub, &key, keys, visited);
        }
    }
    let mut below = Vec::new();
    children(root, schema, &mut below, 0);
    for child in below {
        collect(root, child, owner, keys, visited);
    }
}

/// Every property that is present in `value` (a spec document), with its pointer; properties
/// whose value is JSON `null` are not present.
pub(crate) fn present<'a>(root: &'a Value, value: &'a Value) -> Vec<Seen<'a>> {
    let mut out = Vec::new();
    walk(root, root, "AgentSpec", value, "", &mut out);
    out
}

fn walk<'a>(
    root: &'a Value,
    schema: &'a Value,
    owner: &str,
    value: &'a Value,
    pointer: &str,
    out: &mut Vec<Seen<'a>>,
) {
    match value {
        Value::Object(map) => {
            let mut found = Vec::new();
            objects(root, schema, owner, &mut found, 0);
            let mut known = BTreeSet::new();
            for (name, object) in &found {
                for (property, sub) in object["properties"].as_object().into_iter().flatten() {
                    known.insert(property.as_str());
                    let Some(child) = map.get(property).filter(|child| !child.is_null()) else {
                        continue;
                    };
                    let key = format!("{name}.{property}");
                    let child_pointer = format!("{pointer}/{}", escape(property));
                    out.push(Seen {
                        key: key.clone(),
                        pointer: child_pointer.clone(),
                        value: child,
                    });
                    walk(root, sub, &key, child, &child_pointer, out);
                }
            }
            // Properties the schema does not know at all (it never happens with
            // `deny_unknown_fields`, which is the reason the walker reports them).
            if !found.is_empty() {
                for (property, child) in map {
                    if !known.contains(property.as_str()) && !child.is_null() {
                        out.push(Seen {
                            key: format!("{owner}.{property}"),
                            pointer: format!("{pointer}/{}", escape(property)),
                            value: child,
                        });
                    }
                }
            }
            let mut below = Vec::new();
            children(root, schema, &mut below, 0);
            for child_schema in below {
                for (property, child) in map {
                    if !known.contains(property.as_str()) {
                        walk(
                            root,
                            child_schema,
                            owner,
                            child,
                            &format!("{pointer}/{}", escape(property)),
                            out,
                        );
                    }
                }
            }
        }
        Value::Array(items) => {
            let mut below = Vec::new();
            children(root, schema, &mut below, 0);
            for child_schema in below {
                for (index, item) in items.iter().enumerate() {
                    walk(
                        root,
                        child_schema,
                        owner,
                        item,
                        &format!("{pointer}/{index}"),
                        out,
                    );
                }
            }
        }
        _ => {}
    }
}

fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "a": { "type": "string" },
                "inner": { "anyOf": [ { "$ref": "#/$defs/Inner" }, { "type": "null" } ] },
                "list": { "type": "array", "items": { "$ref": "#/$defs/Inner" } },
                "map": { "type": "object", "additionalProperties": { "$ref": "#/$defs/Inner" } }
            },
            "$defs": { "Inner": { "type": "object", "properties": { "b": { "type": "integer" } } } }
        })
    }

    #[test]
    fn the_keys_name_every_property_of_every_nested_type() {
        let keys: Vec<String> = property_keys(&schema()).into_iter().collect();
        assert_eq!(
            keys,
            [
                "AgentSpec.a",
                "AgentSpec.inner",
                "AgentSpec.list",
                "AgentSpec.map",
                "Inner.b"
            ]
        );
    }

    #[test]
    fn present_properties_come_with_pointers_through_lists_and_maps() {
        let schema = schema();
        let doc = json!({ "a": "x", "inner": { "b": 1 }, "list": [ {}, { "b": 2 } ],
                          "map": { "k/1": { "b": 3 } }, "gone": null });
        let seen: Vec<(String, String)> = present(&schema, &doc)
            .into_iter()
            .map(|seen| (seen.key, seen.pointer))
            .collect();
        assert!(seen.contains(&("Inner.b".into(), "/inner/b".into())));
        assert!(seen.contains(&("Inner.b".into(), "/list/1/b".into())));
        assert!(seen.contains(&("Inner.b".into(), "/map/k~11/b".into())));
        assert!(!seen.iter().any(|(key, _)| key.ends_with("gone")));
    }

    #[test]
    fn a_property_the_schema_does_not_know_is_reported() {
        let schema = schema();
        let doc = json!({ "extra": 1 });
        let seen = present(&schema, &doc);
        assert_eq!(seen[0].key, "AgentSpec.extra");
        assert_eq!(seen[0].pointer, "/extra");
    }
}
