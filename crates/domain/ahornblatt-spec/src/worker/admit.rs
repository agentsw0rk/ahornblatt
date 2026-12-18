//! The admission check (ADR-0142): a task spec may only narrow the envelope of the worker.

use std::sync::OnceLock;

use ahornblatt_spec_model::{
    AgentSpec, BuiltinGroup, GitSpec, NetworkGrantSpec, ToolPackageSpec, VersionRange,
    WorkerEnvelope, escape_pointer_token, group_name, host_matches, placeholder_names,
};
use serde_json::Value;

use super::rules::{ALLOWED_CONDITION_KINDS, Class, Flag, class, node_kind_class};
use super::schema;
use super::{Violation, flag_allowed};
use crate::AgentSpecExt;

fn spec_schema() -> &'static Value {
    static SCHEMA: OnceLock<Value> = OnceLock::new();
    SCHEMA.get_or_init(AgentSpec::json_schema)
}

/// Checks `spec` against `envelope`. On success the returned spec is the task's spec with its
/// limits clamped to the envelope (`min`); on failure every violation is listed, each with the
/// JSON pointer of the place to change. The check is pure: it reads no file and no network and
/// verifies no signature (per-task packages are fetched and verified by the worker, stage 4).
///
/// Anything the envelope does not name is refused; a field of the spec without an entry in the
/// rule table is refused too (`rules::class`).
pub fn admit(envelope: &WorkerEnvelope, spec: &AgentSpec) -> Result<AgentSpec, Vec<Violation>> {
    let mut check = Check {
        envelope,
        spec,
        violations: Vec::new(),
    };
    check.size();
    check.fields();
    check.models();
    check.grants();
    check.packages();
    check.skills();
    check.mcp_servers();
    check.agent_tools();
    check.builtin_tools();
    check.self_tools();
    check.graphs();
    check.variables();
    check.validation();
    let mut violations = check.violations;
    if !violations.is_empty() {
        violations.sort_by(|a, b| (&a.pointer, &a.message).cmp(&(&b.pointer, &b.message)));
        violations.dedup();
        return Err(violations);
    }
    let mut admitted = spec.clone();
    admitted.limits = clamp_limits(envelope, spec);
    Ok(admitted)
}

/// The limits of the task as `min(task, envelope)`; a limit only the envelope has is set.
fn clamp_limits(
    envelope: &WorkerEnvelope,
    spec: &AgentSpec,
) -> Option<ahornblatt_spec_model::LimitsSpec> {
    let ceiling = &envelope.limits;
    let task = spec
        .limits
        .clone()
        .unwrap_or(ahornblatt_spec_model::LimitsSpec {
            max_steps: None,
            max_tool_calls: None,
            max_tokens: None,
            max_cost: None,
            max_prompt_tokens: None,
        });
    fn min_of<T: PartialOrd + Copy>(task: Option<T>, ceiling: Option<T>) -> Option<T> {
        match (task, ceiling) {
            (Some(a), Some(b)) => Some(if b < a { b } else { a }),
            (a, b) => a.or(b),
        }
    }
    let clamped = ahornblatt_spec_model::LimitsSpec {
        max_steps: min_of(task.max_steps, ceiling.max_steps.map(|v| v as usize)),
        max_tool_calls: min_of(task.max_tool_calls, ceiling.max_tool_calls),
        max_tokens: min_of(task.max_tokens, ceiling.max_tokens),
        max_cost: min_of(task.max_cost, ceiling.max_cost),
        max_prompt_tokens: min_of(task.max_prompt_tokens, ceiling.max_prompt_tokens),
    };
    let empty = clamped.max_steps.is_none()
        && clamped.max_tool_calls.is_none()
        && clamped.max_tokens.is_none()
        && clamped.max_cost.is_none()
        && clamped.max_prompt_tokens.is_none();
    if empty && spec.limits.is_none() {
        None
    } else {
        Some(clamped)
    }
}

pub(super) struct Check<'a> {
    envelope: &'a WorkerEnvelope,
    spec: &'a AgentSpec,
    violations: Vec<Violation>,
}

#[cfg(test)]
impl<'a> Check<'a> {
    pub(super) fn new(envelope: &'a WorkerEnvelope, spec: &'a AgentSpec) -> Self {
        Self {
            envelope,
            spec,
            violations: Vec::new(),
        }
    }

