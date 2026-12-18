//! The result contract of an agent with `definition.result` (ADR-0143 D6, F13.19): what the
//! runtime remembers about a run so that a result can be checked against it, and the check.

use std::collections::BTreeMap;

use ahornblatt_prompt::ToolResult;
use serde_json::{Value, json};

/// Key of the tool ledger in the agent storage: one entry `{ id, tool, ok }` per finished tool
/// call of the run. It is kept only for a run with a result contract (the key exists), and as
/// part of the storage it survives compression and resume.
pub const TOOL_LEDGER_KEY: &str = "ahornblatt.tool_ledger";

/// Key of the number of acceptance criteria of the run's work order in the agent storage; the
/// check of a `completed` result needs it (`criteria_met` must cover 1 to this number).
pub const CRITERIA_KEY: &str = "ahornblatt.criteria";

/// Key of the status of the last checked result of the run in the agent storage (ADR-0143 D8):
/// `report_result` sets it when the result is valid, and a run that ended `blocked` is saved with
/// it, so that `continue_with` knows the run waits for a decision.
pub const RESULT_STATUS_KEY: &str = "ahornblatt.result_status";

/// Key of the original input of a run with a result contract in the agent storage (ADR-0143 D8):
/// a continuation derives its input from it.
pub const RUN_INPUT_VALUE_KEY: &str = "ahornblatt.input";

/// Appends the finished call `result` to the ledger, if the run keeps one.
pub(crate) fn record_in_ledger(
    storage: &mut BTreeMap<String, Value>,
    result: &ToolResult,
    ok: bool,
) {
    if let Some(Value::Array(entries)) = storage.get_mut(TOOL_LEDGER_KEY) {
        entries.push(json!({ "id": result.id, "tool": result.tool, "ok": ok }));
    }
}

/// The input of a continuation (ADR-0143 D8): the original input of the run with the decision as
/// its text. A text input is replaced by the decision; a work order (an object with a text field
/// `goal`) keeps all its fields, and its `goal` becomes the decision, which is what the strategy
/// sends as the next user message – the task pinned in the history is not changed. Any other
/// input cannot carry a decision.
pub fn continuation_input(original: &Value, decision: &str) -> Result<Value, String> {
    match original {
        Value::String(_) => Ok(Value::String(decision.to_owned())),
        Value::Object(fields) if fields.get("goal").is_some_and(Value::is_string) => {
            let mut input = fields.clone();
            input.insert("goal".to_owned(), Value::String(decision.to_owned()));
            Ok(Value::Object(input))
        }
        _ => Err(
            "a run can only be continued when its input is text or a work order with a text \
             field `goal`"
                .to_owned(),
        ),
    }
}

/// Problems of `result` (an `AgentResult` that already fits its schema) against the contract:
/// the status must be one of `allowed`; a `completed` result must name every one of the
/// `criteria` acceptance criteria in `criteria_met` and cite only tool calls of the `ledger`
/// that ended without error; a `blocked` result must carry an `escalation`. Empty when the
/// result is valid; every problem starts with the JSON pointer of the field.
pub fn check_result(
    result: &Value,
    allowed: &[String],
    criteria: usize,
    ledger: &Value,
) -> Vec<String> {
    let mut problems = Vec::new();
    let status = result["status"].as_str().unwrap_or_default();
    if !allowed.iter().any(|allowed| allowed == status) {
        problems.push(format!(
            "/status: '{status}' is not allowed (use {})",
            allowed.join(" | ")
        ));
    }
    if status == "completed" {
        let met: Vec<u64> = result["criteria_met"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        for (index, number) in met.iter().enumerate() {
            if *number == 0 || *number as usize > criteria {
                problems.push(format!(
                    "/criteria_met/{index}: there is no criterion {number} (the task has {criteria})"
                ));
            }
        }
        for number in 1..=criteria {
            if !met.contains(&(number as u64)) {
                problems.push(format!("/criteria_met: criterion {number} is not met"));
            }
        }
        let calls = ledger.as_array().map(Vec::as_slice).unwrap_or_default();
        for (index, id) in result["verification_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let id = id.as_str().unwrap_or_default();
            match calls.iter().find(|entry| entry["id"] == id) {
                None => problems.push(format!(
                    "/verification_calls/{index}: '{id}' is not a tool call of this run"
                )),
                Some(entry) if entry["ok"] != Value::Bool(true) => problems.push(format!(
                    "/verification_calls/{index}: the tool call '{id}' ended with an error"
                )),
                Some(_) => {}
            }
        }
    }
    if status == "blocked"
        && result["escalation"]
            .as_str()
            .is_none_or(|text| text.trim().is_empty())
    {
        problems.push("/escalation: a blocked result must report what blocks the run".into());
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Vec<String> {
        vec!["completed".into(), "blocked".into()]
    }

    fn ledger() -> Value {
        json!([
            { "id": "c1", "tool": "run_command", "ok": true },
            { "id": "c2", "tool": "run_command", "ok": false }
        ])
    }

    #[test]
    fn a_continuation_replaces_the_text_or_the_goal_with_the_decision() {
        assert_eq!(
            continuation_input(&json!("Fix it."), "Use serde."),
            Ok(json!("Use serde."))
        );
        assert_eq!(
            continuation_input(
                &json!({ "goal": "Fix it.", "acceptance_criteria": ["It works."] }),
                "Use serde."
            ),
            Ok(json!({ "goal": "Use serde.", "acceptance_criteria": ["It works."] }))
        );
        assert!(
            continuation_input(&json!({ "task": "x" }), "d")
                .unwrap_err()
                .contains("`goal`")
        );
    }

    #[test]
    fn a_complete_result_has_no_problems() {
        let result =
            json!({ "status": "completed", "criteria_met": [2, 1], "verification_calls": ["c1"] });
        assert_eq!(
            check_result(&result, &allowed(), 2, &ledger()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_status_outside_the_allowed_ones_is_a_problem() {
        let result = json!({ "status": "budget_exceeded" });
        assert_eq!(
            check_result(&result, &allowed(), 0, &ledger()),
            ["/status: 'budget_exceeded' is not allowed (use completed | blocked)"]
        );
    }

    #[test]
    fn completed_must_meet_every_criterion_and_only_those_that_exist() {
        let result = json!({ "status": "completed", "criteria_met": [1, 5] });
        assert_eq!(
            check_result(&result, &allowed(), 2, &ledger()),
            [
                "/criteria_met/1: there is no criterion 5 (the task has 2)",
                "/criteria_met: criterion 2 is not met"
            ]
        );
    }

    #[test]
    fn completed_may_cite_only_successful_calls_of_the_ledger() {
        let result = json!({ "status": "completed", "criteria_met": [], "verification_calls": ["c1", "c2", "x"] });
        assert_eq!(
            check_result(&result, &allowed(), 0, &ledger()),
            [
                "/verification_calls/1: the tool call 'c2' ended with an error",
                "/verification_calls/2: 'x' is not a tool call of this run"
            ]
        );
    }

    #[test]
    fn blocked_needs_an_escalation_report() {
        let blank = json!({ "status": "blocked", "escalation": " " });
        let reported = json!({ "status": "blocked", "escalation": "Needs a new dependency." });
        assert_eq!(
            check_result(&blank, &allowed(), 1, &ledger()),
            ["/escalation: a blocked result must report what blocks the run"]
        );
        assert!(check_result(&reported, &allowed(), 1, &ledger()).is_empty());
    }
}
