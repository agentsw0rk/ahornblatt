//! Equivalence interpreter ⇔ generator on the example corpus (ADR-0015, ADR-0019).
//!
//! The tools of each spec are built with ahornblatt-toolbuild; both modes run them in the
//! sandbox. The generated crate is built with cargo in its own target directory and run
//! against the same mock as the interpreter.

use ahornblatt_spec::AgentSpecExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use ahornblatt_generator::AhornblattDependency;
use ahornblatt_interpreter::Interpreter;
use ahornblatt_llm::PromptExecutor;
use ahornblatt_sandbox::SandboxRuntime;
use ahornblatt_spec::AgentSpec;
use ahornblatt_test::MockLlmClient;
use ahornblatt_toolbuild::ToolBuilder;
use ahornblatt_tools::ToolArtifact;

/// Rule of the mock: if the last input contains `needle`, …
enum Rule {
    /// … answer with text.
    Answer(&'static str, &'static str),
    /// … call a tool with JSON arguments.
    CallTool(&'static str, &'static str, &'static str),
    /// … call several tools in one answer (tool, JSON arguments).
    CallTools(&'static str, &'static [(&'static str, &'static str)]),
    /// Answer every request with the messages it was sent as JSON text, so the output holds
    /// the prompt of the model.
    EchoPrompt,
}

/// A case: spec, input (as JSON) and rules of the mock.
struct Case {
    spec: &'static str,
    /// Expected output as JSON, if the case takes a specific path through the graph.
    expect: Option<&'static str>,
    input: &'static str,
    mock: &'static [Rule],
}

const CASES: &[Case] = &[
    // A runtime stop (ADR-0143 D7): the step limit ends the run, which still ends with a
    // `budget_exceeded` result built by the runtime. Output and events must match in both modes.
    Case {
        spec: "definition_budget_stop.json",
        expect: Some(
            r#"{ "status": "budget_exceeded", "summary": "Stopped by the runtime: more than 1 node executions – probably an endless loop", "changes": [], "verification": [], "verification_calls": [], "criteria_met": [], "open_issues": [], "escalation": "", "progress": ["0 tool calls ended without error"] }"#,
        ),
        input: r#"{ "goal": "Fix it.", "acceptance_criteria": ["It works."] }"#,
        mock: &[Rule::Answer("Fix it", "I am working on it.")],
    },
    // A spec that requires `escalation` in its result: the runtime-built `budget_exceeded`
    // result fills it, so the typed struct of the generated code deserializes (ADR-0143 D7).
    Case {
        spec: "definition_budget_stop_escalation.json",
        expect: Some(
            r#"{ "status": "budget_exceeded", "summary": "Stopped by the runtime: more than 1 node executions – probably an endless loop", "changes": [], "verification": [], "verification_calls": [], "criteria_met": [], "open_issues": [], "escalation": "", "progress": ["0 tool calls ended without error"] }"#,
        ),
        input: r#"{ "goal": "Fix it.", "acceptance_criteria": ["It works."] }"#,
        mock: &[Rule::Answer("Fix it", "I am working on it.")],
    },
    // The result contract (ADR-0143 D6): the first report misses a criterion, the check sends
    // the problem back, the second report is valid. Output and the `result_checked` events must
    // match in both modes.
    Case {
        spec: "definition_result.json",
        expect: Some(r#"{ "status": "completed", "summary": "Done.", "criteria_met": [1, 2] }"#),
        input: r#"{ "goal": "Fix it.", "acceptance_criteria": ["It works.", "It is fast."] }"#,
        mock: &[
            Rule::Answer(
                "Your result is rejected",
                r#"{ "status": "completed", "summary": "Done.", "criteria_met": [1, 2] }"#,
            ),
            Rule::Answer(
                "Report the result of your work now",
                r#"{ "status": "completed", "summary": "Done.", "criteria_met": [1] }"#,
            ),
        ],
    },
    // A definition (ADR-0143): rules, definition and task as system messages and the running
    // status with the request. The output is the prompt the model was sent, so both modes must
    // build byte-equal messages.
    Case {
        spec: "definition_developer.json",
        expect: None,
        input: r#"{ "goal": "Fix it.", "acceptance_criteria": ["It works."], "constraints": ["No new dependencies."], "priority": 2 }"#,
        mock: &[Rule::EchoPrompt],
    },
    // Code in graphs (ADR-0102): a `code` node, an `on_code` condition and edge transformations
    // run as embedded WASM modules in the sandbox, in both modes.
    Case {
        spec: "review_router.json",
        expect: Some(r#"{"subject":"Thank you for the praise","body":"A great product"}"#),
        input: r#""The review""#,
        mock: &[Rule::Answer("The review", "A great product")],
    },
    Case {
        spec: "review_router.json",
        expect: Some(r#"{"subject":"We will look into it (4 words)","body":"Not what I hoped"}"#),
        input: r#""The review""#,
        mock: &[Rule::Answer("The review", "Not what I hoped")],
    },
    // A decision node with the model as decider routes to a branch (ADR-0100).
    Case {
        spec: "ticket_router.json",
        expect: Some(r#""We will refund the invoice.""#),
        input: r#""My invoice shows the wrong amount.""#,
        mock: &[
            Rule::Answer("Allowed answers", r#"{ "answer": "billing" }"#),
            Rule::Answer("wrong amount", "We will refund the invoice."),
        ],
    },
    // `temperature` and `think` of a decision apply to its request only (ADR-0100).
    Case {
        spec: "ticket_router_sampling.json",
        expect: Some(r#""We will refund the invoice.""#),
        input: r#""My invoice shows the wrong amount.""#,
        mock: &[
            Rule::Answer("Allowed answers", r#"{ "answer": "billing" }"#),
            Rule::Answer("wrong amount", "We will refund the invoice."),
        ],
    },
    // `set_model` with fallback models via `switch_model` (ADR-0088).
    Case {
        spec: "switching_fallback.json",
        expect: None,
        input: r#""Hello""#,
        mock: &[Rule::Answer("Hello", "Hello")],
    },
    // Temperature and think are part of the generated model and its events (ADR-0097).
    Case {
        spec: "sampling_echo.json",
        expect: None,
        input: r#""Hello""#,
        mock: &[Rule::Answer("Hello", "Hello")],
    },
    // Fallback models are part of the generated model (ADR-0088); only the first one is asked here.
    Case {
        spec: "fallback_echo.json",
        expect: None,
        input: r#""Hello""#,
        mock: &[Rule::Answer("Hello", "Hello")],
    },
    // The system prompt alone has over 4 tokens: the trimming by tokens applies (ADR-0087).
    Case {
        spec: "token_trimmer.json",
        expect: None,
        input: r#""Hello""#,
        mock: &[Rule::Answer("Hello", "Hello back")],
    },
    Case {
        spec: "echo.json",
        expect: None,
        input: r#""Hello world""#,
        mock: &[Rule::Answer("Hello world", "Hello world")],
    },
    Case {
        spec: "streaming_echo.json",
        expect: None,
        input: r#""Hello world""#,
        mock: &[Rule::Answer("Hello world", "Hello world")],
    },
    Case {
        spec: "calculator.json",
        expect: None,
        input: r#""What is 2+3?""#,
        mock: &[
            Rule::CallTool("2+3", "add", r#"{ "a": 2, "b": 3 }"#),
            Rule::Answer("5", "The result is 5."),
        ],
    },
    Case {
        spec: "draft_and_summarize.json",
        expect: None,
        input: r#""Topic""#,
        mock: &[
            Rule::Answer("Topic", "Draft"),
            Rule::Answer("Draft", "Summary"),
        ],
    },
    Case {
        spec: "limited_calculator.json",
        expect: Some(r#""I am not allowed to use more tools.""#),
        input: r#""What is 2+3+4?""#,
        mock: &[
            Rule::Answer("limit of 1", "I am not allowed to use more tools."),
            Rule::CallTool("2+3", "add", r#"{ "a": 2, "b": 3 }"#),
            Rule::CallTool("5", "add", r#"{ "a": 5, "b": 4 }"#),
        ],
    },
    Case {
        spec: "chat_assistant.json",
        expect: Some(r#""Hello! How are you?""#),
        input: r#""Hello""#,
        mock: &[Rule::Answer("Hello", "Hello! How are you?")],
    },
    Case {
        spec: "compact_calculator.json",
        expect: None,
        input: r#""What is 2+3?""#,
        mock: &[
            Rule::CallTool("2+3", "add", r#"{ "a": 2, "b": 3 }"#),
            Rule::Answer("5", "The result is 5."),
        ],
    },
    Case {
        spec: "subgraph_calculator.json",
        expect: None,
        input: r#""What is 2+3?""#,
        mock: &[
            Rule::CallTool("2+3", "add", r#"{ "a": 2, "b": 3 }"#),
            Rule::Answer("5", "The result is 5."),
        ],
    },
    Case {
        spec: "parallel_calculator.json",
        expect: None,
        input: r#""What is 2+3 and 4+5?""#,
        mock: &[
            Rule::CallTools(
                "2+3",
                &[
                    ("add", r#"{ "a": 2, "b": 3 }"#),
                    ("add", r#"{ "a": 4, "b": 5 }"#),
                ],
            ),
            Rule::Answer("9", "5 and 9"),
        ],
    },
    Case {
        spec: "triage.json",
        expect: None,
        input: r#""The Login button does not respond.""#,
        // First answer without the required field `tags`; the error message leads to a valid
        // answer.
        mock: &[
            Rule::Answer(
                "missing required field",
                "```json\n{ \"title\": \"Login button not working\", \"priority\": 1, \"tags\": [\"ui\"], \"estimate\": 2, \"note\": null, \"extra\": true }\n```",
            ),
            Rule::Answer(
                "Login",
                r#"{ "title": "Login button not working", "priority": 1 }"#,
            ),
        ],
    },
    Case {
        spec: "react_calculator.json",
        expect: Some(r#""The result is 5.""#),
        input: r#""What is 2+3?""#,
        mock: &[
            Rule::Answer("result", "The result is 5."),
            Rule::Answer("2+3?", "I add 2 and 3."),
            Rule::CallTool("I add", "add", r#"{ "a": 2, "b": 3 }"#),
            Rule::Answer("5", "The result is fixed: 5."),
        ],
    },
    // First answer wrong, the check rejects it, the feedback leads to the right answer.
    Case {
        spec: "verified_calculator.json",
        expect: Some(r#""It is 5.""#),
        input: r#""What is 2+3?""#,
        mock: &[
            Rule::Answer(
                "Answer:\nIt is 5.",
                r#"{ "correct": true, "feedback": "" }"#,
            ),
            Rule::Answer(
                "Answer:\nIt is 4.",
                r#"{ "correct": false, "feedback": "Recalculate: 2+3 is 5." }"#,
            ),
            Rule::Answer("Recalculate", "It is 5."),
            Rule::CallTool("2+3?", "add", r#"{ "a": 2, "b": 3 }"#),
            Rule::Answer("5", "It is 4."),
        ],
    },
    // Two calls in one answer under the sequential loop run one after another; the tool call
    // limit of 1 applies per call, so the second call gets the limit message.
    Case {
        spec: "limited_calculator.json",
        expect: Some(r#""I am not allowed to use more tools.""#),
        input: r#""What is 2+3 and 4+5?""#,
        mock: &[
            Rule::Answer("limit of 1", "I am not allowed to use more tools."),
            Rule::CallTools(
                "2+3",
                &[
                    ("add", r#"{ "a": 2, "b": 3 }"#),
                    ("add", r#"{ "a": 4, "b": 5 }"#),
                ],
            ),
        ],
    },
    // `react` thinks over all results of an answer with several calls.
    Case {
        spec: "react_calculator.json",
        expect: Some(r#""The result is 5 and 9.""#),
        input: r#""What is 2+3 and 4+5?""#,
        mock: &[
            Rule::Answer("result", "The result is 5 and 9."),
            Rule::Answer("4+5?", "I add both."),
            Rule::CallTools(
                "I add",
                &[
                    ("add", r#"{ "a": 2, "b": 3 }"#),
                    ("add", r#"{ "a": 4, "b": 5 }"#),
                ],
            ),
            Rule::Answer("9", "The result is fixed: 5 and 9."),
        ],
    },
    // `verified` checks the answer that follows several calls in one answer.
    Case {
        spec: "verified_calculator.json",
        expect: Some(r#""It is 5 and 9.""#),
        input: r#""What is 2+3 and 4+5?""#,
        mock: &[
            Rule::Answer(
                "Answer:\nIt is 5 and 9.",
                r#"{ "correct": true, "feedback": "" }"#,
            ),
            Rule::CallTools(
                "2+3",
                &[
                    ("add", r#"{ "a": 2, "b": 3 }"#),
                    ("add", r#"{ "a": 4, "b": 5 }"#),
                ],
            ),
            Rule::Answer("9", "It is 5 and 9."),
        ],
    },
    Case {
        spec: "two_models.json",
        expect: None,
        mock: &[
            Rule::Answer("Topic", "Draft"),
            Rule::Answer("Draft", "Summary"),
        ],
        input: r#""Topic""#,
    },
    Case {
        spec: "remember_task.json",
        expect: Some(r#""Final answer""#),
        mock: &[
            Rule::Answer("Thoughts on the topic\nTopic", "Final answer"),
            Rule::Answer("Topic", "Thoughts on the topic"),
        ],
        input: r#""Topic""#,
    },
    Case {
        spec: "perspectives.json",
        expect: Some(r#""Weighed up: opportunity and risk""#),
        mock: &[
            Rule::Answer(
                "## optimist\nOpportunity\n\n## pessimist\nRisk",
                "Weighed up: opportunity and risk",
            ),
            Rule::Answer("optimistic perspective", "Opportunity"),
            Rule::Answer("pessimistic perspective", "Risk"),
        ],
        input: r#""Is Rust worth it?""#,
    },
    // External tools (ADR-0050): built-in `read_file` under `examples/workspace`.
    Case {
        spec: "notes_reader.json",
        expect: Some(r#""The notes say ahornblatt.""#),
        mock: &[
            Rule::CallTool("notes say", "read_file", r#"{ "path": "notes.md" }"#),
            Rule::Answer("ahornblatt: agent framework", "The notes say ahornblatt."),
        ],
        input: r#""What do the notes say?""#,
    },
    // Skills (ADR-0103): `load_skill` over `examples/specs/skills`, with the `skill_loaded` event.
    Case {
        spec: "skill_writer.json",
        expect: Some(r#""Autumn moon rises\nOver the quiet river\nLeaves drift to the sea""#),
        mock: &[
            Rule::CallTool("autumn", "load_skill", r#"{ "name": "haiku-writer" }"#),
            Rule::Answer(
                "5-7-5",
                "Autumn moon rises\nOver the quiet river\nLeaves drift to the sea",
            ),
        ],
        input: r#""Write something about autumn.""#,
    },
    Case {
        spec: "planner.json",
        expect: Some(r#""Go to Rügen.""#),
        input: r#""Where to go on vacation?""#,
        mock: &[
            Rule::Answer(
                "Create a plan",
                r#"{ "goal": "trip", "steps": ["Choose destination", "Give answer"] }"#,
            ),
            Rule::Answer(
                "Evaluate the plan",
                r#"{ "should_continue": true, "reason": "Fits." }"#,
            ),
            Rule::Answer("step 1 of 2: Choose destination", "Rügen"),
            Rule::Answer("step 2 of 2: Give answer", "Go to Rügen."),
        ],
    },
    Case {
        spec: "goap_baker.json",
        expect: Some(r#""The bread is baked.""#),
        input: r#""Bake a loaf of bread.""#,
        mock: &[
            Rule::Answer("Action: buy_flour", "Flour bought."),
            Rule::Answer("Action: knead_dough", "Dough kneaded."),
            Rule::Answer("Action: bake_bread", "The bread is baked."),
        ],
    },
    Case {
        spec: "relay.json",
        expect: None,
        input: r#"{ "title": "Bug", "priority": 2, "tags": ["ui"], "urgent": true }"#,
        mock: &[],
    },
];

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn load(name: &str) -> AgentSpec {
    let json = std::fs::read_to_string(workspace_root().join("examples/specs").join(name)).unwrap();
    AgentSpec::from_json(&json).unwrap()
}

fn build_tools(spec: &AgentSpec) -> Vec<ToolArtifact> {
    let builder = ToolBuilder::new(workspace_root().join("target/toolbuild-tests"));
    builder.prepare().unwrap();
    spec.tools
        .iter()
        .map(|tool| builder.build(tool).unwrap())
        .chain(
            spec.code_pieces()
                .iter()
                .map(|piece| builder.build_code(piece).unwrap()),
        )
        .collect()
}

fn mock(rules: &[Rule]) -> MockLlmClient {
    rules
        .iter()
        .fold(MockLlmClient::new("?"), |mock, rule| match rule {
            Rule::Answer(needle, answer) => mock.answer_when_contains(*needle, *answer),
            Rule::CallTool(needle, tool, args) => {
                mock.call_tool_when_contains(*needle, *tool, serde_json::from_str(args).unwrap())
            }
            Rule::EchoPrompt => mock.echoing_prompt(),
            Rule::CallTools(needle, calls) => mock.call_tools_when_contains(
                *needle,
                calls
                    .iter()
                    .map(|(tool, args)| (*tool, serde_json::from_str(args).unwrap())),
            ),
        })
}

/// The same mock as a Rust expression for the test in the generated crate.
fn mock_source(rules: &[Rule]) -> String {
    let calls: String = rules
        .iter()
        .map(|rule| match rule {
            Rule::Answer(needle, answer) => format!(".answer_when_contains({needle:?}, {answer:?})"),
            Rule::CallTool(needle, tool, args) => format!(
                ".call_tool_when_contains({needle:?}, {tool:?}, serde_json::from_str({args:?}).unwrap())"
            ),
            Rule::EchoPrompt => ".echoing_prompt()".to_owned(),
            Rule::CallTools(needle, calls) => {
                let calls: String = calls
                    .iter()
                    .map(|(tool, args)| {
                        format!("({tool:?}, serde_json::from_str::<serde_json::Value>({args:?}).unwrap()),")
                    })
                    .collect();
                format!(".call_tools_when_contains({needle:?}, [{calls}])")
            }
        })
        .collect();
    format!("ahornblatt_test::MockLlmClient::new(\"?\"){calls}")
}

fn interpreter_output(
    spec: &AgentSpec,
    case: &Case,
    artifacts: &[ToolArtifact],
) -> serde_json::Value {
    let executor = PromptExecutor::builder()
        .client(spec.model.provider.clone(), Arc::new(mock(case.mock)))
        .build();
    let log = Arc::new(event_log::EventLog::default());
    let agent = Interpreter::new(Arc::new(executor))
        .with_tool_runtime(Arc::new(SandboxRuntime::new().unwrap()))
        .with_tools(external_tools(spec))
        .with_feature(log.clone())
        .load_with_artifacts(spec, artifacts)
        .unwrap();
    // Built-in file tools use tokio::fs and need a Tokio runtime.
    let output = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(agent.run_json(serde_json::from_str(case.input).unwrap()))
        .unwrap();
    serde_json::json!({ "output": output, "events": log.events() })
}

/// Root of the built-in file tools of a spec from `examples/specs`.
fn files_root(spec: &AgentSpec) -> Option<PathBuf> {
    let root = spec.builtin_tools.as_ref()?.root.as_ref()?;
    Some(workspace_root().join("examples/specs").join(root))
}

/// Built-in file tools of the spec, as the CLI provides them (ADR-0046, ADR-0050).
fn file_tools(spec: &AgentSpec) -> Vec<Arc<dyn ahornblatt_tools::DynTool>> {
    match (files_root(spec), &spec.builtin_tools) {
        (Some(root), Some(builtin)) => ahornblatt_builtin_tools::FileTools::new(root)
            .unwrap()
            .tools(builtin.tools.iter().map(String::as_str))
            .unwrap(),
        _ => Vec::new(),
    }
}

/// The skill roots of the spec from `examples/specs`.
fn skill_roots(spec: &AgentSpec) -> Vec<ahornblatt_builtin_tools::SkillRoot> {
    spec.skills
        .iter()
        .map(|source| ahornblatt_builtin_tools::SkillRoot {
            dir: workspace_root()
                .join("examples/specs")
                .join(source.dir.as_ref().unwrap()),
            names: source.names.clone(),
        })
        .collect()
}

/// File tools and skill tools of the spec, as the host provides them.
fn external_tools(spec: &AgentSpec) -> Vec<Arc<dyn ahornblatt_tools::DynTool>> {
    let mut tools = file_tools(spec);
    if !spec.skills.is_empty() {
        tools.extend(
            ahornblatt_builtin_tools::SkillLibrary::load(&skill_roots(spec))
                .unwrap()
                .tools(),
        );
    }
    tools
}

/// The same external tools as source code for the generated crate.
fn file_tools_source(spec: &AgentSpec) -> Option<String> {
    let mut parts = Vec::new();
    if let (Some(root), Some(builtin)) = (files_root(spec), &spec.builtin_tools) {
        parts.push(format!(
            "ahornblatt_builtin_tools::FileTools::new({:?}).unwrap().tools({:?}).unwrap()",
            root.display().to_string(),
            builtin.tools
        ));
    }
    if !spec.skills.is_empty() {
        let roots: Vec<String> = skill_roots(spec)
            .iter()
            .map(|root| {
                format!(
                    "ahornblatt_builtin_tools::SkillRoot {{ dir: {:?}.into(), names: {:?} }}",
                    root.dir.display().to_string(),
                    root.names
                )
            })
            .collect();
        parts.push(format!(
            "ahornblatt_builtin_tools::SkillLibrary::load(&[{}]).unwrap().tools()",
            roots.join(", ")
        ));
    }
    match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(format!(
            "{{ let mut tools = Vec::new(); {} tools }}",
            parts
                .iter()
                .map(|part| format!("tools.extend({part});"))
                .collect::<String>()
        )),
    }
}

/// Writes the generated crate with the test dependencies of its harness to `dir`.
fn write_crate(spec: &AgentSpec, artifacts: &[ToolArtifact], dir: &Path) {
    write_crate_with(
        spec,
        artifacts,
        dir,
        &ahornblatt_generator::GenerateOptions::default(),
    );
}

/// Like [`write_crate`] with `options`, e.g. the service binary.
fn write_crate_with(
    spec: &AgentSpec,
    artifacts: &[ToolArtifact],
    dir: &Path,
    options: &ahornblatt_generator::GenerateOptions,
) {
    let crates = workspace_root().join("crates");
    let generated = ahornblatt_generator::generate_crate_with(
        spec,
        &AhornblattDependency::Path(crates.clone()),
        artifacts,
        options,
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(dir);
    let text = generated
        .files
        .iter()
        .map(|(path, content)| (path, content.as_bytes()));
    let binary = generated
        .binary_files
        .iter()
        .map(|(path, content)| (path, content.as_slice()));
    for (path, content) in text.chain(binary) {
        let target = dir.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, content).unwrap();
    }

    let manifest = dir.join("Cargo.toml");
    let mut content = std::fs::read_to_string(&manifest).unwrap();
    content.push_str(&format!(
        "\n[dev-dependencies]\nfutures-util = \"0.3\"\nserde_json = \"1\"\ntokio = {{ version = \"1\", features = [\"rt-multi-thread\"] }}\nahornblatt-test = {{ path = {:?} }}\nahornblatt-builtin-tools = {{ path = {:?} }}\n",
        crates.join("support/ahornblatt-test").display().to_string(),
        crates.join("adapters/ahornblatt-builtin-tools").display().to_string()
    ));
    std::fs::write(manifest, content).unwrap();
}

/// Writes `source` as an integration test of the generated crate in `dir`.
fn write_test(dir: &Path, source: &str) {
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(dir.join("tests/equivalence.rs"), source).unwrap();
}

/// Test of the generated crate that compares output and events with `expected`.
fn equivalence_test(spec: &AgentSpec, case: &Case, expected: &serde_json::Value) -> String {
    let krate = spec.name.replace('-', "_");
    let tools = file_tools_source(spec)
        .map(|tools| format!("{tools}, "))
        .or_else(|| (!spec.external_tools().is_empty()).then(|| "Vec::new(), ".to_owned()))
        .unwrap_or_default();
    format!(
        r#"use std::sync::Arc;

{event_log}

#[test]
fn matches_the_interpreter() {{
    let executor = ahornblatt_llm::PromptExecutor::builder()
        .client({provider:?}, Arc::new({mock}))
        .build();
    let log = Arc::new(EventLog::default());
    let input = serde_json::from_str({input:?}).unwrap();
    let output = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on({krate}::run_observed(Arc::new(executor), input, {tools}vec![log.clone()]))
        .unwrap();
    let actual = serde_json::json!({{ "output": output, "events": log.events() }});
    let expected: serde_json::Value = serde_json::from_str({expected:?}).unwrap();
    assert_eq!(actual, expected);
}}
"#,
        event_log = include_str!("support/event_log.rs"),
        provider = spec.model.provider,
        mock = mock_source(case.mock),
        input = case.input,
        expected = expected.to_string(),
    )
}

/// Location of the generated crates: in the cargo build directory if one is set – the crates
/// need over a gigabyte and should not end up in the (possibly mounted) workspace.
fn equivalence_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root().join("target"))
        .join("generated-equivalence")
}

/// Runs the tests of the generated crate in `dir`; `name` appears in the error message.
fn run_generated_tests(name: &str, dir: &Path) {
    run_generated_tests_with(name, dir, &[], &[]);
}

/// Like [`run_generated_tests`], with further arguments for `cargo test` and environment variables.
fn run_generated_tests_with(name: &str, dir: &Path, args: &[&str], envs: &[(&str, &str)]) {
    let output = Command::new(env!("CARGO"))
        .args(["test", "--quiet", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .args(args)
        .envs(envs.iter().copied())
        .env("CARGO_TARGET_DIR", equivalence_dir().join("target"))
        // Generated crates belong to no workspace with a profile; without full debug info
        // and incremental data the build directory stays small.
        .env("CARGO_PROFILE_DEV_DEBUG", "line-tables-only")
        .env("CARGO_INCREMENTAL", "0")
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{name}: generated crate deviates from the interpreter or does not build:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
fn generated_crates_behave_like_the_interpreter() {
    // `AHORNBLATT_EQUIVALENCE_ONLY=<spec file>` runs a single case while developing.
    let only = std::env::var("AHORNBLATT_EQUIVALENCE_ONLY").ok();
    for case in CASES {
        if only.as_deref().is_some_and(|only| only != case.spec) {
            continue;
        }
        let spec = load(case.spec);
        let artifacts = build_tools(&spec);
        let expected = interpreter_output(&spec, case, &artifacts);
        if let Some(expect) = case.expect {
            let expect: serde_json::Value = serde_json::from_str(expect).unwrap();
            assert_eq!(
                expected["output"], expect,
                "{}: interpreter does not produce the expected output",
                case.spec
            );
        }
        let dir = equivalence_dir().join(&spec.name);
        write_crate(&spec, &artifacts, &dir);
        write_test(&dir, &equivalence_test(&spec, case, &expected));
        run_generated_tests(case.spec, &dir);
    }
    if only.as_deref().is_none_or(|only| only == CONTINUATION_SPEC) {
        continuation_equivalence();
    }
    if only.as_deref().is_none_or(|only| only == APPROVAL_SPEC) {
        approval_equivalence();
    }
}

/// A run that pauses at a tool of `approval.tools` and is continued with a decision (ADR-0149):
/// the spec lists `a*`, so the `add` tool needs an approval. The mock answers once the tool
/// result (or the rejection) is in the history.
const APPROVAL_SPEC: &str = "approval_calculator.json";
const APPROVAL_INPUT: &str = r#""What is 2+3?""#;
const APPROVAL_MOCK: &[Rule] = &[
    Rule::Answer("rejected: not today", "I may not add."),
    Rule::Answer("5", "The result is 5."),
    Rule::CallTool("2+3", "add", r#"{ "a": 2, "b": 3 }"#),
];

/// Interpreter and generated code pause the same run, approve it once and reject it once: the
/// errors, outputs and events of all runs must match.
fn approval_equivalence() {
    use ahornblatt_agents::approval::ApprovalAnswer;
    use ahornblatt_agents::checkpoints::MemoryCheckpointStore;
    let spec = load(APPROVAL_SPEC);
    let artifacts = build_tools(&spec);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let answers = [
        ApprovalAnswer {
            approved: true,
            reason: None,
            call_id: None,
        },
        ApprovalAnswer {
            approved: false,
            reason: Some("not today".into()),
            call_id: None,
        },
    ];
    let executor = PromptExecutor::builder()
        .client(spec.model.provider.clone(), Arc::new(mock(APPROVAL_MOCK)))
        .build();
    let log = Arc::new(event_log::EventLog::default());
    let agent = Interpreter::new(Arc::new(executor))
        .with_tool_runtime(Arc::new(SandboxRuntime::new().unwrap()))
        .with_feature(log.clone())
        .load_with_artifacts(&spec, &artifacts)
        .unwrap();
    let mut outputs = Vec::new();
    for (index, answer) in answers.iter().enumerate() {
        let store = Arc::new(MemoryCheckpointStore::default());
        let run_id = format!("r{index}");
        let paused = runtime
            .block_on(agent.run_checkpointed(
                serde_json::from_str(APPROVAL_INPUT).unwrap(),
                store.clone(),
                &run_id,
            ))
            .unwrap_err();
        assert!(
            matches!(
                paused,
                ahornblatt_interpreter::InterpreterError::ApprovalPending(_)
            ),
            "{paused}"
        );
        outputs.push(serde_json::json!(paused.to_string()));
        let done = runtime
            .block_on(agent.approve_with(
                store,
                &run_id,
                answer.clone(),
                ahornblatt_interpreter::RunExtras::default(),
            ))
            .unwrap();
        outputs.push(done);
    }
    let expected = serde_json::json!({ "outputs": outputs, "events": log.events() });
    assert_eq!(expected["outputs"][1], "The result is 5.");
    assert_eq!(expected["outputs"][3], "I may not add.");

    let dir = equivalence_dir().join(format!("{}_approval", spec.name));
    write_crate(&spec, &artifacts, &dir);
    let krate = spec.name.replace('-', "_");
    write_test(
        &dir,
        &format!(
            r#"use std::sync::Arc;

{event_log}

#[test]
fn pauses_and_continues_like_the_interpreter() {{
    use ahornblatt_agents::approval::ApprovalAnswer;
    use ahornblatt_agents::checkpoints::{{CheckpointStore, MemoryCheckpointStore}};
    use ahornblatt_agents::run_handles::RunHandles;
    let executor = Arc::new(
        ahornblatt_llm::PromptExecutor::builder()
            .client({provider:?}, Arc::new({mock}))
            .build(),
    );
    let log = Arc::new(EventLog::default());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let answers = [
        ApprovalAnswer {{ approved: true, reason: None, call_id: None }},
        ApprovalAnswer {{ approved: false, reason: Some("not today".to_owned()), call_id: None }},
    ];
    let mut outputs = Vec::new();
    for (index, answer) in answers.into_iter().enumerate() {{
        let store: Arc<dyn CheckpointStore> = Arc::new(MemoryCheckpointStore::default());
        let run_id = format!("r{{index}}");
        let first = RunHandles {{
            checkpoints: Some((store.clone(), run_id.clone())),
            ..RunHandles::default()
        }};
        let input = serde_json::from_str({input:?}).unwrap();
        let paused = runtime
            .block_on({krate}::run_handled(executor.clone(), Some(input), vec![log.clone()], first))
            .unwrap_err();
        // The cause is the same pause as the interpreter's `ApprovalPending`.
        let paused = ahornblatt_agents::approval::find_pending(&*paused)
            .expect("the run ends with a pause")
            .to_string();
        assert!(paused.contains("approval pending"), "{{paused}}");
        outputs.push(serde_json::json!(paused));
        let second = RunHandles {{
            checkpoints: Some((store, run_id)),
            approval: Some(answer),
            ..RunHandles::default()
        }};
        let done = runtime
            .block_on({krate}::run_handled(executor.clone(), None, vec![log.clone()], second))
            .unwrap();
        outputs.push(serde_json::json!(done));
    }}
    let actual = serde_json::json!({{ "outputs": outputs, "events": log.events() }});
    let expected: serde_json::Value = serde_json::from_str({expected:?}).unwrap();
    assert_eq!(actual, expected);
}}
"#,
            event_log = include_str!("support/event_log.rs"),
            provider = spec.model.provider,
            mock = mock_source(APPROVAL_MOCK),
            input = APPROVAL_INPUT,
            expected = expected.to_string(),
        ),
    );
    run_generated_tests(APPROVAL_SPEC, &dir);
}

/// A run that ends `blocked` and is continued with a decision (ADR-0143 D8): the spec, the input,
/// the decision and the mock. The mock reports `blocked` until the decision is in the history.
const CONTINUATION_SPEC: &str = "definition_blocked.json";
const CONTINUATION_INPUT: &str = r#"{ "goal": "Fix it.", "acceptance_criteria": ["It works."] }"#;
const CONTINUATION_DECISION: &str = "Use serde.";
const CONTINUATION_MOCK: &[Rule] = &[
    Rule::Answer(
        "Decided to use serde.",
        r#"{ "status": "completed", "summary": "Done.", "criteria_met": [1] }"#,
    ),
    Rule::Answer("Use serde.", "Decided to use serde."),
    Rule::Answer(
        "Report the result of your work now",
        r#"{ "status": "blocked", "summary": "Stuck.", "escalation": "Needs a new dependency." }"#,
    ),
];

/// Interpreter and generated code run the same blocked run and continue it with the same
/// decision: both outputs and the events of both runs must match.
fn continuation_equivalence() {
    use ahornblatt_agents::checkpoints::MemoryCheckpointStore;
    let spec = load(CONTINUATION_SPEC);
    let artifacts = build_tools(&spec);
    let executor = PromptExecutor::builder()
        .client(
            spec.model.provider.clone(),
            Arc::new(mock(CONTINUATION_MOCK)),
        )
        .build();
    let log = Arc::new(event_log::EventLog::default());
    let agent = Interpreter::new(Arc::new(executor))
        .with_feature(log.clone())
        .load_with_artifacts(&spec, &artifacts)
        .unwrap();
    let store = Arc::new(MemoryCheckpointStore::default());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let blocked = runtime
        .block_on(agent.run_checkpointed(
            serde_json::from_str(CONTINUATION_INPUT).unwrap(),
            store.clone(),
            "r1",
        ))
        .unwrap();
    assert_eq!(blocked["status"], "blocked");
    let completed = runtime
        .block_on(agent.continue_with(store, "r1", CONTINUATION_DECISION))
        .unwrap();
    assert_eq!(completed["status"], "completed");
    let expected = serde_json::json!({ "outputs": [blocked, completed], "events": log.events() });

    let dir = equivalence_dir().join(format!("{}_continued", spec.name));
    write_crate(&spec, &artifacts, &dir);
    let krate = spec.name.replace('-', "_");
    write_test(
        &dir,
        &format!(
            r#"use std::sync::Arc;

{event_log}

#[test]
fn continues_like_the_interpreter() {{
    use ahornblatt_agents::checkpoints::{{CheckpointStore, MemoryCheckpointStore}};
    use ahornblatt_agents::run_handles::RunHandles;
    let executor = Arc::new(
        ahornblatt_llm::PromptExecutor::builder()
            .client({provider:?}, Arc::new({mock}))
            .build(),
    );
    let log = Arc::new(EventLog::default());
    let store: Arc<dyn CheckpointStore> = Arc::new(MemoryCheckpointStore::default());
    let input = serde_json::from_str({input:?}).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let first = RunHandles {{
        checkpoints: Some((store.clone(), "r1".to_owned())),
        ..RunHandles::default()
    }};
    let blocked = runtime
        .block_on({krate}::run_handled(executor.clone(), Some(input), vec![log.clone()], first))
        .unwrap();
    let second = RunHandles {{
        checkpoints: Some((store, "r1".to_owned())),
        continue_with: Some({decision:?}.to_owned()),
        ..RunHandles::default()
    }};
    let completed = runtime
        .block_on({krate}::run_handled(executor, None, vec![log.clone()], second))
        .unwrap();
    let actual = serde_json::json!({{
        "outputs": [blocked, completed],
        "events": log.events()
    }});
    let expected: serde_json::Value = serde_json::from_str({expected:?}).unwrap();
    assert_eq!(actual, expected);
}}
"#,
            event_log = include_str!("support/event_log.rs"),
            provider = spec.model.provider,
            mock = mock_source(CONTINUATION_MOCK),
            input = CONTINUATION_INPUT,
            decision = CONTINUATION_DECISION,
            expected = expected.to_string(),
        ),
    );
    run_generated_tests(CONTINUATION_SPEC, &dir);
}

/// A decision node with the `system_one` decider (ADR-0100): the generated crate takes the
/// decider as an argument and routes like the interpreter.
#[test]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
fn generated_crates_route_by_the_decider_they_are_given() {
    const DECIDER: &str = r#"
struct Technical;

impl ahornblatt_agents::decision::Decider for Technical {
    fn decide<'a>(
        &'a self,
        _decision: &'a ahornblatt_agents::decision::Decision,
        _state: &'a serde_json::Value,
    ) -> futures_util::future::BoxFuture<'a, Result<ahornblatt_agents::decision::Verdict, ahornblatt_agents::decision::DecideError>> {
        Box::pin(std::future::ready(Ok(ahornblatt_agents::decision::Verdict::new("technical"))))
    }
}
"#;
    let mut spec: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(workspace_root().join("examples/specs/ticket_router.json"))
            .unwrap(),
    )
    .unwrap();
    spec["name"] = "decided_router".into();
    spec["graph"]["nodes"][0]["params"]["decider"] = "system_one".into();
    let spec = AgentSpec::from_json(&spec.to_string()).unwrap();
    let case = Case {
        spec: "decided_router",
        expect: Some(r#""Restart the printer.""#),
        input: r#""The printer is broken.""#,
        mock: &[Rule::Answer("printer", "Restart the printer.")],
    };

    #[derive(Debug)]
    struct Technical;
    impl ahornblatt_agents::decision::Decider for Technical {
        fn decide<'a>(
            &'a self,
            _decision: &'a ahornblatt_agents::decision::Decision,
            _state: &'a serde_json::Value,
        ) -> futures_util::future::BoxFuture<
            'a,
            Result<ahornblatt_agents::decision::Verdict, ahornblatt_agents::decision::DecideError>,
        > {
            Box::pin(std::future::ready(Ok(
                ahornblatt_agents::decision::Verdict::new("technical"),
            )))
        }
    }
    let executor = PromptExecutor::builder()
        .client(spec.model.provider.clone(), Arc::new(mock(case.mock)))
        .build();
    let log = Arc::new(event_log::EventLog::default());
    let agent = Interpreter::new(Arc::new(executor))
        .with_decider(Arc::new(Technical))
        .with_feature(log.clone())
        .load(&spec)
        .unwrap();
    let output =
        futures_executor::block_on(agent.run_json(serde_json::from_str(case.input).unwrap()))
            .unwrap();
    assert_eq!(output, serde_json::json!("Restart the printer."));
    let expected = serde_json::json!({ "output": output, "events": log.events() });

    let dir = equivalence_dir().join(&spec.name);
    write_crate(&spec, &[], &dir);
    let test = equivalence_test(&spec, &case, &expected).replace(
        "run_observed(Arc::new(executor), input, vec![log.clone()])",
        "run_observed(Arc::new(executor), input, Some(Arc::new(Technical)), vec![log.clone()])",
    );
    write_test(&dir, &format!("{test}\n{DECIDER}"));
    run_generated_tests(case.spec, &dir);

    // As an app, the crate reads the service from the environment and fails before the run
    // with a clear message when there is none.
    std::fs::write(
        dir.join("tests/app.rs"),
        r#"#[test]
fn the_app_needs_a_service_for_its_system_one_decisions() {
    let error = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(decided_router::run_app(std::path::Path::new("."), "The printer is broken.".to_owned()))
        .unwrap_err();
    assert!(error.to_string().contains("RKEV_BASE_URL"), "{error}");
}
"#,
    )
    .unwrap();
    run_generated_tests_with(
        case.spec,
        &dir,
        &["--features", "app", "--test", "app"],
        &[("RKEV_BASE_URL", "")],
    );
}

#[path = "support/event_log.rs"]
mod event_log;

/// `run_app_with` with feature `app` (ADR-0084): providers from the environment, built-in tools and
/// the long-term memory of the given user relative to `base_dir`, events to the features –
/// without wiring code of its own, against a mocked Ollama.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_apps_provide_providers_tools_and_memory_themselves() {
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    let reply = |message: serde_json::Value| {
        ResponseTemplate::new(200)
            .set_body_json(serde_json::json!({ "message": message, "done": true }))
    };
    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "embeddings": [[1.0, 0.0]] })),
        )
        .mount(&ollama)
        .await;
    // Bob's fact must not appear in Anna's prompt.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_string_contains("Bob looks after"))
        .respond_with(reply(
            serde_json::json!({ "role": "assistant", "content": "Wrong user" }),
        ))
        .mount(&ollama)
        .await;
    // The result of read_file is there: answer.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_string_contains("Feed the wolves at eight"))
        .respond_with(reply(serde_json::json!({
            "role": "assistant", "content": "Anna, the wolves get their food at eight."
        })))
        .mount(&ollama)
        .await;
    // The fact from memory is there: read the note.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_string_contains("Anna looks after the wolves"))
        .respond_with(reply(serde_json::json!({
            "role": "assistant", "content": "",
            "tool_calls": [ { "function": { "name": "read_file", "arguments": { "path": "today.txt" } } } ]
        })))
        .mount(&ollama)
        .await;

    let spec = load("app_assistant.json");
    let base = equivalence_dir().join("app_base");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("notes")).unwrap();
    std::fs::write(base.join("notes/today.txt"), "Feed the wolves at eight").unwrap();
    std::fs::write(
        base.join("memory.json"),
        serde_json::json!({
            "model": "ollama:nomic-embed-text",
            "facts": [
                {
                    "user": "bob",
                    "chunk": { "id": "f1", "source": "remember", "text": "Bob looks after the cats" },
                    "embedding": [1.0, 0.0]
                },
                {
                    "user": "anna",
                    "chunk": { "id": "f2", "source": "remember", "text": "Anna looks after the wolves" },
                    "embedding": [1.0, 0.0]
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let dir = equivalence_dir().join(&spec.name);
    write_crate(&spec, &[], &dir);
    write_test(
        &dir,
        &format!(
            r#"use std::sync::Arc;

{event_log}

#[test]
fn runs_as_an_app_for_a_user() {{
    let log = Arc::new(EventLog::default());
    let options = ahornblatt::app::RunOptions {{
        user: Some("anna".into()),
        features: vec![log.clone()],
        ..Default::default()
    }};
    let output = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on({krate}::run_app_with(std::path::Path::new({base:?}), "What is on today?".to_owned(), ahornblatt::provisioning::ProvisionOptions::new(std::sync::Arc::new(ahornblatt::config::ProcessEnv)), options))
        .unwrap();
    assert_eq!(output, "Anna, the wolves get their food at eight.");
    let events = log.events();
    let kinds: Vec<&str> = events.as_array().unwrap().iter().map(|event| event["event"].as_str().unwrap()).collect();
    assert_eq!(kinds.first(), Some(&"agent_starting"));
    assert!(kinds.contains(&"memory_recalled"), "{{kinds:?}}");
    assert_eq!(kinds.last(), Some(&"agent_completed"));
}}
"#,
            event_log = include_str!("support/event_log.rs"),
            krate = spec.name,
            base = base.display().to_string(),
        ),
    );

    let uri = ollama.uri();
    tokio::task::spawn_blocking(move || {
        run_generated_tests_with(
            "app_assistant.json",
            &dir,
            &["--features", "app"],
            &[("OLLAMA_HOST", uri.as_str())],
        )
    })
    .await
    .unwrap();
}

/// ADR-0119: a generated app takes what the interpreter's runs have – the price table of
/// `AHORNBLATT_PRICES` (cost on the completion event) and a conversation that remembers the first
/// request – through `provision` once and `run_provisioned` with `RunOptions`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_apps_price_their_runs_and_keep_conversations() {
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    let reply = |content: &str| {
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "message": { "role": "assistant", "content": content }, "done": true,
            "prompt_eval_count": 1_000_000, "eval_count": 1_000_000
        }))
    };
    // Only the second request carries the name from the first one.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_string_contains("my name is Ada"))
        .and(body_string_contains("Who am I"))
        .respond_with(reply("You are Ada"))
        .mount(&ollama)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(reply("Nice to meet you"))
        .mount(&ollama)
        .await;

    let spec = load("echo.json");
    let base = equivalence_dir().join("conversation_base");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(
        base.join("prices.json"),
        r#"{ "currency": "USD", "models": { "ollama:llama3.2": { "input": 1.0, "output": 2.0 } } }"#,
    )
    .unwrap();
    let dir = equivalence_dir().join("echo_conversation");
    write_crate(&spec, &[], &dir);
    write_test(
        &dir,
        &format!(
            r#"use std::sync::Arc;

{event_log}

#[test]
fn prices_and_conversations_come_with_the_options() {{
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let log = Arc::new(EventLog::default());
    let store: Arc<dyn ahornblatt_agents::memory::ChatHistoryStore> =
        Arc::new(ahornblatt_agents::memory::MemoryChatHistoryStore::default());
    let provisioned = runtime
        .block_on({krate}::provision(
            std::path::Path::new({base:?}),
            ahornblatt::provisioning::ProvisionOptions::new(Arc::new(ahornblatt::config::ProcessEnv)),
        ))
        .unwrap();
    let options = || ahornblatt::app::RunOptions {{
        features: vec![log.clone()],
        conversation: Some((store.clone(), "chat-1".to_owned())),
        ..Default::default()
    }};
    let first = runtime
        .block_on({krate}::run_provisioned(&provisioned, "my name is Ada".to_owned(), options()))
        .unwrap();
    let second = runtime
        .block_on({krate}::run_provisioned(&provisioned, "Who am I?".to_owned(), options()))
        .unwrap();
    assert_eq!(first, "Nice to meet you");
    assert_eq!(second, "You are Ada");
    let events = log.events();
    let cost = events
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|event| event["event"] == "agent_completed")
        .map(|event| event["cost"].as_f64());
    assert_eq!(cost, Some(Some(3.0)));
}}
"#,
            event_log = include_str!("support/event_log.rs"),
            krate = spec.name,
            base = base.display().to_string(),
        ),
    );

    let uri = ollama.uri();
    tokio::task::spawn_blocking(move || {
        run_generated_tests_with(
            "echo.json (prices, conversation)",
            &dir,
            &["--features", "app"],
            &[
                ("OLLAMA_HOST", uri.as_str()),
                ("AHORNBLATT_PRICES", "prices.json"),
            ],
        )
    })
    .await
    .unwrap();
}

/// Sub-agents of a generated app run through the loader with the per-agent features of
/// `ProvisionOptions::with_agent_features` (ADR-0094): each reports its own model under its own name.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_apps_install_the_agent_features_in_their_sub_agents() {
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    let reply = |model: &str, message: serde_json::Value| {
        ResponseTemplate::new(200)
            .set_body_json(serde_json::json!({ "model": model, "message": message, "done": true }))
    };
    // The translator (sub-agent) answers.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_string_contains("You translate the text"))
        .respond_with(reply(
            "translator-model",
            serde_json::json!({ "role": "assistant", "content": "Hello world" }),
        ))
        .mount(&ollama)
        .await;
    // The coordinator has the translation: report.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_string_contains("Hello world"))
        .respond_with(reply(
            "coordinator-model",
            serde_json::json!({ "role": "assistant", "content": "Done: Hello world" }),
        ))
        .mount(&ollama)
        .await;
    // The coordinator's first request: hand over to the translator.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(reply(
            "coordinator-model",
            serde_json::json!({
                "role": "assistant", "content": "",
                "tool_calls": [ { "function": { "name": "translator", "arguments": { "request": "Hallo Welt" } } } ]
            }),
        ))
        .mount(&ollama)
        .await;

    let spec = load("coordinator.json");
    let base = equivalence_dir().join("coordinator_base");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    std::fs::copy(
        workspace_root().join("examples/specs/translator.json"),
        base.join("translator.json"),
    )
    .unwrap();
    let dir = equivalence_dir().join(&spec.name);
    write_crate(&spec, &[], &dir);
    write_test(
        &dir,
        &format!(
            r#"use std::sync::{{Arc, Mutex}};

/// Records the models of `llm_call_completed` under the name of the agent it was installed for.
struct Models(String, Arc<Mutex<Vec<(String, Option<String>)>>>);

impl ahornblatt_agents::events::Feature for Models {{
    fn on_event(&self, event: &ahornblatt_agents::events::AgentEvent) {{
        let json = serde_json::to_value(event).unwrap();
        if json["event"] == "llm_call_completed" {{
            let model = json["model"].as_str().map(str::to_owned);
            self.1.lock().unwrap().push((self.0.clone(), model));
        }}
    }}
}}

#[test]
fn sub_agents_get_the_features_for_their_own_spec() {{
    let seen: Arc<Mutex<Vec<(String, Option<String>)>>> = Arc::default();
    let sink = seen.clone();
    let options = ahornblatt::provisioning::ProvisionOptions::new(std::sync::Arc::new(ahornblatt::config::ProcessEnv))
        .with_agent_features(Some(Arc::new(move |spec: &ahornblatt::spec::AgentSpec| {{
            let feature: Arc<dyn ahornblatt_agents::events::Feature> =
                Arc::new(Models(spec.name.clone(), sink.clone()));
            vec![feature]
        }})));
    let output = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on({krate}::run_app_with(std::path::Path::new({base:?}), "Translate: Hallo Welt".to_owned(), options, Default::default()))
        .unwrap();
    assert_eq!(output, "Done: Hello world");
    assert!(
        seen.lock().unwrap().contains(&("translator".to_owned(), Some("translator-model".to_owned()))),
        "{{:?}}",
        seen.lock().unwrap()
    );
}}
"#,
            krate = spec.name,
            base = base.display().to_string(),
        ),
    );

    let uri = ollama.uri();
    tokio::task::spawn_blocking(move || {
        run_generated_tests_with(
            "coordinator.json",
            &dir,
            &["--features", "app"],
            &[("OLLAMA_HOST", uri.as_str())],
        )
    })
    .await
    .unwrap();
}

/// An MCP server whose one tool is named `<name>_<n>`, `n` counting the `tools/list` calls: a
/// run that sees a higher number listed the tools anew.
async fn counting_mcp_server(name: &'static str) -> wiremock::MockServer {
    counting_mcp_server_on(name, None).await
}

/// Like [`counting_mcp_server`], on the given listener (an address the agent already has).
async fn counting_mcp_server_on(
    name: &'static str,
    listener: Option<std::net::TcpListener>,
) -> wiremock::MockServer {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use wiremock::matchers::{body_partial_json, method};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = match listener {
        Some(listener) => MockServer::builder().listener(listener).start().await,
        None => MockServer::start().await,
    };
    let init = serde_json::json!({ "protocolVersion": "2025-06-18",
        "capabilities": { "tools": {} }, "serverInfo": { "name": name, "version": "1" } });
    Mock::given(method("POST"))
        .and(body_partial_json(
            serde_json::json!({ "method": "initialize" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "result": init })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(body_partial_json(
            serde_json::json!({ "method": "notifications/initialized" }),
        ))
        .respond_with(ResponseTemplate::new(202))
        .mount(&server)
        .await;
    let listed = AtomicUsize::new(0);
    Mock::given(method("POST"))
        .and(body_partial_json(
            serde_json::json!({ "method": "tools/list" }),
        ))
        .respond_with(move |request: &wiremock::Request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let n = listed.fetch_add(1, Ordering::SeqCst) + 1;
            ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "jsonrpc": "2.0", "id": body["id"], "result": { "tools": [ {
                    "name": format!("{name}_{n}"), "description": "d",
                    "inputSchema": { "type": "object" } } ] } }))
        })
        .mount(&server)
        .await;
    server
}

/// The names of the tools of every chat request `ollama` got, sorted per request.
async fn offered_tools(ollama: &wiremock::MockServer) -> Vec<Vec<String>> {
    ollama
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let mut names: Vec<String> = body["tools"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
                .collect();
            names.sort();
            names
        })
        .collect()
}

/// `"tools": "*"` and an MCP server without `tools` (ADR-0147 Q27): the tool names are unknown
/// when the crate is generated, yet the model gets them, listed anew for every run – like in the
/// interpreter (`ahornblatt-host/tests/mcp_fresh_tools.rs`), both for a generated app
/// (`run_provisioned`) and for the generated service, which the assistant image is.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_agents_offer_all_tools_of_a_server_listed_for_every_run() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "m", "message": { "role": "assistant", "content": "ok" }, "done": true
        })))
        .mount(&ollama)
        .await;
    let studio = counting_mcp_server("studio").await;
    let extra = counting_mcp_server("extra").await;
    let spec = AgentSpec::from_json(
        &serde_json::json!({
            "spec_version": 1, "name": "star_servers",
            "model": { "provider": "ollama", "id": "m" },
            "mcp_servers": {
                "studio": { "url": "${STUDIO_URL}/mcp", "tools": "*" },
                "extra": { "url": "${EXTRA_URL}/mcp" }
            },
            "strategy": { "kind": "chat" }
        })
        .to_string(),
    )
    .unwrap();
    let dir = equivalence_dir().join(&spec.name);
    let base = equivalence_dir().join("star_servers_base");
    std::fs::create_dir_all(&base).unwrap();
    write_crate_with(
        &spec,
        &[],
        &dir,
        &ahornblatt_generator::GenerateOptions {
            service: true,
            ..Default::default()
        },
    );
    write_test(
        &dir,
        &format!(
            r#"#[test]
fn runs_twice() {{
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let provisioned = runtime
        .block_on(star_servers::provision(
            std::path::Path::new({base:?}),
            ahornblatt::provisioning::ProvisionOptions::new(std::sync::Arc::new(ahornblatt::config::ProcessEnv)),
        ))
        .unwrap();
    for _ in 0..2 {{
        runtime
            .block_on(star_servers::run_provisioned(&provisioned, "Hello".to_owned(), Default::default()))
            .unwrap();
    }}
}}
"#,
            base = base.display().to_string(),
        ),
    );
    let envs = [
        ("OLLAMA_HOST", ollama.uri()),
        ("STUDIO_URL", studio.uri()),
        ("EXTRA_URL", extra.uri()),
    ];
    let app_envs = envs.clone();
    let app_dir = dir.clone();
    tokio::task::spawn_blocking(move || {
        let envs: Vec<(&str, &str)> = app_envs
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        run_generated_tests_with("star_servers", &app_dir, &["--features", "app"], &envs);
    })
    .await
    .unwrap();
    // The start listed once, then every run lists again.
    assert_eq!(
        offered_tools(&ollama).await,
        [["extra_2", "studio_2"], ["extra_3", "studio_3"]]
    );

    let _lock = SERVICE_BUILD.lock().await;
    build_service(&dir).await;
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut service = Command::new(equivalence_dir().join("target/debug/agent"))
        .envs(envs.iter().map(|(name, value)| (*name, value.as_str())))
        .env("SERVER_PORT", port.to_string())
        .env("AHORNBLATT_ALLOW_ANONYMOUS", "true")
        .env("AHORNBLATT_DATA_DIR", &base)
        .spawn()
        .unwrap();
    let url = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::new();
    for _ in 0..100 {
        if client.get(format!("{url}/health")).send().await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let mut statuses = Vec::new();
    for _ in 0..2 {
        let response = client
            .post(format!("{url}/run"))
            .json(&serde_json::json!({ "input": "Hello" }))
            .send()
            .await
            .unwrap();
        statuses.push(response.status().as_u16());
    }
    service.kill().unwrap();
    let _ = service.wait();
    assert_eq!(statuses, [200, 200]);
    assert_eq!(
        offered_tools(&ollama).await[2..],
        [["extra_5", "studio_5"], ["extra_6", "studio_6"]]
    );
}

/// An address nothing listens on (yet).
fn free_address() -> std::net::SocketAddr {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

/// An `"*"` MCP server that is down when the agent starts and up later (the studio and its
/// assistant restart together, ADR-0147 Q27): the agent starts without its tools and every run
/// lists them anew, so they appear without a restart – in a generated app and in the generated
/// service, like in the interpreter (`ahornblatt-host/tests/mcp_fresh_tools.rs`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_agents_find_a_server_that_was_down_at_the_start_when_it_is_up() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "m", "message": { "role": "assistant", "content": "ok" }, "done": true
        })))
        .mount(&ollama)
        .await;
    let spec = AgentSpec::from_json(
        &serde_json::json!({
            "spec_version": 1, "name": "late_star",
            "model": { "provider": "ollama", "id": "m" },
            "mcp_servers": { "studio": { "url": "${STUDIO_URL}/mcp", "tools": "*" } },
            "strategy": { "kind": "chat" }
        })
        .to_string(),
    )
    .unwrap();
    let dir = equivalence_dir().join(&spec.name);
    let base = equivalence_dir().join("late_star_base");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    write_crate_with(
        &spec,
        &[],
        &dir,
        &ahornblatt_generator::GenerateOptions {
            service: true,
            ..Default::default()
        },
    );
    // The generated test runs once, tells the outer test, waits until the server is up and runs
    // again.
    write_test(
        &dir,
        &format!(
            r#"#[test]
fn runs_before_and_after_the_server_is_up() {{
    let base = std::path::Path::new({base:?});
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let provisioned = runtime
        .block_on(late_star::provision(
            base,
            ahornblatt::provisioning::ProvisionOptions::new(std::sync::Arc::new(ahornblatt::config::ProcessEnv)),
        ))
        .unwrap();
    runtime
        .block_on(late_star::run_provisioned(&provisioned, "Hello".to_owned(), Default::default()))
        .unwrap();
    std::fs::write(base.join("first-run-done"), "").unwrap();
    for _ in 0..1200 {{
        if base.join("server-is-up").exists() {{
            break;
        }}
        std::thread::sleep(std::time::Duration::from_millis(100));
    }}
    runtime
        .block_on(late_star::run_provisioned(&provisioned, "Hello".to_owned(), Default::default()))
        .unwrap();
}}
"#,
            base = base.display().to_string(),
        ),
    );
    let app_address = free_address();
    let app_envs = [
        ("OLLAMA_HOST", ollama.uri()),
        ("STUDIO_URL", format!("http://{app_address}")),
    ];
    let app_dir = dir.clone();
    let app = tokio::task::spawn_blocking(move || {
        let envs: Vec<(&str, &str)> = app_envs
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        run_generated_tests_with("late_star", &app_dir, &["--features", "app"], &envs);
    });
    for _ in 0..6000 {
        if base.join("first-run-done").exists() || app.is_finished() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let studio = counting_mcp_server_on(
        "studio",
        Some(std::net::TcpListener::bind(app_address).unwrap()),
    )
    .await;
    std::fs::write(base.join("server-is-up"), "").unwrap();
    app.await.unwrap();
    drop(studio);
    // The first run had no tools of the server, the second lists them.
    assert_eq!(
        offered_tools(&ollama).await,
        [Vec::<String>::new(), vec!["studio_1".to_owned()]]
    );

    let _lock = SERVICE_BUILD.lock().await;
    build_service(&dir).await;
    let studio_address = free_address();
    let port = free_address().port();
    let mut service = Command::new(equivalence_dir().join("target/debug/agent"))
        .env("OLLAMA_HOST", ollama.uri())
        .env("STUDIO_URL", format!("http://{studio_address}"))
        .env("SERVER_PORT", port.to_string())
        .env("AHORNBLATT_ALLOW_ANONYMOUS", "true")
        .env("AHORNBLATT_DATA_DIR", &base)
        .spawn()
        .unwrap();
    let url = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::new();
    let mut up = false;
    for _ in 0..100 {
        if client.get(format!("{url}/health")).send().await.is_ok() {
            up = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let run = |client: &reqwest::Client| {
        client
            .post(format!("{url}/run"))
            .json(&serde_json::json!({ "input": "Hello" }))
            .send()
    };
    let mut statuses = Vec::new();
    if up {
        statuses.push(run(&client).await.unwrap().status().as_u16());
    }
    let studio = counting_mcp_server_on(
        "studio",
        Some(std::net::TcpListener::bind(studio_address).unwrap()),
    )
    .await;
    if up {
        statuses.push(run(&client).await.unwrap().status().as_u16());
    }
    service.kill().unwrap();
    let _ = service.wait();
    drop(studio);
    assert!(up, "the service does not start while the server is down");
    assert_eq!(statuses, [200, 200]);
    assert_eq!(
        offered_tools(&ollama).await[2..],
        [Vec::<String>::new(), vec!["studio_1".to_owned()]]
    );
}

/// The echo service is built in one directory, so the tests that use it take turns.
static SERVICE_BUILD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Generates the service for `echo.json` and builds its binary `agent`.
async fn build_echo_service() {
    let spec = load("echo.json");
    let dir = equivalence_dir().join("echo_service");
    write_crate_with(
        &spec,
        &[],
        &dir,
        &ahornblatt_generator::GenerateOptions {
            service: true,
            ..Default::default()
        },
    );
    build_service(&dir).await;
}

/// Builds the binary `agent` of the generated service crate in `dir`.
async fn build_service(dir: &Path) {
    let build_dir = dir.to_owned();
    tokio::task::spawn_blocking(move || {
        let output = Command::new(env!("CARGO"))
            .args([
                "build",
                "--quiet",
                "--features",
                "service",
                "--manifest-path",
            ])
            .arg(build_dir.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", equivalence_dir().join("target"))
            .env("CARGO_PROFILE_DEV_DEBUG", "line-tables-only")
            .env("CARGO_INCREMENTAL", "0")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "the service does not build:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    })
    .await
    .unwrap();
}

/// A generated crate with `--service` (ADR-0093): the binary `agent` builds with the feature
/// `service`, listens on `SERVER_PORT` and answers `/health`, `/run` and the chat API against a
/// mocked Ollama. With `AHORNBLATT_EVENTS=1` it writes the events of the runs as JSON lines to
/// stderr (`agent_starting` among them).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_services_answer_health_and_run() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "echo-model",
            "message": { "role": "assistant", "content": "Hello from the service" },
            "done": true
        })))
        .mount(&ollama)
        .await;
    let _lock = SERVICE_BUILD.lock().await;
    build_echo_service().await;

    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let a2a_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut service = Command::new(equivalence_dir().join("target/debug/agent"))
        .env("SERVER_PORT", port.to_string())
        .env("A2A_PORT", a2a_port.to_string())
        .env("A2A_BASE_PATH", "/a2a")
        .env("AHORNBLATT_ALLOW_ANONYMOUS", "true")
        .env("AHORNBLATT_CHAT_API", "1")
        // The events of the runs go to stderr as JSON lines (`AHORNBLATT_EVENTS`).
        .env("AHORNBLATT_EVENTS", "1")
        .stderr(std::process::Stdio::piped())
        .env("OLLAMA_HOST", ollama.uri())
        .spawn()
        .unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::new();
    let mut health = None;
    for _ in 0..100 {
        if let Ok(response) = client.get(format!("{base}/health")).send().await {
            health = Some(response.text().await.unwrap());
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let answer: serde_json::Value = client
        .post(format!("{base}/run"))
        .json(&serde_json::json!({ "input": "Hello" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let chat: serde_json::Value = client
        .post(format!("{base}/api/chat"))
        .json(&serde_json::json!({ "message": "Hello" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let signature: serde_json::Value = client
        .get(format!("{base}/api/signature"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let card: serde_json::Value = client
        .get(format!("{base}/.well-known/agent-card.json"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let second: serde_json::Value = client
        .get(format!(
            "http://127.0.0.1:{a2a_port}/a2a/.well-known/agent-card.json"
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    service.kill().unwrap();
    let _ = service.wait();
    let mut stderr = String::new();
    std::io::Read::read_to_string(&mut service.stderr.take().unwrap(), &mut stderr).unwrap();
    let events: Vec<serde_json::Value> = stderr
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert!(
        events
            .iter()
            .any(|event| event["event"] == "agent_starting"),
        "no agent_starting event on stderr:\n{stderr}"
    );

    assert_eq!(
        second["supportedInterfaces"][0]["url"],
        format!("http://localhost:{a2a_port}/a2a/a2a")
    );
    assert_eq!(health.as_deref(), Some("ok"));
    assert_eq!(
        answer,
        serde_json::json!({ "output": "Hello from the service" })
    );
    assert_eq!(card["name"], "echo");
    // The chat API (ADR-0094): the same run, and the model the run used is observed.
    assert_eq!(
        chat,
        serde_json::json!({ "response": "Hello from the service" })
    );
    assert!(signature["signature"].is_null());
    assert_eq!(
        signature["observations"]["models"]["echo"][0]["modelId"],
        "echo-model"
    );
}

/// A generated service with `AHORNBLATT_OTEL=1` (ADR-0123) exports its spans over OTLP/HTTP to a
/// stand-in for the collector, continues the `traceparent` of a request, and sends the spans
/// still pending when it gets SIGTERM. The collector is a wiremock that accepts
/// `POST /v1/traces`; the protobuf body is not decoded: ids are `bytes` and names are `string`
/// fields, which protobuf writes unchanged, so they are looked for as byte sequences.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_services_export_spans_and_continue_the_callers_trace() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "echo-model",
            "message": { "role": "assistant", "content": "Hello from the service" },
            "done": true
        })))
        .mount(&ollama)
        .await;
    let collector = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/traces"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&collector)
        .await;
    let _lock = SERVICE_BUILD.lock().await;
    build_echo_service().await;

    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut service = Command::new(equivalence_dir().join("target/debug/agent"))
        .env("SERVER_PORT", port.to_string())
        .env("AHORNBLATT_ALLOW_ANONYMOUS", "true")
        .env("AHORNBLATT_OTEL", "1")
        .env("OTEL_EXPORTER_OTLP_ENDPOINT", collector.uri())
        .env("OTEL_SERVICE_NAME", "echo-service")
        .env("OLLAMA_HOST", ollama.uri())
        .spawn()
        .unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::new();
    let mut up = false;
    for _ in 0..100 {
        if client.get(format!("{base}/health")).send().await.is_ok() {
            up = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(up, "the service does not start");

    let trace_id: [u8; 16] = *b"\x4b\xf9\x2f\x35\x77\xb3\x4d\xa6\xa3\xce\x92\x9d\x0e\x0e\x47\x36";
    let parent_id: [u8; 8] = *b"\x00\xf0\x67\xaa\x0b\xa9\x02\xb7";
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let answer: serde_json::Value = client
        .post(format!("{base}/run"))
        .header(
            "traceparent",
            format!("00-{}-{}-01", hex(&trace_id), hex(&parent_id)),
        )
        .json(&serde_json::json!({ "input": "Hello" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        answer,
        serde_json::json!({ "output": "Hello from the service" })
    );
    // The batch exporter waits seconds for more spans: only the flush on SIGTERM brings them
    // now.
    assert!(
        collector.received_requests().await.unwrap().is_empty(),
        "the spans were not batched"
    );
    let terminated = Command::new("kill")
        .args(["-TERM", &service.id().to_string()])
        .status()
        .unwrap();
    assert!(terminated.success());
    let mut exit = None;
    for _ in 0..100 {
        if let Some(status) = service.try_wait().unwrap() {
            exit = Some(status);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    if exit.is_none() {
        service.kill().unwrap();
        let _ = service.wait();
    }
    assert!(exit.is_some_and(|status| status.success()), "{exit:?}");

    let requests = collector.received_requests().await.unwrap();
    assert!(!requests.is_empty(), "no span arrived at the collector");
    let contains = |haystack: &[u8], needle: &[u8]| {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    };
    let body: Vec<u8> = requests.iter().flat_map(|r| r.body.clone()).collect();
    assert!(
        requests
            .iter()
            .all(|r| r.url.path() == "/v1/traces" && r.method.as_str() == "POST")
    );
    assert!(contains(&body, b"invoke_agent"), "no invoke_agent span");
    assert!(contains(&body, b"echo-service"), "service name missing");
    assert!(
        contains(&body, &trace_id),
        "the span is not in the trace of the caller"
    );
    assert!(
        contains(&body, &parent_id),
        "the span is not a child of the caller's span"
    );
}

/// A generated service with `AHORNBLATT_SPIFFE=1` against the fake Workload API (ADR-0109,
/// ADR-0119): a mapped client reaches the mTLS port, an unmapped one gets `403`, and the run
/// reports the caller in `agent_starting` – the same behavior as `spec serve`. The fake Workload
/// API runs in this process on a Unix socket, the service connects to it like to a SPIRE agent.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_services_authenticate_callers_by_spiffe() {
    use ahornblatt_spiffe::testing::{FakeIdentity, FakeWorkloadApi, TestCa};
    use ahornblatt_spiffe::{SpiffeId, SpiffeMatch, TlsIdentity};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const SERVICE: &str = "spiffe://agentswork.de/ns/reviewer/sa/reviewer";
    const COORDINATOR: &str = "spiffe://agentswork.de/ns/coordinator/sa/coordinator";
    const INTRUDER: &str = "spiffe://agentswork.de/ns/intruder/sa/intruder";

    let ollama = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "echo-model",
            "message": { "role": "assistant", "content": "Hello from the service" },
            "done": true
        })))
        .mount(&ollama)
        .await;
    let _lock = SERVICE_BUILD.lock().await;
    build_echo_service().await;

    let dir = ahornblatt_test::TestDir::new("generated-spiffe");
    let ca = TestCa::new("agentswork.de");
    let socket = dir.join("agent.sock");
    let workload_api = FakeWorkloadApi::start_with_ca(&socket, SERVICE, 0, &ca);
    let callers = dir.join("callers.json");
    std::fs::write(
        &callers,
        serde_json::json!({ COORDINATOR: "coordinator" }).to_string(),
    )
    .unwrap();
    let free_port = || {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    };
    let (port, mtls_port) = (free_port(), free_port());
    let mut service = Command::new(equivalence_dir().join("target/debug/agent"))
        .env("SERVER_PORT", port.to_string())
        .env("AHORNBLATT_ALLOW_ANONYMOUS", "true")
        .env("OLLAMA_HOST", ollama.uri())
        .env("AHORNBLATT_SPIFFE", "1")
        .env("AHORNBLATT_SPIFFE_PORT", mtls_port.to_string())
        .env("AHORNBLATT_SPIFFE_USERS", &callers)
        .env("SPIFFE_ENDPOINT_SOCKET", workload_api.endpoint())
        .spawn()
        .unwrap();

    let client_for = |id: &str| {
        let identity = FakeIdentity::with_ca(&ca, id);
        let tls = identity
            .client_tls(&SpiffeMatch::Id(SpiffeId::parse(SERVICE).unwrap()))
            .unwrap();
        reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .build()
            .unwrap()
    };
    let coordinator = client_for(COORDINATOR);
    let mtls = format!("https://localhost:{mtls_port}");
    let mut health = None;
    for _ in 0..100 {
        if let Ok(response) = coordinator.get(format!("{mtls}/health")).send().await {
            health = Some(response.text().await.unwrap());
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let run = |client: reqwest::Client, route: &'static str| {
        let url = format!("{mtls}{route}");
        async move {
            let response = client
                .post(url)
                .json(&serde_json::json!({ "input": "Hello" }))
                .send()
                .await
                .unwrap();
            (response.status().as_u16(), response.text().await.unwrap())
        }
    };
    let mapped = run(coordinator.clone(), "/run").await;
    let streamed = run(coordinator, "/run/stream").await;
    let unmapped = run(client_for(INTRUDER), "/run").await;
    // Without a certificate the mTLS port refuses the handshake.
    let bare = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .unwrap();
    let refused = bare.get(format!("{mtls}/health")).send().await.is_err();
    service.kill().unwrap();
    let _ = service.wait();

    assert_eq!(health.as_deref(), Some("ok"));
    assert_eq!(
        mapped,
        (200, r#"{"output":"Hello from the service"}"#.to_owned())
    );
    assert_eq!(streamed.0, 200);
    let starting = streamed
        .1
        .lines()
        .find(|line| line.contains("\"event\":\"agent_starting\""))
        .unwrap_or_else(|| panic!("no agent_starting in {}", streamed.1));
    let event: serde_json::Value =
        serde_json::from_str(starting.trim_start_matches("data: ")).unwrap();
    assert_eq!(event["caller"], COORDINATOR);
    assert_eq!(unmapped.0, 403, "{}", unmapped.1);
    assert!(
        refused,
        "the mTLS port accepted a client without a certificate"
    );
}

/// Tool sources (ADR-0095): a crate generated with `tool_sources` does not build until the
/// modules exist – and the error names `ahornblatt tools build` –; once they are built from the
/// sources it behaves like the interpreter, like the variant with embedded modules.
#[test]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
fn generated_crates_with_tool_sources_build_after_their_modules_are_built() {
    let case = CASES
        .iter()
        .find(|case| case.spec == "calculator.json")
        .unwrap();
    let spec = load(case.spec);
    let expected = interpreter_output(&spec, case, &build_tools(&spec));
    let dir = equivalence_dir().join("calculator_sources");
    let sources = spec
        .tools
        .iter()
        .map(|tool| ahornblatt_toolbuild::guest_crate(tool).unwrap())
        .collect();
    write_crate_with(
        &spec,
        &[],
        &dir,
        &ahornblatt_generator::GenerateOptions {
            tool_sources: Some(sources),
            ..Default::default()
        },
    );
    write_test(&dir, &equivalence_test(&spec, case, &expected));

    let before = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", equivalence_dir().join("target"))
        .output()
        .unwrap();
    assert!(!before.status.success());
    assert!(
        String::from_utf8_lossy(&before.stderr).contains("ahornblatt tools build"),
        "{}",
        String::from_utf8_lossy(&before.stderr)
    );

    let builder = ToolBuilder::new(workspace_root().join("target/toolbuild-tests"));
    builder.prepare().unwrap();
    for tool in &spec.tools {
        let guest = ahornblatt_toolbuild::guest_crate(tool).unwrap();
        let artifact = builder.build_sources(&guest).unwrap();
        std::fs::write(
            dir.join(format!("tools/{}.wasm", tool.name)),
            artifact.bytes,
        )
        .unwrap();
    }
    run_generated_tests("calculator (tool sources)", &dir);
}

/// A package tool with a `config` (ADR-0141) gets `{"args", "config"}` from the interpreter and from
/// the generated crate alike: the tool answers with both, and the runs match event for event.
#[test]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
fn generated_crates_hand_a_package_tool_the_same_args_and_config_as_the_interpreter() {
    let case = Case {
        spec: "calculator.json",
        expect: None,
        input: r#""Shout hi""#,
        mock: &[
            Rule::CallTool("Shout hi", "shout", r#"{ "t": "hi" }"#),
            Rule::Answer("https://x", "Done."),
        ],
    };
    let mut spec = load(case.spec);
    spec.tool_packages = vec![
        serde_json::from_value(serde_json::json!({ "oci": "registry.example/test/shout:1" }))
            .unwrap(),
    ];
    let builder = ToolBuilder::new(workspace_root().join("target/toolbuild-tests"));
    builder.prepare().unwrap();
    let artifact = builder
        .build(&ahornblatt_spec::ToolSpec {
            name: "shout".into(),
            description: "Echoes its arguments and its config".into(),
            args: serde_json::json!({ "type": "object", "properties": { "t": { "type": "string" } } }),
            code: "Ok(format!(\"{}|{}\", args[\"t\"], config()[\"base\"]))".into(),
            network: None,
        })
        .unwrap();
    let packaged = ahornblatt_tools::ResolvedTool {
        name: "shout".into(),
        description: "Echoes its arguments and its config".into(),
        args: serde_json::json!({ "type": "object", "properties": { "t": { "type": "string" } } }),
        artifact,
        limits: Default::default(),
        network: None,
        warnings: Vec::new(),
        config: Some(serde_json::json!({ "base": "https://x" })),
    };
    let artifacts = build_tools(&spec);

    let executor = PromptExecutor::builder()
        .client(spec.model.provider.clone(), Arc::new(mock(case.mock)))
        .build();
    let log = Arc::new(event_log::EventLog::default());
    let agent = Interpreter::new(Arc::new(executor))
        .with_tool_runtime(Arc::new(SandboxRuntime::new().unwrap()))
        .with_package_tools(vec![packaged.clone()])
        .with_feature(log.clone())
        .load_with_artifacts(&spec, &artifacts)
        .unwrap();
    let output = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(agent.run_json(serde_json::from_str(case.input).unwrap()))
        .unwrap();
    assert_eq!(output, serde_json::json!("Done."));
    let events = log.events();
    assert!(
        events.to_string().contains("\\\"hi\\\"|\\\"https://x\\\""),
        "{events}"
    );
    let expected = serde_json::json!({ "output": output, "events": events });

    let dir = equivalence_dir().join("package_config");
    write_crate_with(
        &spec,
        &artifacts,
        &dir,
        &ahornblatt_generator::GenerateOptions {
            package_tools: vec![packaged],
            ..Default::default()
        },
    );
    write_test(&dir, &equivalence_test(&spec, &case, &expected));
    run_generated_tests("package tool with config", &dir);
}

/// A multi-agent flow (ADR-0101): a generated app runs the `agent` and `for_each` nodes with
/// its sub-agents from the loader, like the interpreter does in
/// `ahornblatt-interpreter/tests/flow_for_each.rs`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_flows_run_agent_and_for_each_nodes_like_the_interpreter() {
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    let answer = |marker: &'static str, topic: Option<&'static str>, content: &'static str| {
        let mut mock = Mock::given(method("POST"))
            .and(path("/api/chat"))
            .and(body_string_contains(marker));
        if let Some(topic) = topic {
            mock = mock.and(body_string_contains(topic));
        }
        mock.respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "flow-model",
            "message": { "role": "assistant", "content": content },
            "done": true
        })))
    };
    // The decision of the flow, then the sub-agents.
    answer(
        "coherent summary of several short articles",
        None,
        r#"{ "probability": 0.95 }"#,
    )
    .mount(&ollama)
    .await;
    answer("You pick topics", None, r#"["alpha", "beta", "gamma"]"#)
        .mount(&ollama)
        .await;
    for (topic, article) in [
        ("alpha", "Article alpha"),
        ("beta", "Article beta"),
        ("gamma", "Article gamma"),
    ] {
        answer("You write short texts", Some(topic), article)
            .mount(&ollama)
            .await;
    }
    answer("You summarize", None, "Summary of three articles")
        .mount(&ollama)
        .await;

    let spec = load("topic_report.json");
    let base = equivalence_dir().join("topic_report_base");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    for file in [
        "topic_researcher.json",
        "topic_writer.json",
        "topic_summarizer.json",
    ] {
        std::fs::copy(
            workspace_root().join("examples/specs").join(file),
            base.join(file),
        )
        .unwrap();
    }
    let dir = equivalence_dir().join(&spec.name);
    write_crate(&spec, &[], &dir);
    write_test(
        &dir,
        &format!(
            r#"#[test]
fn flows_like_the_interpreter() {{
    let output = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on({krate}::run_app_with(std::path::Path::new({base:?}), "Three topics about animals".to_owned(), ahornblatt::provisioning::ProvisionOptions::new(std::sync::Arc::new(ahornblatt::config::ProcessEnv)), Default::default()))
        .unwrap();
    assert_eq!(output, "Summary of three articles");
}}
"#,
            krate = spec.name,
            base = base.display().to_string(),
        ),
    );

    let uri = ollama.uri();
    tokio::task::spawn_blocking(move || {
        run_generated_tests_with(
            "topic_report.json",
            &dir,
            &["--features", "app"],
            &[("OLLAMA_HOST", uri.as_str())],
        )
    })
    .await
    .unwrap();
}

/// GOAP with sub-agents and a subgraph as executors (addendum to ADR-0070): the review loop of
/// `examples/specs/review_loop.json` – a rejected review counts an attempt, the draft is revised,
/// the second review approves – in a generated app, like the interpreter runs it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_goap_runs_the_review_loop_with_agent_and_subgraph_actions() {
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    let answer = |markers: &[&'static str], content: &'static str| {
        let mut mock = Mock::given(method("POST")).and(path("/api/chat"));
        for marker in markers {
            mock = mock.and(body_string_contains(*marker));
        }
        mock.respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "flow-model",
            "message": { "role": "assistant", "content": content },
            "done": true
        })))
    };
    // The first review rejects, later ones approve.
    answer(
        &["You are a reviewer", "First draft"],
        "REJECTED: add a title",
    )
    .up_to_n_times(1)
    .mount(&ollama)
    .await;
    answer(&["You are a reviewer"], "APPROVED")
        .mount(&ollama)
        .await;
    answer(
        &["You are a writer", "Revise the text"],
        "Title\nSecond draft",
    )
    .mount(&ollama)
    .await;
    answer(&["You are a writer", "Write a short text"], "First draft")
        .mount(&ollama)
        .await;
    answer(&["You confirm that a text was saved"], "Saved")
        .mount(&ollama)
        .await;

    let spec = load("review_loop.json");
    let base = equivalence_dir().join("review_loop_base");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    for file in ["draft_writer.json", "draft_reviewer.json"] {
        std::fs::copy(
            workspace_root().join("examples/specs").join(file),
            base.join(file),
        )
        .unwrap();
    }
    let dir = equivalence_dir().join(&spec.name);
    write_crate(&spec, &[], &dir);
    write_test(
        &dir,
        &format!(
            r#"#[test]
fn reviews_like_the_interpreter() {{
    let output = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on({krate}::run_app_with(std::path::Path::new({base:?}), "Autumn".to_owned(), ahornblatt::provisioning::ProvisionOptions::new(std::sync::Arc::new(ahornblatt::config::ProcessEnv)), Default::default()))
        .unwrap();
    assert_eq!(output, "Title\nSecond draft");
}}
"#,
            krate = spec.name,
            base = base.display().to_string(),
        ),
    );

    let uri = ollama.uri();
    tokio::task::spawn_blocking(move || {
        run_generated_tests_with(
            "review_loop.json",
            &dir,
            &["--features", "app"],
            &[("OLLAMA_HOST", uri.as_str())],
        )
    })
    .await
    .unwrap();
}

/// ADR-0135: a tool with a network grant behaves the same in the interpreter (loader) and in a
/// generated app (`provision` + `run_provisioned`): same output, same events, a header from the
/// grant that only the server sees, and the token in no event.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: compiles generated crates with cargo and runs them"]
async fn generated_apps_run_tools_with_a_network_grant_like_the_interpreter() {
    use wiremock::matchers::{body_string_contains, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const TOKEN: &str = "equiv-secret-123";
    let service = MockServer::start().await;
    // The service answers only when the grant's header is there.
    Mock::given(method("GET"))
        .and(path("/status"))
        .and(header("x-api-key", TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_string("all systems go"))
        .mount(&service)
        .await;

    let ollama = MockServer::start().await;
    let reply = |message: serde_json::Value| {
        ResponseTemplate::new(200)
            .set_body_json(serde_json::json!({ "message": message, "done": true }))
    };
    let status_url = format!("{}/status", service.uri());
    // With the tool result: the final answer.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_string_contains("200 all systems go"))
        .respond_with(reply(serde_json::json!({
            "role": "assistant", "content": "The service says: all systems go."
        })))
        .mount(&ollama)
        .await;
    // First request: call the tool.
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(reply(serde_json::json!({
            "role": "assistant", "content": "",
            "tool_calls": [ { "function": { "name": "fetch_status", "arguments": { "url": status_url } } } ]
        })))
        .mount(&ollama)
        .await;

    let spec = load("http_tool.json");
    let artifacts = build_tools(&spec);
    let dir = equivalence_dir().join(&spec.name);
    write_crate(&spec, &artifacts, &dir);
    let spec_file = dir.join("spec.json");
    std::fs::write(&spec_file, spec.to_json()).unwrap();
    let cache = workspace_root().join("target/toolbuild-tests");
    write_test(
        &dir,
        &format!(
            r#"use std::sync::Arc;

{event_log}

#[test]
fn http_tool_like_the_interpreter() {{
    let env: Arc<dyn ahornblatt::config::Env> = Arc::new(ahornblatt::config::MapEnv::new([
        ("EQUIV_TOKEN", {token:?}),
        ("OLLAMA_HOST", {ollama:?}),
    ]));
    let runtime = tokio::runtime::Runtime::new().unwrap();

    let generated_log = Arc::new(EventLog::default());
    let generated = runtime
        .block_on(async {{
            let provisioned = {krate}::provision(
                std::path::Path::new({base:?}),
                ahornblatt::provisioning::ProvisionOptions::new(env.clone()),
            )
            .await?;
            let options = ahornblatt::app::RunOptions {{
                features: vec![generated_log.clone()],
                ..Default::default()
            }};
            {krate}::run_provisioned(&provisioned, "Check the service".to_owned(), options).await
        }})
        .unwrap();

    let interpreted_log = Arc::new(EventLog::default());
    let loader = ahornblatt::loader::AgentLoader::new(ahornblatt::toolbuild::ToolBuilder::new({cache:?}))
        .with_env(env.clone())
        .with_feature(interpreted_log.clone());
    let interpreted = runtime
        .block_on(async {{
            let (_, agent) = loader.load(std::path::Path::new({spec_file:?}), None).await?;
            agent.run("Check the service").await.map_err(|error| error.to_string())
        }})
        .unwrap();

    assert_eq!(generated, "The service says: all systems go.");
    assert_eq!(generated, interpreted);
    let kinds = |log: &EventLog| -> Vec<String> {{
        log.events().as_array().unwrap().iter().map(|event| event["event"].as_str().unwrap().to_owned()).collect()
    }};
    assert_eq!(kinds(&generated_log), kinds(&interpreted_log));
    assert_eq!(generated_log.events(), interpreted_log.events());
    for log in [&generated_log, &interpreted_log] {{
        let text = log.events().to_string();
        assert!(text.contains("200 all systems go"), "{{text}}");
        assert!(!text.contains({token:?}), "the token is in an event: {{text}}");
    }}
}}
"#,
            event_log = include_str!("support/event_log.rs"),
            krate = spec.name,
            base = dir.display().to_string(),
            token = TOKEN,
            ollama = ollama.uri(),
            cache = cache.display().to_string(),
            spec_file = spec_file.display().to_string(),
        ),
    );

    tokio::task::spawn_blocking(move || {
        run_generated_tests_with(
            "http_tool.json",
            &dir,
            // The interpreter side of the test needs the loader of the facade.
            &[
                "--features",
                "app,ahornblatt/mcp,ahornblatt/builtin,ahornblatt/a2a,ahornblatt/packages",
            ],
            &[],
        )
    })
    .await
    .unwrap();
}
