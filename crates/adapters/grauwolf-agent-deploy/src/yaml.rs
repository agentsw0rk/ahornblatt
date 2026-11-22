//! YAML for rendered objects, written by hand.
//!
//! No YAML library: the input is always a JSON `Value`, and the output has to be stable byte for
//! byte (it is committed, diffed and applied). Every string that is not plainly safe is written as
//! a JSON string, which is a valid YAML double-quoted scalar, so nothing is ever mis-read (`"8080"`,
//! `"true"`, `"a: b"`, multi-line text). Keys: `apiVersion`, `kind`, `metadata` first, the rest
//! sorted; nested objects are sorted (`serde_json::Map` is a sorted map); arrays keep their order.

use serde_json::Value;

/// The objects as YAML documents, each starting with `---`.
pub fn to_yaml(objects: &[Value]) -> String {
    let mut out = String::new();
    for object in objects {
        out.push_str("---\n");
        write_map(&mut out, object.as_object().expect("an object"), 0, true);
    }
    out
}

const FIRST: [&str; 3] = ["apiVersion", "kind", "metadata"];

fn write_map(out: &mut String, map: &serde_json::Map<String, Value>, indent: usize, top: bool) {
    let mut keys: Vec<&String> = map.keys().collect();
    if top {
        keys.sort_by_key(|key| {
            FIRST
                .iter()
                .position(|first| first == key)
                .unwrap_or(FIRST.len())
        });
    }
    for key in keys {
        out.push_str(&" ".repeat(indent));
        out.push_str(&scalar_key(key));
        write_value(out, &map[key], indent, false);
    }
}

/// After a key (`in_list` false) or a `- ` (true) at `indent`.
fn write_value(out: &mut String, value: &Value, indent: usize, in_list: bool) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            if in_list {
                // `- key: v` then the other keys under it, aligned.
                let mut first = true;
                for (key, inner) in map {
                    if first {
                        first = false;
                    } else {
                        out.push_str(&" ".repeat(indent + 2));
                    }
                    out.push_str(&scalar_key(key));
                    write_value(out, inner, indent + 2, false);
                }
            } else {
                out.push('\n');
                write_map(out, map, indent + 2, false);
            }
        }
        Value::Array(items) if !items.is_empty() => {
            if !in_list {
                out.push('\n');
            }
            for item in items {
                out.push_str(&" ".repeat(if in_list { indent + 2 } else { indent }));
                out.push_str("- ");
                write_value(out, item, if in_list { indent + 2 } else { indent }, true);
            }
        }
        other => {
            out.push_str(if in_list { "" } else { " " });
            out.push_str(&scalar(other));
            out.push('\n');
        }
    }
}

fn scalar_key(key: &str) -> String {
    format!("{}:", scalar(&Value::String(key.to_owned())))
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) if plain(text) => text.clone(),
        Value::String(text) => serde_json::to_string(text).expect("a string"),
        Value::Array(_) => "[]".to_owned(),
        Value::Object(_) => "{}".to_owned(),
    }
}

/// Safe to write without quotes: starts with a letter, holds letters, digits and `. _ - / @ :` but
/// no `: ` or ` #`, and is not a word or number YAML would read as another type.
fn plain(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-/@".contains(c))
        && !matches!(
            text.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n"
        )
}
