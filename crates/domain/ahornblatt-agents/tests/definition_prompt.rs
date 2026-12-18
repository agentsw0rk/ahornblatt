//! The pinned task and the running status of an agent with a definition (ADR-0143 D5, F13.18).

use std::sync::{Arc, Mutex};

use ahornblatt_agents::checkpoints::MemoryCheckpointStore;
use ahornblatt_agents::events::AgentEvent;
use ahornblatt_agents::run_lifecycle::AgentRun;
use ahornblatt_agents::{AgentContext, Budget, HistoryCompression};
use ahornblatt_llm::{LlmClient, LlmError, PromptExecutor};
use ahornblatt_prompt::{LlModel, Message, Prompt, ToolDescriptor};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

/// Records the messages of every request and answers "done".
#[derive(Default)]
struct Recorder(Mutex<Vec<Vec<Message>>>);

impl LlmClient for Recorder {
    fn execute<'a>(
        &'a self,
        prompt: &'a Prompt,
        _model: &'a LlModel,
        _tools: &'a [ToolDescriptor],
    ) -> BoxFuture<'a, Result<Message, LlmError>> {
        self.0.lock().unwrap().push(prompt.messages.clone());
        Box::pin(async { Ok(Message::assistant("done")) })
    }
}

fn context(client: &Arc<Recorder>) -> AgentContext {
    let executor = PromptExecutor::builder()
        .client("mock", client.clone())
        .build();
    AgentContext::new(
        Arc::new(executor),
        LlModel::new("mock", "m"),
        Prompt::builder("p").system("rules").build(),
    )
}

const TASK: &str = "# Current task\nFix it.";

#[test]
fn the_task_is_pinned_after_the_system_prompt_and_the_status_joins_each_request_only() {
    let client = Arc::new(Recorder::default());
    let mut ctx = context(&client).with_budget(Budget {
        max_tokens: Some(1000),
        max_tool_calls: Some(10),
        ..Budget::default()
    });
    ctx.store(
        "ahornblatt.todo",
        &json!({ "next_id": 3, "tasks": [
            { "id": 1, "title": "read the code", "completed": true },
            { "id": 2, "title": "write the test", "completed": false }
        ] }),
    )
    .unwrap();

    let run = AgentRun::new(json!("Fix it.")).with_definition_prompt(TASK, Some(50));
    block_on(run.run(&mut ctx, |ctx, _observer| {
        Box::pin(async move {
            ctx.emit(AgentEvent::NodeStarting {
                path: vec!["call_llm".into()],
                input: Value::Null,
            });
            ctx.append(Message::user("Fix it."));
            ctx.request_llm().await.unwrap();
            Ok(json!("done"))
        })
    }))
    .unwrap();

    let status = "\
# Running status
Steps: 1 of at most 50 used (49 left).
Tool calls: 0 of at most 10 used (10 left).
Tokens: 0 of at most 1000 used (1000 left).
Open tasks:
- 2: write the test
Completed tasks: 1";
    let sent = client.0.lock().unwrap()[0].clone();
    assert_eq!(
        sent,
        [
            Message::system("rules"),
            Message::system(TASK),
            Message::user("Fix it."),
            Message::system(status),
        ]
    );
    assert_eq!(
        ctx.prompt().messages,
        [
            Message::system("rules"),
            Message::system(TASK),
            Message::user("Fix it."),
            Message::assistant("done"),
        ]
    );
}

#[test]
fn compression_keeps_the_pinned_task() {
    let client = Arc::new(Recorder::default());
    let mut ctx = context(&client);
    let run = AgentRun::new(json!("Fix it.")).with_definition_prompt(TASK, None);
    block_on(run.run(&mut ctx, |ctx, _observer| {
        Box::pin(async move {
            for text in ["one", "two", "three"] {
                ctx.append(Message::user(text));
                ctx.append(Message::assistant("ok"));
            }
            ctx.compress_history(HistoryCompression::KeepLast(2))
                .await
                .unwrap();
            Ok(json!("done"))
        })
    }))
    .unwrap();
    let kept = &ctx.prompt().messages;
    assert_eq!(kept[..2], [Message::system("rules"), Message::system(TASK)]);
    assert_eq!(kept.len(), 4);
}

#[test]
fn a_resumed_run_keeps_the_stored_task_and_shows_the_status_again() {
    let client = Arc::new(Recorder::default());
    let store = Arc::new(MemoryCheckpointStore::default());
    let mut ctx = context(&client);
    ctx.append(Message::system(TASK));
    ctx.append(Message::user("Fix it."));
    let snapshot = ctx.snapshot();
    let mut restored = AgentContext::restore(ctx_executor(&client), snapshot);
    let run = AgentRun::new(json!("Fix it."))
        .with_definition_prompt("# Current task\nAnother task.", None)
        .with_checkpoints(store, "run-1")
        .resumed();
    block_on(run.run(&mut restored, |ctx, _observer| {
        Box::pin(async move {
            ctx.request_llm().await.unwrap();
            Ok(json!("done"))
        })
    }))
    .unwrap();
    let sent = client.0.lock().unwrap()[0].clone();
    assert_eq!(sent[1], Message::system(TASK));
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert!(
        matches!(&sent[3], Message::System { content } if content.starts_with("# Running status"))
    );
}

fn ctx_executor(client: &Arc<Recorder>) -> Arc<PromptExecutor> {
    Arc::new(
        PromptExecutor::builder()
            .client("mock", client.clone())
            .build(),
    )
}

#[test]
fn a_conversation_does_not_store_the_pinned_task() {
    use ahornblatt_agents::memory::{ChatHistoryStore, MemoryChatHistoryStore};
    let client = Arc::new(Recorder::default());
    let chat = Arc::new(MemoryChatHistoryStore::default());
    let mut ctx = context(&client);
    let run = AgentRun::new(json!("Fix it."))
        .with_definition_prompt(TASK, None)
        .with_conversation(chat.clone(), "c1");
    block_on(run.run(&mut ctx, |ctx, _observer| {
        Box::pin(async move {
            ctx.append(Message::user("Fix it."));
            ctx.request_llm().await.unwrap();
            Ok(json!("done"))
        })
    }))
    .unwrap();
    let stored = block_on(chat.load("c1")).unwrap();
    assert_eq!(
        stored,
        [Message::user("Fix it."), Message::assistant("done")]
    );
}
