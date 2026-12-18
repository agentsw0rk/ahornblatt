//! The delegation probe (ADR-0144): a plain service that shows, call by call, whether the
//! caller's workload identity and the person's Txn-Token are valid. No model, no spec, no tool.
//!
//! [`whoami_router`] is served over mTLS ([`crate::SpiffeInbound::serve`]); [`page_router`] (the
//! last calls, the counter-check buttons) is bound to loopback only (decision D4: it shows
//! people's names); [`health_router`] carries no data. A token never appears in an answer, a page
//! or a log line; the last verified one is kept in memory for the counter-checks only.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use ahornblatt_identity::{IdentityClient, LEEWAY_SECS, TxnClaims, peek_claims, tampered};
use ahornblatt_spiffe::SpiffeId;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::spiffe::PeerSpiffe;

/// How many calls the page lists.
pub const KEPT_CALLS: usize = 50;

/// One check of a call and its result.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub check: &'static str,
    pub ok: bool,
    pub reason: String,
}

/// What the probe answers for one call, and what it records.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    /// The HTTP status of the answer.
    pub status: u16,
    pub body: Value,
    #[serde(skip)]
    checks: Vec<Check>,
    #[serde(skip)]
    claims: Option<TxnClaims>,
}

/// One call in the list of the page.
#[derive(Debug, Clone, Serialize)]
struct Call {
    time: u64,
    status: u16,
    calling_agent: Option<String>,
    person: Option<Value>,
    txn: Option<String>,
    checks: Vec<Check>,
}

