//! AgentSpec (E13): loading with strategy expansion and semantic validation of the DSL.
//!
//! The data model (types, parsing without expansion, JSON schema, read-only helpers) lives in
//! `ahornblatt-spec-model` and is re-exported here, so every path `ahornblatt_spec::…` stays valid
//! (ADR-0108 stage 6). What cannot be an inherent method of a type from another crate –
//! `from_json`, `validate`, `validate_with`, `warnings`, `warnings_with` – is provided by the
//! extension trait [`AgentSpecExt`]; bring it into scope with
//! `use ahornblatt_spec::AgentSpecExt;`.

mod validate;
mod worker;

pub use worker::{Violation, admit, catalog_of, host_covered};

use ahornblatt_graph::Catalogs;
pub use ahornblatt_spec_model::*;
pub use validate::{SpecWarning, ValidationError, ValidationErrorKind};

/// Loading and checking of an [`AgentSpec`]: the methods that need strategy expansion or the
/// validation rules and therefore cannot live in `ahornblatt-spec-model`.
pub trait AgentSpecExt: Sized {
    /// Loads a spec from a JSON string: parses it (see [`AgentSpec::parse`]) and expands the
    /// `strategy` into the graph.
    fn from_json(json: &str) -> Result<Self, SpecError>;

    /// Checks the spec against the built-in catalogs and returns all errors found.
    fn validate(&self) -> Result<(), Vec<ValidationError>>;

    /// Checks the spec against `catalogs` and returns all errors found.
    fn validate_with(&self, catalogs: &Catalogs) -> Result<(), Vec<ValidationError>>;

    /// Errors for `agent` nodes and `for_each` agent bodies whose declared types differ from the
    /// signature (input type, output type) of the sub-agent's own spec; `signatures` maps the
    /// names in `agent_tools` to them. Agents without a signature are not checked (ADR-0101).
    fn check_sub_agent_types(
        &self,
        signatures: &std::collections::BTreeMap<String, (String, String)>,
    ) -> Vec<ValidationError>;

    /// The pieces of code of the graphs (ADR-0102): `code` nodes, `on_code` conditions and edge
    /// transformations, with stable names and the JSON pointer of their code. Meant for
    /// validated specs; pieces with invalid parameters or types are left out.
    fn code_pieces(&self) -> Vec<CodePiece>;

    /// Warnings of the spec against the built-in catalogs; they never fail the validation.
    fn warnings(&self) -> Vec<SpecWarning>;

    /// Warnings of the spec against `catalogs`, in graph order.
    fn warnings_with(&self, catalogs: &Catalogs) -> Vec<SpecWarning>;
}

impl AgentSpecExt for AgentSpec {
    fn from_json(json: &str) -> Result<Self, SpecError> {
        let mut spec = AgentSpec::parse(json)?;
        if let Some(strategy) = &spec.strategy {
            if !spec.graph.nodes.is_empty() || !spec.graph.edges.is_empty() {
                return Err(SpecError::Strategy(
                    "`strategy` and `graph` are mutually exclusive".into(),
                ));
            }
            let expansion = ahornblatt_strategies::expand(strategy).map_err(SpecError::Strategy)?;
            for (name, schema) in expansion.types {
                if spec.types.contains_key(&name) {
                    return Err(SpecError::Strategy(format!(
                        "type '{name}' is reserved for the strategy '{}'",
                        strategy.kind
                    )));
                }
                spec.types.insert(name, schema);
            }
            spec.graph = expansion.graph;
            add_result_report(&mut spec);
            add_goal_step(&mut spec);
        }
        Ok(spec)
    }

    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        validate::validate(self)
    }

    fn validate_with(&self, catalogs: &Catalogs) -> Result<(), Vec<ValidationError>> {
        validate::validate_with(self, catalogs)
    }

    fn check_sub_agent_types(
        &self,
        signatures: &std::collections::BTreeMap<String, (String, String)>,
    ) -> Vec<ValidationError> {
        validate::check_sub_agent_types(self, signatures)
    }

    fn code_pieces(&self) -> Vec<CodePiece> {
        validate::code_pieces(self)
    }

    fn warnings(&self) -> Vec<SpecWarning> {
        validate::warnings(self)
    }

    fn warnings_with(&self, catalogs: &Catalogs) -> Vec<SpecWarning> {
        validate::warnings_with(self, catalogs)
    }
}

/// With `definition.result` the strategy ends with a checked `AgentResult` (ADR-0143 D6, F13.19):
/// every answer goes through the node `report` (`report_result`), the type `AgentResult` is added
/// (a type of that name already there is left for the validation to refuse) and the output of
/// the spec, if it is the default text, becomes that type.
fn add_result_report(spec: &mut AgentSpec) {
    let Some(result) = spec
        .definition
        .as_ref()
        .and_then(|definition| definition.result.clone())
    else {
        return;
    };
    spec.graph = ahornblatt_strategies::report_result(std::mem::take(&mut spec.graph), &result);
    spec.types
        .entry(AGENT_RESULT_TYPE.to_owned())
        .or_insert_with(|| result.agent_result_schema());
    if spec.output == STRING_TYPE {
        spec.output = AGENT_RESULT_TYPE.to_owned();
    }
}

/// Node that gives a strategy the goal of a work order as its text input (ADR-0143 D5).
const GOAL_NODE: &str = "task";

/// A strategy starts with a text request. With a `definition` and a work order (a named input
/// type with a text field `goal`) the model gets the whole work order as its pinned task, and
/// the first user message is its goal: this puts a `get_field goal` step between `start` and the
/// first node of the strategy.
fn add_goal_step(spec: &mut AgentSpec) {
    let has_goal = spec.definition.is_some()
        && spec
            .types
            .get(&spec.input)
            .is_some_and(|schema| schema["properties"]["goal"]["type"] == "string");
    if !has_goal || spec.graph.nodes.iter().any(|node| node.id == GOAL_NODE) {
        return;
    }
    for edge in spec
        .graph
        .edges
        .iter_mut()
        .filter(|edge| edge.from == START)
    {
        edge.from = GOAL_NODE.to_owned();
    }
    spec.graph.edges.insert(
        0,
        ahornblatt_spec_model::EdgeSpec {
            from: START.to_owned(),
            to: GOAL_NODE.to_owned(),
            when: None,
            transform: None,
        },
    );
    spec.graph.nodes.insert(
        0,
        ahornblatt_spec_model::NodeSpec {
            id: GOAL_NODE.to_owned(),
            kind: "get_field".to_owned(),
            params: Some(serde_json::json!({ "type": spec.input, "field": "goal" })),
        },
    );
}
