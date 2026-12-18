//! The agent definition (ADR-0143, F13.17): identity, texts, autonomy lists and the result
//! contract. Stage 1 only checks the section; nothing reads it at run time.

use ahornblatt_spec_model::{
    ACCEPTANCE_CRITERIA_FIELD, AGENT_RESULT_TYPE, DefinitionSpec, RESULT_FIELDS, RESULT_STATUSES,
    ResultSpec, STRING_TYPE, SUPPORTED_DEFINITION_VERSION, escape_pointer_token,
};

use super::Rules;
use super::{SpecWarning, ValidationError, ValidationErrorKind, is_snake_case_identifier};

fn invalid(path: impl Into<String>, reason: impl Into<String>) -> ValidationError {
    ValidationError {
        path: path.into(),
        kind: ValidationErrorKind::InvalidDefinition {
            reason: reason.into(),
        },
    }
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

impl Rules<'_> {
    /// Checks the `definition` section; a spec without it is not touched.
    pub(super) fn check_definition(&self, errors: &mut Vec<ValidationError>) {
        let Some(definition) = &self.definition else {
            return;
        };
        check_identity(definition, errors);
        check_texts(definition, errors);
        check_result(definition, errors);
        self.check_definition_types(definition, errors);
    }

    /// The types and the signature a definition constrains (ADR-0143 D3).
    fn check_definition_types(
        &self,
        definition: &DefinitionSpec,
        errors: &mut Vec<ValidationError>,
    ) {
        // The contract's own type, as the strategy expansion adds it, is the only one allowed.
        let own_type = definition
            .result
            .as_ref()
            .map(ResultSpec::agent_result_schema);
        if self
            .types
            .get(AGENT_RESULT_TYPE)
            .is_some_and(|schema| Some(schema) != own_type.as_ref())
        {
            errors.push(invalid(
                format!("/types/{AGENT_RESULT_TYPE}"),
                format!(
                    "'{AGENT_RESULT_TYPE}' is reserved for the result contract of a definition: rename the type"
                ),
            ));
        }
        if definition.result.is_some()
            && self.output != STRING_TYPE
            && self.output != AGENT_RESULT_TYPE
        {
            errors.push(invalid(
                "/output",
                format!(
                    "with `definition.result` the output must stay `string` or be `{AGENT_RESULT_TYPE}` (the runtime sets it), not '{}'",
                    self.output
                ),
            ));
        }
        let criteria = self
            .types
            .get(&self.input)
            .and_then(|schema| schema.get("properties"))
            .and_then(|properties| properties.get(ACCEPTANCE_CRITERIA_FIELD));
        if let Some(schema) = criteria {
            let is_text_list = schema.get("type").and_then(serde_json::Value::as_str)
                == Some("array")
                && schema
                    .get("items")
                    .and_then(|items| items.get("type"))
                    .and_then(serde_json::Value::as_str)
                    == Some("string");
            if !is_text_list {
                errors.push(invalid(
                    format!(
                        "/types/{}/properties/{ACCEPTANCE_CRITERIA_FIELD}",
                        escape_pointer_token(&self.input)
                    ),
                    format!(
                        "`{ACCEPTANCE_CRITERIA_FIELD}` must be an array of string: one text per criterion"
                    ),
                ));
            }
        }
    }

    /// `result.allowed_statuses` without `budget_exceeded`: the runtime still produces it
    /// (ADR-0143 owner decision 6).
    pub(super) fn warn_definition(&self, warnings: &mut Vec<SpecWarning>) {
        let leaves_out = self
            .definition
            .as_ref()
            .and_then(|definition| definition.result.as_ref())
            .is_some_and(|result| {
                result.allowed_statuses.iter().any(|s| s == "completed")
                    && !result
                        .allowed_statuses
                        .iter()
                        .any(|s| s == "budget_exceeded")
            });
        if leaves_out {
            warnings.push(SpecWarning {
                pointer: "/definition/result/allowed_statuses".into(),
                message: "`budget_exceeded` is not listed, but the runtime still ends a run that \
                          hits a limit with this status"
                    .into(),
            });
        }
    }
}

fn check_result(definition: &DefinitionSpec, errors: &mut Vec<ValidationError>) {
    let Some(result) = &definition.result else {
        return;
    };
    for (index, field) in result.required_fields.iter().enumerate() {
        if !RESULT_FIELDS.contains(&field.as_str()) {
            errors.push(invalid(
                format!("/definition/result/required_fields/{index}"),
                format!(
                    "'{field}' is not a field of {AGENT_RESULT_TYPE}: use one of {}",
                    RESULT_FIELDS.join(", ")
                ),
            ));
        }
    }
    for (index, status) in result.allowed_statuses.iter().enumerate() {
        if !RESULT_STATUSES.contains(&status.as_str()) {
            errors.push(invalid(
                format!("/definition/result/allowed_statuses/{index}"),
                format!(
                    "'{status}' is not a status: use {}",
                    RESULT_STATUSES.join(" | ")
                ),
            ));
        }
    }
    if !result.allowed_statuses.iter().any(|s| s == "completed") {
        errors.push(invalid(
            "/definition/result/allowed_statuses",
            "must contain \"completed\": a run needs a way to end successfully",
        ));
    }
}

fn check_identity(definition: &DefinitionSpec, errors: &mut Vec<ValidationError>) {
    if let Some(found) = definition.schema_version
        && found != SUPPORTED_DEFINITION_VERSION
    {
        errors.push(invalid(
            "/definition/schema_version",
            format!(
                "unsupported schema_version {found}: only {SUPPORTED_DEFINITION_VERSION} is known"
            ),
        ));
    }
    if !is_snake_case_identifier(&definition.id) {
        errors.push(ValidationError {
            path: "/definition/id".into(),
            kind: ValidationErrorKind::InvalidId {
                id: definition.id.clone(),
            },
        });
    }
}

fn check_texts(definition: &DefinitionSpec, errors: &mut Vec<ValidationError>) {
    let mut text = |path: &str, value: &str| {
        if blank(value) {
            errors.push(invalid(path, "must not be blank"));
        }
    };
    text("/definition/version", &definition.version);
    text("/definition/role", &definition.role);
    text("/definition/goal", &definition.goal);
    if let Some(backstory) = &definition.backstory {
        text("/definition/backstory", backstory);
    }
    let mut list = |path: &str, entries: &[String]| {
        for (index, entry) in entries.iter().enumerate() {
            if blank(entry) {
                errors.push(invalid(format!("{path}/{index}"), "must not be blank"));
            }
        }
    };
    list(
        "/definition/working_principles",
        &definition.working_principles,
    );
    if let Some(autonomy) = &definition.autonomy {
        list(
            "/definition/autonomy/independent_decisions",
            &autonomy.independent_decisions,
        );
        list(
            "/definition/autonomy/escalation_triggers",
            &autonomy.escalation_triggers,
        );
        list(
            "/definition/autonomy/escalation_report",
            &autonomy.escalation_report,
        );
    }
}
