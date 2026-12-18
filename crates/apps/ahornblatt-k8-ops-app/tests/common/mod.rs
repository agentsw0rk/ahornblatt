//! A fake cluster with SPIRE installed and a fake OpenBao behind the API server's service proxy.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::atomic::AtomicU16;
use std::sync::{Arc, Mutex};

#[allow(unused_imports)] // each test file uses some of them
pub use ahornblatt_cluster_setup::testing::{
    BaoState, FakeEnv, bao_call, fake_env, oidc_ready, policy_allows, policy_capabilities,
    seed_spire,
};
use ahornblatt_k8_ops_app::{Cli, Io, Services, execute};
use ahornblatt_k8s::testing::FakeCluster;
use clap::Parser;
use serde_json::{Value, json};

pub use ahornblatt_cluster_setup::testing::DOMAIN;

/// A CA certificate with the URI SAN `spiffe://<domain>` (made with openssl, see the x509 tests).
pub fn ca_pem(domain: &str) -> &'static str {
    match domain {
        "example.org" => include_str!("example.org.pem"),
        "agentswork.de" => include_str!("agentswork.de.pem"),
        "other.test" => include_str!("other.test.pem"),
        _ => panic!("no test CA for {domain}"),
    }
}

pub struct Env {
    pub fake: FakeCluster,
    pub bao: Arc<Mutex<BaoState>>,
    pub token: Option<String>,
    /// The status `/health` of a deployed agent answers through the service proxy.
    pub health: Arc<AtomicU16>,
    /// What host names resolve to for the egress policies (nothing by default).
    pub dns: Mutex<BTreeMap<String, Vec<std::net::IpAddr>>>,
}

pub struct Run {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Run {
    pub fn all(&self) -> String {
        format!("{}{}", self.out, self.err)
    }
}

/// SPIRE as k3s runs it, with a fake OpenBao that has the token's capabilities of an admin.
pub fn env() -> Env {
    let FakeEnv { fake, bao, health } = fake_env(DOMAIN);
    Env {
        fake,
        bao,
        token: Some("root-token".into()),
        health,
        dns: Mutex::new(BTreeMap::new()),
    }
}

impl Env {
    /// Runs one command line (without the program name) with `stdin`.
    pub async fn run(&self, args: &[&str], stdin: &str) -> Run {
        let mut argv = vec!["ahornblatt-k8-ops"];
        argv.extend(args);
        let cli = Cli::try_parse_from(argv).expect("arguments parse");
        let mut services = Services::new(
            cli.settings.clone(),
            self.fake.cluster(),
            self.token.clone(),
        );
        services.resolver =
            ahornblatt_k8_ops_app::Resolver::Fixed(self.dns.lock().unwrap().clone());
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut input = Cursor::new(stdin.as_bytes().to_vec());
        let code = {
            let mut io = Io::new(&mut out, &mut err, &mut input);
            execute(cli.command, &services, &mut io).await
        };
        Run {
            code,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    /// `identity install` with fixed Entra settings.
    pub async fn install_identity(&self, image: &str) {
        let run = self
            .run(
                &[
                    "identity",
                    "install",
                    "--tenant",
                    "11111111-1111-1111-1111-111111111111",
                    "--issuer",
                    "https://entra.example.com/11111111-1111-1111-1111-111111111111/v2.0",
                    "--audience",
                    "22222222-2222-2222-2222-222222222222",
                    "--jwks-url",
                    "https://entra.example.com/keys",
                    "--image",
                    image,
                ],
                "",
            )
            .await;
        assert_eq!(run.code, 0, "{}", run.all());
    }

    /// Everything the tool needs in OpenBao and the cluster for `agent add`.
    pub async fn prepare(&self) {
        assert_eq!(self.run(&["oidc", "install"], "").await.code, 0);
        oidc_ready(&self.fake);
        assert_eq!(self.run(&["openbao", "setup"], "").await.code, 0);
    }

    /// From now on every call is checked against the policy `name` as written to OpenBao, like
    /// a token that has only that policy.
    pub fn restrict_to(&self, name: &str) {
        let mut bao = self.bao.lock().unwrap();
        assert!(bao.policies.contains_key(name), "no policy {name}");
        bao.enforce = Some(name.to_owned());
        bao.token_policies = vec![name.to_owned()];
        bao.capabilities = Some(Vec::new());
    }

    pub fn bao_writes(&self) -> usize {
        self.bao.lock().unwrap().writes.len()
    }
}

impl Env {
    /// Stores a grant of the identity service as it does: metadata and refresh token apart.
    pub fn store_grant(&self, grant: Value) {
        let id = grant["id"].as_str().unwrap().to_owned();
        let mut bao = self.bao.lock().unwrap();
        bao.kv
            .insert(format!("kv/identity/grants/{id}"), vec![String::new()]);
        bao.kv_data
            .insert(format!("kv/identity/grants/{id}"), grant);
        bao.kv.insert(
            format!("kv/identity/grant-tokens/{id}"),
            vec![String::new()],
        );
        bao.kv_data.insert(
            format!("kv/identity/grant-tokens/{id}"),
            json!({"refresh_token": "rt-secret"}),
        );
    }
}
