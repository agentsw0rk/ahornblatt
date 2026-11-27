//! The objects of a harness (ADR-0128 addendum H11): what `agent deploy --harness` renders, for a
//! caller that must not talk to OpenBao – the studio. The harness's settings and the facts read
//! from the cluster become a [`DeployInput`]; an agent that is not prepared yet is rendered with
//! the defaults that are well defined, and the notes say so.

use grauwolf_k8s::Cluster;
use serde_json::Value;

use crate::callers::{Callers, read_callers};
use crate::config::{OpenBaoSettings, default_config, token_mapping, variables_of};
use crate::env::parse_env;
use crate::gather::{current_config, find_agent_namespace};
use crate::names::TOKEN_VARIABLE;
use crate::{DeployInput, DeploySettings, render};
use grauwolf_spec::{ClusterIdentity, Harness};

/// The service's port without a `port` in the harness (`SERVER_PORT` of a generated service).
pub const DEFAULT_PORT: u16 = 8080;
/// The port of the SPIFFE mTLS listener.
pub const DEFAULT_MTLS_PORT: u16 = 8443;

/// What the cluster says about the agent; every field is "unknown" without a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClusterFacts {
    /// The namespace with the agent's labels (`agent add` made it); `None`: not prepared.
    pub namespace: Option<String>,
    /// The owner the namespace names (`grauwolf.io/owner`, ADR-0128 H12), if it has one.
    pub owner: Option<String>,
    /// The text of the agent's `grauwolf.toml` in the cluster.
    pub config: Option<String>,
    /// The current `grauwolf-callers`; `None` if the ConfigMap does not exist (or is unknown).
    pub callers: Option<Callers>,
    /// The current `grauwolf-users`; `None` if the ConfigMap does not exist (or is unknown).
    pub users: Option<crate::users::Users>,
    /// Why the cluster could not be read, if it could not.
    pub problem: Option<String>,
}

/// Reads what the render depends on. Never fails: a cluster that cannot be read is a `problem`.
pub async fn read_facts(cluster: &Cluster, agent: &str) -> ClusterFacts {
    let mut facts = ClusterFacts::default();
    match find_agent_namespace(cluster, agent).await {
        Ok(Some((namespace, owner))) => {
            facts.owner = owner;
            match current_config(cluster, &namespace).await {
                Ok(config) => facts.config = config,
                Err(error) => facts.problem = Some(error),
            }
            match read_callers(cluster, &namespace).await {
                Ok(callers) => facts.callers = callers,
                Err(error) => {
                    facts.problem.get_or_insert(error);
                }
            }
            match crate::users::read_users(cluster, &namespace).await {
                Ok(users) => facts.users = users,
                Err(error) => {
                    facts.problem.get_or_insert(error);
                }
            }
            facts.namespace = Some(namespace);
        }
        Ok(None) => {}
        Err(error) => facts.problem = Some(error),
    }
    facts
}

/// Whether `agent add` has prepared the agent: the namespace with the agent labels, its
/// configuration and the mapping of `GRAUWOLF_SERVER_TOKEN` in it. The error says what is missing.
pub fn prepared(facts: &ClusterFacts) -> Result<(), String> {
    if facts.namespace.is_none() {
        return Err("no namespace with the agent labels".to_owned());
    }
    let Some(config) = &facts.config else {
        return Err("no configuration".to_owned());
    };
    if !variables_of(config).contains_key(TOKEN_VARIABLE) {
        return Err(format!(
            "{TOKEN_VARIABLE} is not mapped in the configuration"
        ));
    }
    Ok(())
}

/// The rendered objects and what to tell about them.
#[derive(Debug, Clone)]
pub struct Rendered {
    pub objects: Vec<Value>,
    pub namespace: String,
    /// The agent is prepared in the cluster (namespace, configuration).
    pub prepared: bool,
    /// What is worth saying: defaults that were used, objects that are left out.
    pub notes: Vec<String>,
}

impl Rendered {
    /// Adds the NetworkPolicy `grauwolf-egress` of `plan` (from [`gather_egress`]) as the last
    /// object, as `render` puts it, and the plan's warnings and notes to `notes`.
    pub fn add_egress(&mut self, plan: crate::egress::Plan) {
        self.notes.extend(plan.warnings);
        self.notes.extend(plan.notes);
        self.objects.push(plan.policy);
    }
}

