//! The context of a run for the tool calls it makes (ADR-0147, F09.19).
//!
//! The service wraps a run in [`with_run_context`]; clients of remote tools (the MCP client) read
//! [`tool_call_meta`] when they build a call and send it as `params._meta`, so a server can
//! correlate the call with a run, a conversation and its trace. As with the delegation, the scope
//! belongs to the future: it holds across `.await` points inside it, a sub-agent in the same
//! process sees it, a spawned task does not. It never holds a secret: the Txn-Token stays a header.

use std::cell::RefCell;
use std::future::Future;
use std::sync::Arc;

use serde_json::{Map, Value};

/// `_meta` key of the run id.
pub const META_RUN: &str = "ahornblatt.io/run";
/// `_meta` key of the A2A `contextId`.
pub const META_CONTEXT: &str = "ahornblatt.io/context";
/// `_meta` key of the A2A `taskId`.
pub const META_TASK: &str = "ahornblatt.io/task";

/// The task a run belongs to when a worker runs it (ADR-0142): reported in `agent_starting` and
/// as span attributes, so a task can be followed through logs and traces.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkerInfo {
    /// The task ID = run ID = A2A task ID.
    pub task_id: String,
    /// The name of the envelope the task runs in.
    pub envelope: String,
    /// Hex SHA-256 of the task spec as canonical JSON.
    pub spec_sha256: String,
}

/// What a run tells the servers of its tool calls.
#[derive(Debug, Clone, PartialEq)]
pub struct RunContext {
    /// The id of this run.
    pub run_id: String,
    /// The A2A `contextId`, for a run started over A2A.
    pub context_id: Option<String>,
    /// The A2A `taskId`, for a run started over A2A.
    pub task_id: Option<String>,
    /// The entries of the A2A `message.metadata` the caller sent, as given.
    pub metadata: Map<String, Value>,
    /// The worker task, for a run that a worker started (ADR-0142). Not sent to tool servers.
    pub worker: Option<WorkerInfo>,
}

impl RunContext {
    /// A context with a run id only.
    pub fn new(run_id: impl Into<String>) -> Self {
        Self {
            run_id: run_id.into(),
            context_id: None,
            task_id: None,
            metadata: Map::new(),
            worker: None,
        }
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<RunContext>>> = const { RefCell::new(None) };
}

/// The context of the enclosing [`with_run_context`] scope; `None` outside of one.
pub fn current_run_context() -> Option<Arc<RunContext>> {
    CURRENT.with(|current| current.borrow().clone())
}

/// The `params._meta` object of a tool call of the current run: the entries of the caller's message
/// metadata whose key starts with `ahornblatt.io/` as given, then `ahornblatt.io/run`, `/context`, `/task` (these win over a metadata entry of the
/// same name) and the `traceparent` of the current span. `None` when there is nothing to say.
pub fn tool_call_meta() -> Option<Value> {
    let mut meta = Map::new();
    if let Some(context) = current_run_context() {
        // Only the `ahornblatt.io/` entries leave the process; the rest stays in the run context (Q25).
        meta.extend(
            (context.metadata.iter())
                .filter(|(key, _)| key.starts_with("ahornblatt.io/"))
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        meta.insert(META_RUN.into(), context.run_id.clone().into());
        for (key, value) in [
            (META_CONTEXT, &context.context_id),
            (META_TASK, &context.task_id),
        ] {
            if let Some(value) = value {
                meta.insert(key.into(), value.clone().into());
            }
        }
    }
    meta.remove("traceparent");
    if let Some((_, traceparent)) = crate::current_trace_headers()
        .into_iter()
        .find(|(name, _)| name == "traceparent")
    {
        meta.insert("traceparent".into(), traceparent.into());
    }
    (!meta.is_empty()).then_some(Value::Object(meta))
}

/// Runs `future` with `context` as [`current_run_context`]. `None` keeps the scope of an
/// enclosing call.
pub async fn with_run_context<F: Future>(context: Option<RunContext>, future: F) -> F::Output {
    let context = context.map(Arc::new);
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| {
        let Some(context) = &context else {
            return future.as_mut().poll(cx);
        };
        let outer = CURRENT.with(|current| current.replace(Some(Arc::clone(context))));
        // Restores the outer scope even when the poll panics.
        struct Restore(Option<Arc<RunContext>>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.with(|current| *current.borrow_mut() = self.0.take());
            }
        }
        let _restore = Restore(outer);
        future.as_mut().poll(cx)
    })
    .await
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;
    use serde_json::json;

    use super::*;

    #[test]
    fn there_is_nothing_to_send_outside_of_a_scope() {
        assert_eq!(tool_call_meta(), None);
    }

    #[test]
    fn the_meta_holds_ids_metadata_and_the_traceparent_and_the_ids_win() {
        let mut context = RunContext::new("run-1");
        context.context_id = Some("ctx-1".into());
        context.task_id = Some("task-1".into());
        context
            .metadata
            .insert("ahornblatt.io/turn".into(), json!("t1"));
        context.metadata.insert(META_RUN.into(), json!("spoofed"));
        context
            .metadata
            .insert("other.example/key".into(), json!("stays"));
        context.metadata.insert("plain".into(), json!("stays"));
        let traced = vec![("traceparent".to_owned(), "00-a-b-01".to_owned())];
        let meta = block_on(crate::with_trace_headers(traced, async {
            with_run_context(Some(context), async { tool_call_meta() }).await
        }));
        assert_eq!(
            meta,
            Some(json!({
                "ahornblatt.io/turn": "t1",
                "ahornblatt.io/run": "run-1",
                "ahornblatt.io/context": "ctx-1",
                "ahornblatt.io/task": "task-1",
                "traceparent": "00-a-b-01"
            }))
        );
        assert_eq!(tool_call_meta(), None);
    }

    #[test]
    fn an_empty_scope_keeps_the_outer_one() {
        let seen = block_on(with_run_context(Some(RunContext::new("outer")), async {
            with_run_context(None, async { tool_call_meta() }).await
        }));
        assert_eq!(seen, Some(json!({ "ahornblatt.io/run": "outer" })));
    }

    #[test]
    fn the_traceparent_goes_alone_without_a_run_context() {
        let traced = vec![("traceparent".to_owned(), "00-a-b-01".to_owned())];
        let meta = block_on(crate::with_trace_headers(traced, async {
            tool_call_meta()
        }));
        assert_eq!(meta, Some(json!({ "traceparent": "00-a-b-01" })));
    }
}
