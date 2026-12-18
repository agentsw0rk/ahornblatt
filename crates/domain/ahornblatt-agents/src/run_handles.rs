//! What a caller brings to a run of generated code (ADR-0119): prices, a budget of its own,
//! the approver, the frame sink, a conversation, attachments and checkpoints. The interpreter
//! gets the same things through its `RunExtras`; generated code takes them as one value and lets
//! [`RunHandles`] apply them to the context and the run lifecycle, so both behave alike.

use std::sync::Arc;

use ahornblatt_graph::{EngineError, NodeData, TypedGraph};
use ahornblatt_llm::PromptExecutor;
use ahornblatt_prompt::{Attachment, LlModel, Prices, Prompt};
use ahornblatt_tools::DynTool;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::approval::{ApprovalAnswer, ApprovalGate, ApprovalPause, ToolApprover, apply_answer};
use crate::checkpoints::{CheckpointStore, ExecutionState};
use crate::events::{OnBehalfOf, TraceParent};
use crate::memory::ChatHistoryStore;
use crate::result_contract::{RESULT_STATUS_KEY, RUN_INPUT_VALUE_KEY, continuation_input};
use crate::run_lifecycle::{AgentRun, RunError};
use crate::{AgentContext, Budget, FrameSink};

/// Why a run could not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// There is no stored checkpoint for the run to resume.
    #[error("no checkpoint for run '{run_id}'")]
    NoCheckpoint {
        /// The run ID that was asked for.
        run_id: String,
    },
    /// The checkpoint store failed.
    #[error("checkpoint store failed: {0}")]
    Checkpoint(String),
    /// A resume without checkpoints to resume from.
    #[error("a resume needs a checkpoint store and a run ID")]
    ResumeWithoutCheckpoints,
    /// A checkpoint run together with a conversation (ADR-0077).
    #[error("checkpoint runs cannot be combined with a conversation")]
    CheckpointConversation,
    /// A fresh run without an input.
    #[error("a run that is not a resume needs an input")]
    MissingInput,
    /// `limits.max_cost` without a price table: costs would be unknown, the limit ineffective.
    #[error("`limits.max_cost` needs a price table (`AHORNBLATT_PRICES`, CLI `--prices`)")]
    CostLimitWithoutPrices,
    /// A continuation of a run that did not end `blocked` (ADR-0143 D8).
    #[error("run '{run_id}' did not end blocked, so it cannot be continued with a decision")]
    NotBlocked {
        /// The run ID that was asked for.
        run_id: String,
    },
    /// The input of a continuation cannot be built from the run's input and the decision.
    #[error("{0}")]
    Continuation(String),
    /// The decision does not fit the paused run (ADR-0149).
    #[error("{0}")]
    Approval(String),
    /// The input cannot be converted to JSON.
    #[error("input cannot be converted: {0}")]
    Input(#[source] serde_json::Error),
}

/// The handles of one run of generated code; the default is a plain run.
#[derive(Clone, Default)]
pub struct RunHandles {
    /// Price table: events carry the cost, `max_cost` can be checked (ADR-0071).
    pub prices: Option<Arc<Prices>>,
    /// The caller's limits; each field set here wins over the spec's `limits` (ADR-0072).
    pub budget: Option<Budget>,
    /// Receives the frames of streaming nodes (ADR-0023).
    pub frame_sink: Option<FrameSink>,
    /// Decides on approval-required tools; without one they are refused (ADR-0061).
    pub approver: Option<ToolApprover>,
    /// The conversation to continue: store and ID (ADR-0060).
    pub conversation: Option<(Arc<dyn ChatHistoryStore>, String)>,
    /// Attachments to the input (ADR-0081).
    pub attachments: Vec<Attachment>,
    /// Checkpoints of the run: store and run ID (ADR-0020).
    pub checkpoints: Option<(Arc<dyn CheckpointStore>, String)>,
    /// Continue the run of `checkpoints` instead of starting a new one (ADR-0034).
    pub resume: bool,
    /// Continue the run of `checkpoints` that ended `blocked` with this decision (ADR-0143 D8):
    /// its context is restored, but the graph starts again from `start` with the input of
    /// [`RunHandles::continuation_input`].
    pub continue_with: Option<String>,
    /// The decision that continues a run paused at tool calls that need an approval (ADR-0149):
    /// it is written into the checkpoint of `checkpoints` and the run resumes at its node.
    pub approval: Option<ApprovalAnswer>,
    /// The SPIFFE ID of the calling workload, reported as `caller` in `agent_starting`
    /// (ADR-0109).
    pub caller: Option<String>,
    /// The trace context the caller sent, reported as `trace_parent` in `agent_starting`
    /// (ADR-0123).
    pub trace_parent: Option<TraceParent>,
    /// The person the run acts for, reported as `on_behalf_of` in `agent_starting` (ADR-0111).
    pub on_behalf_of: Option<OnBehalfOf>,
    /// Tools of this run only, like `RunExtras.tools` of the interpreter: those looked up per run,
    /// such as the tools of an `"*"` MCP server (ADR-0147 Q27). Their names are unknown when the
    /// code is generated; they replace same-named tools of the agent.
    pub tools: Vec<Arc<dyn DynTool>>,
}

