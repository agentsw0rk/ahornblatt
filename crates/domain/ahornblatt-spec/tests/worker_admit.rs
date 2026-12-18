//! The admission check of workers (ADR-0142 stage 1, F09.12): one allowed and one refused case per
//! rule, pointers, several violations at once, clamping.

use ahornblatt_spec::{AgentSpec, AgentSpecExt, Violation, WorkerEnvelope, admit};
use serde_json::{Value, json};

/// An envelope that allows what the allowed cases need and nothing more.
fn envelope() -> Value {
    json!({
        "models": ["anthropic:claude-sonnet-*", "openai:gpt-5-mini"],
        "builtin_tools": ["think", "todo", "file"],
        "tool_packages": [
            { "git": "https://github.com/acme/pkgs", "path": "fetch", "tag": "fetch-v1.0.0" } ],
        "package_catalogs": [
            { "git": "https://github.com/acme/pkgs", "signers": ["owner-tags"],
              "packages": { "atlassian": "^1", "github": ">=1.0.0, <2.0.0" } } ],
        "network": { "allowed_hosts": ["*.atlassian.net", "api.github.com"] },
        "credentials": ["GITHUB_TOKEN", "ATLASSIAN_API_TOKEN"],
        "agent_tools": ["harness:reviewer"],
        "limits": { "max_cost": 0.5, "max_tokens": 200000, "max_steps": 200, "max_tool_calls": 50 },
        "max_spec_bytes": 20000
    })
}

fn base() -> Value {
    json!({
        "spec_version": 1, "name": "task",
        "model": { "provider": "anthropic", "id": "claude-sonnet-4-5" },
        "strategy": { "kind": "single_run" }
    })
}

/// `base()` with the fields of `patch` set.
fn spec_with(patch: Value) -> Value {
    let mut spec = base();
    for (key, value) in patch.as_object().unwrap() {
        spec[key] = value.clone();
    }
    spec
}

fn envelope_with(patch: Value) -> Value {
    let mut env = envelope();
    for (key, value) in patch.as_object().unwrap() {
        env[key] = value.clone();
    }
    env
}

fn run(envelope: &Value, spec: &Value) -> Result<AgentSpec, Vec<Violation>> {
    let envelope = WorkerEnvelope::parse(&envelope.to_string()).unwrap();
    assert_eq!(envelope.check(), vec![], "the test envelope must be clean");
    let spec = AgentSpec::from_json(&spec.to_string()).unwrap();
    admit(&envelope, &spec)
}

fn pointers(result: Result<AgentSpec, Vec<Violation>>) -> Vec<String> {
    match result {
        Ok(_) => vec![],
        Err(violations) => violations.into_iter().map(|v| v.pointer).collect(),
    }
}