    pub(super) fn into_violations(self) -> Vec<Violation> {
        self.violations
    }
}

/// Whether a property value counts as set (a refused `false` or empty list is not a use).
fn is_set(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => true,
    }
}

/// The host of an `http(s)` URL, lower case, without user info and port.
fn url_host(url: &str) -> Option<(&str, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let host = if authority.starts_with('[') {
        authority.split(']').next()?.trim_start_matches('[')
    } else {
        authority.split(':').next()?
    };
    (!host.is_empty()).then(|| (scheme, host.to_ascii_lowercase()))
}

/// Whether the envelope host list covers `pattern` (an exact host or `*.domain`).
pub fn host_covered(hosts: &[String], pattern: &str) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    hosts.iter().any(|allowed| {
        let allowed = allowed.trim().to_ascii_lowercase();
        if allowed == pattern {
            return true;
        }
        match pattern.strip_prefix("*.") {
            None => host_matches(&allowed, &pattern),
            Some(domain) => allowed
                .strip_prefix("*.")
                .is_some_and(|base| domain.ends_with(&format!(".{base}"))),
        }
    })
}

/// The catalog a per-task package entry of a task spec comes from: `None` for an entry that is
/// one of the envelope's own `tool_packages` (locked at start) and for a repository that no
/// catalog names. The worker resolves exactly the entries for which this is `Some` (ADR-0142 D5).
pub fn catalog_of<'a>(
    envelope: &'a WorkerEnvelope,
    entry: &ToolPackageSpec,
) -> Option<&'a ahornblatt_spec_model::PackageCatalog> {
    if envelope
        .tool_packages
        .iter()
        .any(|locked| same_source(locked, entry))
    {
        return None;
    }
    let wanted = normalize_git(entry.git.as_deref()?);
    envelope
        .package_catalogs
        .iter()
        .find(|catalog| normalize_git(&catalog.git) == wanted)
}

fn normalize_git(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    url.strip_suffix(".git").unwrap_or(url).to_ascii_lowercase()
}

