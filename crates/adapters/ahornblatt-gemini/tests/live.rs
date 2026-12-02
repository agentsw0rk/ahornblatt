//! Conformance suite against the real Gemini API (opt-in).
//!
//! Runs only with `AHORNBLATT_GEMINI_API_KEY` set; optionally `AHORNBLATT_GEMINI_MODEL`.

use ahornblatt_gemini::GeminiClient;
use ahornblatt_prompt::LlModel;
use ahornblatt_test::conformance::check_llm_client;

#[tokio::test]
async fn passes_the_conformance_suite_against_the_real_api() {
    let Ok(api_key) = std::env::var("AHORNBLATT_GEMINI_API_KEY") else {
        eprintln!("skipped: AHORNBLATT_GEMINI_API_KEY not set");
        return;
    };
    let model =
        std::env::var("AHORNBLATT_GEMINI_MODEL").unwrap_or_else(|_| "gemini-2.5-flash".into());
    let client = GeminiClient::new(api_key);

    let failures = check_llm_client(&client, &LlModel::new("gemini", model)).await;

    assert!(failures.is_empty(), "{failures:#?}");
}