/// The caller's budget over the limits of the spec, field by field (what the interpreter does
/// for `with_budget` and `limits`); `None` when nothing is limited.
pub fn merged_budget(caller: Option<Budget>, spec: Budget) -> Option<Budget> {
    let caller = caller.unwrap_or_default();
    let budget = Budget {
        max_tokens: caller.max_tokens.or(spec.max_tokens),
        max_cost: caller.max_cost.or(spec.max_cost),
        max_tool_calls: caller.max_tool_calls.or(spec.max_tool_calls),
        max_prompt_tokens: caller.max_prompt_tokens.or(spec.max_prompt_tokens),
    };
    (budget != Budget::default()).then_some(budget)
}

impl RunHandles {
    /// The state to resume from, when this is a resume; `None` for a new run.
    pub async fn resume_state(&self) -> Result<Option<ExecutionState>, StartError> {
        if self.conversation.is_some() && self.checkpoints.is_some() {
            return Err(StartError::CheckpointConversation);
        }
        if !self.resume && self.continue_with.is_none() && self.approval.is_none() {
            return Ok(None);
        }
        let Some((store, run_id)) = &self.checkpoints else {
            return Err(StartError::ResumeWithoutCheckpoints);
        };
        let mut state = store
            .load(run_id)
            .await
            .map_err(|error| StartError::Checkpoint(error.to_string()))?
            .ok_or_else(|| StartError::NoCheckpoint {
                run_id: run_id.clone(),
            })?;
        if self.continue_with.is_some()
            && state
                .context
                .storage
                .get(RESULT_STATUS_KEY)
                .and_then(Value::as_str)
                != Some("blocked")
        {
            return Err(StartError::NotBlocked {
                run_id: run_id.clone(),
            });
        }
        if let Some(answer) = &self.approval {
            apply_answer(&mut state.context.storage, run_id, answer)
                .map_err(StartError::Approval)?;
        }
        Ok(Some(state))
    }

    /// The input of a continuation (ADR-0143 D8): the original input of the run in `state` with
    /// the decision; `None` when this is not a continuation. Generated code takes it over the
    /// input it was given.
    pub fn continuation_input<I: DeserializeOwned>(
        &self,
        state: Option<&ExecutionState>,
    ) -> Result<Option<I>, StartError> {
        let (Some(decision), Some(state)) = (&self.continue_with, state) else {
            return Ok(None);
        };
        let original = state
            .context
            .storage
            .get(RUN_INPUT_VALUE_KEY)
            .cloned()
            .unwrap_or_default();
        let input = continuation_input(&original, decision).map_err(StartError::Continuation)?;
        serde_json::from_value(input)
            .map(Some)
            .map_err(|error| StartError::Continuation(format!("the continued input: {error}")))
    }

    /// The state that [`RunHandles::start`] and [`RunHandles::run_graph`] resume from: the
    /// restored `state` of a resume, nothing for a continuation (its graph starts again).
    pub fn resumed_state(&self, state: Option<ExecutionState>) -> Option<ExecutionState> {
        state.filter(|_| self.continue_with.is_none())
    }

