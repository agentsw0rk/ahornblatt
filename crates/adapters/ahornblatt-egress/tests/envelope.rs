//! The destinations of worker envelopes (ADR-0142 D4, stage 3).

use ahornblatt_egress::{Destination, Options, Phase, derive_envelopes};
use ahornblatt_spec::WorkerEnvelope;
use serde_json::{Value, json};

fn envelope(value: Value) -> WorkerEnvelope {
    WorkerEnvelope::parse(&value.to_string()).unwrap()
}

fn targets(all: &[Destination]) -> Vec<String> {
    all.iter().map(Destination::target).collect()
}

#[test]
fn the_models_hosts_and_agents_of_an_envelope_are_its_destinations() {
    let research = envelope(json!({
        "models": ["anthropic:claude-sonnet-*", "openai:gpt-5-mini"],
        "network": { "allowed_hosts": ["*.atlassian.net", "api.github.com"] },
        "agent_tools": ["harness:reviewer", "https://agents.example/review"]
    }));

    let all = derive_envelopes(&[("research", &research)], &Options::default());

    let found = targets(&all);
    for expected in [
        "https://api.anthropic.com:443",
        "https://api.openai.com:443",
        "https://*.atlassian.net:443",
        "https://api.github.com:443",
        "https://agents.example:443",
    ] {
        assert!(
            found.iter().any(|t| t == expected),
            "{expected} in {found:?}"
        );
    }
    // A `harness:` reference is for the caller to resolve; no destination of its own here.
    assert!(!found.iter().any(|t| t.contains("reviewer")), "{found:?}");
    assert!(all.iter().all(|d| d.phase == Phase::Run));
    let anthropic = all
        .iter()
        .find(|d| d.host.as_deref() == Some("api.anthropic.com"))
        .unwrap();
    assert_eq!(anthropic.purpose, "model (anthropic)");
    assert_eq!(anthropic.pointer, "research:/models/0");
}

#[test]
fn a_pool_has_the_union_of_its_envelopes_merged() {
    let research = envelope(json!({
        "models": ["anthropic:*"], "network": { "allowed_hosts": ["api.github.com"] }
    }));
    let summarizer = envelope(json!({
        "models": ["anthropic:*", "ollama:*"], "network": { "allowed_hosts": ["api.github.com"] }
    }));

    let all = derive_envelopes(
        &[("research", &research), ("summarizer", &summarizer)],
        &Options::default(),
    );

    let found = targets(&all);
    assert_eq!(
        found
            .iter()
            .filter(|t| *t == "https://api.github.com:443")
            .count(),
        1,
        "{found:?}"
    );
    assert!(
        found.iter().any(|t| t == "http://localhost:11434"),
        "{found:?}"
    );
    let github = all
        .iter()
        .find(|d| d.host.as_deref() == Some("api.github.com"))
        .unwrap();
    assert!(github.pointer.contains("research:") && github.pointer.contains("summarizer:"));
}

#[test]
fn an_envelope_without_models_hosts_or_packages_has_no_destination() {
    let closed = envelope(json!({}));

    assert!(derive_envelopes(&[("closed", &closed)], &Options::default()).is_empty());
}

#[test]
fn the_sources_of_packages_and_catalogs_are_needed_while_the_worker_runs() {
    let packages = envelope(json!({
        "tool_packages": [
            { "git": "https://github.com/acme/tools", "path": "fetch", "tag": "fetch-v1.0.0" },
            { "oci": "registry.example/acme/jira:1.0.0" }
        ],
        "package_catalogs": [
            { "git": "https://git.example/catalog", "signers": ["owner"] }
        ]
    }));

    let all = derive_envelopes(&[("p", &packages)], &Options::default());

    let found = targets(&all);
    for expected in [
        "https://github.com:443",
        "https://registry.example:443",
        "https://git.example:443",
    ] {
        assert!(
            found.iter().any(|t| t == expected),
            "{expected} in {found:?}"
        );
    }
    assert!(all.iter().all(|d| d.phase == Phase::Run));
}

#[test]
fn openbao_and_the_trace_collector_come_from_the_options() {
    let closed = envelope(json!({}));
    let options = Options {
        credentials_toml: Some("[credentials.openbao]\naddress = \"https://bao.example:8200\"\n"),
        otel: true,
    };

    let all = derive_envelopes(&[("closed", &closed)], &options);

    assert!(targets(&all).contains(&"https://bao.example:8200".to_owned()));
    assert!(
        all.iter()
            .any(|d| d.from_env.as_deref() == Some("OTEL_EXPORTER_OTLP_ENDPOINT"))
    );
}

#[test]
fn the_module_hosts_of_catalogs_are_destinations_too() {
    let research = envelope(json!({
        "package_catalogs": [
            { "git": "https://github.com/acme/packages", "signers": ["owner"] },
            { "git": "https://git.example/catalog", "signers": ["owner"],
              "module_url": "https://releases.example.com/{tag}/{file}" },
            { "git": "https://plain.example/catalog", "signers": ["owner"] }
        ]
    }));

    let all = derive_envelopes(&[("research", &research)], &Options::default());

    let found = targets(&all);
    for expected in [
        "https://github.com:443",
        "https://release-assets.githubusercontent.com:443",
        "https://objects.githubusercontent.com:443",
        "https://git.example:443",
        "https://releases.example.com:443",
        "https://plain.example:443",
    ] {
        assert!(
            found.iter().any(|t| t == expected),
            "{expected} in {found:?}"
        );
    }
    // Nothing beyond the repository hosts and the module hosts.
    assert_eq!(found.len(), 6, "{found:?}");
}
