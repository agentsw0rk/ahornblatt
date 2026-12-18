//! The agent definition (ADR-0143, F13.17): the reusable identity of an agent – role, goal,
//! working context, working principles, autonomy rules and the result contract.
//!
//! Stage 1: the section is parsed and validated; nothing renders or enforces it yet.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The only supported `schema_version` of a definition.
pub const SUPPORTED_DEFINITION_VERSION: u32 = 1;

/// Fields an `AgentResult` knows (ADR-0143 D6); `result.required_fields` is a subset.
pub const RESULT_FIELDS: [&str; 9] = [
    "status",
    "summary",
    "changes",
    "verification",
    "verification_calls",
    "criteria_met",
    "open_issues",
    "escalation",
    "progress",
];

/// The statuses of a result (ADR-0143 D6).
pub const RESULT_STATUSES: [&str; 3] = ["completed", "blocked", "budget_exceeded"];

/// Name of the result type the runtime adds with `definition.result` (ADR-0143 D6); a user type
/// of this name collides.
pub const AGENT_RESULT_TYPE: &str = "AgentResult";

/// Name of the input field that holds the acceptance criteria (ADR-0143 D1).
pub const ACCEPTANCE_CRITERIA_FIELD: &str = "acceptance_criteria";

/// The identity of an agent, kept apart from the work order of a run and from the execution
/// configuration (model, tools, limits).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefinitionSpec {
    /// Version of the definition format; only `1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<u32>,
    /// Identifier of the definition (snake_case), e.g. `developer`.
    pub id: String,
    /// Version of the definition, e.g. `1.2.0`; free text, not empty.
    pub version: String,
    /// The role of the agent in one sentence.
    pub role: String,
    /// What the agent is for.
    pub goal: String,
    /// Working context: what the agent works in and with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backstory: Option<String>,
    /// How the agent works, one rule per entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub working_principles: Vec<String>,
    /// What the agent decides alone and when it hands over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autonomy: Option<AutonomySpec>,
    /// The structure of the result the run ends with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ResultSpec>,
}

impl DefinitionSpec {
    /// Reads a definition document, e.g. the content of a `definition_file`: strict, with format
    /// errors as `SpecError::Format` whose pointer is relative to the document (`/goal`).
    pub fn parse(json: &str) -> Result<Self, crate::SpecError> {
        let document: serde_json::Value = serde_json::from_str(json)?;
        serde_path_to_error::deserialize(document).map_err(crate::format_error)
    }

    /// The hex SHA-256 of the definition as canonical JSON (keys sorted, no whitespace,
    /// optional empty fields left out), reported in `agent_starting` (ADR-0143 D9) so that a
    /// changed definition under an unchanged `version` shows in logs and traces.
    pub fn sha256(&self) -> String {
        // A value built from a struct keeps its keys in sorted order (`serde_json::Map`). The
        // domain layer has no hash crate (ADR-0016), so the hash is the small `sha256` module.
        let canonical = serde_json::to_value(self)
            .map(|value| value.to_string())
            .unwrap_or_default();
        crate::sha256::sha256_hex(canonical.as_bytes())
    }
}

/// Autonomy rules of a definition. They are instructions to the model; they grant and restrict
/// no tool or right (ADR-0143 D4).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutonomySpec {
    /// What the agent may decide on its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub independent_decisions: Vec<String>,
    /// Situations in which the agent stops and escalates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub escalation_triggers: Vec<String>,
    /// What an escalation report contains.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub escalation_report: Vec<String>,
}

/// The result contract of a definition (ADR-0143 D6).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResultSpec {
    /// Fields of `AgentResult` that must be present: a subset of `status`, `summary`, `changes`,
    /// `verification`, `verification_calls`, `criteria_met`, `open_issues`, `escalation`,
    /// `progress`.
    #[serde(default)]
    pub required_fields: Vec<String>,
    /// Statuses the run may end with: `completed`, `blocked`, `budget_exceeded`; must contain
    /// `completed`. Without it all three are allowed.
    #[serde(default = "all_statuses")]
    pub allowed_statuses: Vec<String>,
}

fn all_statuses() -> Vec<String> {
    RESULT_STATUSES
        .iter()
        .map(|status| (*status).into())
        .collect()
}

impl ResultSpec {
    /// The schema of the `AgentResult` type of this contract (ADR-0143 D6): flat, inside the
    /// schema subset; `required_fields` become its `required` list, in the order they are
    /// declared.
    pub fn agent_result_schema(&self) -> serde_json::Value {
        let text = || serde_json::json!({ "type": "string" });
        let texts = || serde_json::json!({ "type": "array", "items": { "type": "string" } });
        serde_json::json!({
            "type": "object",
            "properties": {
                "status": text(),
                "summary": text(),
                "changes": texts(),
                "verification": texts(),
                "verification_calls": texts(),
                "criteria_met": { "type": "array", "items": { "type": "integer" } },
                "open_issues": texts(),
                "escalation": text(),
                "progress": texts()
            },
            "required": self.required_fields
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(goal: &str) -> DefinitionSpec {
        DefinitionSpec::parse(&format!(
            r#"{{ "id": "dev", "version": "1.0.0", "role": "Developer.", "goal": "{goal}" }}"#
        ))
        .unwrap()
    }

    #[test]
    fn the_digest_is_the_sha256_of_the_canonical_json_and_follows_every_change() {
        let digest = definition("Ship.").sha256();

        assert_eq!(digest.len(), 64);
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
        // Same content in another field order: same digest.
        let reordered = DefinitionSpec::parse(
            r#"{ "goal": "Ship.", "role": "Developer.", "version": "1.0.0", "id": "dev" }"#,
        )
        .unwrap();
        assert_eq!(reordered.sha256(), digest);
        assert_ne!(definition("Ship it.").sha256(), digest);
    }

    #[test]
    fn the_result_type_requires_the_declared_fields_in_their_order() {
        let result = ResultSpec {
            required_fields: vec!["summary".into(), "status".into()],
            allowed_statuses: all_statuses(),
        };

        let schema = result.agent_result_schema();

        assert_eq!(schema["required"], serde_json::json!(["summary", "status"]));
        assert_eq!(
            schema["properties"].as_object().unwrap().len(),
            RESULT_FIELDS.len()
        );
        for field in RESULT_FIELDS {
            assert!(schema["properties"][field].is_object(), "{field}");
        }
        assert_eq!(
            schema["properties"]["criteria_met"]["items"]["type"],
            "integer"
        );
    }
}
