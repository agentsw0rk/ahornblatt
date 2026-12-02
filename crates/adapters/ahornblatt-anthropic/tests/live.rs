//! Conformance suite against the real Anthropic API (opt-in).
//!
//! Runs only when `AHORNBLATT_ANTHROPIC_API_KEY` is set; optionally `AHORNBLATT_ANTHROPIC_MODEL`.

use ahornblatt_anthropic::AnthropicClient;
use ahornblatt_prompt::LlModel;
use ahornblatt_test::conformance::check_llm_client;

#[tokio::test]
async fn passes_the_conformance_suite_against_the_real_api() {
    let Ok(api_key) = std::env::var("AHORNBLATT_ANTHROPIC_API_KEY") else {
        eprintln!("skipped: AHORNBLATT_ANTHROPIC_API_KEY not set");
        return;
    };
    let model =
        std::env::var("AHORNBLATT_ANTHROPIC_MODEL").unwrap_or_else(|_| "claude-opus-5-5".into());
    let client = AnthropicClient::new(api_key);

    let failures = check_llm_client(&client, &LlModel::new("anthropic", model)).await;

    assert!(failures.is_empty(), "{failures:#?}");
}
