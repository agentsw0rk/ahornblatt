//! Starts the MCP servers of a spec and provides their tools (ADR-0036).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use ahornblatt_mcp::{McpClient, McpPrompt, McpPromptArgument, McpResource, McpServer};
use ahornblatt_spec::{AgentSpec, McpHttpTransport, McpServerSpec};
use ahornblatt_tools::DynTool;

use crate::config::Env;
use crate::mcp_observer::McpToolsObserver;

/// Starts all MCP servers from `spec.mcp_servers` and returns their declared tools; the servers
/// run as long as the tools live. `${VAR}` in the headers comes from `env`, `observer` (if any)
/// sees the tool list of every server.
pub(crate) async fn start_servers_with(
    spec: &AgentSpec,
    env: &Arc<dyn Env>,
    observer: Option<&McpToolsObserver>,
) -> Result<(Vec<Arc<dyn DynTool>>, Vec<crate::provisioning::FreshTools>), String> {
    start_servers_bounded(spec, env, observer, Bounds::DEFAULT).await
}

/// How long a `"*"` server may take: at the start (connect and listing together, before the
/// agent goes on without it) and for the listing of every run. A server that stays down or
/// silent must not hold the start or every run for the connect or read timeout.
#[derive(Clone, Copy)]
pub(crate) struct Bounds {
    pub start: Duration,
    pub run: Duration,
}

impl Bounds {
    pub(crate) const DEFAULT: Bounds = Bounds {
        start: Duration::from_secs(30),
        run: Duration::from_secs(5),
    };
}

/// A `"*"` server that did not answer at the start: the run connects when it lists (ADR-0147 Q27).
struct Late {
    name: String,
    server: McpServerSpec,
    env: Arc<dyn Env>,
    bound: Duration,
    client: tokio::sync::Mutex<Option<Arc<McpClient>>>,
    reported: AtomicBool,
}

impl Late {
    async fn tools(&self) -> Vec<Arc<dyn DynTool>> {
        let attempt = async {
            let mut slot = self.client.lock().await;
            if slot.is_none() {
                let client = connect(&self.name, &self.server, &*self.env).await?;
                *slot = Some(Arc::new(client));
            }
            let client = slot.as_ref().cloned().expect("just set");
            client.tools().await.map_err(|error| error.to_string())
        };
        let result = match tokio::time::timeout(self.bound, attempt).await {
            Ok(result) => result,
            Err(_) => Err(format!("no answer within {} s", self.bound.as_secs_f32())),
        };
        match result {
            Ok(tools) => {
                self.reported.store(false, Ordering::Relaxed);
                tools
            }
            Err(error) => {
                if !self.reported.swap(true, Ordering::Relaxed) {
                    eprintln!(
                        "MCP server '{}': still not reachable, this run has none of its tools: {error}",
                        self.name
                    );
                }
                Vec::new()
            }
        }
    }
}