/// The probe: verifies calls and remembers the last ones.
pub struct Probe {
    client: Arc<IdentityClient>,
    own: SpiffeId,
    calls: Mutex<VecDeque<Call>>,
    last_token: Mutex<Option<String>>,
    log: ahornblatt_identity::log::Sink,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Probe {
    /// A probe with the identity service `client` (Txn-Tokens must name its trust domain as `aud`)
    /// and its own SPIFFE ID.
    pub fn new(client: Arc<IdentityClient>, own: SpiffeId) -> Arc<Self> {
        Self::with_log_sink(client, own, ahornblatt_identity::log::stderr_sink())
    }

    /// As [`new`](Self::new), with the call lines (ADR-0145 D2) going to `sink` (tests capture).
    pub fn with_log_sink(
        client: Arc<IdentityClient>,
        own: SpiffeId,
        sink: ahornblatt_identity::log::Sink,
    ) -> Arc<Self> {
        Arc::new(Self {
            client,
            own,
            calls: Mutex::new(VecDeque::new()),
            last_token: Mutex::new(None),
            log: sink,
        })
    }

    /// The checks of D2, in order, at time `now`: the caller, the `Txn-Token`'s presence and its
    /// validity (signature, `typ`, `iss`, `aud`, `exp`). The first failure ends the list.
    pub async fn evaluate(
        &self,
        peer: Option<&SpiffeId>,
        token: Option<&str>,
        now: u64,
    ) -> Outcome {
        let mut checks = Vec::new();
        let finish = |status: u16, checks: Vec<Check>, claims: Option<&TxnClaims>| {
            let verified = claims.is_some();
            let mut body = json!({
                "verified": verified,
                "calling_agent": peer.map(SpiffeId::as_str),
                "checks": &checks,
            });
            if let Some(claims) = claims {
                body["person"] =
                    json!({ "oid": claims.sub, "name": claims.name, "upn": claims.upn });
                body["txn"] = json!(claims.txn);
                body["purpose"] = json!(claims.purp);
                body["requested_by"] = json!(claims.req_wl);
                body["expires_in"] = json!(claims.exp.saturating_sub(now));
            }
            Outcome {
                status,
                body,
                checks,
                claims: claims.cloned(),
            }
        };
        let push = |checks: &mut Vec<Check>, check, ok, reason: String| {
            checks.push(Check { check, ok, reason });
        };
        let own_domain = self.own.trust_domain();
        match peer {
            Some(peer) if peer.trust_domain() == own_domain => push(
                &mut checks,
                "caller",
                true,
                format!("{peer} in {own_domain}"),
            ),
            Some(peer) => {
                push(
                    &mut checks,
                    "caller",
                    false,
                    format!("{peer} is not in {own_domain}"),
                );
                return finish(403, checks, None);
            }
            None => {
                push(&mut checks, "caller", false, "no client certificate".into());
                return finish(401, checks, None);
            }
        }
        let Some(token) = token.filter(|token| !token.is_empty()) else {
            push(
                &mut checks,
                "txn_token_present",
                false,
                "no Txn-Token header".into(),
            );
            return finish(401, checks, None);
        };
        push(
            &mut checks,
            "txn_token_present",
            true,
            "header Txn-Token".into(),
        );
        match self.client.verify_strict(token, now).await {
            Ok(claims) => {
                push(
                    &mut checks,
                    "txn_token_valid",
                    true,
                    "signature, typ, iss, aud, exp".into(),
                );
                finish(200, checks, Some(&claims))
            }
            Err(error) => {
                push(&mut checks, "txn_token_valid", false, error.to_string());
                finish(error.status(), checks, None)
            }
        }
    }

    /// Answers one call to `/whoami` and records it (and, if valid, keeps its token for the
    /// counter-checks).
    async fn whoami(&self, peer: Option<&SpiffeId>, token: Option<&str>) -> Outcome {
        let at = now();
        let outcome = self.evaluate(peer, token, at).await;
        if let Some(token) = token
            && outcome.claims.is_some()
        {
            *self.last_token.lock().unwrap() = Some(token.to_owned());
        }
        let call = Call {
            time: at,
            status: outcome.status,
            calling_agent: peer.map(|peer| peer.to_string()),
            person: outcome
                .claims
                .as_ref()
                .map(|c| json!({ "oid": c.sub, "name": c.name, "upn": c.upn })),
            txn: outcome.claims.as_ref().map(|c| c.txn.clone()),
            checks: outcome.checks.clone(),
        };
        // One line, no token: who, which chain, how it ended.
        ahornblatt_identity::log::log_line(
            &self.log,
            ahornblatt_identity::log::Level::Info,
            "probe",
            "probe_call",
            &[
                ("calling_agent", json!(call.calling_agent)),
                ("txn", json!(call.txn)),
                ("status", json!(call.status)),
            ],
        );
        let mut calls = self.calls.lock().unwrap();
        calls.push_front(call);
        calls.truncate(KEPT_CALLS);
        outcome
    }

    /// A counter-check (`tampered`, `none` or `expired`) against the same [`evaluate`](Self::evaluate)
    /// the endpoint uses, as the probe itself. `Err`: why it cannot run.
    pub async fn self_test(&self, kind: &str) -> Result<Outcome, String> {
        let last = self.last_token.lock().unwrap().clone();
        let need_call = || "make one call first (no verified token to test with)".to_owned();
        let at = now();
        let (token, at) = match kind {
            "none" => (None, at),
            "tampered" => (
                Some(tampered(&last.ok_or_else(need_call)?).ok_or("the last token has no sub")?),
                at,
            ),
            "expired" => {
                let token = last.ok_or_else(need_call)?;
                let exp = peek_claims(&token).and_then(|claims| claims["exp"].as_u64());
                (
                    Some(token),
                    exp.ok_or("the last token has no exp")? + LEEWAY_SECS + 1,
                )
            }
            other => return Err(format!("unknown test '{other}'")),
        };
        Ok(self.evaluate(Some(&self.own), token.as_deref(), at).await)
    }
}

/// `/whoami` (any method) over mTLS.
pub fn whoami_router(probe: Arc<Probe>) -> Router {
    Router::new()
        .route("/whoami", any(whoami))
        .merge(health_router())
        .with_state(probe)
}

/// `GET /health` only.
pub fn health_router() -> Router<Arc<Probe>> {
    Router::new().route("/health", get(|| async { "ok" }))
}

async fn whoami(State(probe): State<Arc<Probe>>, request: axum::extract::Request) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<PeerSpiffe>>()
        .map(|ConnectInfo(PeerSpiffe(id))| id.clone());
    let token = request
        .headers()
        .get("txn-token")
        .and_then(|value| value.to_str().ok());
    let outcome = probe.whoami(peer.as_ref(), token).await;
    (
        StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        [(header::CACHE_CONTROL, "no-store")],
        Json(outcome.body),
    )
        .into_response()
}

/// The page and the counter-checks; for loopback only, and it answers only to the host names
/// `localhost` and `127.0.0.1` (a name that points at loopback by DNS rebinding gets 403).
pub fn page_router(probe: Arc<Probe>) -> Router {
    Router::new()
        .route("/", get(page))
        .route("/selftest/{kind}", post(self_test))
        .layer(axum::middleware::from_fn(local_host_only))
        .with_state(probe)
}

