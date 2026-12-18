//! Tools that require approval (ADR-0061, ADR-0149).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::AgentContext;
use crate::events::{AgentEvent, Interceptor, ToolDecision};
use ahornblatt_graph::NodeError;
use ahornblatt_prompt::ToolCall;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Decides asynchronously on an approval-required tool call, e.g. by asking a person
/// (ADR-0061).
pub type ToolApprover = Arc<dyn Fn(&ToolCall) -> BoxFuture<'static, ToolDecision> + Send + Sync>;

/// Agent storage key of the calls that wait for a decision (ADR-0149 D5).
pub const PENDING_KEY: &str = "ahornblatt.approval.pending";

/// Agent storage key of the decisions given, `{ call_id: { approved, reason } }` (ADR-0149 D6).
pub const DECISIONS_KEY: &str = "ahornblatt.approval.decisions";

/// A tool call that waits for a person's decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingApproval {
    /// The call ID of the model's answer.
    pub id: String,
    /// The tool.
    pub tool: String,
    /// The arguments the model asked for.
    pub args: Value,
}

/// A person's decision on a call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalDecision {
    /// Whether the call may run.
    pub approved: bool,
    /// Why not (or why), shown to the model on a rejection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The answer that continues a paused run (ADR-0149 D6): without `call_id` it applies to all
/// calls pending at that moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalAnswer {
    /// Whether the call(s) may run.
    pub approved: bool,
    /// Why (shown to the model on a rejection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The call that is meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
}

/// The run ended because calls wait for a decision (ADR-0149 D5); it is the cause of the
/// run's error, found with [`find_pending`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("approval pending: {}", .calls.iter().map(|call| call.tool.as_str()).collect::<Vec<_>>().join(", "))]
pub struct ApprovalPending {
    /// The calls without a decision.
    pub calls: Vec<PendingApproval>,
}

/// The [`ApprovalPending`] in the chain of causes of `error`, if there is one.
pub fn find_pending<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a ApprovalPending> {
    let mut current = Some(error);
    while let Some(error) = current {
        if let Some(pending) = error.downcast_ref::<ApprovalPending>() {
            return Some(pending);
        }
        current = error.source();
    }
    None
}

