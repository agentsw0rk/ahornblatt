//! The running status of an agent with a definition (ADR-0143 D5, section 4): rebuilt from the
//! counters and the agent storage for every request and never stored, so it is right after a
//! resume too.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ahornblatt_prompt::{Message, Prompt, ToolDescriptor, Usage};
use serde_json::Value;

use crate::MODERATION_PROMPT_ID;
use crate::accounting::{Budget, SharedCounters};
use crate::events::{AgentEvent, Feature, Interceptor};

/// Key of the task list of the todo tools in the agent storage (`ahornblatt-builtin-tools`,
/// ADR-0098). The list is read as plain JSON, so this crate needs no dependency on the tools.
const TODO_STATE_KEY: &str = "ahornblatt.todo";

/// Interceptor that adds the running status as the last message of every request, and the
/// feature that counts the steps (top-level node executions) it reports.
pub(crate) struct StatusInterceptor {
    usage: Arc<Mutex<Option<Usage>>>,
    tool_calls: Arc<Mutex<u64>>,
    budget: Option<Budget>,
    storage: Arc<Mutex<BTreeMap<String, Value>>>,
    max_steps: Option<usize>,
    steps: Mutex<u64>,
}

impl StatusInterceptor {
    pub(crate) fn new(
        counters: SharedCounters,
        storage: Arc<Mutex<BTreeMap<String, Value>>>,
        max_steps: Option<usize>,
    ) -> Self {
        Self {
            usage: counters.usage,
            tool_calls: counters.tool_calls,
            budget: counters.budget,
            storage,
            max_steps,
            steps: Mutex::new(0),
        }
    }

    /// The status text: only what the runtime counts, nothing the model said.
    fn text(&self) -> String {
        let steps = *self.steps.lock().unwrap_or_else(|p| p.into_inner());
        let calls = *self.tool_calls.lock().unwrap_or_else(|p| p.into_inner());
        let tokens = self
            .usage
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .map_or(0, |usage| usage.input_tokens + usage.output_tokens);
        let mut lines = vec![
            "# Running status".to_owned(),
            counter("Steps", steps, self.max_steps.map(|steps| steps as u64)),
            counter(
                "Tool calls",
                calls,
                self.budget.and_then(|budget| budget.max_tool_calls),
            ),
            counter(
                "Tokens",
                tokens,
                self.budget.and_then(|budget| budget.max_tokens),
            ),
        ];
        let storage = self.storage.lock().unwrap_or_else(|p| p.into_inner());
        let tasks = storage
            .get(TODO_STATE_KEY)
            .and_then(|list| list.get("tasks"))
            .and_then(Value::as_array);
        if let Some(tasks) = tasks.filter(|tasks| !tasks.is_empty()) {
            let open: Vec<String> = tasks
                .iter()
                .filter(|task| task["completed"] != Value::Bool(true))
                .map(|task| {
                    format!(
                        "- {}: {}",
                        task["id"],
                        task["title"].as_str().unwrap_or_default()
                    )
                })
                .collect();
            let open_count = open.len();
            if !open.is_empty() {
                lines.push("Open tasks:".to_owned());
                lines.extend(open);
            }
            let done = tasks.len() - open_count;
            if done > 0 {
                lines.push(format!("Completed tasks: {done}"));
            }
        }
        lines.join("\n")
    }
}

fn counter(name: &str, used: u64, limit: Option<u64>) -> String {
    match limit {
        Some(limit) => format!(
            "{name}: {used} of at most {limit} used ({} left).",
            limit.saturating_sub(used)
        ),
        None => format!("{name}: {used} used."),
    }
}

impl Interceptor for StatusInterceptor {
    fn before_llm_call(&self, prompt: &mut Prompt, _tools: &mut Vec<ToolDescriptor>) {
        if prompt.id != MODERATION_PROMPT_ID {
            prompt.messages.push(Message::system(self.text()));
        }
    }
}

impl Feature for StatusInterceptor {
    fn on_event(&self, event: &AgentEvent) {
        if let AgentEvent::NodeStarting { path, .. } = event
            && path.len() == 1
        {
            *self.steps.lock().unwrap_or_else(|p| p.into_inner()) += 1;
        }
    }
}
