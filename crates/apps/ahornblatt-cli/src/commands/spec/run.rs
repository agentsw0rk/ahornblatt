//! `ahornblatt spec run` and `spec resume`: one run of the agent, fresh or from a checkpoint.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ahornblatt_agents::FrameSink;
use ahornblatt_agents::checkpoints::CheckpointStore;
use ahornblatt_agents::memory::{ChatHistoryStore, conversation_key};
use ahornblatt_host::checkpoints::FileCheckpointStore;
use ahornblatt_host::memory::FileChatHistoryStore;
use ahornblatt_host::otel::OtelTracing;
use ahornblatt_interpreter::RunExtras;
use ahornblatt_llm::StreamFrame;
use serde_json::Value;

use super::handles::{console_approver, parse_input};
use super::loader::agent_loader;
use crate::options::{DEFAULT_RUNS, RunOptions, Usage};
use crate::output::{Io, errln, out, outln, report};

/// How a run starts: fresh (optionally with checkpoints) or at the last checkpoint.
pub enum Start {
    Fresh {
        input: String,
        run_id: Option<String>,
        user: Option<String>,
        attachments: Vec<PathBuf>,
    },
    Resume {
        run_id: String,
        user: Option<String>,
    },
    /// A run that paused at tools that need an approval, continued with the decision
    /// (ADR-0149).
    Approve {
        run_id: String,
        answer: ahornblatt_agents::approval::ApprovalAnswer,
        user: Option<String>,
    },
    /// A run that ended `blocked`, continued with a decision (ADR-0143).
    Continue {
        run_id: String,
        decision: String,
        user: Option<String>,
    },
}

/// `ahornblatt spec run <file> <input> [--run-id <id>]` and
/// `ahornblatt spec resume <file> --run-id <id>`.
pub fn run(io: &Io, file: &Path, start: Start, options: &RunOptions) -> ExitCode {
    let usage = match &start {
        Start::Fresh { run_id, .. } => Usage::Run {
            checkpointed: run_id.is_some(),
        },
        Start::Resume { .. } => Usage::Resume,
        Start::Continue { .. } | Start::Approve { .. } => Usage::Run { checkpointed: true },
    };
    if let Err(error) = options.check_effect(usage) {
        return report(io, Err(error));
    }
    let tracing = match options
        .otel
        .then(|| {
            OtelTracing::init_with(
                None,
                &ahornblatt_host::config::TelemetryConfig::from_env(
                    &ahornblatt_host::config::ProcessEnv,
                ),
            )
        })
        .transpose()
    {
        Ok(tracing) => tracing,
        Err(error) => return report(io, Err(error)),
    };
    let result = run_agent(io, file, start, options, tracing.as_ref());
    // Send open spans even after errors.
    let flushed = tracing.map_or(Ok(()), OtelTracing::shutdown);
    report(io, result.and(flushed))
}