/// The calls that wait for a decision in a saved agent storage.
pub fn pending_approvals(storage: &BTreeMap<String, Value>) -> Vec<PendingApproval> {
    storage
        .get(PENDING_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

/// Writes `answer` into the saved agent `storage` of run `run_id` as the decision on the
/// pending call(s); the run then resumes at its node (ADR-0149 D6).
pub fn apply_answer(
    storage: &mut BTreeMap<String, Value>,
    run_id: &str,
    answer: &ApprovalAnswer,
) -> Result<(), String> {
    let pending = pending_approvals(storage);
    if pending.is_empty() {
        return Err(format!("run '{run_id}' has no pending approval"));
    }
    if let Some(id) = &answer.call_id
        && !pending.iter().any(|call| &call.id == id)
    {
        return Err(format!(
            "run '{run_id}' has no pending approval for the call '{id}'"
        ));
    }
    let mut decisions: BTreeMap<String, ApprovalDecision> = storage
        .get(DECISIONS_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    for call in pending
        .iter()
        .filter(|call| answer.call_id.as_ref().is_none_or(|id| id == &call.id))
    {
        decisions.insert(
            call.id.clone(),
            ApprovalDecision {
                approved: answer.approved,
                reason: answer.reason.clone(),
            },
        );
    }
    storage.insert(
        DECISIONS_KEY.to_owned(),
        serde_json::to_value(decisions).map_err(|error| error.to_string())?,
    );
    Ok(())
}

/// Does `pattern` match the tool name `name`? `*` matches any run of characters, also none;
/// everything else must be equal. The same rule as `ahornblatt_spec::approval_matches`.
pub fn approval_matches(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if name.len() < first.len() + last.len() || !name.starts_with(first) || !name.ends_with(last) {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

fn listed(patterns: &[String], tool: &str) -> bool {
    patterns
        .iter()
        .any(|pattern| approval_matches(pattern, tool))
}

/// A run that pauses at listed tools instead of asking or refusing (ADR-0149): it has
/// checkpoints and no approver. The decisions come from the checkpoint's storage.
pub struct ApprovalPause {
    patterns: Vec<String>,
    decisions: Mutex<BTreeMap<String, ApprovalDecision>>,
}

impl ApprovalPause {
    /// A pause for the tools matching `patterns`.
    pub fn new(patterns: Vec<String>) -> Self {
        Self {
            patterns,
            decisions: Mutex::default(),
        }
    }

    fn decision(&self, id: &str) -> Option<ApprovalDecision> {
        self.decisions.lock().expect("decisions").get(id).cloned()
    }
}

/// Checks the calls of one model answer before any of them runs (ADR-0149 D5, D7): the listed
/// calls without a decision pause the run. A call with a decision is reported as decided.
pub(crate) async fn require_approvals(
    ctx: &mut AgentContext,
    calls: &[ToolCall],
) -> Result<(), NodeError> {
    let Some(pause) = ctx.approval_pause() else {
        return Ok(());
    };
    let stored: BTreeMap<String, ApprovalDecision> =
        ctx.load(DECISIONS_KEY).ok().flatten().unwrap_or_default();
    pause
        .decisions
        .lock()
        .expect("decisions")
        .extend(stored.clone());
    let mut pending = Vec::new();
    for call in calls
        .iter()
        .filter(|call| listed(&pause.patterns, &call.tool))
    {
        match stored.get(&call.id) {
            Some(decision) => ctx.emit(AgentEvent::ToolApprovalDecided {
                id: call.id.clone(),
                tool: call.tool.clone(),
                approved: decision.approved,
                reason: decision.reason.clone(),
            }),
            None => pending.push(PendingApproval {
                id: call.id.clone(),
                tool: call.tool.clone(),
                args: call.args.clone(),
            }),
        }
    }
    if pending.is_empty() {
        ctx.remove(PENDING_KEY);
        return Ok(());
    }
    ctx.store(PENDING_KEY, &pending)?;
    ctx.save_progress().await?;
    ctx.emit(AgentEvent::ToolApprovalPending {
        calls: calls
            .iter()
            .filter(|call| pending.iter().any(|p| p.id == call.id))
            .cloned()
            .collect(),
    });
    Err(Box::new(ApprovalPending { calls: pending }))
}

/// Gate in front of approval-required tools: asks the run's approver; without one it takes the
/// decision of a paused run (ADR-0149) or rejects the call.
pub struct ApprovalGate {
    /// Tool names or `*` patterns.
    pub tools: Vec<String>,
    pub approver: Option<ToolApprover>,
    /// The pause of a checkpointed run without an approver.
    pub pause: Option<Arc<ApprovalPause>>,
}

impl Interceptor for ApprovalGate {
    fn approve_tool_call<'a>(&'a self, call: &'a ToolCall) -> BoxFuture<'a, ToolDecision> {
        if !listed(&self.tools, &call.tool) {
            return Box::pin(std::future::ready(ToolDecision::Proceed));
        }
        if let Some(approver) = &self.approver {
            return approver(call);
        }
        if let Some(decision) = self
            .pause
            .as_ref()
            .and_then(|pause| pause.decision(&call.id))
        {
            return Box::pin(std::future::ready(if decision.approved {
                ToolDecision::Proceed
            } else {
                ToolDecision::Deny(format!(
                    "tool '{}' was rejected: {}",
                    call.tool,
                    decision
                        .reason
                        .unwrap_or_else(|| "the approval was refused".to_owned())
                ))
            }));
        }
        Box::pin(std::future::ready(ToolDecision::Deny(format!(
            "tool '{}' needs an approval that nobody can give here",
            call.tool
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(tool: &str) -> ToolCall {
        ToolCall {
            id: "1".into(),
            tool: tool.into(),
            args: serde_json::json!({}),
        }
    }

    fn decide(gate: &ApprovalGate, tool: &str) -> ToolDecision {
        futures_executor::block_on(gate.approve_tool_call(&call(tool)))
    }

    #[test]
    fn other_tools_pass_and_listed_ones_are_denied_without_an_approver() {
        let gate = ApprovalGate {
            tools: vec!["run_command".into()],
            approver: None,
            pause: None,
        };
        assert!(matches!(decide(&gate, "other"), ToolDecision::Proceed));
        match decide(&gate, "run_command") {
            ToolDecision::Deny(text) => assert_eq!(
                text,
                "tool 'run_command' needs an approval that nobody can give here"
            ),
            ToolDecision::Proceed => panic!("must be denied"),
        }
    }

    #[test]
    fn patterns_select_tools_like_the_spec_rule() {
        let gate = ApprovalGate {
            tools: vec!["jira_*".into()],
            approver: None,
            pause: None,
        };
        assert!(matches!(
            decide(&gate, "jira_create_issue"),
            ToolDecision::Deny(_)
        ));
        assert!(matches!(decide(&gate, "search"), ToolDecision::Proceed));
    }

    /// Counts its calls.
    struct Counting(Arc<Mutex<Vec<String>>>, &'static str);

    impl ahornblatt_tools::DynTool for Counting {
        fn name(&self) -> &str {
            self.1
        }
        fn descriptor(&self) -> ahornblatt_prompt::ToolDescriptor {
            ahornblatt_prompt::ToolDescriptor {
                name: self.1.into(),
                description: String::new(),
                parameters: serde_json::json!({ "type": "object" }),
            }
        }
        fn call_json(
            &self,
            _args: Value,
        ) -> BoxFuture<'_, Result<String, ahornblatt_tools::ToolError>> {
            self.0.lock().unwrap().push(self.1.into());
            Box::pin(async { Ok("done".to_owned()) })
        }
    }

    #[test]
    fn a_batch_with_a_listed_call_runs_nothing_until_it_is_decided() {
        let ran = Arc::new(Mutex::new(Vec::new()));
        let registry = ahornblatt_tools::ToolRegistry::builder()
            .tool(Counting(ran.clone(), "read"))
            .tool(Counting(ran.clone(), "write"))
            .build();
        let mut ctx = AgentContext::new(
            Arc::new(ahornblatt_llm::PromptExecutor::builder().build()),
            ahornblatt_prompt::LlModel::new("mock", "m"),
            ahornblatt_prompt::Prompt::builder("t").build(),
        )
        .with_tools(registry)
        .with_approval_pause(Arc::new(ApprovalPause::new(vec!["write".into()])));
        let calls = vec![
            ToolCall {
                id: "a".into(),
                tool: "read".into(),
                args: serde_json::json!({}),
            },
            ToolCall {
                id: "b".into(),
                tool: "write".into(),
                args: serde_json::json!({}),
            },
        ];

        let error =
            futures_executor::block_on(crate::nodes::execute_multiple_tools(&mut ctx, calls))
                .unwrap_err();

        assert_eq!(
            find_pending(&*error).map(|pending| pending.calls.len()),
            Some(1)
        );
        assert!(ran.lock().unwrap().is_empty(), "nothing of the batch ran");
    }
}
