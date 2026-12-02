//! Checkpoints in SQL (F07.15, ADR-0048), tested against SQLite.

use ahornblatt_agents::checkpoints::{
    CheckpointStore, ContextSnapshot, EXECUTION_STATE_VERSION, ExecutionState,
};
use ahornblatt_graph::Checkpoint;
use ahornblatt_prompt::{LlModel, Prompt};
use ahornblatt_store_sql::SqlCheckpointStore;
use serde_json::json;

fn database(name: &str) -> (ahornblatt_test::TestDir, String) {
    let dir = ahornblatt_test::TestDir::new(name);
    let url = format!("sqlite://{}", dir.join("store.db").display());
    (dir, url)
}

fn state(node: &str) -> ExecutionState {
    ExecutionState {
        version: EXECUTION_STATE_VERSION,
        checkpoint: Checkpoint {
            path: vec!["solve".into(), node.into()],
            input: json!("Topic"),
        },
        context: ContextSnapshot {
            prompt: Prompt::builder("p").user("Topic").build(),
            model: LlModel::new("ollama", "m"),
            storage: Default::default(),
            self_tools: Vec::new(),
            usage: None,
            cost: None,
            tool_calls: 0,
        },
    }
}

#[tokio::test]
async fn keeps_the_latest_state_of_each_run_across_connections() {
    let (_dir, url) = database("checkpoints");
    let store = SqlCheckpointStore::connect(&url).await.unwrap();

    store.save("run-1", &state("draft")).await.unwrap();
    store.save("run-1", &state("summarize")).await.unwrap();
    store.save("run-2", &state("draft")).await.unwrap();
    drop(store);
    let reopened = SqlCheckpointStore::connect(&url).await.unwrap();

    assert_eq!(
        reopened.load("run-1").await.unwrap(),
        Some(state("summarize"))
    );
    assert_eq!(reopened.load("run-2").await.unwrap(), Some(state("draft")));
    assert_eq!(reopened.load("unknown").await.unwrap(), None);
}
