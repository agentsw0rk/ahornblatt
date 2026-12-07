//! Checking the `config` of a tool package entry against the schema of the package manifest
//! (ADR-0141). A small subset of JSON schema, enough for flat settings: `type`, `enum`,
//! `required`, `properties`, `additionalProperties` (`false` or a schema) and `items`; other keywords
//! are ignored. Errors carry a JSON pointer relative to the config.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde_json::Value;

use crate::{DynTool, ToolDescriptor, ToolError};

/// A package tool with the config of its tool_packages entry (ADR-0141): the model sees the
/// descriptor of the inner tool, the module gets {"args": ..., "config": ...}.
pub struct ConfiguredTool {
    inner: Arc<dyn DynTool>,
    config: Value,
}

impl ConfiguredTool {
    /// Wraps the inner tool; every call carries the config.
    pub fn wrap(inner: Arc<dyn DynTool>, config: Value) -> Arc<dyn DynTool> {
        Arc::new(Self { inner, config })
    }
}

impl DynTool for ConfiguredTool {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn descriptor(&self) -> ToolDescriptor {
        self.inner.descriptor()
    }

    fn call_json(&self, args: Value) -> BoxFuture<'_, Result<String, ToolError>> {
        let envelope = serde_json::json!({ "args": args, "config": self.config });
        self.inner.call_json(envelope)
    }
}

/// Every way `config` violates `schema`: (pointer relative to the config, reason).
pub fn check_config(schema: &Value, config: &Value) -> Vec<(String, String)> {
    let mut errors = Vec::new();
    check("", schema, config, &mut errors);
    errors
}

fn type_matches(name: &str, value: &Value) -> bool {
    match name {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        _ => true,
    }
}

fn check(pointer: &str, schema: &Value, value: &Value, errors: &mut Vec<(String, String)>) {
    let mut fail = |reason: String| errors.push((pointer.to_owned(), reason));
    let types: Vec<&str> = match &schema["type"] {
        Value::String(name) => vec![name.as_str()],
        Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !types.is_empty() && !types.iter().any(|name| type_matches(name, value)) {
        fail(format!("must be of type {}", types.join(" or ")));
        return;
    }
    if let Some(allowed) = schema["enum"].as_array() {
        if !allowed.contains(value) {
            let list: Vec<String> = allowed.iter().map(Value::to_string).collect();
            fail(format!("must be one of {}", list.join(", ")));
        }
    }
    if let Some(map) = value.as_object() {
        for name in schema["required"].as_array().into_iter().flatten() {
            if let Some(name) = name.as_str().filter(|name| !map.contains_key(*name)) {
                errors.push((pointer.to_owned(), format!("'{name}' is required")));
            }
        }
        let properties = schema["properties"].as_object();
        for (key, item) in map {
            let at = format!("{pointer}/{}", key.replace('~', "~0").replace('/', "~1"));
            match properties.and_then(|properties| properties.get(key)) {
                Some(sub) => check(&at, sub, item, errors),
                None => match &schema["additionalProperties"] {
                    Value::Bool(false) => errors.push((at, "is not a known setting".to_owned())),
                    sub @ Value::Object(_) => check(&at, sub, item, errors),
                    _ => {}
                },
            }
        }
    }
    if let (Some(items), sub @ Value::Object(_)) = (value.as_array(), &schema["items"]) {
        for (index, item) in items.iter().enumerate() {
            check(&format!("{pointer}/{index}"), sub, item, errors);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn schema() -> Value {
        json!({ "type": "object", "required": ["base_url"], "additionalProperties": false,
            "properties": {
                "base_url": { "type": "string" },
                "page_size": { "type": "integer" },
                "mode": { "enum": ["a", "b"] },
                "sites": { "type": "array", "items": { "type": "string" } }
            } })
    }

    #[test]
    fn a_configured_tool_hides_the_config_from_the_model_and_sends_the_envelope() {
        struct Echo;
        impl DynTool for Echo {
            fn name(&self) -> &str {
                "echo"
            }
            fn descriptor(&self) -> ToolDescriptor {
                ToolDescriptor {
                    name: "echo".into(),
                    description: "d".into(),
                    parameters: json!({ "type": "object" }),
                }
            }
            fn call_json(&self, args: Value) -> BoxFuture<'_, Result<String, ToolError>> {
                Box::pin(async move { Ok(args.to_string()) })
            }
        }
        let tool = ConfiguredTool::wrap(Arc::new(Echo), json!({ "k": 1 }));
        assert_eq!(tool.descriptor().parameters, json!({ "type": "object" }));
        let out = futures_executor::block_on(tool.call_json(json!({ "a": 2 }))).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&out).unwrap(),
            json!({ "args": { "a": 2 }, "config": { "k": 1 } })
        );
    }

    #[test]
    fn a_fitting_config_has_no_errors() {
        let config =
            json!({ "base_url": "https://x", "page_size": 5, "mode": "a", "sites": ["s"] });
        assert!(check_config(&schema(), &config).is_empty());
    }

    #[test]
    fn errors_name_the_pointer_and_the_reason() {
        let config = json!({ "page_size": "5", "mode": "c", "sites": [1], "extra": true });
        let errors = check_config(&schema(), &config);
        let has = |pointer: &str, part: &str| {
            errors.iter().any(|(p, r)| p == pointer && r.contains(part))
        };
        assert!(has("", "'base_url' is required"), "{errors:?}");
        assert!(has("/page_size", "integer"), "{errors:?}");
        assert!(has("/mode", "one of"), "{errors:?}");
        assert!(has("/sites/0", "string"), "{errors:?}");
        assert!(has("/extra", "not a known setting"), "{errors:?}");
    }
}