/// Runs the spec `file`; with `tracing` every agent reports its spans.
fn run_agent(
    io: &Io,
    file: &Path,
    start: Start,
    options: &RunOptions,
    tracing: Option<&OtelTracing>,
) -> Result<(), String> {
    (|| {
        let fail = |error: &dyn std::fmt::Display| format!("{}: {error}", file.display());
        let runtime = tokio::runtime::Runtime::new().map_err(|error| fail(&error))?;
        // Live output: write text deltas immediately; then the text is not repeated at the end.
        let streamed = Arc::new(AtomicBool::new(false));
        let sink: Option<FrameSink> = options.stream.then(|| {
            let io = io.clone();
            let streamed = Arc::clone(&streamed);
            Arc::new(move |frame: &StreamFrame| {
                if let StreamFrame::TextDelta { text } = frame {
                    out!(io, "{text}");
                    streamed.store(true, Ordering::Relaxed);
                }
            }) as FrameSink
        });
        let (spec, agent, provisioned) =
            runtime.block_on(agent_loader(io, options, tracing)?.load_provisioned(file, sink))?;
        let store: Arc<dyn CheckpointStore> = match &options.runs_db {
            Some(url) => {
                runtime.block_on(ahornblatt_host::checkpoints::sql_checkpoint_store(url))?
            }
            None => Arc::new(FileCheckpointStore::new(options.runs_dir())),
        };
        let fresh_run_id = match &start {
            Start::Fresh { run_id, .. } => Some(run_id.clone()),
            _ => None,
        };
        // The run that a pause at an approval can be continued under (ADR-0149).
        let paused_run_id = match &start {
            Start::Fresh { run_id, .. } => run_id.clone(),
            Start::Resume { run_id, .. }
            | Start::Continue { run_id, .. }
            | Start::Approve { run_id, .. } => Some(run_id.clone()),
        };
        let output = match start {
            Start::Fresh {
                input,
                run_id,
                user,
                attachments,
            } => {
                let input = parse_input(&spec, input)?;
                let attachments = attachments
                    .iter()
                    .map(|file| ahornblatt_host::attachments::from_file(file))
                    .collect::<Result<Vec<_>, _>>()?;
                // The user's memory tools replace those of the shared area (ADR-0059);
                // without memory, `--user` only affects the conversation (ADR-0060).
                if user.is_some() && !provisioned.has_memory() && options.conversation.is_none() {
                    return Err("--user needs a long_term_memory in the spec \
                                or --conversation"
                        .to_owned());
                }
                let base = runtime.block_on(provisioned.run(user.as_deref())?.extras());
                match (run_id, &options.conversation) {
                    (Some(_), Some(_)) => {
                        return Err("--run-id and --conversation cannot be combined".to_owned());
                    }
                    (Some(run_id), None) => {
                        // Checkpoint runs with the same handles as ordinary runs (ADR-0077).
                        let extras = RunExtras {
                            approver: console_approver(&spec),
                            attachments: attachments.clone(),
                            ..base
                        };
                        runtime.block_on(agent.run_checkpointed_with(input, store, &run_id, extras))
                    }
                    (None, Some(conversation)) => {
                        let history: Arc<dyn ChatHistoryStore> = match &options.conversations_db {
                            Some(url) => runtime
                                .block_on(ahornblatt_host::memory::sql_chat_history_store(url))?,
                            None => {
                                Arc::new(FileChatHistoryStore::new(options.conversations_dir()))
                            }
                        };
                        // The conversation belongs to the user (ADR-0060).
                        let key = conversation_key(user.as_deref(), conversation)?;
                        let extras = RunExtras {
                            conversation: Some((history, key)),
                            approver: console_approver(&spec),
                            attachments: attachments.clone(),
                            ..base
                        };
                        runtime.block_on(agent.run_with(input, extras))
                    }
                    (None, None) => {
                        let extras = RunExtras {
                            approver: console_approver(&spec),
                            attachments: attachments.clone(),
                            ..base
                        };
                        runtime.block_on(agent.run_with(input, extras))
                    }
                }
            }
            Start::Resume { run_id, user } => {
                // Tools directory, memory (the user's or the shared area) and approval
                // as at the start (ADR-0077).
                if user.is_some() && !provisioned.has_memory() {
                    return Err("--user needs a long_term_memory in the spec".to_owned());
                }
                let base = runtime.block_on(provisioned.run(user.as_deref())?.extras());
                let extras = RunExtras {
                    approver: console_approver(&spec),
                    ..base
                };
                runtime.block_on(agent.resume_with(store, &run_id, extras))
            }
            Start::Approve {
                run_id,
                answer,
                user,
            } => {
                if user.is_some() && !provisioned.has_memory() {
                    return Err("--user needs a long_term_memory in the spec".to_owned());
                }
                let base = runtime.block_on(provisioned.run(user.as_deref())?.extras());
                let extras = RunExtras {
                    approver: console_approver(&spec),
                    ..base
                };
                runtime.block_on(agent.approve_with(store, &run_id, answer, extras))
            }
            Start::Continue {
                run_id,
                decision,
                user,
            } => {
                if user.is_some() && !provisioned.has_memory() {
                    return Err("--user needs a long_term_memory in the spec".to_owned());
                }
                let base = runtime.block_on(provisioned.run(user.as_deref())?.extras());
                let extras = RunExtras {
                    approver: console_approver(&spec),
                    ..base
                };
                runtime.block_on(agent.continue_with_extras(store, &run_id, &decision, extras))
            }
        }
        .map_err(|error| match (&error, &paused_run_id) {
            (ahornblatt_interpreter::InterpreterError::ApprovalPending(pending), Some(run_id)) => {
                fail(&pause_message(file, run_id, pending, options))
            }
            _ => fail(&error),
        })?;
        if fresh_run_id.is_some() {
            blocked_hint(io, file, &spec, &output, fresh_run_id.flatten(), options);
        }
        match output {
            Value::String(_) if streamed.load(Ordering::Relaxed) => outln!(io),
            Value::String(text) => outln!(io, "{text}"),
            other => outln!(io, "{other:#}"),
        }
        Ok(())
    })()
}