/// The spec tree of a harness whose egress is derived: the root spec file and, to resolve its
/// `harness:<name>` references, the links of the harness file (ADR-0128 H13).
pub struct EgressSource<'a> {
    /// The root spec.
    pub spec_file: &'a std::path::Path,
    /// The workspace's harnesses; `None` leaves references unresolved (an error if there are any).
    pub links: Option<grauwolf_agent_tree::HarnessLinks>,
}

/// The egress policy of a harness with `egress: true` – what `agent deploy --egress` derives:
/// the destinations of the agent tree at `source.spec_file` (the harness's `spec`, resolved by the
/// caller), the harness's `env` and the OpenBao address of the agent's configuration, then the
/// policy with what the cluster says about services and the `resolver`'s addresses, with the
/// default settings of `agent deploy --egress`. `None` when the harness has no `egress`. An error
/// (the tree cannot be read, `env` is invalid) means the policy cannot be made.
pub async fn gather_egress(
    cluster: &Cluster,
    resolver: &crate::egress::Resolver,
    harness: &Harness,
    source: EgressSource<'_>,
    identity: &ClusterIdentity,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<Option<crate::egress::Plan>, String> {
    if !harness.egress {
        return Ok(None);
    }
    let agent = identity.name.as_str();
    let current = match &facts.config {
        Some(config) => config.clone(),
        None => default_config(openbao, agent),
    };
    let mapping = token_mapping(openbao, agent, &current);
    let env_lines: Vec<String> = harness
        .env
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let mapped = variables_of(&mapping.config);
    let (env, _) =
        parse_env(&env_lines, &mapped, false, false).map_err(|error| format!("env: {error}"))?;
    let (destinations, warnings) = crate::egress::derive_in_workspace(
        source.spec_file,
        source.links,
        &mapping.config,
        otel_of(harness).as_ref().map(|otel| otel.endpoint.as_str()),
        &env,
        &mapped,
    )
    .map_err(|error| format!("egress: {error}"))?;
    let namespace = facts
        .namespace
        .clone()
        .unwrap_or_else(|| identity.namespace.clone());
    let mut plan = crate::egress::plan(
        cluster,
        resolver,
        agent,
        &namespace,
        &destinations,
        &crate::egress::EgressOptions::default(),
    )
    .await;
    plan.warnings.splice(0..0, warnings);
    Ok(Some(plan))
}

/// The traces of a harness (`observability`): the endpoint (default
/// [`grauwolf_spec::DEFAULT_OTEL_ENDPOINT`]) and whether contents are recorded; `None` when off.
pub fn otel_of(harness: &Harness) -> Option<crate::OtelSettings> {
    let observability = harness.observability.as_ref().filter(|o| o.otel)?;
    Some(crate::OtelSettings {
        endpoint: observability
            .otel_endpoint
            .clone()
            .unwrap_or_else(|| grauwolf_spec::DEFAULT_OTEL_ENDPOINT.to_owned()),
        content: observability.otel_content,
    })
}

fn events_of(harness: &Harness) -> bool {
    harness.observability.as_ref().is_some_and(|o| o.events)
}

fn quantity(field: &str, value: &Option<String>) -> Result<(), String> {
    match value {
        Some(value) if !grauwolf_spec::is_quantity(value) => Err(format!(
            "{field} '{value}' is not a quantity (examples: 500m, 512Mi, 1Gi)"
        )),
        _ => Ok(()),
    }
}

/// The objects of `harness` as the agent `identity` (ADR-0128 H12: its name and namespace in the
/// cluster, `Harness::cluster_identity`) with `image` (by digest), from the facts of the cluster. Pure.
/// An error means rendering is impossible (a setting the objects cannot carry).
pub fn render_harness(
    harness: &Harness,
    identity: &ClusterIdentity,
    image: &str,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<Rendered, String> {
    let agent = identity.name.as_str();
    let port = harness.port.unwrap_or(DEFAULT_PORT);
    if port == 0 {
        return Err("port must not be 0".to_owned());
    }
    if port == DEFAULT_MTLS_PORT {
        return Err(format!(
            "port must differ from the mTLS port {DEFAULT_MTLS_PORT}"
        ));
    }
    let replicas = harness.replicas.unwrap_or(1);
    if replicas == 0 {
        return Err("replicas must be at least 1".to_owned());
    }
    if replicas > 1 && harness.data_size.is_some() {
        return Err(format!(
            "replicas: {replicas} replicas cannot share the volume of `data_size` (ReadWriteOnce): set `replicas` to 1"
        ));
    }
    let cpu = harness.resources.as_ref().and_then(|r| r.cpu.clone());
    let memory = harness.resources.as_ref().and_then(|r| r.memory.clone());
    quantity("resources.cpu", &cpu)?;
    quantity("resources.memory", &memory)?;
    quantity("data_size", &harness.data_size)?;
    let ingress = harness.ingress.as_ref();
    if let Some(ingress) = ingress
        && !grauwolf_spec::is_host_name(&ingress.host)
    {
        return Err(format!(
            "ingress.host takes a host name, not '{}'",
            ingress.host
        ));
    }

    let mut notes = Vec::new();
    let prepared = facts.namespace.is_some() && facts.config.is_some();
    let namespace = facts
        .namespace
        .clone()
        .unwrap_or_else(|| identity.namespace.clone());
    let current = match &facts.config {
        Some(config) => config.clone(),
        None => default_config(openbao, agent),
    };
    if let Some(problem) = &facts.problem {
        notes.push(format!(
            "the cluster could not be read completely ({problem}): rendered with defaults – namespace {namespace}, default configuration, callers {{}}"
        ));
    } else if !prepared {
        notes.push(format!(
            "agent {agent} is not prepared in the cluster (no namespace with the agent labels): rendered with defaults – namespace {namespace}, default configuration, callers {{}}; run `grauwolf-k8-ops agent add {agent}` once"
        ));
    }
    let mapping = token_mapping(openbao, agent, &current);
    if let Some(other) = &mapping.other {
        notes.push(format!(
            "GRAUWOLF_SERVER_TOKEN is mapped to {other} in the agent's configuration, kept as it is"
        ));
    }
    let env_lines: Vec<String> = harness
        .env
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let otel = otel_of(harness);
    let (env, warnings) = parse_env(
        &env_lines,
        &variables_of(&mapping.config),
        otel.is_some(),
        events_of(harness),
    )
    .map_err(|error| format!("env: {error}"))?;
    notes.extend(warnings);
    if facts.callers.is_some() {
        notes.push(
            "grauwolf-callers exists in the cluster and is not rendered: `agent allow` owns it"
                .to_owned(),
        );
    }
    let objects = render(&DeployInput {
        agent: agent.to_owned(),
        namespace: namespace.clone(),
        settings: DeploySettings {
            image: image.to_owned(),
            port,
            mtls_port: DEFAULT_MTLS_PORT,
            replicas,
            cpu,
            memory,
            data_size: harness.data_size.clone(),
            host: ingress.map(|i| i.host.clone()),
            tls_issuer: ingress.and_then(|i| i.tls_issuer.clone()),
            ingress_class: ingress.and_then(|i| i.class.clone()),
            otel,
            events: events_of(harness),
        },
        env,
        config: mapping.config,
        tree: None,
        identity: None,
        callers: facts.callers.clone(),
        users: facts.users.clone(),
        pull_secret: None,
        egress_policy: None,
    });
    Ok(Rendered {
        objects,
        namespace,
        prepared,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use grauwolf_k8s::kinds;
    use grauwolf_k8s::testing::FakeCluster;
    use serde_json::json;

    use super::*;
    use crate::names::{AGENT_LABEL, MANAGED_BY, MANAGER};

    const IMAGE: &str =
        "ghcr.io/x/bot@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn render_default(
        harness: &Harness,
        image: &str,
        facts: &ClusterFacts,
        openbao: &OpenBaoSettings,
    ) -> Result<Rendered, String> {
        let identity = harness.cluster_identity(None)?;
        render_harness(harness, &identity, image, facts, openbao)
    }

    #[test]
    fn the_agent_is_rendered_under_its_name_and_namespace_in_the_cluster() {
        let harness = harness(json!({"cluster_name": "acme-bot", "namespace": "team-a"}));
        let identity = harness.cluster_identity(None).unwrap();

        let rendered = render_harness(
            &harness,
            &identity,
            IMAGE,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert_eq!(rendered.namespace, "team-a");
        let deployment = rendered
            .objects
            .iter()
            .find(|o| o["kind"] == "Deployment")
            .unwrap();
        assert_eq!(deployment["metadata"]["name"], "acme-bot");
        assert_eq!(deployment["metadata"]["namespace"], "team-a");
        assert_eq!(deployment["metadata"]["labels"][AGENT_LABEL], "acme-bot");
        assert!(
            rendered
                .notes
                .iter()
                .any(|n| n.contains("agent add acme-bot")),
            "{:?}",
            rendered.notes
        );
    }

    fn deployment_env(rendered: &Rendered) -> Vec<(String, String)> {
        let deployment = rendered
            .objects
            .iter()
            .find(|o| o["kind"] == "Deployment")
            .unwrap();
        deployment["spec"]["template"]["spec"]["containers"][0]["env"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["name"].as_str().unwrap().to_owned(),
                    e["value"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn observability_of_the_harness_switches_traces_and_events_on_in_the_pod() {
        let render = |harness: &Harness| {
            deployment_env(
                &render_default(
                    harness,
                    IMAGE,
                    &ClusterFacts::default(),
                    &OpenBaoSettings::default(),
                )
                .unwrap(),
            )
        };
        let has = |env: &[(String, String)], name: &str, value: &str| {
            env.iter().any(|(n, v)| n == name && v == value)
        };

        let off = render(&harness(json!({})));
        assert!(
            !off.iter()
                .any(|(n, _)| n.starts_with("GRAUWOLF_OTEL") || n == "GRAUWOLF_EVENTS")
        );

        let default = render(&harness(
            json!({"observability": {"otel": true, "events": true}}),
        ));
        assert!(has(&default, "GRAUWOLF_OTEL", "1"));
        assert!(has(&default, "GRAUWOLF_EVENTS", "1"));
        assert!(has(
            &default,
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "http://lgtm.lgtm.svc:4318"
        ));
        assert!(has(&default, "OTEL_SERVICE_NAME", "bot"));
        assert!(!default.iter().any(|(n, _)| n == "GRAUWOLF_OTEL_CONTENT"));

        let custom = render(&harness(json!({"observability": {
            "otel": true, "otel_endpoint": "http://otel.example:4318", "otel_content": true}})));
        assert!(has(
            &custom,
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "http://otel.example:4318"
        ));
        assert!(has(&custom, "GRAUWOLF_OTEL_CONTENT", "1"));
        assert!(!custom.iter().any(|(n, _)| n == "GRAUWOLF_EVENTS"));
    }

    fn harness(extra: Value) -> Harness {
        let mut file = json!({"version": 1, "name": "bot", "spec": "bot.json"});
        for (key, value) in extra.as_object().unwrap() {
            file[key] = value.clone();
        }
        Harness::parse(&file.to_string()).unwrap()
    }

    #[test]
    fn an_agent_is_prepared_only_with_namespace_configuration_and_the_token_mapping() {
        let settings = OpenBaoSettings::default();
        let plain = crate::config::render_config(&settings, "bot", &Default::default());
        let facts = |namespace: bool, config: Option<String>| ClusterFacts {
            namespace: namespace.then(|| "bot".to_owned()),
            config,
            ..Default::default()
        };

        assert!(prepared(&facts(false, None)).is_err());
        assert!(prepared(&facts(true, None)).is_err());
        assert!(prepared(&facts(true, Some(plain.clone()))).is_err());
        let mapped = default_config(&settings, "bot");
        assert_eq!(prepared(&facts(true, Some(mapped))), Ok(()));
    }

    #[tokio::test]
    async fn the_collector_of_the_traces_is_an_egress_destination() {
        let dir = grauwolf_test::TestDir::new("egress-otel");
        let spec = dir.join("bot.json");
        std::fs::write(
            &spec,
            json!({"spec_version": 1, "name": "bot",
                "model": {"provider": "ollama", "id": "m"},
                "strategy": {"kind": "single_run"}})
            .to_string(),
        )
        .unwrap();
        let harness = harness(
            json!({"egress": true, "env": {"OLLAMA_HOST": "http://10.1.2.3:11434"},
            "observability": {"otel": true, "otel_endpoint": "http://10.9.8.7:4318"}}),
        );
        let identity = harness.cluster_identity(None).unwrap();

        let plan = gather_egress(
            &FakeCluster::new().cluster(),
            &crate::egress::Resolver::default(),
            &harness,
            EgressSource {
                spec_file: &spec,
                links: None,
            },
            &identity,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .await
        .unwrap()
        .unwrap();

        let rules = plan.policy["spec"]["egress"].as_array().unwrap();
        assert!(
            rules
                .iter()
                .any(|rule| rule["to"][0]["ipBlock"]["cidr"] == "10.9.8.7/32"),
            "{rules:?}"
        );
    }

    #[tokio::test]
    async fn a_harness_with_egress_gets_the_policy_derived_from_its_spec_tree() {
        let dir = grauwolf_test::TestDir::new("egress-harness");
        let spec = dir.join("bot.json");
        std::fs::write(
            &spec,
            json!({"spec_version": 1, "name": "bot",
                "model": {"provider": "ollama", "id": "m"},
                "strategy": {"kind": "single_run"}})
            .to_string(),
        )
        .unwrap();
        let fake = FakeCluster::new();
        let harness =
            harness(json!({"egress": true, "env": {"OLLAMA_HOST": "http://10.1.2.3:11434"}}));
        let identity = harness.cluster_identity(None).unwrap();
        let facts = ClusterFacts::default();
        let openbao = OpenBaoSettings::default();

        let plan = gather_egress(
            &fake.cluster(),
            &crate::egress::Resolver::default(),
            &harness,
            EgressSource {
                spec_file: &spec,
                links: None,
            },
            &identity,
            &facts,
            &openbao,
        )
        .await
        .unwrap()
        .expect("egress is on");
        let mut rendered = render_default(&harness, IMAGE, &facts, &openbao).unwrap();
        rendered.add_egress(plan);

        let policy = rendered.objects.last().unwrap();
        assert_eq!(policy["metadata"]["name"], "grauwolf-egress");
        assert_eq!(policy["metadata"]["namespace"], "bot");
        let rules = policy["spec"]["egress"].as_array().unwrap();
        assert!(
            rules
                .iter()
                .any(|rule| rule["to"][0]["ipBlock"]["cidr"] == "10.1.2.3/32"),
            "{rules:?}"
        );
        // Without the switch nothing is gathered.
        let off = Harness {
            egress: false,
            ..harness.clone()
        };
        let none = gather_egress(
            &fake.cluster(),
            &crate::egress::Resolver::default(),
            &off,
            EgressSource {
                spec_file: &spec,
                links: None,
            },
            &identity,
            &facts,
            &openbao,
        )
        .await
        .unwrap();
        assert!(none.is_none());
    }

    fn kinds_of(rendered: &Rendered) -> Vec<String> {
        rendered
            .objects
            .iter()
            .map(|o| {
                format!(
                    "{}/{}",
                    o["kind"].as_str().unwrap(),
                    o["metadata"]["name"].as_str().unwrap()
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn an_agent_that_is_not_prepared_is_rendered_with_defaults_and_the_note_says_so() {
        let fake = FakeCluster::new();
        let facts = read_facts(&fake.cluster(), "bot").await;

        let rendered = render_default(
            &harness(json!({})),
            IMAGE,
            &facts,
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert!(!rendered.prepared);
        assert_eq!(rendered.namespace, "bot");
        assert!(
            rendered.notes[0].contains("agent add bot"),
            "{:?}",
            rendered.notes
        );
        assert_eq!(
            kinds_of(&rendered),
            [
                "ConfigMap/grauwolf-config",
                "ConfigMap/grauwolf-callers",
                "ConfigMap/grauwolf-users",
                "Deployment/bot",
                "Service/bot",
                "NetworkPolicy/grauwolf-mtls-callers"
            ]
        );
        let deployment = &rendered.objects[3];
        assert_eq!(
            deployment["spec"]["template"]["spec"]["containers"][0]["image"],
            IMAGE
        );
        assert_eq!(
            rendered.objects[1]["data"]["callers.json"]
                .as_str()
                .unwrap()
                .trim(),
            "{}"
        );
    }

    #[tokio::test]
    async fn a_prepared_agent_keeps_its_namespace_configuration_and_callers() {
        let fake = FakeCluster::new();
        let cluster = fake.cluster();
        cluster
            .ensure(
                &kinds::NAMESPACE,
                None,
                &json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": "team-bot",
                    "labels": {AGENT_LABEL: "bot", MANAGED_BY: MANAGER}}}),
            )
            .await
            .unwrap();
        cluster
            .ensure(
                &kinds::CONFIG_MAP,
                Some("team-bot"),
                &crate::objects::config_map_object(
                    "team-bot",
                    "[credentials.variables]\nFOO = \"openbao:kv/x#v\"\n",
                ),
            )
            .await
            .unwrap();
        cluster
            .ensure(
                &kinds::CONFIG_MAP,
                Some("team-bot"),
                &crate::callers::callers_object("team-bot", &Callers::new()),
            )
            .await
            .unwrap();
        let facts = read_facts(&cluster, "bot").await;

        let rendered = render_default(
            &harness(json!({"replicas": 2, "env": {"MODE": "x"}})),
            IMAGE,
            &facts,
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert!(rendered.prepared);
        assert_eq!(rendered.namespace, "team-bot");
        assert!(!kinds_of(&rendered).contains(&"ConfigMap/grauwolf-callers".to_owned()));
        let config = rendered.objects[0]["data"]["grauwolf.toml"]
            .as_str()
            .unwrap();
        assert!(config.contains("FOO") && config.contains("GRAUWOLF_SERVER_TOKEN"));
        assert!(
            rendered
                .notes
                .iter()
                .any(|n| n.contains("grauwolf-callers exists"))
        );
    }

    #[test]
    fn settings_the_objects_cannot_carry_make_rendering_impossible() {
        // The format refuses most of these already; the renderer does not rely on that.
        let facts = ClusterFacts::default();
        type Change = Box<dyn Fn(&mut Harness)>;
        let cases: Vec<(Change, &str)> = vec![
            (
                Box::new(|h| {
                    h.replicas = Some(2);
                    h.data_size = Some("1Gi".into());
                }),
                "cannot share the volume",
            ),
            (
                Box::new(|h| {
                    h.data_size = Some("lots".into());
                }),
                "not a quantity",
            ),
            (
                Box::new(|h| {
                    h.env.insert("SERVER_PORT".into(), "1".into());
                }),
                "env:",
            ),
            (
                Box::new(|h| {
                    h.port = Some(8443);
                }),
                "mTLS port",
            ),
        ];
        for (change, text) in cases {
            let mut broken = harness(json!({}));
            change(&mut broken);

            let error =
                render_default(&broken, IMAGE, &facts, &OpenBaoSettings::default()).unwrap_err();

            assert!(error.contains(text), "{error}");
        }
    }

    #[test]
    fn the_rendering_is_the_same_every_time() {
        let facts = ClusterFacts::default();
        let a = render_default(
            &harness(json!({"ingress": {"host": "a.example.com"}})),
            IMAGE,
            &facts,
            &OpenBaoSettings::default(),
        )
        .unwrap();
        let b = render_default(
            &harness(json!({"ingress": {"host": "a.example.com"}})),
            IMAGE,
            &facts,
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert_eq!(a.objects, b.objects);
        assert!(kinds_of(&a).contains(&"Ingress/bot".to_owned()));
    }

    #[tokio::test]
    async fn the_facts_carry_the_owner_the_namespace_names() {
        let fake = FakeCluster::new();
        let cluster = fake.cluster();
        let namespace = |owner: Option<&str>| {
            let mut object = json!({"apiVersion": "v1", "kind": "Namespace",
                "metadata": {"name": "bot", "labels": {AGENT_LABEL: "bot", MANAGED_BY: MANAGER}}});
            if let Some(owner) = owner {
                object["metadata"]["annotations"] = json!({crate::owner::OWNER_ANNOTATION: owner});
            }
            object
        };
        cluster
            .ensure(&kinds::NAMESPACE, None, &namespace(None))
            .await
            .unwrap();
        assert_eq!(read_facts(&cluster, "bot").await.owner, None);

        cluster
            .ensure(
                &kinds::NAMESPACE,
                None,
                &namespace(Some("github.com/a/b#x.harness.json")),
            )
            .await
            .unwrap();
        let facts = read_facts(&cluster, "bot").await;
        assert_eq!(facts.namespace.as_deref(), Some("bot"));
        assert_eq!(
            facts.owner.as_deref(),
            Some("github.com/a/b#x.harness.json")
        );
    }
}
