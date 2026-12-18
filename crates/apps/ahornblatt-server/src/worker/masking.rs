//! Keeps the values of the envelope's credentials out of everything a task reports.

use serde_json::Value;

/// What replaces a secret.
const MASK: &str = "***";

/// Replaces the secret values it was made with.
pub(super) struct Masker {
    /// Every secret as it is, and as it appears inside a JSON string.
    secrets: Vec<String>,
}

impl Masker {
    pub(super) fn new(values: impl IntoIterator<Item = String>) -> Self {
        let mut secrets = Vec::new();
        for value in values.into_iter().filter(|value| !value.is_empty()) {
            let escaped = serde_json::to_string(&value)
                .map(|quoted| quoted[1..quoted.len() - 1].to_owned())
                .unwrap_or_default();
            secrets.push(value);
            if !escaped.is_empty() && !secrets.contains(&escaped) {
                secrets.push(escaped);
            }
        }
        // The longest first, so that a secret that contains another is hidden as a whole.
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        Self { secrets }
    }

    pub(super) fn text(&self, text: &str) -> String {
        let mut masked = text.to_owned();
        for secret in &self.secrets {
            if masked.contains(secret.as_str()) {
                masked = masked.replace(secret.as_str(), MASK);
            }
        }
        masked
    }

    pub(super) fn value(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.text(text)),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.value(item)).collect())
            }
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, value)| (self.text(key), self.value(value)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}