pub(crate) async fn start_servers_bounded(
    spec: &AgentSpec,
    env: &Arc<dyn Env>,
    observer: Option<&McpToolsObserver>,
    bounds: Bounds,
) -> Result<(Vec<Arc<dyn DynTool>>, Vec<crate::provisioning::FreshTools>), String> {
    let mut tools = Vec::new();
    let mut fresh: Vec<crate::provisioning::FreshTools> = Vec::new();
    for (name, server) in &spec.mcp_servers {
        // A missing variable is no outage: it fails the start however the server is declared.
        check_variables(server, &**env).map_err(|error| format!("MCP server '{name}': {error}"))?;
        let attempt = async {
            let client = connect(name, server, &**env)
                .await
                .map(Arc::new)
                .map_err(|error| format!("MCP server '{name}': {error}"))?;
            let offered = client
                .tools()
                .await
                .map_err(|error| format!("MCP server '{name}': {error}"))?;
            Ok::<_, String>((client, offered))
        };
        // Named tools are required, so those servers keep waiting for their own timeouts.
        let started = if server.all_tools() {
            tokio::time::timeout(bounds.start, attempt)
                .await
                .unwrap_or_else(|_| {
                    Err(format!(
                        "MCP server '{name}': no answer within {} s",
                        bounds.start.as_secs_f32()
                    ))
                })
        } else {
            attempt.await
        };
        let (client, offered) = match started {
            Ok(started) => started,
            // Only `"*"` may start without its server: named tools and resources are required.
            // The studio and its assistant restart together, so the server is often not up yet;
            // every run lists again and finds it as soon as it is (ADR-0147 Q27).
            Err(error) if server.all_tools() && !server.resources => {
                eprintln!("{error}; starting without the tools of '{name}', every run tries again");
                let late = Arc::new(Late {
                    name: name.clone(),
                    server: server.clone(),
                    env: Arc::clone(env),
                    bound: bounds.run,
                    client: tokio::sync::Mutex::new(None),
                    reported: AtomicBool::new(true),
                });
                fresh.push(Arc::new(move || {
                    let late = Arc::clone(&late);
                    Box::pin(async move { late.tools().await })
                }));
                continue;
            }
            Err(error) => return Err(error),
        };
        let descriptors: Vec<_> = offered.iter().map(|tool| tool.descriptor()).collect();
        if let Some(observer) = observer {
            observer(name, &descriptors);
        }
        // `"*"`: the tools at the start serve runs without a service; a served run lists them
        // again (ADR-0147 Q27).
        if server.all_tools() {
            tools.extend(offered.iter().cloned());
            let client = Arc::clone(&client);
            let name = name.clone();
            let at_start = offered.clone();
            fresh.push(Arc::new(move || {
                let client = Arc::clone(&client);
                let name = name.clone();
                let at_start = at_start.clone();
                Box::pin(async move {
                    let listed = match tokio::time::timeout(bounds.run, client.tools()).await {
                        Ok(listed) => listed.map_err(|error| error.to_string()),
                        Err(_) => Err(format!("no answer within {} s", bounds.run.as_secs_f32())),
                    };
                    listed.unwrap_or_else(|error| {
                        eprintln!("MCP server '{name}': listing its tools failed: {error}");
                        at_start
                    })
                })
            }));
        }
        for declared in server.tools.iter().filter(|_| !server.all_tools()) {
            let tool = offered
                .iter()
                .find(|tool| tool.name() == declared)
                .ok_or_else(|| {
                    let names: Vec<&str> = offered.iter().map(|tool| tool.name()).collect();
                    format!(
                        "MCP server '{name}' does not offer tool '{declared}' (available: {})",
                        names.join(", ")
                    )
                })?;
            tools.push(Arc::clone(tool));
        }
        if server.resources {
            tools.extend(client.resource_tools(name));
        }
    }
    Ok((tools, fresh))
}

/// `${VAR}` in `url` and `headers` must be set.
fn check_variables(server: &McpServerSpec, env: &dyn Env) -> Result<(), String> {
    if let Some(url) = &server.url {
        crate::env::expand_with(url, env).map_err(|error| format!("url: {error}"))?;
    }
    for value in server.headers.values() {
        crate::env::expand_with(value, env)?;
    }
    Ok(())
}

/// The tools the server `name` offers, all of them, whatever the spec declares (ahornblatt studio's
/// discovery, ADR-0126 decision 13): it connects like a run does (stdio, Streamable HTTP or SSE,
/// `${VAR}` in the headers from `env`, workload identity) and closes again.
pub async fn list_tools(
    name: &str,
    server: &McpServerSpec,
    env: &dyn Env,
) -> Result<Vec<ahornblatt_prompt::ToolDescriptor>, String> {
    let client = connect(name, server, env)
        .await
        .map_err(|error| format!("MCP server '{name}': {error}"))?;
    client
        .list_tools()
        .await
        .map_err(|error| format!("MCP server '{name}': {error}"))
}

/// Connection via stdio (`command`), Streamable HTTP (`url`, ADR-0051) or, with
/// `transport: "sse"`, the older HTTP+SSE transport (ADR-0112).
async fn connect(name: &str, server: &McpServerSpec, env: &dyn Env) -> Result<McpClient, String> {
    match (&server.command, &server.url) {
        (Some(command), _) => {
            // The child gets the agent's identity only on request (ADR-0110).
            let vars = if server.workload_api {
                crate::spiffe::workload_env(env, &format!("MCP server '{name}'"))?
            } else {
                Vec::new()
            };
            let timeout = server
                .timeout_duration()
                .unwrap_or(ahornblatt_mcp::DEFAULT_READ_TIMEOUT);
            McpClient::spawn_with_read_timeout(command, &server.args, &vars, timeout)
                .await
                .map_err(|error| format!("{command}: {error}"))
        }
        (None, Some(url)) => {
            // `${VAR}` in the address: the studio's URL comes from the agent's environment
            // (ADR-0147 Q28).
            let url =
                &crate::env::expand_with(url, env).map_err(|error| format!("url: {error}"))?;
            let headers = server
                .headers
                .iter()
                .map(|(name, value)| Ok((name.clone(), crate::env::expand_with(value, env)?)))
                .collect::<Result<Vec<_>, String>>()?;
            let auth = match &server.auth {
                Some(auth) => Some(
                    crate::spiffe::client_auth(env, &format!("MCP server '{name}'"), auth).await?,
                ),
                None => None,
            };
            let timeout = server
                .timeout_duration()
                .unwrap_or(ahornblatt_mcp::DEFAULT_READ_TIMEOUT);
            match server.http_transport() {
                McpHttpTransport::StreamableHttp => {
                    McpClient::connect_http_with_auth(url, &headers, timeout, auth).await
                }
                McpHttpTransport::Sse => {
                    McpClient::connect_sse_with_auth(url, &headers, timeout, auth).await
                }
            }
            .map_err(|error| format!("{url}: {error}"))
        }
        (None, None) => Err("neither `command` nor `url` given".into()),
    }
}