fn allowed(env: Value, spec: Value) {
    if let Err(violations) = run(&env, &spec) {
        panic!(
            "expected the spec to be admitted: {}",
            violations
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
}

fn refused(env: Value, spec: Value, expected: &[&str]) {
    assert_eq!(pointers(run(&env, &spec)), expected, "{spec}");
}

fn code_graph() -> Value {
    json!({
        "nodes": [ { "id": "c", "kind": "code",
                     "params": { "input": "string", "output": "string", "code": "Ok(input)" } } ],
        "edges": [ { "from": "start", "to": "c" }, { "from": "c", "to": "finish" } ]
    })
}

#[test]
fn the_base_spec_is_admitted() {
    allowed(envelope(), base());
}

// ---- models ----

#[test]
fn models_are_matched_against_the_patterns_of_the_envelope() {
    allowed(
        envelope(),
        spec_with(json!({ "model": { "provider": "openai", "id": "gpt-5-mini" } })),
    );
    refused(
        envelope(),
        spec_with(json!({ "model": { "provider": "openai", "id": "gpt-4o" } })),
        &["/model"],
    );
}

#[test]
fn every_fallback_must_match_too() {
    let model = |fallback: Value| {
        json!({ "model": { "provider": "anthropic", "id": "claude-sonnet-4-5",
        "fallbacks": [ { "provider": "openai", "id": "gpt-5-mini" }, fallback ] } })
    };
    allowed(
        envelope(),
        spec_with(model(
            json!({ "provider": "anthropic", "id": "claude-sonnet-4" }),
        )),
    );
    refused(
        envelope(),
        spec_with(model(json!({ "provider": "ollama", "id": "x" }))),
        &["/model/fallbacks/1"],
    );
}

#[test]
fn models_of_subgraphs_and_nodes_are_checked() {
    let graph = json!({
        "nodes": [
            { "id": "sw", "kind": "set_model",
              "params": { "provider": "ollama", "id": "m", "value": "string",
                          "fallbacks": [ { "provider": "openai", "id": "gpt-4" } ] } },
            { "id": "d", "kind": "decide",
              "params": { "value": "string", "kind": "yes_no", "question": "ok?", "model": "ollama/m" } },
            { "id": "call", "kind": "llm_request" }
        ],
        "edges": [ { "from": "start", "to": "sw" }, { "from": "sw", "to": "d" },
                   { "from": "d", "to": "call" },
                   { "from": "call", "to": "finish", "when": { "kind": "on_assistant_message" } } ]
    });
    let spec = json!({
        "spec_version": 1, "name": "t", "model": { "provider": "anthropic", "id": "claude-sonnet-4-5" },
        "subgraphs": { "side": { "model": { "provider": "ollama", "id": "m" },
            "graph": { "nodes": [ { "id": "c", "kind": "llm_request" } ],
                       "edges": [ { "from": "start", "to": "c" },
                                  { "from": "c", "to": "finish", "when": { "kind": "on_assistant_message" } } ] } } },
        "graph": graph
    });
    // The graph is not a valid flow (the test only needs the models), so the normal validation
    // adds its own findings; the model violations must all be there.
    let got = pointers(run(&envelope(), &spec));
    for expected in [
        "/graph/nodes/0/params",
        "/graph/nodes/0/params/fallbacks/0",
        "/graph/nodes/1/params/model",
        "/subgraphs/side/model",
    ] {
        assert!(
            got.contains(&expected.to_owned()),
            "{expected} missing in {got:?}"
        );
    }
}

#[test]
fn the_models_a_caller_may_pick_are_checked_as_well() {
    let model = |entry: &str| json!({ "model": { "provider": "anthropic", "id": "claude-sonnet-4-5", "allowed": [entry] } });
    allowed(envelope(), spec_with(model("openai/gpt-5-mini")));
    refused(
        envelope(),
        spec_with(model("openai/gpt-4o")),
        &["/model/allowed/0"],
    );
}

// ---- tools and packages ----

fn inline_tool(host: &str) -> Value {
    json!({ "tools": [ { "name": "echo", "description": "d", "args": { "type": "object" },
        "code": "Ok(String::new())", "network": { "allowed_hosts": [host] } } ] })
}

#[test]
fn inline_tool_code_needs_allow_code_and_its_grant_stays_inside_the_hosts() {
    refused(
        envelope(),
        spec_with(inline_tool("api.github.com")),
        &["/tools"],
    );
    let env = envelope_with(json!({ "allow": { "code": true } }));
    allowed(env.clone(), spec_with(inline_tool("api.github.com")));
    refused(
        env,
        spec_with(inline_tool("evil.example.com")),
        &["/tools/0/network/allowed_hosts/0"],
    );
}

fn package(entry: Value) -> Value {
    json!({ "tool_packages": [ entry ] })
}

#[test]
fn a_package_equal_to_an_envelope_entry_is_admitted() {
    let same =
        json!({ "git": "https://github.com/acme/pkgs", "path": "fetch", "tag": "fetch-v1.0.0" });
    allowed(envelope(), spec_with(package(same)));
    let other =
        json!({ "git": "https://github.com/acme/pkgs", "path": "fetch", "tag": "fetch-v1.0.1" });
    refused(
        envelope(),
        spec_with(package(other)),
        &["/tool_packages/0/tag"],
    );
}

#[test]
fn catalog_packages_need_a_tag_inside_the_allow_list() {
    let entry = |path: &str, tag: &str| {
        spec_with(package(
            json!({ "git": "https://github.com/acme/pkgs.git", "path": path, "tag": tag }),
        ))
    };
    allowed(envelope(), entry("atlassian", "atlassian-v1.2.0"));
    allowed(envelope(), entry("tools/github", "github-v1.9.9"));
    refused(
        envelope(),
        entry("atlassian", "atlassian-v2.0.0"),
        &["/tool_packages/0/tag"],
    );
    refused(
        envelope(),
        entry("github", "github-v2.0.0"),
        &["/tool_packages/0/tag"],
    );
    refused(
        envelope(),
        entry("shell", "shell-v1.0.0"),
        &["/tool_packages/0/tag"],
    );
    refused(
        envelope(),
        entry("atlassian", "atlassian-latest"),
        &["/tool_packages/0/tag"],
    );
    refused(
        envelope(),
        entry("jira", "atlassian-v1.0.0"),
        &["/tool_packages/0/path"],
    );
}

#[test]
fn catalog_packages_are_pinned_by_tag_only_and_come_from_a_catalog() {
    let rev = package(
        json!({ "git": "https://github.com/acme/pkgs", "path": "atlassian", "rev": "abcdef1" }),
    );
    refused(envelope(), spec_with(rev), &["/tool_packages/0/tag"]);
    let elsewhere = package(
        json!({ "git": "https://github.com/evil/pkgs", "path": "atlassian", "tag": "atlassian-v1.0.0" }),
    );
    refused(envelope(), spec_with(elsewhere), &["/tool_packages/0/git"]);
    let oci = package(json!({ "oci": "ghcr.io/evil/tools:1" }));
    refused(envelope(), spec_with(oci), &["/tool_packages/0"]);
}

#[test]
fn package_grants_stay_inside_the_hosts() {
    let entry = |host: &str| {
        spec_with(package(
            json!({ "git": "https://github.com/acme/pkgs", "path": "atlassian",
            "tag": "atlassian-v1.0.0", "tools": ["search"],
            "network": { "search": { "allowed_hosts": [host] } } }),
        ))
    };
    allowed(envelope(), entry("acme.atlassian.net"));
    allowed(envelope(), entry("*.atlassian.net"));
    refused(
        envelope(),
        entry("evil.example.com"),
        &["/tool_packages/0/network/search/allowed_hosts/0"],
    );
    refused(
        envelope(),
        entry("*.net"),
        &["/tool_packages/0/network/search/allowed_hosts/0"],
    );
}

#[test]
fn skills_come_from_catalog_repositories_with_a_tag() {
    let skill = |entry: Value| spec_with(json!({ "skills": [ entry ] }));
    allowed(
        envelope(),
        skill(
            json!({ "git": "https://github.com/acme/pkgs", "path": "skills", "tag": "skills-v1.0.0" }),
        ),
    );
    refused(
        envelope(),
        skill(json!({ "dir": "skills" })),
        &["/skills/0/dir"],
    );
    refused(
        envelope(),
        skill(json!({ "git": "https://github.com/evil/s", "tag": "v1" })),
        &["/skills/0/git"],
    );
    refused(
        envelope(),
        skill(json!({ "git": "https://github.com/acme/pkgs", "branch": "main" })),
        &["/skills/0/tag"],
    );
}

// ---- MCP servers and sub-agents ----

#[test]
fn http_mcp_servers_stay_inside_the_hosts() {
    let server = |url: &str| spec_with(json!({ "mcp_servers": { "gh": { "url": url } } }));
    allowed(envelope(), server("https://api.github.com/mcp"));
    refused(
        envelope(),
        server("https://evil.example.com/mcp"),
        &["/mcp_servers/gh/url"],
    );
    refused(
        envelope(),
        server("http://api.github.com/mcp"),
        &["/mcp_servers/gh/url"],
    );
    refused(
        envelope(),
        server("https://${GITHUB_TOKEN}.api.github.com/mcp"),
        &["/mcp_servers/gh/url"],
    );
}

#[test]
fn stdio_mcp_servers_need_allow_mcp_stdio() {
    let spec =
        spec_with(json!({ "mcp_servers": { "local": { "command": "npx", "args": ["x"] } } }));
    refused(envelope(), spec.clone(), &["/mcp_servers/local/command"]);
    allowed(
        envelope_with(json!({ "allow": { "mcp_stdio": true } })),
        spec,
    );
}

#[test]
fn identities_are_not_handed_to_mcp_servers() {
    let spec = spec_with(
        json!({ "mcp_servers": { "gh": { "url": "https://api.github.com/mcp",
        "auth": { "spiffe": { "trust_domain": "example.org" } } } } }),
    );
    refused(envelope(), spec, &["/mcp_servers/gh/auth"]);
}

#[test]
fn agent_tools_are_the_envelope_targets_only() {
    let tool = |entry: Value| spec_with(json!({ "agent_tools": { "reviewer": entry } }));
    allowed(
        envelope(),
        tool(json!({ "url": "harness:reviewer", "description": "d" })),
    );
    refused(
        envelope(),
        tool(json!({ "url": "harness:other", "description": "d" })),
        &["/agent_tools/reviewer/url"],
    );
    refused(
        envelope(),
        tool(json!({ "url": "https://evil.example.com", "description": "d" })),
        &["/agent_tools/reviewer/url"],
    );
    refused(
        envelope(),
        tool(json!({ "spec": "sub.json", "description": "d" })),
        &["/agent_tools/reviewer/spec"],
    );
}

#[test]
fn a_task_cannot_send_a_worker_spec_on() {
    let tool = |entry: Value| spec_with(json!({ "agent_tools": { "reviewer": entry } }));
    refused(
        envelope(),
        tool(json!({ "url": "harness:reviewer", "description": "d", "worker_spec": "w.json" })),
        &["/agent_tools/reviewer/worker_spec"],
    );
    refused(
        envelope(),
        tool(
            json!({ "url": "harness:reviewer", "description": "d", "worker_spec": "w.json",
        "envelope": "pool-member" }),
        ),
        &[
            "/agent_tools/reviewer/envelope",
            "/agent_tools/reviewer/worker_spec",
        ],
    );
}

// ---- built-in tools ----

#[test]
fn builtin_groups_must_be_in_the_envelope() {
    let tools = |names: Value| spec_with(json!({ "builtin_tools": { "tools": names } }));
    allowed(envelope(), tools(json!(["think", "add_task", "read_file"])));
    refused(
        envelope(),
        tools(json!(["think", "store_value"])),
        &["/builtin_tools/tools/1"],
    );
}

#[test]
fn the_user_group_is_always_refused_and_command_needs_allow_command() {
    let env = envelope_with(json!({ "builtin_tools": ["think", "user", "command"] }));
    let user = spec_with(json!({ "builtin_tools": { "tools": ["ask_user"] } }));
    refused(env.clone(), user, &["/builtin_tools/tools/0"]);
    let command = spec_with(json!({ "builtin_tools": { "tools": ["run_command"],
        "command": { "allowed": ["ls"] }, "root": null } }));
    // `root` is the worker's business: a given one is refused (see the next test).
    refused(env.clone(), command.clone(), &["/builtin_tools/tools/0"]);
    let env = envelope_with(json!({ "builtin_tools": ["command"], "allow": { "command": true } }));
    allowed(env, command);
}

#[test]
fn a_given_root_is_refused_and_the_worker_supplies_it() {
    let spec = spec_with(json!({ "builtin_tools": { "tools": ["read_file"], "root": "data" } }));
    refused(envelope(), spec, &["/builtin_tools/root"]);
    // Without a root a file tool is valid for a worker.
    allowed(
        envelope(),
        spec_with(json!({ "builtin_tools": { "tools": ["read_file"] } })),
    );
}

#[test]
fn command_environment_names_must_be_credentials() {
    let env = envelope_with(
        json!({ "builtin_tools": ["command", "file"], "allow": { "command": true } }),
    );
    let spec = |name: &str| {
        spec_with(json!({ "builtin_tools": { "tools": ["run_command"],
        "command": { "allowed": ["ls"], "env": ["PATH", name] } } }))
    };
    allowed(env.clone(), spec("GITHUB_TOKEN"));
    refused(
        env.clone(),
        spec("AWS_SECRET"),
        &["/builtin_tools/command/env/1"],
    );
    let shell = spec_with(json!({ "builtin_tools": { "tools": ["run_command"],
        "command": { "allowed": ["*"], "shell": true, "i_understand_shell": true, "approve_each_call": false } } }));
    refused(
        env,
        shell,
        &[
            "/builtin_tools/command/i_understand_shell",
            "/builtin_tools/command/shell",
        ],
    );
}

#[test]
fn git_tools_need_an_allowed_host_and_a_credential_for_the_token() {
    let env = envelope_with(json!({ "builtin_tools": ["git", "file"] }));
    let spec = |url: &str, token: bool| {
        spec_with(json!({ "builtin_tools": { "tools": ["git_checkout"],
        "git": { "repo_url": url, "use_token": token } } }))
    };
    allowed(
        env.clone(),
        spec("https://api.github.com/acme/r.git", false),
    );
    refused(
        env.clone(),
        spec("https://evil.example.com/r.git", false),
        &["/builtin_tools/git/repo_url"],
    );
    refused(
        env.clone(),
        spec("https://api.github.com/acme/r.git", true),
        &["/builtin_tools/git/use_token"],
    );
    let env = envelope_with(json!({ "builtin_tools": ["git"], "credentials": ["GIT_TOKEN"] }));
    allowed(env, spec("https://api.github.com/acme/r.git", true));
}

// ---- refused sections ----

#[test]
fn knowledge_memory_and_tools_dir_are_refused() {
    let embedding = json!({ "provider": "openai", "id": "gpt-5-mini" });
    refused(
        envelope(),
        spec_with(json!({ "knowledge": { "sources": ["docs"], "embedding_model": embedding } })),
        &["/knowledge"],
    );
    refused(
        envelope(),
        spec_with(
            json!({ "long_term_memory": { "store": "m.json", "embedding_model": embedding } }),
        ),
        &["/long_term_memory"],
    );
    refused(
        envelope(),
        spec_with(json!({ "tools_dir": "tools" })),
        &["/tools_dir"],
    );
}

#[test]
fn approvals_are_refused_because_nobody_can_answer() {
    refused(
        envelope(),
        spec_with(json!({ "approval": { "tools": ["*"] } })),
        &["/approval"],
    );
}

// ---- limits ----

#[test]
fn limits_are_clamped_to_the_envelope() {
    let spec =
        spec_with(json!({ "limits": { "max_cost": 2.0, "max_tokens": 1000, "max_steps": 500 } }));
    let admitted = run(&envelope(), &spec).unwrap();
    let limits = admitted.limits.unwrap();
    assert_eq!(limits.max_cost, Some(0.5));
    assert_eq!(limits.max_tokens, Some(1000));
    assert_eq!(limits.max_steps, Some(200));
    assert_eq!(limits.max_tool_calls, Some(50));
    assert_eq!(limits.max_prompt_tokens, None);
}

#[test]
fn a_spec_without_limits_gets_the_ceilings_and_an_envelope_without_ceilings_changes_nothing() {
    let admitted = run(&envelope(), &base()).unwrap();
    assert_eq!(admitted.limits.unwrap().max_cost, Some(0.5));
    let bare = envelope_with(json!({ "limits": {} }));
    assert_eq!(run(&bare, &base()).unwrap().limits, None);
    let spec = spec_with(json!({ "limits": { "max_cost": 3.0 } }));
    assert_eq!(
        run(&bare, &spec).unwrap().limits.unwrap().max_cost,
        Some(3.0)
    );
}

// ---- self tools, code ----

#[test]
fn self_tools_need_allow_self_tools_and_no_confirmation() {
    let spec = |confirm: bool| spec_with(json!({ "self_tools": { "confirm": confirm } }));
    refused(envelope(), spec(false), &["/self_tools"]);
    let env = envelope_with(json!({ "allow": { "self_tools": true } }));
    allowed(env.clone(), spec(false));
    refused(env.clone(), spec(true), &["/self_tools/confirm"]);
    let save =
        spec_with(json!({ "self_tools": { "confirm": false, "save": true }, "tools_dir": "t" }));
    refused(env, save, &["/self_tools/save", "/tools_dir"]);
}

#[test]
fn code_nodes_conditions_and_transforms_need_allow_code() {
    let spec = json!({ "spec_version": 1, "name": "t", "model": { "provider": "anthropic", "id": "claude-sonnet-4-5" },
        "graph": code_graph() });
    refused(envelope(), spec.clone(), &["/graph/nodes/0/kind"]);
    allowed(envelope_with(json!({ "allow": { "code": true } })), spec);

    let transform = json!({ "spec_version": 1, "name": "t", "model": { "provider": "anthropic", "id": "claude-sonnet-4-5" },
        "graph": { "nodes": [ { "id": "call", "kind": "llm_request" } ],
            "edges": [ { "from": "start", "to": "call", "transform": { "output": "string", "code": "Ok(input)" } },
                       { "from": "call", "to": "finish", "when": { "kind": "on_assistant_message" } } ] } });
    refused(envelope(), transform.clone(), &["/graph/edges/0/transform"]);
    allowed(
        envelope_with(json!({ "allow": { "code": true } })),
        transform,
    );

    let on_code = json!({ "spec_version": 1, "name": "t", "model": { "provider": "anthropic", "id": "claude-sonnet-4-5" },
        "graph": { "nodes": [ { "id": "call", "kind": "llm_request" } ],
            "edges": [ { "from": "start", "to": "call" },
                       { "from": "call", "to": "finish",
                         "when": { "kind": "on_code", "params": { "input": "message", "code": "true" } } } ] } });
    let got = pointers(run(&envelope(), &on_code));
    assert!(
        got.contains(&"/graph/edges/1/when/kind".to_owned()),
        "{got:?}"
    );
}

#[test]
fn unknown_node_kinds_are_refused() {
    let spec = json!({ "spec_version": 1, "name": "t", "model": { "provider": "anthropic", "id": "claude-sonnet-4-5" },
        "graph": { "nodes": [ { "id": "x", "kind": "teleport" } ],
                   "edges": [ { "from": "start", "to": "x" }, { "from": "x", "to": "finish" } ] } });
    let got = pointers(run(&envelope(), &spec));
    assert!(got.contains(&"/graph/nodes/0/kind".to_owned()), "{got:?}");
}

// ---- variables ----

#[test]
fn placeholders_name_credentials_only() {
    let spec = |var: &str| {
        spec_with(
            json!({ "mcp_servers": { "gh": { "url": "https://api.github.com/mcp",
        "headers": { "Authorization": format!("Bearer ${{{var}}}") } } } }),
        )
    };
    allowed(envelope(), spec("GITHUB_TOKEN"));
    refused(
        envelope(),
        spec("AWS_SECRET"),
        &["/mcp_servers/gh/headers/Authorization"],
    );
    let grant = spec_with(
        json!({ "agent_tools": { "reviewer": { "url": "https://agent.example.com/a2a", "description": "d",
        "headers": { "X": "${OTHER}" } } } }),
    );
    refused(
        envelope_with(json!({ "agent_tools": ["https://agent.example.com/a2a"] })),
        grant,
        &["/agent_tools/reviewer/headers/X"],
    );
    refused(
        envelope(),
        spec_with(json!({ "system_prompt": "token ${HOME}" })),
        &["/system_prompt"],
    );
}

// ---- size, validation, several at once ----

#[test]
fn the_serialized_spec_must_fit_max_spec_bytes() {
    let env = envelope_with(json!({ "max_spec_bytes": 600 }));
    allowed(env.clone(), base());
    refused(
        env,
        spec_with(json!({ "system_prompt": "x".repeat(800) })),
        &[""],
    );
}

#[test]
fn the_normal_validation_must_pass_too() {
    let spec = spec_with(json!({ "input": "Missing" }));
    let got = run(&envelope(), &spec).unwrap_err();
    assert!(
        got.iter()
            .any(|v| v.pointer == "/input" && v.message.starts_with("invalid spec")),
        "{got:?}"
    );
}

#[test]
fn violations_come_together_with_messages_that_say_what_to_change() {
    let spec = spec_with(json!({
        "model": { "provider": "ollama", "id": "m" },
        "tools_dir": "tools",
        "mcp_servers": { "gh": { "url": "https://evil.example.com/mcp" } },
        "approval": { "tools": ["x"] }
    }));
    let violations = run(&envelope(), &spec).unwrap_err();
    let pointers: Vec<&str> = violations.iter().map(|v| v.pointer.as_str()).collect();
    assert_eq!(
        pointers,
        ["/approval", "/mcp_servers/gh/url", "/model", "/tools_dir"]
    );
    assert!(
        violations.iter().all(|v| v.message.len() > 20),
        "{violations:?}"
    );
    assert!(violations[2].message.contains("anthropic:claude-sonnet-*"));
}

#[test]
fn definitions_and_result_contracts_are_allowed() {
    let spec = spec_with(
        json!({ "definition": { "id": "dev", "version": "1.0.0", "role": "r", "goal": "g",
        "result": { "required_fields": ["summary"] } } }),
    );
    allowed(envelope(), spec);
}

#[test]
fn a_spec_parsed_without_expansion_is_checked_the_same() {
    let envelope = WorkerEnvelope::parse(&envelope().to_string()).unwrap();
    let spec = AgentSpec::parse(&base().to_string()).unwrap();
    assert!(admit(&envelope, &spec).is_ok());
    let spec = AgentSpec::parse(&spec_with(json!({ "tools_dir": "t" })).to_string()).unwrap();
    assert_eq!(
        admit(&envelope, &spec).unwrap_err()[0].pointer,
        "/tools_dir"
    );
}

#[test]
fn catalog_of_picks_exactly_the_entries_the_worker_resolves_per_task() {
    let envelope = WorkerEnvelope::parse(&envelope().to_string()).unwrap();
    let entry = |value: Value| serde_json::from_value(value).unwrap();

    let per_task = entry(
        json!({ "git": "https://github.com/acme/pkgs.git/", "path": "atlassian",
        "tag": "atlassian-v1.2.0" }),
    );
    assert_eq!(
        ahornblatt_spec::catalog_of(&envelope, &per_task).map(|c| c.git.as_str()),
        Some("https://github.com/acme/pkgs")
    );

    // The envelope's own locked package is not resolved per task.
    let locked = entry(
        json!({ "git": "https://github.com/acme/pkgs", "path": "fetch",
        "tag": "fetch-v1.0.0" }),
    );
    assert!(ahornblatt_spec::catalog_of(&envelope, &locked).is_none());

    let foreign =
        entry(json!({ "git": "https://elsewhere.test/pkgs", "path": "x", "tag": "x-v1.0.0" }));
    assert!(ahornblatt_spec::catalog_of(&envelope, &foreign).is_none());
    let oci = entry(json!({ "oci": "registry.test/acme/x:1" }));
    assert!(ahornblatt_spec::catalog_of(&envelope, &oci).is_none());

    assert!(ahornblatt_spec::host_covered(
        &["*.atlassian.net".to_owned()],
        "acme.atlassian.net"
    ));
}