async fn local_host_only(request: axum::extract::Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .and_then(|host| {
            host.rsplit_once(':')
                .map_or(Some(host), |(name, _)| Some(name))
        })
        .unwrap_or_default();
    if matches!(host, "localhost" | "127.0.0.1") {
        next.run(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

async fn self_test(State(probe): State<Arc<Probe>>, Path(kind): Path<String>) -> Response {
    match probe.self_test(&kind).await {
        Ok(outcome) => Json(json!({
            "status": outcome.status,
            "reason": outcome.body["checks"].as_array().and_then(|c| c.last())
                .and_then(|c| c["reason"].as_str()).unwrap_or_default(),
        }))
        .into_response(),
        Err(reason) => (StatusCode::CONFLICT, Json(json!({ "error": reason }))).into_response(),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn clock(time: u64) -> String {
    let day = time % 86_400;
    format!(
        "{:02}:{:02}:{:02} UTC",
        day / 3600,
        day % 3600 / 60,
        day % 60
    )
}

async fn page(State(probe): State<Arc<Probe>>) -> Html<String> {
    let mut rows = String::new();
    for call in probe.calls.lock().unwrap().iter() {
        let person = call.person.as_ref().map_or(String::from("-"), |person| {
            format!(
                "{} ({}) {}",
                escape(person["name"].as_str().unwrap_or("?")),
                escape(person["upn"].as_str().unwrap_or("?")),
                escape(person["oid"].as_str().unwrap_or("?")),
            )
        });
        let checks: String = call
            .checks
            .iter()
            .map(|check| {
                format!(
                    "<span style=\"color:{}\">{} {}: {}</span><br>",
                    if check.ok { "green" } else { "red" },
                    if check.ok { "ok" } else { "FAIL" },
                    check.check,
                    escape(&check.reason)
                )
            })
            .collect();
        rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            clock(call.time),
            call.status,
            escape(call.calling_agent.as_deref().unwrap_or("-")),
            person,
            escape(call.txn.as_deref().unwrap_or("-")),
            checks
        ));
    }
    Html(format!(
        "<!doctype html><meta charset=utf-8><title>delegation probe</title>\
<body style=\"font-family:sans-serif\"><h1>delegation probe</h1>\
<p>The last {KEPT_CALLS} calls to /whoami (newest first, kept in memory).</p>\
<p>Counter-checks: <button onclick=\"t('tampered')\">tampered</button> \
<button onclick=\"t('none')\">no token</button> <button onclick=\"t('expired')\">expired</button> \
<code id=out></code></p>\
<table border=1 cellpadding=4><tr><th>time</th><th>status</th><th>calling agent</th><th>person</th>\
<th>txn</th><th>checks</th></tr>{rows}</table>\
<script>async function t(k){{const r=await fetch('/selftest/'+k,{{method:'POST'}});\
const j=await r.json();document.getElementById('out').textContent=\
j.error?j.error:k+' -> '+j.status+' '+j.reason}}</script>"
    ))
}

/// Serves the probe until SIGTERM or SIGINT with its workload identity `identity`: `/whoami` over
/// mTLS on the SPIFFE port of `settings`, `/health` on `health_port` (all addresses, no data) and
/// the page on `page_port` of the loopback address only (D4).
#[cfg(feature = "service")]
pub async fn serve_probe(
    client: Arc<IdentityClient>,
    identity: Arc<dyn ahornblatt_spiffe::Identity>,
    settings: &ahornblatt_host::config::SpiffeServiceConfig,
    health_port: u16,
    page_port: u16,
) -> Result<(), String> {
    use std::net::{Ipv4Addr, SocketAddr};
    let own = identity
        .id()
        .ok_or("the workload identity has no SPIFFE ID")?;
    let mut accepted = vec![own.trust_domain().to_owned()];
    accepted.extend(settings.trust_domains.iter().cloned());
    accepted.dedup();
    let inbound = crate::spiffe::SpiffeInbound::with_identity(
        settings.port,
        identity,
        crate::spiffe::CallerMap::empty(),
        settings.audience.clone(),
        &accepted,
        false,
    )?;
    let probe = Probe::new(client, own);
    let bind = |ip: Ipv4Addr, port: u16| async move {
        tokio::net::TcpListener::bind(SocketAddr::new(ip.into(), port))
            .await
            .map_err(|error| format!("port {port}: {error}"))
    };
    let mtls = bind(Ipv4Addr::UNSPECIFIED, inbound.port).await?;
    let health = bind(Ipv4Addr::UNSPECIFIED, health_port).await?;
    let page = bind(Ipv4Addr::LOCALHOST, page_port).await?;
    eprintln!(
        "ahornblatt delegation-probe: mTLS port {}, /health on {health_port}, page on 127.0.0.1:{page_port}",
        inbound.port
    );
    let shutdown = crate::service::shutdown_signal();
    let serve = |listener, router: Router| {
        let shutdown = shutdown.clone();
        async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown)
                .await
                .map_err(|error| error.to_string())
        }
    };
    let (health, page, mtls) = tokio::join!(
        serve(health, health_router().with_state(Arc::clone(&probe))),
        serve(page, page_router(Arc::clone(&probe))),
        inbound.serve(mtls, whoami_router(probe), shutdown.clone()),
    );
    health.and(page).and(mtls)
}