/// MCP server for an agent (ADR-0089): `tools` (usually the agent itself), as resources
/// the spec (`ahornblatt://<name>/spec`) and the documents from `knowledge.sources` relative to
/// `base_dir` (`ahornblatt://<name>/knowledge/<path>`, UTF-8 text only), as prompt `<name>` with
/// argument `request` the system prompt of the agent together with the request.
pub async fn agent_server(
    spec: &AgentSpec,
    base_dir: &std::path::Path,
    tools: Vec<Arc<dyn DynTool>>,
) -> Result<McpServer, String> {
    let name = &spec.name;
    let mut resources = vec![McpResource {
        uri: format!("ahornblatt://{name}/spec"),
        name: "spec".into(),
        description: format!("The spec of the agent {name}"),
        mime_type: "application/json".into(),
        text: spec.to_json(),
    }];
    for source in spec
        .knowledge
        .iter()
        .flat_map(|knowledge| &knowledge.sources)
    {
        for file in crate::knowledge::files(&base_dir.join(source)).await? {
            // Binary files are not part of the knowledge (ADR-0038); they are missing here too.
            let Ok(text) = tokio::fs::read_to_string(&file).await else {
                continue;
            };
            let relative = file
                .strip_prefix(base_dir)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            let markdown = file.extension().is_some_and(|extension| extension == "md");
            resources.push(McpResource {
                uri: format!("ahornblatt://{name}/knowledge/{relative}"),
                name: relative.clone(),
                description: format!("Knowledge document {relative}"),
                mime_type: if markdown {
                    "text/markdown"
                } else {
                    "text/plain"
                }
                .into(),
                text,
            });
        }
    }
    let template = match &spec.system_prompt {
        Some(system) => format!("{system}\n\n{{request}}"),
        None => "{request}".to_owned(),
    };
    let prompt = McpPrompt {
        name: name.clone(),
        description: format!("Request in the style of the agent {name} (its system prompt)"),
        arguments: vec![McpPromptArgument {
            name: "request".into(),
            description: "Request".into(),
            required: true,
        }],
        template,
    };
    Ok(McpServer::new(name.clone(), tools)
        .with_resources(resources)
        .with_prompts(vec![prompt]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MapEnv;
    use ahornblatt_spec::AgentSpecExt;

    /// A server that accepts connections and never answers.
    async fn silent_server() -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                held.push(stream);
            }
        });
        address
    }

    fn spec(address: std::net::SocketAddr) -> AgentSpec {
        AgentSpec::from_json(
            &serde_json::json!({ "spec_version": 1, "name": "agent",
                "model": { "provider": "ollama", "id": "m" },
                "mcp_servers": { "studio": { "url": format!("http://{address}/mcp"), "tools": "*" } },
                "strategy": { "kind": "single_run" } })
            .to_string(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn a_silent_star_server_holds_neither_the_start_nor_a_run_for_its_read_timeout() {
        let env: Arc<dyn Env> = Arc::new(MapEnv::new([]));
        let bounds = Bounds {
            start: Duration::from_millis(300),
            run: Duration::from_millis(300),
        };
        let begun = std::time::Instant::now();

        let (tools, fresh) =
            start_servers_bounded(&spec(silent_server().await), &env, None, bounds)
                .await
                .expect("the start goes on without the server");
        let listed = fresh[0]().await;

        assert!(tools.is_empty() && listed.is_empty());
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "{:?}",
            begun.elapsed()
        );
    }
}