impl Check<'_> {
    fn add(&mut self, pointer: impl Into<String>, message: impl Into<String>) {
        self.violations.push(Violation {
            pointer: pointer.into(),
            message: message.into(),
        });
    }

    /// Whole serialized size.
    fn size(&mut self) {
        // What the caller wrote: a strategy counts, the graph it expanded to does not.
        let mut written = self.spec.clone();
        if written.strategy.is_some() {
            written.graph = Default::default();
        }
        let size = serde_json::to_string(&written).map_or(0, |json| json.len()) as u64;
        if size > self.envelope.max_spec_bytes {
            self.add(
                "",
                format!(
                    "the spec is {size} bytes; this worker accepts at most {} (max_spec_bytes); shorten the prompts and types or split the task",
                    self.envelope.max_spec_bytes
                ),
            );
        }
    }

    /// The table-driven rules: every property that is present gets its class; refused ones and
    /// properties without an entry are violations.
    fn fields(&mut self) {
        let Ok(document) = serde_json::to_value(self.spec) else {
            return;
        };
        self.fields_in(spec_schema(), &document);
    }

    /// `fields` for any schema and document (the tests hand in a schema that is ahead of the
    /// rule table).
    pub(super) fn fields_in(&mut self, schema: &Value, document: &Value) {
        for seen in schema::present(schema, document) {
            match class(&seen.key) {
                None => self.add(
                    seen.pointer.clone(),
                    format!(
                        "`{}` has no admission rule for workers and is refused by default; remove it",
                        seen.key
                    ),
                ),
                Some(Class::Refuse(reason)) if is_set(seen.value) => {
                    self.add(seen.pointer.clone(), (*reason).to_owned());
                }
                Some(Class::Unless(flag, reason))
                    if is_set(seen.value) && !flag_allowed(self.envelope, *flag) =>
                {
                    self.add(seen.pointer.clone(), (*reason).to_owned());
                }
                _ => {}
            }
        }
    }

    // ---- models ----

    fn check_model(&mut self, pointer: &str, provider: &str, id: &str) {
        if !self.envelope.allows_model(provider, id) {
            let allowed = if self.envelope.models.is_empty() {
                "the envelope allows no model".to_owned()
            } else {
                format!("allowed: {}", self.envelope.models.join(", "))
            };
            self.add(
                pointer,
                format!(
                    "model '{provider}:{id}' is not allowed by the envelope ({allowed}); use one of the allowed models"
                ),
            );
        }
    }

    fn check_model_spec(
        &mut self,
        base: &str,
        provider: &str,
        id: &str,
        fallbacks: &[(String, String)],
    ) {
        self.check_model(base, provider, id);
        for (index, (provider, id)) in fallbacks.iter().enumerate() {
            self.check_model(&format!("{base}/fallbacks/{index}"), provider, id);
        }
    }

    fn models(&mut self) {
        let spec = self.spec;
        let fallbacks = |model: &ahornblatt_spec_model::ModelSpec| -> Vec<(String, String)> {
            model
                .fallbacks
                .iter()
                .map(|f| (f.provider.clone(), f.id.clone()))
                .collect()
        };
        self.check_model_spec(
            "/model",
            &spec.model.provider,
            &spec.model.id,
            &fallbacks(&spec.model),
        );
        for (index, entry) in spec.model.allowed.iter().flatten().enumerate() {
            if let Some((provider, id)) = ahornblatt_spec_model::split_model(entry) {
                self.check_model(&format!("/model/allowed/{index}"), provider, id);
            }
        }
        for (name, subgraph) in &spec.subgraphs {
            if let Some(model) = &subgraph.model {
                let base = format!("/subgraphs/{}/model", escape_pointer_token(name));
                self.check_model_spec(&base, &model.provider, &model.id, &fallbacks(model));
            }
        }
        for (base, graph) in graph_list(spec) {
            for (index, node) in graph.nodes.iter().enumerate() {
                let Some(params) = node.params.as_ref() else {
                    continue;
                };
                let text = |value: &Value, key: &str| {
                    value.get(key).and_then(Value::as_str).map(str::to_owned)
                };
                let pointer = format!("{base}/nodes/{index}/params");
                match node.kind.as_str() {
                    "set_model" | "llm_moderate" => {
                        if let (Some(provider), Some(id)) =
                            (text(params, "provider"), text(params, "id"))
                        {
                            let fallbacks: Vec<(String, String)> = params
                                .get("fallbacks")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                                .filter_map(|f| Some((text(f, "provider")?, text(f, "id")?)))
                                .collect();
                            self.check_model_spec(&pointer, &provider, &id, &fallbacks);
                        }
                    }
                    "decide" if text(params, "decider").as_deref() != Some("system_one") => {
                        if let Some(model) = text(params, "model")
                            && let Some((provider, id)) = ahornblatt_spec_model::split_model(&model)
                        {
                            self.check_model(&format!("{pointer}/model"), provider, id);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // ---- network grants ----

    fn check_grant(&mut self, pointer: &str, grant: &NetworkGrantSpec) {
        for (index, host) in grant.allowed_hosts.iter().enumerate() {
            if !host_covered(&self.envelope.network.allowed_hosts, host) {
                self.add(
                    format!("{pointer}/allowed_hosts/{index}"),
                    format!(
                        "host '{host}' is outside the envelope's network.allowed_hosts ({}); grant only hosts the envelope allows",
                        self.envelope.network.allowed_hosts.join(", ")
                    ),
                );
            }
        }
    }

    fn grants(&mut self) {
        let spec = self.spec;
        for (index, tool) in spec.tools.iter().enumerate() {
            if let Some(grant) = &tool.network {
                self.check_grant(&format!("/tools/{index}/network"), grant);
            }
        }
    }

    // ---- tool packages and skills ----

    fn catalog_for(&self, git: &str) -> Option<&ahornblatt_spec_model::PackageCatalog> {
        let wanted = normalize_git(git);
        self.envelope
            .package_catalogs
            .iter()
            .find(|catalog| normalize_git(&catalog.git) == wanted)
    }

    fn packages(&mut self) {
        let spec = self.spec;
        for (index, entry) in spec.tool_packages.iter().enumerate() {
            let base = format!("/tool_packages/{index}");
            for (tool, grant) in &entry.network {
                self.check_grant(
                    &format!("{base}/network/{}", escape_pointer_token(tool)),
                    grant,
                );
            }
            if self
                .envelope
                .tool_packages
                .iter()
                .any(|locked| same_source(locked, entry))
            {
                continue;
            }
            let Some(git) = entry.git.as_deref() else {
                self.add(
                    &base,
                    "this package is neither one of the envelope's locked tool_packages nor from a package catalog; use an entry of the envelope or a `git` + `path` + `tag` reference into one of its catalogs",
                );
                continue;
            };
            let catalog = self.catalog_for(git).cloned();
            let Some(catalog) = catalog else {
                self.add(
                    format!("{base}/git"),
                    "this repository is not one of the envelope's package_catalogs; use a locked package of the envelope or a catalog repository",
                );
                continue;
            };
            if entry.rev.is_some() || entry.branch.is_some() || entry.tag.is_none() {
                self.add(
                    format!("{base}/tag"),
                    "per-task packages must be pinned by a signed `tag` (`<package>-vX.Y.Z`); remove `rev`/`branch` and set `tag`",
                );
                continue;
            }
            let tag = entry.tag.as_deref().unwrap_or_default();
            let Some((name, version)) = tag.rsplit_once("-v") else {
                self.add(
                    format!("{base}/tag"),
                    format!("tag '{tag}' does not look like `<package>-vX.Y.Z`; use the package's release tag"),
                );
                continue;
            };
            let folder = entry
                .path
                .as_deref()
                .map(|path| path.trim_matches('/'))
                .and_then(|path| path.rsplit('/').next())
                .unwrap_or_default();
            if folder != name {
                self.add(
                    format!("{base}/path"),
                    format!(
                        "`path` must be the folder of the package '{name}' named by the tag (its last segment is '{folder}')"
                    ),
                );
            }
            if let Some(packages) = &catalog.packages {
                match packages.get(name) {
                    None => self.add(
                        format!("{base}/tag"),
                        format!(
                            "package '{name}' is not in the catalog's allow-list ({}); use one of those packages",
                            packages.keys().cloned().collect::<Vec<_>>().join(", ")
                        ),
                    ),
                    Some(range) => {
                        let allowed = VersionRange::parse(range)
                            .is_ok_and(|range| range.matches(version));
                        if !allowed {
                            self.add(
                                format!("{base}/tag"),
                                format!(
                                    "version {version} of '{name}' is outside the allowed range '{range}'; use a tag inside it"
                                ),
                            );
                        }
                    }
                }
            }
        }
    }

    fn skills(&mut self) {
        let spec = self.spec;
        for (index, entry) in spec.skills.iter().enumerate() {
            let base = format!("/skills/{index}");
            // `dir` is refused by the table (SkillSourceSpec.dir).
            let Some(git) = entry.git.as_deref() else {
                continue;
            };
            if self.catalog_for(git).is_none() {
                self.add(
                    format!("{base}/git"),
                    "this repository is not one of the envelope's package_catalogs; use a catalog repository",
                );
            } else if entry.tag.is_none() || entry.rev.is_some() || entry.branch.is_some() {
                self.add(
                    format!("{base}/tag"),
                    "skills from a catalog must be pinned by a signed `tag`; remove `rev`/`branch` and set `tag`",
                );
            }
        }
    }

    // ---- MCP, sub-agents, built-in tools ----

    fn mcp_servers(&mut self) {
        let spec = self.spec;
        for (name, server) in &spec.mcp_servers {
            let base = format!("/mcp_servers/{}", escape_pointer_token(name));
            if server.command.is_some() && !self.envelope.allow.mcp_stdio {
                self.add(
                    format!("{base}/command"),
                    "a stdio MCP server starts a local process; use an HTTP `url` server or ask the operator for allow.mcp_stdio",
                );
            }
            let Some(url) = server.url.as_deref() else {
                continue;
            };
            match url_host(url) {
                Some((scheme, host)) if !host.contains("${") => {
                    if scheme != "https" {
                        self.add(
                            format!("{base}/url"),
                            "an MCP server of a task must be reached with `https://`",
                        );
                    }
                    if !host_covered(&self.envelope.network.allowed_hosts, &host) {
                        self.add(
                            format!("{base}/url"),
                            format!(
                                "host '{host}' is outside the envelope's network.allowed_hosts ({}); use an allowed host",
                                self.envelope.network.allowed_hosts.join(", ")
                            ),
                        );
                    }
                }
                _ => self.add(
                    format!("{base}/url"),
                    "the host of the URL must be written out (no `${VAR}` in the host) so that it can be checked against network.allowed_hosts",
                ),
            }
        }
    }

    fn agent_tools(&mut self) {
        let spec = self.spec;
        for (name, tool) in &spec.agent_tools {
            if let Some(url) = tool.url.as_deref()
                && !self.envelope.agent_tools.iter().any(|target| target == url)
            {
                self.add(
                    format!("/agent_tools/{}/url", escape_pointer_token(name)),
                    format!(
                        "'{url}' is not an agent tool target of the envelope ({}); call only the envelope's targets",
                        if self.envelope.agent_tools.is_empty() {
                            "it names none".to_owned()
                        } else {
                            self.envelope.agent_tools.join(", ")
                        }
                    ),
                );
            }
        }
    }

    fn builtin_tools(&mut self) {
        let Some(builtin) = &self.spec.builtin_tools else {
            return;
        };
        for (index, tool) in builtin.tools.iter().enumerate() {
            let Some(group) = BuiltinGroup::of_tool(tool) else {
                continue;
            };
            let pointer = format!("/builtin_tools/tools/{index}");
            let name = group_name(group);
            if group == BuiltinGroup::User {
                self.add(
                    pointer,
                    format!("'{tool}' talks to a user; there is no human at a worker, remove it"),
                );
            } else if !self.envelope.builtin_tools.iter().any(|g| g == name) {
                self.add(
                    pointer,
                    format!(
                        "the tool group '{name}' of '{tool}' is not in the envelope's builtin_tools ({}); use only allowed groups",
                        self.envelope.builtin_tools.join(", ")
                    ),
                );
            } else if group == BuiltinGroup::Command && !self.envelope.allow.command {
                self.add(
                    pointer,
                    "`run_command` needs allow.command in the envelope; remove it",
                );
            }
        }
        if let Some(GitSpec {
            repo_url,
            use_token,
            ..
        }) = &builtin.git
        {
            match url_host(repo_url) {
                Some((_, host)) if host_covered(&self.envelope.network.allowed_hosts, &host) => {}
                _ => self.add(
                    "/builtin_tools/git/repo_url",
                    "the repository host is outside the envelope's network.allowed_hosts; use an allowed host",
                ),
            }
            if *use_token && !self.envelope.credentials.iter().any(|c| c == "GIT_TOKEN") {
                self.add(
                    "/builtin_tools/git/use_token",
                    "GIT_TOKEN is not in the envelope's credentials; set `use_token` to false",
                );
            }
        }
        if let Some(command) = &builtin.command {
            for (index, name) in command.env.iter().flatten().enumerate() {
                if name != "PATH" && !self.envelope.credentials.iter().any(|c| c == name) {
                    self.add(
                        format!("/builtin_tools/command/env/{index}"),
                        format!("'{name}' is not in the envelope's credentials; a task cannot hand it to a program"),
                    );
                }
            }
        }
    }

    fn self_tools(&mut self) {
        let Some(self_tools) = &self.spec.self_tools else {
            return;
        };
        if let Some(grant) = &self_tools.network {
            self.check_grant("/self_tools/network", grant);
        }
        if self.envelope.allow.self_tools && self_tools.confirm {
            self.add(
                "/self_tools/confirm",
                "a new tool needs a human's confirmation and there is no human at a worker; set `confirm` to false",
            );
        }
    }

    // ---- graphs ----

    fn graphs(&mut self) {
        let code_allowed = self.envelope.allow.code;
        let graphs = graph_list(self.spec);
        let mut found = Vec::new();
        for (base, graph) in graphs {
            for (index, node) in graph.nodes.iter().enumerate() {
                let pointer = format!("{base}/nodes/{index}/kind");
                match node_kind_class(&node.kind) {
                    Some(Class::Unless(Flag::Code, _)) if !code_allowed => found.push((
                        pointer,
                        format!(
                            "node kind '{}' runs inline code; the envelope does not allow code (allow.code)",
                            node.kind
                        ),
                    )),
                    Some(_) => {}
                    None => found.push((
                        pointer,
                        format!(
                            "node kind '{}' is not allowed at a worker; use one of the known node kinds",
                            node.kind
                        ),
                    )),
                }
            }
            for (index, edge) in graph.edges.iter().enumerate() {
                if let Some(when) = &edge.when
                    && when.kind == ahornblatt_spec_model::ON_CODE_KIND
                    && !code_allowed
                {
                    found.push((
                        format!("{base}/edges/{index}/when/kind"),
                        "condition 'on_code' runs inline code; the envelope does not allow code (allow.code)".to_owned(),
                    ));
                } else if let Some(when) = &edge.when
                    && when.kind != ahornblatt_spec_model::ON_CODE_KIND
                    && !ALLOWED_CONDITION_KINDS.contains(&when.kind.as_str())
                {
                    found.push((
                        format!("{base}/edges/{index}/when/kind"),
                        format!("condition '{}' is not allowed at a worker", when.kind),
                    ));
                }
            }
        }
        for (pointer, message) in found {
            self.add(pointer, message);
        }
    }

    // ---- ${VAR} ----

    fn variables(&mut self) {
        let Ok(document) = serde_json::to_value(self.spec) else {
            return;
        };
        let mut found = Vec::new();
        scan_variables(&document, "", &mut found);
        for (pointer, name) in found {
            if !self.envelope.credentials.contains(&name) {
                self.add(
                    pointer,
                    format!(
                        "`${{{name}}}` is not one of the envelope's credentials; a task can only name the secrets the operator gave the worker"
                    ),
                );
            }
        }
    }

    // ---- the normal validation ----

    fn validation(&mut self) {
        let mut candidate = self.spec.clone();
        // A spec read with `from_json` carries its strategy next to the graph it expanded to.
        if candidate.strategy.is_some() && !candidate.graph.nodes.is_empty() {
            candidate.strategy = None;
        }
        // The worker sets the root of the file tools (the task's temporary directory) itself.
        if let Some(builtin) = candidate.builtin_tools.as_mut()
            && builtin.root.is_none()
        {
            builtin.root = Some("task".into());
        }
        let json = match serde_json::to_string(&candidate) {
            Ok(json) => json,
            Err(error) => {
                self.add("", format!("the spec cannot be written as JSON: {error}"));
                return;
            }
        };
        match AgentSpec::from_json(&json) {
            Err(ahornblatt_spec_model::SpecError::Format { pointer, message }) => {
                self.add(pointer, format!("invalid spec: {message}"));
            }
            Err(error) => self.add("", format!("invalid spec: {error}")),
            Ok(expanded) => {
                if let Err(errors) = expanded.validate() {
                    for error in errors {
                        self.add(error.path, format!("invalid spec: {}", error.kind));
                    }
                }
            }
        }
    }
}

/// The main graph and the subgraphs with the pointer of each.
fn graph_list(spec: &AgentSpec) -> Vec<(String, &ahornblatt_spec_model::GraphSpec)> {
    let mut graphs = vec![("/graph".to_owned(), &spec.graph)];
    for (name, subgraph) in &spec.subgraphs {
        graphs.push((
            format!("/subgraphs/{}/graph", escape_pointer_token(name)),
            &subgraph.graph,
        ));
    }
    graphs
}

fn same_source(a: &ToolPackageSpec, b: &ToolPackageSpec) -> bool {
    a.oci == b.oci
        && a.git == b.git
        && a.path == b.path
        && a.rev == b.rev
        && a.tag == b.tag
        && a.branch == b.branch
}

/// Every `${NAME}` in a string value of the document, with the pointer of the value.
fn scan_variables(value: &Value, pointer: &str, out: &mut Vec<(String, String)>) {
    match value {
        Value::String(text) => {
            for name in placeholder_names(text) {
                out.push((pointer.to_owned(), name.to_owned()));
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                scan_variables(item, &format!("{pointer}/{index}"), out);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                scan_variables(
                    item,
                    &format!("{pointer}/{}", escape_pointer_token(key)),
                    out,
                );
            }
        }
        _ => {}
    }
}