/// The flags that name the checkpoint store of a run, for the command that continues it.
fn store_flags(options: &RunOptions) -> String {
    match (&options.runs_db, &options.runs_dir) {
        (Some(url), _) => format!(" --runs-db {url}"),
        (None, Some(dir)) => format!(" --runs-dir {}", dir.display()),
        (None, None) => String::new(),
    }
}

/// What a run that paused at tools that need an approval tells (ADR-0149): the calls and the
/// command that continues it.
fn pause_message(
    file: &Path,
    run_id: &str,
    pending: &ahornblatt_agents::approval::ApprovalPending,
    options: &RunOptions,
) -> String {
    let calls: Vec<String> = pending
        .calls
        .iter()
        .map(|call| format!("  {} {}", call.tool, call.args))
        .collect();
    format!(
        "the run waits for an approval (run {run_id}):\n{}\nContinue it with:\n  \
         ahornblatt spec run {} --continue-approval {run_id} --approve{store}\n\
         or --reject [--reason \"<text>\"] [--call-id <id>] to refuse",
        calls.join("\n"),
        file.display(),
        store = store_flags(options),
    )
}

/// After a fresh run of an agent with `definition.result` that ended `blocked`: the run ID and
/// the exact command that continues it, or how to get a checkpoint store to be able to
/// (ADR-0143 stage 5).
fn blocked_hint(
    io: &Io,
    file: &Path,
    spec: &ahornblatt_spec::AgentSpec,
    output: &Value,
    run_id: Option<String>,
    options: &RunOptions,
) {
    let has_contract = spec
        .definition
        .as_ref()
        .is_some_and(|definition| definition.result.is_some());
    if !has_contract || output.get("status").and_then(Value::as_str) != Some("blocked") {
        return;
    }
    match run_id {
        Some(run_id) => {
            let store = match (&options.runs_db, &options.runs_dir) {
                (Some(url), _) => format!(" --runs-db {url}"),
                (None, Some(dir)) => format!(" --runs-dir {}", dir.display()),
                (None, None) => String::new(),
            };
            errln!(
                io,
                "blocked: run {run_id} waits for a decision. Continue it with:\n  \
                 ahornblatt spec run {} --continue {run_id} --decision \"<decision>\"{store}",
                file.display()
            );
        }
        None => errln!(
            io,
            "blocked: this run was not checkpointed, so it cannot be continued. Run it again \
             with --run-id <id> (checkpoints in --runs-dir, default {DEFAULT_RUNS}, or \
             --runs-db <url>) to continue it with --continue <id> --decision <text>."
        ),
    }
}