    /// The context of the run: new, or restored from `state` when resuming. It has the prices,
    /// the budget (the caller's over `limits` of the spec), the frame sink, the tools of the run and – for the tools
    /// in `approval_tools` – the approval gate with the run's approver. The caller adds tools,
    /// features and the decider. `limits.max_cost` without prices is an error, as when the
    /// interpreter loads such a spec.
    pub fn context(
        &self,
        executor: Arc<PromptExecutor>,
        model: LlModel,
        prompt: Prompt,
        state: Option<&ExecutionState>,
        limits: Budget,
        approval_tools: &[&str],
    ) -> Result<AgentContext, StartError> {
        let budget = merged_budget(self.budget, limits);
        if budget.is_some_and(|budget| budget.max_cost.is_some()) && self.prices.is_none() {
            return Err(StartError::CostLimitWithoutPrices);
        }
        let mut ctx = match state {
            Some(state) => AgentContext::restore(executor, state.context.clone()),
            None => AgentContext::new(executor, model, prompt),
        };
        // Sub-agents of a flow run with the approver of this run (ADR-0101).
        if let Some(approver) = &self.approver {
            ctx = ctx.with_run_handle(Arc::new(approver.clone()));
        }
        if let Some(prices) = &self.prices {
            ctx = ctx.with_prices(Arc::clone(prices));
        }
        if let Some(budget) = budget {
            ctx = ctx.with_budget(budget);
        }
        if let Some(sink) = &self.frame_sink {
            ctx = ctx.with_frame_sink(Arc::clone(sink));
        }
        ctx = ctx.with_run_tools(self.tools.clone());
        if !approval_tools.is_empty() {
            let tools: Vec<String> = approval_tools
                .iter()
                .map(|tool| (*tool).to_owned())
                .collect();
            // Checkpoints and no approver: the run waits for a decision (ADR-0149).
            let pause = (self.approver.is_none() && self.checkpoints.is_some())
                .then(|| Arc::new(ApprovalPause::new(tools.clone())));
            if let Some(pause) = &pause {
                ctx = ctx.with_approval_pause(Arc::clone(pause));
            }
            ctx.intercept(Arc::new(ApprovalGate {
                tools,
                approver: self.approver.clone(),
                pause,
            }));
        }
        Ok(ctx)
    }

    /// The lifecycle of the run with conversation, attachments and checkpoints. A resume takes
    /// the input of the checkpoint and skips what is already part of it.
    pub fn start<I: Serialize>(
        &self,
        input: Option<&I>,
        state: Option<&ExecutionState>,
    ) -> Result<AgentRun, StartError> {
        let value = match (state, input) {
            (Some(state), _) => state.checkpoint.input.clone(),
            (None, Some(input)) => serde_json::to_value(input).map_err(StartError::Input)?,
            (None, None) => return Err(StartError::MissingInput),
        };
        let mut run = AgentRun::new(value)
            .with_caller(self.caller.clone())
            .with_trace_parent(self.trace_parent.clone())
            .with_on_behalf_of(self.on_behalf_of.clone());
        if let Some((store, run_id)) = &self.checkpoints {
            run = run.with_checkpoints(Arc::clone(store), run_id);
        }
        if state.is_some() {
            return Ok(run.resumed());
        }
        if self.continue_with.is_some() {
            return Ok(run.continued());
        }
        if let Some((store, id)) = &self.conversation {
            run = run.with_conversation(Arc::clone(store), id);
        }
        Ok(run.with_attachments(self.attachments.clone()))
    }

    /// Runs `graph` in the lifecycle `run`: from `input`, or from the checkpoint in `state`.
    pub async fn run_graph<I, O>(
        run: AgentRun,
        ctx: &mut AgentContext,
        graph: TypedGraph<AgentContext, I, O>,
        input: Option<I>,
        state: Option<ExecutionState>,
    ) -> Result<O, RunError>
    where
        I: NodeData,
        O: NodeData,
    {
        run.run(ctx, move |ctx, observer| {
            Box::pin(async move {
                match (state, input) {
                    (Some(state), _) => graph.resume(ctx, state.checkpoint, observer).await,
                    (None, Some(input)) => graph.run_observed(ctx, input, observer).await,
                    (None, None) => Err(EngineError::InvalidData(serde::de::Error::custom(
                        "the run has no input",
                    ))),
                }
            })
        })
        .await
    }
}
