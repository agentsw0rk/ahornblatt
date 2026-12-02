//! Conformance suite against a real Ollama server (opt-in).
//!
//! Runs only when `AHORNBLATT_OLLAMA_URL` is set, e.g.
//! `AHORNBLATT_OLLAMA_URL=http://localhost:11434 AHORNBLATT_OLLAMA_MODEL=qwen3.5:9b cargo test -p ahornblatt-ollama --test live`.

use ahornblatt_ollama::OllamaClient;
use ahornblatt_prompt::LlModel;
use ahornblatt_test::conformance::check_llm_client;

#[tokio::test]
async fn passes_the_conformance_suite_against_a_real_server() {
    let Ok(url) = std::env::var("AHORNBLATT_OLLAMA_URL") else {
        eprintln!("skipped: AHORNBLATT_OLLAMA_URL not set");
        return;
    };
    let model = std::env::var("AHORNBLATT_OLLAMA_MODEL").unwrap_or_else(|_| "qwen3.5:9b".into());
    let client = OllamaClient::new(url);

    let failures = check_llm_client(&client, &LlModel::new("ollama", model)).await;

    assert!(failures.is_empty(), "{failures:#?}");
}
