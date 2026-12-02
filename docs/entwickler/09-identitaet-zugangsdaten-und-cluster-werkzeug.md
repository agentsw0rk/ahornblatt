# Kapitel 9: Identität, Zugangsdaten und Cluster-Werkzeug

Die Kapitel 1 bis 8 handeln vom Agenten selbst. Dieses Kapitel handelt vom Boden, auf dem er steht, wenn er in Kubernetes läuft: **wer der Agent ist** (eine SPIFFE-Identität aus SPIRE), **woher seine Geheimnisse kommen** (ein Geheimnis-Broker, OpenBao, statt Umgebungsvariablen) und **wie ein Cluster dafür eingerichtet wird** (das Betriebsprogramm `ahornblatt-k8-ops`). Fünf Crates tragen das, und du begegnest ihnen, wenn du eine Zugangsdaten-Quelle ergänzt, ändern willst, was das Betriebsprogramm anlegt, oder einen Test schreibst, der einen Kubernetes-API-Server braucht.

Die Nutzersicht beschreibt das Nutzerhandbuch in [Kapitel 12](../handbuch/12-zugangsdaten-aus-openbao.md) (Zugangsdaten aus OpenBao mit SPIFFE) und [Kapitel 13](../handbuch/13-cluster-einrichten.md) (`ahornblatt-k8-ops`). Dieses Kapitel wiederholt sie nicht; es geht um den Code. Die Entscheidungen stehen in
[ADR-0109](../adr/0109-workload-identity-with-spiffe.md),
[ADR-0110](../adr/0110-workload-identity-for-tools-and-credentials.md),
[ADR-0120](../adr/0120-ahornblatt-k8-ops.md) und
[ADR-0121](../adr/0121-ahornblatt-k8-ops-agent-deploy.md), einschließlich ihrer Implementierungshinweise und Live-Prüfungen. Du solltest [Kapitel 1](01-architektur.md) (Schichten, Ports und Adapter) und [Kapitel 5](05-erweitern.md) (Ports und Adapter in der Praxis) kennen.

## 9.1 Die Crates und wer von wem abhängt

| Crate | Schicht | Aufgabe |
|---|---|---|
| [`ahornblatt-spiffe`](../../crates/adapters/ahornblatt-spiffe/AGENTS.md) | Adapter | Der Port `WorkloadIdentity` (eine JWT-SVID für ein Publikum) und ein eigener, minimaler Workload-API-Client |
| [`ahornblatt-openbao`](../../crates/adapters/ahornblatt-openbao/AGENTS.md) | Adapter | Die HTTP-API von OpenBao: JWT-Anmeldung und KV-Lesen (Agenten) sowie die Admin-Aufrufe der Einrichtung (Betreiber) |
| [`ahornblatt-credentials`](../../crates/adapters/ahornblatt-credentials/AGENTS.md) | Adapter | Der Abschnitt `[credentials]` und `CredentialEnv`, ein `Env`, das zugeordnete Variablen aus `file:`- und `openbao:`-Quellen beantwortet |
| [`ahornblatt-identity`](../../crates/adapters/ahornblatt-identity/AGENTS.md) | Adapter | Delegation (ADR-0111): Txn-Tokens, Personen-Tokens von Entra und der Signierschlüssel hinter Ports, die Entscheidungen des Identitätsdienstes und der Client des Agenten ([9.9](#99-delegation-ahornblatt-identity)) |
| [`ahornblatt-k8s`](../../crates/adapters/ahornblatt-k8s/AGENTS.md) | Adapter | `Cluster`, eine kleine JSON-API über kube-rs, und (Feature `testing`) `FakeCluster` |
| [`ahornblatt-egress`](../../crates/adapters/ahornblatt-egress/AGENTS.md) | Adapter | Die Ziele eines Agentenbaums, aus seinen Specs abgeleitet (`derive_tree`), die eine Tabelle der Standardadressen der Modellanbieter und `resolve_all` für `from_env` |
| [`ahornblatt-agent-deploy`](../../crates/adapters/ahornblatt-agent-deploy/AGENTS.md) | Adapter | Die Objekte von `agent deploy`: ein reines `render(&DeployInput)` plus die Lesevorgänge, die die Eingabe liefern (Dateien des Agentenbaums, Aufrufer, Egress-Richtlinie); von Betriebsprogramm und später dem Studio gemeinsam genutzt (ADR-0128 H11) |
| [`ahornblatt-k8-ops-app`](../../crates/apps/ahornblatt-k8-ops-app/AGENTS.md) | Apps | Das Betriebsprogramm: Bibliothek `ahornblatt_k8_ops_app`, Binärdatei `ahornblatt-k8-ops` |

```mermaid
flowchart LR
  cfg[ahornblatt-config<br/>Env, VARIABLES]
  spiffe[ahornblatt-spiffe]
  bao[ahornblatt-openbao]
  creds[ahornblatt-credentials]
  k8s[ahornblatt-k8s]
  tree[ahornblatt-agent-tree]
  host[ahornblatt-host<br/>feature credentials]
  ops[ahornblatt-k8-ops-app]
  deployobjs[ahornblatt-agent-deploy]
  deployobjs --> k8s & tree
  spiffe --> cfg
  creds --> cfg & spiffe & bao
  host --> creds & spiffe
  ops --> cfg & k8s & bao & tree & deployobjs
```

Drei Dinge fallen auf:

- **Die Laufzeit des Agenten sieht nie Kubernetes.** `ahornblatt-k8s` (kube-rs, k8s-openapi) wird nur von `ahornblatt-k8-ops-app` gelinkt. `ahornblatt-host` bindet `ahornblatt-credentials` und `ahornblatt-spiffe` hinter seinem Cargo-Feature `credentials` ein (in `default`, außerdem ein Feature der Fassade `ahornblatt` und der CLI). Ein erzeugter Dienst zahlt also für einen HTTP-Client und `h2`, nicht für einen Kubernetes-Client.
- **`ahornblatt-openbao` wird geteilt.** Die Zugangsdaten-Quelle des Agenten und das Betriebsprogramm nutzen dieselben `Bao`-Aufrufe. Anmeldung und KV-Lesen wurden von `ahornblatt-credentials` dorthin verschoben, ohne Verhalten oder Fehlertexte zu ändern (die Tests von `ahornblatt-credentials` blieben grün).
- **`ahornblatt-k8-ops-app` ist ein App-Crate, das kein anderes App-Crate berühren darf.** `cargo xtask check-arch` lehnt eine Abhängigkeit auf Host, Server, CLI, Fassade oder Tools-App ab und lehnt jedes App-Crate ab, das von ihm abhängt (`arch::K8S_OPS_APP` in `xtask/src/arch.rs`). Es darf Adapter nutzen, darunter `ahornblatt-agent-tree` (liest die Dateien des Agenten für `agent deploy --spec`; dadurch kommen die Tool-Build-Crates in die Binärdatei) und `ahornblatt-spec`. Von `ahornblatt-config` nutzt es nur `VARIABLES`, um Variablennamen zu prüfen.

## 9.2 Workload-Identität: `ahornblatt-spiffe`

### Der Port und das Token

```rust
pub trait WorkloadIdentity: Send + Sync {
    fn jwt_svid<'a>(&'a self, audience: &'a str) -> BoxFuture<'a, Result<JwtSvid, SpiffeError>>;
}
```

Mehr braucht ahornblatt heute nicht von einer Identität: eine JWT-SVID (ein kurzlebiges, signiertes Token, das die SPIFFE-ID des Workloads nennt, `spiffe://<trust domain>/ns/<namespace>/sa/<service account>`) für ein Publikum. Der Port ist absichtlich ein Trait: Die X.509-Seite und die Prüfung eingehender Tokens sind weitere Methoden (siehe unten „mTLS und eingehende Aufrufer“), damit Zugangsdaten-Quellen sowie die A2A- und MCP-Clients nie den Transport sehen.

`JwtSvid` hält das Token und die SPIFFE-ID. `token()` ist die Zugangsdaten; `spiffe_id()` dient Logs und Fehlern („login as spiffe://…“). Seine `Debug`-Implementierung zeigt die ID und verbirgt das Token (`finish_non_exhaustive`), und auch `SpiffeError` enthält nie ein Token. Behalte das bei, wenn du Felder ergänzt: Ein Token, das in einer Logzeile in einem `{:?}` landet, ist ein Leck.

### Ein eigener Workload-API-Client statt des Crates `spiffe`

`WorkloadApiClient` spricht gRPC (`FetchJWTSVID`) mit dem SPIRE-Agenten über den Unix-Socket, den `SPIFFE_ENDPOINT_SOCKET` nennt (`ENDPOINT_VARIABLE`, `unix:///path`; `from_env` liefert ohne sie `None`, sodass sich für Aufbauten ohne SPIRE nichts ändert). Er baut direkt auf `h2` auf, und die Protobuf-Nachrichten in `src/proto.rs` sind von Hand geschrieben, mit dem `prost`-Derive neben `proto/workload.proto`.

Warum nicht das Crate `spiffe`? Es ließe sich offline bauen, aber es zieht `tonic`, `prost-build` und `protox`, `jsonwebtoken` und `x509-parser` in jeden Build, nur für einen unären Aufruf, und das offline Builder-Image ([ADR-0096](../adr/0096-builder-and-cli-images.md)) müsste sie mitführen (ADR-0109, Implementierungshinweise). `h2` ist ohnehin über `reqwest` und `hyper` in der Lockdatei.
Für dich heißt das: kein `protoc`, keine Codeerzeugung zur Bauzeit, nichts zu committen, das auseinanderlaufen könnte. Der Client setzt den Header `workload.spiffe.io: true`, den die API verlangt, und verbindet sich je Aufruf neu, sodass ein neu gestarteter SPIRE-Agent keine Behandlung braucht. Wenn du einen Aufruf ergänzt (etwa `FetchX509SVID`), trage die Nachrichtentypen von Hand in `proto.rs` ein und erweitere `proto/workload.proto`.

### Der Wiederholungsversuch beim Start

Ein Pod startet meist, bevor spire-controller-manager seinen Registrierungseintrag angelegt und der SPIRE-Agent ihn übernommen hat. Im Live-Betrieb gefunden (ADR-0110): Der erste Aufruf bekommt dann `PERMISSION_DENIED` („no identity issued“, gRPC-Status 7), und ahornblatt scheiterte früher sofort. `jwt_svid` wiederholt jetzt:

- **Vorübergehend** (`is_transient`): `SpiffeError::Unavailable` (Socket fehlt oder ist nicht erreichbar) und `SpiffeError::Refused` mit Status 7 (`PERMISSION_DENIED`) oder 14 (`UNAVAILABLE`). Alles andere kehrt sofort zurück.
- **Pause** ab 200 ms, sich verdoppelnd bis 5 s (`with_first_backoff` verkürzt die erste Pause in Tests).
- **Frist** standardmäßig 30 s; `SPIFFE_FETCH_TIMEOUT` (`FETCH_TIMEOUT_VARIABLE`, `30s`, `250ms`, `1m`) oder `with_fetch_timeout` ändern sie, `0s` versucht genau einmal. Bei Ablauf der Frist ist der Fehler `SpiffeError::GaveUp`, der sagt, wie lange gewartet wurde und was der letzte Fehler war.

`agent deploy` setzt `SPIFFE_FETCH_TIMEOUT=2m` im Pod, weil eine erste Identität auf einem ausgelasteten Cluster länger als 30 s dauern kann. Wenn du einen weiteren vorübergehenden Fall ergänzt, nimm ihn in `is_transient` auf und schreibe zuerst den Test (siehe unten).

### Tests ohne SPIRE

Das Feature `testing` (in deinen `dev-dependencies` aktivieren) stellt bereit:

- `FakeIdentity`: ein `WorkloadIdentity` im selben Prozess mit Test-Tokens (`FakeIdentity::new(id)`, `fail_with(reason)`, `audiences()` zeigt, was angefragt wurde). Nutze es überall dort, wo ein Unit-Test eine Identität braucht.
- `FakeWorkloadApi`: ein echter Workload-API-Server (auf `h2`, auf einem Unix-Socket, den du ihm gibst; für den Pfad `ahornblatt_test::TestDir`). `start(socket, id, registered)` antwortet mit `PERMISSION_DENIED` für einen nicht registrierten Workload und prüft den Sicherheits-Header; `start_denying(socket, id, n)` verweigert die ersten `n` Aufrufe und stellt danach aus, so wird der Wiederholungsversuch getestet; `endpoint()` ist die `unix:`-Adresse, `requests()` die angefragten Publikumsangaben.
- `test_token` und `test_token_claims`: Tokens in der Form von JWT-SVIDs, aber nicht signiert.

`tests/workload_api.rs` ist das Muster: den Fake starten, einen `WorkloadApiClient` bauen, aufrufen, prüfen. Es deckt den Normalfall ab, einen abgelehnten Workload, einen fehlenden Socket, den Endpunkt aus der Umgebung, das Warten auf den Eintrag, einen Socket, der später erscheint, die Frist und die Frist aus `SPIFFE_FETCH_TIMEOUT`.

### mTLS und eingehende Aufrufer (ADR-0109, Stufen 1 und 2)

Stufe 1 (ausgehendes mTLS und JWT-SVIDs für A2A und MCP) und Stufe 2 (HTTPS im Dienst, Prüfung der Aufrufer, Abbildung von SPIFFE-IDs auf Nutzer) sind gebaut; davon ist nichts offen. Sie erweitern dieses Crate und diesen Port. Die Aufrufer sind die A2A- und MCP-Clients (`ahornblatt-a2a`, `ahornblatt-mcp`) und der Dienst (`ahornblatt-server`), die den Port wie die Zugangsdaten-Quellen vom Host erhalten. Wie Dienst und Clients ihn nutzen, steht in [Kapitel 8](08-server-und-protokolle.md#authentifizierung-mit-spiffe).

Der Port besteht aus zwei Traits und einem Bündel. `WorkloadIdentity` ergänzt `validate_jwt_svid(token, audience) -> SpiffeId`: Der SPIRE-Agent prüft Signatur, Ablauf und Publikum (`ValidateJWTSVID`), ahornblatt hat also keine JWT-Kryptografie; ein abgelehntes Token ist ein `SpiffeError::Refused`, für das `is_invalid_token()` wahr ist. `TlsIdentity` hat `id()`, `client_tls(&SpiffeMatch) -> rustls::ClientConfig` und `server_tls(&[trust domains]) -> rustls::ServerConfig`; `Identity` ist beides. `WorkloadApiClient` ist der zustandslose JWT-Client; `SpiffeWorkload::connect(client)` startet außerdem die `X509Source`.

- **Live-Quelle** (`source.rs`): zwei Server-Streams, `FetchX509SVID` und `FetchX509Bundles`, aktualisieren die neueste SVID und das Bündel je Trust Domain; ein ausgefallener Stream wird mit der sich verdoppelnden Pause neu verbunden, und `connect` wartet bis zur Frist auf die erste SVID und das erste Bündel (`SpiffeError::GaveUp`).
- **Rotation ohne Neustart** (`tls.rs`): `ResolvesServerCert` und `ResolvesClientCert` lesen die Quelle bei jedem Handshake; die Prüfer ebenso. Bestehende Verbindungen behalten ihr Zertifikat; neue bekommen das neue.
- **Prüfer**: Die Kette wird mit `webpki` (`EndEntityCert::verify_for_usage`) gegen das Bündel der **eigenen Trust Domain des Zertifikats** geprüft, nicht gegen die Web-PKI und nicht gegen einen Hostnamen (SVIDs haben keinen DNS-Namen). Danach die SPIFFE-ID: Der Client prüft sie gegen das `SpiffeMatch` (`Id`, `Ids`, `TrustDomain`), der Server verlangt, dass die Trust Domain in seiner Liste akzeptierter Domains steht. Die ID ist der eine URI-SAN mit dem Schema `spiffe` (`der.rs` ist ein minimaler DER-Leser; zwei URI-SANs oder keiner werden abgelehnt). Nur TLS 1.3.
- **Ausgehend**: `ClientAuth` (`mtls` oder `jwt` mit Publikum) gibt den HTTP-Clients eine `rustls::ClientConfig` für `reqwest::ClientBuilder::use_preconfigured_tls` und pro Anfrage einen frischen Bearer. `ahornblatt-a2a` und `ahornblatt-mcp` nehmen sie (`connect_with_auth`, `connect_http_with_auth`, `connect_sse_with_auth`); der Host baut sie aus der Spec in `spiffe::client_auth`, je Prozess und Socket für die Identität (`spiffe::workload`). Erzeugte Crates provisionieren über denselben Host-Code.
- **Eingehend** (`ahornblatt-server`, `spiffe.rs` und `auth.rs`): `SpiffeInbound::start` (Identität, Aufruferdatei, akzeptierte Domains), `TlsListener` (ein `axum::serve::Listener`, der die Handshakes nebenläufig ausführt und Verbindungen mit `PeerSpiffe`, der geprüften ID, als Connect-Info liefert), `CallerMap` (die Abbildungsdatei; fragt alle zwei Sekunden den aufgelösten Pfad, mtime und Größe ab, sodass der `..data`-Symlink-Tausch einer ConfigMap bemerkt wird; eine ungültige neue Datei behält die alte Abbildung). `with_spiffe_auth` entscheidet in dieser Reihenfolge: (1) `ConnectInfo<PeerSpiffe>`; (2) ein Bearer, der wie ein JWT aussieht, wird mit `validate_jwt_svid` für das Publikum geprüft (ungültig: `401`, Workload-API nicht erreichbar: `503`); (3) die Token-Regeln. Eine zugeordnete ID wird `Caller::User(user)`, sodass alles Nutzerbezogene folgt; eine nicht zugeordnete ist `403`. `service::routers_with_history` baut die Routen einmal je Port (`ServiceRouters { main, mtls }`): Run, MCP und der Rest werden geteilt, A2A aber zweimal gebaut, weil die Agentenkarte den Endpunkt nennt, an den der Client dann sendet (`AHORNBLATT_SPIFFE_PUBLIC_URL`, Standard `https://localhost:<port>`; `spec serve` tut dasselbe). Der zusätzliche A2A-Port (`A2A_PORT`) gehört nicht zum mTLS-Entwurf: Er bleibt unverschlüsselt und nutzt JWT-SVIDs. Die ID des Aufrufers landet als `CallerSpiffe` in den Request-Extensions (nie ein Token). Von dort fließt sie als Text weiter: Die Handler (`/run`, `/run/stream`, `/api/chat`, das A2A-`rpc`, das MCP-Tool) setzen `RunExtras.caller`; der Interpreter reicht sie an `AgentRun::with_caller` weiter; bei erzeugten Diensten kopiert `GeneratedAgent::run` sie in `RunOptions.caller` des Hosts, dessen `handles()` sie in `RunHandles.caller` legt, und `RunHandles::start` ruft ebenfalls `with_caller` auf. Der Lebenszyklus meldet sie als `caller` in `AgentStarting`, und `OtelFeature` schreibt sie als `ahornblatt.caller` auf den Span `invoke_agent` (einen eigenen HTTP-Request-Span gibt es nicht).
- **`tls_refusal`** (`tls.rs`): `tls_refusal(&error) -> Option<String>` durchläuft eine Fehlerkette, auch innerhalb von `std::io::Error` (dessen `source()` verbirgt, was es umschließt), nach einem abgelehnten rustls-Handshake und liefert den Grund der Prüfer (`the server is <id>, expected <id>`) oder die eigene Meldung von rustls. Warum: Im Live-Test zeigte sich eine falsche `auth.spiffe.id` nur als `no connection ... (refused or given up after 30 s)`, weil reqwest einen gescheiterten Handshake als Verbindungsfehler meldet. `ahornblatt-a2a` und `ahornblatt-mcp` fragen sie, bevor sie auf die Verbindungsmeldung zurückfallen, und sagen `TLS handshake with <url> failed: <reason>; the call was not executed`. Tests: `ahornblatt-server/tests/spiffe_a2a.rs` und `ahornblatt-mcp/tests/spiffe.rs`.
- **Fakes** (Feature `testing`): `TestCa` stellt zur Testzeit SVIDs für gegebene IDs aus (P-256, die DER von Hand gebaut und mit aws-lc-rs signiert; kein `rcgen`); `FakeIdentity` ist der Port im selben Prozess (`rotate()`, `expire()`, `trust(ca)`); `FakeWorkloadApi` bedient JWT, `ValidateJWTSVID` und beide X.509-Streams auf einem Unix-Socket (`rotate()`, `add_bundle()`, `disconnect_streams()`). Test-Tokens tragen eine Platzhaltersignatur, die nur die Fakes akzeptieren.

Tests: `ahornblatt-spiffe/tests/mtls.rs` (Handshakes, Rotation, Streams, Prüfung), `ahornblatt-server/tests/spiffe.rs` (mTLS-Port, 403, JWT auf dem HTTP-Port, Neuladen nach einem Symlink-Tausch) und `tests/spiffe_a2a.rs` (der A2A-Client gegen den Server, beides mit Fakes), `ahornblatt-spec/tests/auth.rs` (Prüfung).

### Werkzeuge, die die Identität nutzen (ADR-0110, Stufe 1)

Die Identität erreicht vier weitere Stellen. Das Muster ist überall gleich: **der Host löst auf, das Tool empfängt**. Das Auflösen braucht die Workload-API (asynchron); Tools zu bauen ist synchron. Deshalb ist `provisioning::builtin_tools` asynchron und ruft zuerst `builtin::resolve_auth(builtin, env)` auf, das `builtin_tools.fetch.auth` und `git.auth` in `Arc<ClientAuth>` umwandelt (über `spiffe::client_auth`, Fehler benannt `builtin_tools.fetch.auth.<host>`) und sie den Tools in `builtin::Settings` übergibt. Erzeugte Crates provisionieren über denselben Code und verhalten sich daher gleich; es gibt keinen eigenen Pfad im Generator und keinen neuen langsamen Test.

- **`fetch`** (`ahornblatt-tools-web`): `FetchConfig.auth` ist eine Liste von `(Host-Muster, ClientAuth)`; je Sprung entscheidet der erste passende Eintrag. Der Client bekommt `use_preconfigured_tls(tls_config)` und/oder `bearer_auth(jwt)`, sodass eine Weiterleitung auf einen Host ohne Eintrag nichts mitschickt. Ein Identitäts-Host über `http://` wird in der Anfrage abgelehnt (`allow_http` gilt global, deshalb kann die Prüfung das nicht entscheiden); ein abgelehnter Handshake wird mit `tls_refusal` gemeldet.
- **Git-Tools** (`ahornblatt-tools-git`, `ahornblatt-git`): `GitConfig.auth` wird zu `Settings.auth` (mTLS im blockierenden reqwest-Client des eigenen Transports) und `Settings.bearer`. Der Transport ist blockierend und läuft in `spawn_blocking`, deshalb wird eine JWT-SVID im asynchronen Teil des Aufrufs (`call_json`) geholt und in `Settings` übergeben; sie geht nur an den Ursprung, wie das Token. `use_token` und `auth` schließen sich bei der Prüfung aus.
- **MCP über stdio** (`ahornblatt-mcp`, `ahornblatt-host`): `McpClient::spawn_with_env(command, args, env)`. `spawn` entfernt `SPIFFE_ENDPOINT_SOCKET` und `SPIFFE_FETCH_TIMEOUT` aus dem, was das Kind erbt (der Kindprozess startet nicht mit geleerter Umgebung, aber die Identität muss ausdrücklich freigegeben werden), und `mcp_servers.<n>.workload_api` fügt sie über `spiffe::workload_env` wieder hinzu. Das Kind bekommt die Identität des Agenten; SPIRE kann die Prozesse eines Pods nicht unterscheiden.
- **`run_command`**: `builtin_tools.command.workload_api` fügt dieselben zwei Variablen in `builtin::command_tool` der Umgebung des Programms hinzu; die Spec lehnt das im Shell-Modus ab.

Tests: `ahornblatt-tools-web/tests/spiffe.rs` (ein Test-HTTPS-Server im selben Prozess mit verpflichtendem Client-Zertifikat und `TestCa`), `ahornblatt-tools-git/tests/spiffe.rs` (der Test-Git-Server unten), `ahornblatt-mcp/tests/stdio.rs` mit `tests/fixtures/env_mcp_server.py`, `ahornblatt-host/tests/workload_identity.rs` (Provisionierungsfehler, das Kind und der Befehl sehen den Socket), `ahornblatt-spec/tests/workload_identity.rs` (Prüfung).

### Der Test-Git-Server im mTLS-Modus (ADR-0110, Frage 5)

`ahornblatt-git` (Feature `test-git-server`) hat einen Smart-HTTP-Server für Tests: upload-pack und seit Stufe 1 **receive-pack** (die Befehle, das Pack, mit dem Pack-Writer von libgit2 indiziert, Refs aktualisiert, `report-status`). `TestGitServer::start_spiffe(repository, &identity, &accepted, SpiffeAccess)` bedient ihn über rustls mit der SVID der Identität und **verlangt Client-Zertifikate**; die SPIFFE-ID des Aufrufers kommt aus dem Handshake in die Request-Extensions. `SpiffeAccess` ist die Abbildung `{ "<id oder prefix/*>": { "user", "push" } }` (zuerst der exakte Eintrag, dann das längste Präfix, ganze Segmente; eine Datei wird bei jeder Anfrage neu gelesen, sodass ein ConfigMap-Update wirkt). Nicht zugeordnete IDs erhalten `403`, IDs nur mit Leserecht erhalten bei `push` `403`. `RecordedRequest` hat außerdem `spiffe_id` und `status`.

Der Listener und die Abbildung sind eine kleine Kopie von `TlsListener` und `CallerMap` aus `ahornblatt-server`: Ein Adapter darf nicht von einer App abhängen, und sie nach unten zu verschieben hätte ein neues Crate für rund 120 Zeilen bedeutet, die nur Tests brauchen. Kommt ein dritter Nutzer hinzu, verschiebe beide nach `ahornblatt-spiffe`.

Das Beispiel `serve_folder … --spiffe <mapping> [--bind <addr>] [--trust-domain <d>]` startet ihn mit der SVID aus der Workload-API unter `SPIFFE_ENDPOINT_SOCKET`; `docker/test-git-server.Dockerfile` baut ihn als Image (kein Release-Image), und `examples/test-git-server/` enthält das Manifest (eingeschränkte Pod Security: uid 65532, Root-Dateisystem nur lesbar, `/tmp` als `emptyDir`, der CSI-Socket), eine Abbildungsdatei und die Schritte.

## 9.3 Zugangsdaten-Quellen: `ahornblatt-credentials`

### Die Idee: ein weiteres `Env`

Alles, was ahornblatt von außen liest, läuft über den Port `Env` von `ahornblatt-config` (ADR-0108): `Env::var(name)`, mit `ProcessEnv` als echter Implementierung und `MapEnv` für Tests. Eine Zugangsdaten-Quelle ist **eine weitere Implementierung dieses Ports**. `CredentialEnv` beantwortet die im Abschnitt `[credentials]` zugeordneten Variablen aus ihrer Quelle und jede andere Variable aus dem darunterliegenden `Env`. Was `ATLASSIAN_API_TOKEN` oder `OPENAI_API_KEY` über `Env` liest, sieht dann den vermittelten Wert, und kein Verbraucher muss davon wissen.

Der Abschnitt (das Format steht im Nutzerhandbuch) wird von `CredentialsConfig::parse(text, base)` in `src/config.rs` gelesen: die optionale Tabelle `[credentials.openbao]` (`address`, `auth.spiffe` mit `audience`, `role`, `mount`, `refresh`) und `[credentials.variables]`, eine Abbildung von Variablennamen auf eine Quellenzeichenkette. `parse_source` macht aus `file:/pfad` und `openbao:<mount>/<pfad>#<feld>` (Alias `vault:`) eine `Source`; relative `file:`-Pfade sind relativ zur Konfigurationsdatei.

### Die Regeln

Sie werden beim Parsen oder in `CredentialEnv::start` durchgesetzt, und jede hat einen Test:

- **Nur Namen aus `VARIABLES`** dürfen zugeordnet werden; ein unbekannter Name ist ein Fehler.
- **Nicht zuordenbare Variablen.** Variablen, die der Prozess direkt aus seiner Umgebung liest, können nicht zugeordnet werden, weil eine Quelle für sie still wirkungslos bliebe: `OTEL_EXPORTER_OTLP_*`, `CARGO`, `RUSTC`, `HOME`, `PATH`, `DOCKER_CONFIG` sowie die eigenen Variablen der Quellen `AHORNBLATT_CREDENTIALS`, `SPIFFE_ENDPOINT_SOCKET`, `SPIFFE_FETCH_TIMEOUT` (`NOT_THROUGH_ENV` in `config.rs`). Wenn du eine Variable ergänzt, die etwas mit `std::env::var` statt über `Env` liest, trage sie dort ein.
- **Konflikte.** Eine zugeordnete Variable, die auch in der Basisumgebung gesetzt ist, ist ein Fehler („remove one of them“): Es gibt keinen stillen Vorrang.
- **Kein Ersatzweg.** Eine Quelle, die beim Start nicht gelesen werden kann, lässt den Start mit einem Fehler scheitern, der Variable und Quelle nennt; nichts fällt auf die Umgebung zurück. Ein leerer Wert ist ebenfalls ein Fehler.
- Eine `openbao:`-Quelle braucht `[credentials.openbao]` (sonst ein Parse-Fehler) und eine Identität (`SPIFFE_ENDPOINT_SOCKET`; `start` scheitert und nennt diese Variable, wenn sie fehlt).

### Auflösen und Erneuern

`CredentialEnv::start(base, &config, identity)` löst jede zugeordnete Variable einmal **blockierend** auf und hält sie danach frisch. Der synchrone Konfigurationscode (Abschnitte von `Config`, `ServiceConfig`) kann nicht `await`en, deshalb läuft die Arbeit in einem eigenen Thread (`ahornblatt-credentials`) mit einer tokio-Laufzeit auf einem einzigen Thread; das erste Ergebnis wird über einen Kanal zurückgegeben, sodass eine fehlschlagende Quelle `start` scheitern lässt. Nach `refresh` (Standard 5 Minuten, `DEFAULT_REFRESH`) löst der Thread alles erneut auf und tauscht die Abbildung unter einem `RwLock` aus; ein fehlgeschlagenes Erneuern behält die alten Werte und meldet sich auf stderr („ahornblatt: refreshing VAR from SOURCE: reason“ – nur Variable und Quelle). Der Thread hält nur eine `Weak`-Referenz auf die Abbildung und endet daher, wenn das letzte `CredentialEnv` fällt. `file:`-Quellen werden im selben Intervall neu gelesen; ein abschließender Zeilenumbruch wird entfernt.

Die OpenBao-Seite ist `OpenBaoClient` (`src/openbao.rs`): Er meldet sich mit einer JWT-SVID an (`POST /v1/auth/<mount>/login {role, jwt}`), hält das Token im Speicher, ersetzt es durch eine **frische Anmeldung** (eine neue JWT-SVID, sie leben 5 Minuten), wenn es weniger als 30 s vor Ablauf seiner Lease steht (`TOKEN_MARGIN`), und einmal nach einem `403`, und liest Felder aus KV v2. Tokens erneuert er nicht.

### Wo es verdrahtet ist

| Stelle | Wie |
|---|---|
| `ahornblatt_host::credentials::env_for(base, spec file)` | Der eine Einstiegspunkt: `base` unverändert ohne Abschnitt `[credentials]`, sonst `CredentialEnv::for_spec`. Ohne das Cargo-Feature `credentials` ist eine Konfiguration, die Quellen verlangt, ein Fehler und wird nicht stillschweigend ignoriert. |
| `AgentLoader` (`credential_env(file)`, `with_credential_env(env)`) | `load_provisioned` (also `load`) baut die Umgebung einmal je Loader und teilt sie zwischen Klonen, sodass `spec run`, `chat`, `resume`, `mcp`, `serve`, Sub-Agenten und das Provisioning alle über die Quellen lesen. |
| `spec serve` (`ahornblatt-cli`, `commands/spec/serve.rs`) | Baut die Umgebung selbst zuerst, weil es darüber auch `AHORNBLATT_SERVER_TOKEN` und die Chat-API liest, und übergibt sie mit `with_credential_env` an den Loader. |
| Erzeugte Dienste (`ahornblatt_server::service::main`) | Nutzt `AHORNBLATT_CREDENTIALS`, sonst `ahornblatt.toml` in `AHORNBLATT_DATA_DIR`, und liest jede Variable darüber. |
| `ahornblatt credentials check <VAR>…` / `--all` | `ahornblatt_host::credentials::check_many` (`CredentialEnv::check_many`) löst jede Variable für sich auf, sodass eine fehlschlagende Quelle die anderen nicht verdeckt (eine OpenBao-Anmeldung wird geteilt), und gibt je Variable `resolved <VAR> from <file\|openbao\|environment> (N bytes)` aus, sonst den Fehler auf stderr; Exit-Code 1, wenn eine scheitert. Das führt der Check-Job von `agent check` mit den Namen aller zugeordneten Variablen aus. |

**Pfade, die es noch nicht nutzen:** Das schlanke Programm `ahornblatt tools …` (`ahornblatt-tools-app`) liest die Prozessumgebung (`ProcessEnv`); der Code, den `spec generate` ohne `--service` erzeugt (`run_app`), baut seine Provisionierungsoptionen mit `ProcessEnv`; `RegistryAuth::from_env` von `ahornblatt-oci` hat im Workspace keinen Aufrufer (der Host übergibt eine `RegistryConfig`, die über `Env` liest, sodass Registry-Zugangsdaten *aus einer Quelle* kommen können); die OTLP-Variablen liest das SDK selbst, und der Tool-Build liest `CARGO` und `RUSTC`. Wo ein neuer Codepfad eine Variable liest, lies sie über `Env` und nimm die Umgebung vom Loader, nicht von `ProcessEnv`.

### Eine neue Quellenart ergänzen

Angenommen, du willst `exec:` (einen Befehl ausführen) oder eine Quelle `aws-sm:`:

1. **Zuerst den Test**, in `src/config.rs` (Parsen, Ablehnungen) und `src/env.rs` (Auflösen); eine Quelle, die einen Server braucht, bekommt eine eigene Integrationstestdatei neben `tests/openbao.rs`, mit gemocktem Server (siehe 9.4).
2. Füge eine Variante zu `Source` hinzu und behandle sie in `parse_source` (das Präfix), `Source::describe` (was in Fehlern erscheint: Schema und Ort, **nie ein Wert**) und `resolve_all` in `src/env.rs`.
3. Braucht sie einen Client, erzeuge ihn in `CredentialEnv::start` wie `OpenBaoClient` (nur wenn eine Variable ihn nutzt) und gib ihr die Identität, wenn sie sich damit anmeldet.
4. Sind die HTTP-Aufrufe allgemein genug auch für das Betriebsprogramm, lege sie in ein eigenes Adapter-Crate, wie `ahornblatt-openbao` es ist, und trage das Crate in die erlaubten Abhängigkeiten in der `AGENTS.md` ein.
5. Aktualisiere die `AGENTS.md` des Crates, das [Kapitel 12 des Nutzerhandbuchs](../handbuch/12-zugangsdaten-aus-openbao.md), die [Referenz](../handbuch/referenz-konfiguration.md) und eine ADR-Notiz.

### Schwärzung: keine Werte in Fehlern, `Debug` oder Logs

Die Invariante (`AGENTS.md` des Crates, ADR-0110): Ein Wert erscheint nie in einem Fehler, einer Logzeile, der `Debug`-Ausgabe, einem Ereignis oder einem Span; Fehler nennen nur Variable und Quelle. Im Code heißt das:

- `CredentialError { variable, source, reason }` hat kein Wertfeld; seine `Display`-Ausgabe ist „VAR from SOURCE: reason“.
- Das `Debug` von `CredentialEnv` zeigt die Variablennamen, nicht die Abbildung.
- `BaoError` trägt den HTTP-Status und die Meldungen `errors` des Servers, nie einen Rumpf.
- Das `Debug` von `JwtSvid` verbirgt das Token.
- Fehler von `read_file` stammen von `std::io::Error` (das den Pfad nennt, nicht den Inhalt) und von festen Texten.

Die Tests erzwingen das mit einer Markierung: `tests/openbao.rs` hat eine Konstante `SECRET` (`"jira-token-s3cret"`) als Wert, den der Mock liefert, und `errors_never_contain_secret_values` provoziert Fehler und prüft, dass kein Fehlertext ihn enthält; `env.rs` hat `debug_output_names_the_variables_but_not_the_values` und `check_reports_source_and_length_but_not_the_value`; die Tests des Betriebsprogramms prüfen, dass das Base64 eines gespeicherten Geheimnisses in keiner Ausgabe steht. Wenn du einen Fehlerpfad ergänzt, schreibe den Test, der einen erkennbaren Wert in den Mock legt und prüft, dass er in keiner Meldung vorkommt.

## 9.4 Der OpenBao-Client: `ahornblatt-openbao`

`Bao<T: Transport>` hält die Aufrufe; ein `Transport` sendet eine Anfrage (`Request { method, path, token, body }`, der Pfad unterhalb der Serveradresse) und liefert `Response { status, body }`. `HttpTransport` spricht eine Adresse mit reqwest an (10 s Zeitlimit, Token in `X-Vault-Token`, Fehler ohne die URL). Das Betriebsprogramm stellt einen zweiten Transport bereit, `ProxyTransport`, der dieselbe Anfrage über den Service-Proxy des Kubernetes-API-Servers schickt (9.6). Weil der Transport ein Typparameter ist (`Bao<AnyTransport>` im Programm), wissen die Aufrufe nicht, wie sie reisen.

`Bao::new(transport)` hat kein Token; `with_token(token)` liefert denselben Server mit einem Token (Admin-Aufrufe brauchen eines; Agenten melden sich mit `login_jwt` an und nutzen dann `with_token`).

- **Aufrufe des Agenten:** `login_jwt(mount, role, jwt) -> Token` (Wert und Lease-Sekunden) und `kv_read_field(mount, path, field)`.
- **Admin-Aufrufe:** `health`, `capabilities_self`, `auth_methods`, `mounts`, `ensure_jwt_auth`, `jwt_config`, `ensure_kv2`, `ensure_policy`, `read_policy`, `delete_policy`, `ensure_jwt_role`, `read_jwt_role`, `list_jwt_roles`, `delete_jwt_role`, `kv_put_field`, `kv_list`, `kv_current_version`, `kv_delete_all`, `kv_delete_tree`. Die Helfer `jwt_role(audience, subject, policy)` und `kv_read_policy(mount, prefix)` bauen die Rolle (`role_type=jwt`, `user_claim=sub`, `bound_subject` = die genaue SPIFFE-ID, `token_ttl` 1 h) und die Policy (nur Lesen unterhalb des Präfixes des Agenten).

### Das Muster `ensure_*`: lesen, vergleichen, schreiben

Jedes `ensure_*` liest, was existiert, vergleicht es mit dem Sollzustand und schreibt **nur, wenn sie sich unterscheiden**, und liefert `Outcome::Created`, `Updated` oder `Unchanged`. Der Vergleich erfolgt nach *Teilmenge*: Die gespeicherte Rolle darf mehr Felder haben als die gewünschte (OpenBao ergänzt Standardwerte), deshalb schreibt `ensure_jwt_role` nur, wenn ein gewünschtes Feld fehlt oder abweicht; eine Policy wird als getrimmter Text verglichen. Ein Aufruf „ändert nichts über das hinaus, was sein Name sagt“; Idempotenz ist Aufgabe der `ensure_*`-Aufrufe, aufgebaut auf den `read_*`-Aufrufen, die für ein fehlendes Objekt `None` liefern (`find` bildet 404 auf `None` ab).

Wenn du einen Admin-Aufruf ergänzt, füge zuerst sein `read_*` hinzu (was liefert der Server, wenn es existiert, und was, wenn nicht?), dann `ensure_*` mit den drei Ergebnissen. Fehler kommen aus `BaoError::status(what, status, body)`: „what: HTTP 403: permission denied“, nur aus Status und dem Feld `errors` des Servers zusammengesetzt.

### Tests

`tests/admin.rs` mockt OpenBao mit **wiremock** (`MockServer`, `Mock::given(method(…)).and(path(…))`, `body_partial_json`) und nutzt `HttpTransport` dagegen. Typische Fälle: JWT-Authentifizierung einmal aktiviert und konfiguriert, eine unveränderte bleibt unangetastet, ein KV-Mount der falschen Art, eine Rolle wird nur geschrieben, wenn sie abweicht (`.expect(1)` am Schreib-Mock), eine auf das Präfix begrenzte Policy, ein Baum, der rekursiv entfernt wird, mit einem Fehler, der keinen Wert enthält, Capabilities, ein versiegelter Server. Das Betriebsprogramm nutzt wiremock nicht: Es hat einen kleinen OpenBao-Fake im Speicher hinter dem Service-Proxy-Hook von `FakeCluster` (9.5 und 9.6), der auch `ProxyTransport` ausübt.

## 9.5 Zugriff auf Kubernetes: `ahornblatt-k8s`

### `Cluster`: JSON-Werte und ein `Kind`

`Cluster` umhüllt ein `kube::Client`. Objekte sind einfache `serde_json::Value`s, adressiert über ein `Kind` (Gruppe, Version, Art, Plural, namespaced); `ahornblatt_k8s::kinds` enthält die verwendeten (`NAMESPACE`, `CONFIG_MAP`, `SECRET`, `SERVICE`, `POD`, `DEPLOYMENT`, `STATEFUL_SET`, `DAEMON_SET`, `JOB`, `INGRESS`, `CRD`, `CSI_DRIVER`, `CLUSTER_SPIFFE_ID`, …). Es gibt keine erzeugten Typen und kein `DynamicObject`: `ClusterSPIFFEID` und die eingebauten Arten werden gleich behandelt, und `k8s-openapi` steht im Manifest nur, um das Kubernetes-Versionsfeature (`v1_34`) auszuwählen, das kube braucht. Eine neue Art ist eine weitere `const` in `kind.rs`. Anfragen laufen über `Client::send` als rohes HTTP, sodass nichts von den Features `runtime` oder `ws` von kube abhängt.

| Aufruf | Was er tut |
|---|---|
| `get`, `list(kind, ns, label selector)` | Lesen; ein fehlendes Objekt ist `None` |
| `ensure(kind, ns, desired)` | Server-Side Apply, `force=true`, Feldmanager `ahornblatt-k8-ops` (`FIELD_MANAGER`); `Outcome::Created/Updated/Unchanged` |
| `patch(kind, ns, name, patch)` | JSON-Merge-Patch (`null` entfernt ein Feld) eines vorhandenen Objekts, ohne die Verantwortung zu übernehmen; ein fehlendes Objekt ist ein 404-Fehler und wird nie angelegt |
| `delete` | Propagation `Background`; `false`, wenn keines da war |
| `pod_log`, `pod_log_previous` | Die letzten Zeilen; das Log des Laufs vor einem Neustart |
| `pod_log_stream(ns, pod, tail, follow, sink)` | Das Log in Stücken aus **vollständigen Zeilen** an einen Abschluss, bis es endet (mit `follow`, bis Pod oder Verbindung enden) |
| `can_i(verb, group, resource, ns)` | `SelfSubjectAccessReview`; `pods/log` ist eine Ressource mit Unterressource |
| `version`, `raw(method, path, headers, body)` | `raw` ist jede Anfrage über den API-Server (genutzt für den OpenBao-Service-Proxy); ein HTTP-Fehlerstatus ist eine normale Antwort |

### `ensure` und die Annotation mit dem Anwendungs-Hash

`ensure` überspringt das Schreiben, wenn die Annotation `ahornblatt.io/applied-hash` (`APPLIED_HASH`) des vorhandenen Objekts dem `hash_of(desired)` gleicht (ein kurzer SHA-256 des JSON des Soll-Objekts). Warum nicht Felder vergleichen? Der API-Server ergänzt Standardwerte in den Arrays eines Deployments, ein Feldvergleich käme also nie zur Ruhe. Der Preis: Eine von Hand vorgenommene Änderung an einem verwalteten Objekt fällt erst auf, wenn sich das Soll-Objekt ändert (Kapitel 13 des Nutzerhandbuchs sagt das, und `doctor` prüft die Teile, die für den Zugriff zählen). Ein von Hand angelegtes Objekt hat keine Annotation, daher überschreibt das erste `ensure` es und übernimmt die Felder (`updated`); so übernimmt `oidc install` einen Anbieter, der aus `examples/spire-openbao/` angelegt wurde.

`hash_of` ist öffentlich, damit ein Programm einen Hash in eine Annotation der Pod-Vorlage schreiben kann. `agent deploy` tut das: `ahornblatt.io/config-hash` über die Pod-Spec, den Text von `ahornblatt.toml` und die Dateien des Agenten, sodass ein unveränderter Deploy nichts schreibt und ein geänderter genau den Pod neu startet.

### Der rustls-Provider

`Cluster::connect(kubeconfig, context)` nimmt den Kontext der Kubeconfig (`--context`; ohne ihn den aktuellen, und ein nicht existierender Kontext ist ein Fehler, der die verfügbaren nennt) und merkt sich die Server-URL und den Kontext (`server()`, `context()`, `describe()` für die erste Zeile von `doctor`; `FakeCluster::cluster()` meldet `https://fake-cluster.test:6443`, Kontext `fake-context`). Zuerst ruft er `rustls::crypto::ring::default_provider().install_default()` auf und ignoriert das Ergebnis. Warum: kube wird mit `ring` gebaut, andere Crates im selben Binärprogramm bringen aber `aws-lc-rs` mit; bei zwei gelinkten Providern weigert sich rustls zu wählen und **paniziert beim ersten TLS-Client**. Im Live-Betrieb gefunden: `doctor` gegen einen echten Cluster paniziert sofort, während alle Tests grün waren, weil `FakeCluster` kein TLS hat. Ein bereits installierter Provider bleibt bestehen. Der Regressionstest ist ein Binärtest, der das Programm auf eine HTTPS-Adresse richtet, auf der nichts lauscht, und einen Fehler statt einer Panik erwartet (`tests/binary.rs`, `a_tls_connection_fails_with_an_error_not_a_panic`). Wenn du diesem Crate einen TLS-Client hinzufügst oder einen weiteren Provider linkst, halte diesen Test grün.

Fehler sind `K8sError { status, message }`: der HTTP-Status und die Meldung des API-Servers, **keine Objektrümpfe** (eine ConfigMap oder ein Secret kann Werte enthalten).

### `FakeCluster`: ein API-Server im Speicher

Das Feature `testing` liefert `FakeCluster`, einen `tower::Service`, den `Client::new` umhüllen kann; derselbe `Cluster`-Code läuft dagegen wie gegen einen echten Server. Er hält Objekte nach URL-Pfad (sodass `/api/v1/namespaces/a/configmaps/c` zugleich der Schlüssel und das ist, was `GET` liefert), implementiert Server-Side Apply als tiefes Zusammenführen, JSON-Merge-Patch (ein fehlendes Objekt ist 404), Label-Selektoren, eine kaskadierende Löschung von Namespaces und Zugriffsprüfungen. Er zeichnet `writes()` auf (die `PATCH`-Pfade jeder Schreibung, die etwas änderte, in Reihenfolge – ein unveränderter `ensure` schreibt nichts, die Liste belegt also die Idempotenz) und `deleted()`.

Seine Hooks machen ihn mehr als einen Speicher:

- `on_change(|fake, method, path| …)` läuft nach jedem erfolgreichen `PATCH` und `DELETE`, außerhalb der Sperre, sodass der Hook den Fake lesen und ändern darf. Ein Test **spielt die Controller**: Ein auf 0 skaliertes StatefulSet lässt seine Pods verschwinden, ein Server mit frischem Volume schreibt eine CA für die neue Trust Domain. Ein vergessener Schritt zeigt sich dann als Zeitüberschreitung statt stillschweigend bestanden.
- `set_deployment_outcome(DeploymentOutcome::Ready(log) | Starting(log) | CrashLoop(log) | Never)` lässt ein angewendetes Deployment eine Generation, einen Status und einen Pod `<name>-x1` bekommen (bereit, startend oder wartend mit `CrashLoopBackOff`) mit dem gegebenen Log.
- `set_job_outcome(JobOutcome::Succeeds(log) | Fails(log) | Never)` tut dasselbe für Jobs.
- `on_proxy(|method, service, path, body| (status, body))` beantwortet Anfragen unterhalb von `.../services/<service>/proxy/…` – der Fake-OpenBao und der `/health` eines bereitgestellten Agenten.
- `deny(verb, resource)` lässt Zugriffsprüfungen `allowed: false` liefern.
- `insert(path, object)` und `remove(path)` befüllen und ändern den Speicher ohne Hooks; `object(path)` und `paths(prefix)` prüfen ihn.

Ein Test damit, in der Form von `crates/adapters/ahornblatt-k8s/tests/cluster.rs`:

```rust
use ahornblatt_k8s::testing::{DeploymentOutcome, FakeCluster};
use ahornblatt_k8s::{Outcome, kinds};
use serde_json::json;

#[tokio::test]
async fn a_second_ensure_of_the_same_object_writes_nothing() {
    let fake = FakeCluster::new();
    fake.set_deployment_outcome(DeploymentOutcome::Ready("listening\n".into()));
    let cluster = fake.cluster();
    let desired = json!({"apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": {"name": "d", "namespace": "a"},
        "spec": {"template": {"metadata": {"labels": {"app": "d"}},
            "spec": {"containers": [{"name": "main", "image": "x:1"}]}}}});

    let first = cluster.ensure(&kinds::DEPLOYMENT, Some("a"), &desired).await.unwrap();
    let again = cluster.ensure(&kinds::DEPLOYMENT, Some("a"), &desired).await.unwrap();

    assert_eq!((first, again), (Outcome::Created, Outcome::Unchanged));
    assert_eq!(fake.writes().len(), 1);
    let pods = cluster.list(&kinds::POD, Some("a"), Some("app=d")).await.unwrap();
    assert_eq!(pods[0]["status"]["containerStatuses"][0]["ready"], true);
}
```

Braucht dein Code eine Antwortform, die der Fake noch nicht liefert, erweitere `testing.rs` (und füge einen Test für die Erweiterung in `tests/cluster.rs` hinzu), statt es in den Tests des Programms zu umgehen.

## 9.6 Das Betriebsprogramm: `ahornblatt-k8-ops`

### Aufbau des Crates

Die Befehle sind Funktionen über `Services` und `Io`, sodass Tests sie ohne Binärdatei ausführen:

- `Services` (`services.rs`) hält die `Settings` (globale clap-Optionen mit den Standardwerten des Clusters: Namespaces, Dienstnamen, JWT-Mount, KV-Mount, Publikum), den `Cluster` und ein `Bao<AnyTransport>` plus `has_token`. `Services::connect` liest die Kubeconfig und das Token (`--token-file` oder `OPENBAO_TOKEN`, nie ein Argument); `Services::new(settings, cluster, token)` nutzen die Tests mit einem `FakeCluster`. `services.admin()?` liefert den OpenBao-Client oder den Grund, warum Admin-Aufrufe unmöglich sind (kein Token).
- OpenBao wird standardmäßig über den Service-Proxy des API-Servers erreicht (`ProxyTransport`: `/api/v1/namespaces/<ns>/services/http:<name>:<port>/proxy/…`, so braucht es nur die Kubeconfig) oder direkt mit `--openbao-addr` (`HttpTransport`); `AnyTransport` ist die Summe der beiden. `ProxyTransport` macht die eigenen `Status`-Fehler des API-Servers (kein solcher Dienst, keine Endpunkte) zu einem klaren Fehler, während OpenBao-eigene Fehler (sie tragen eine Liste `errors`) unverändert durchgereicht werden.
- `Io` (`io.rs`) ist die Stelle, an der ein Befehl ausgibt und liest: `line`, `text` (ein Log-Stück wie es ist), `value` (ein Geheimnis, ungetrimmt), `error`, `read_line`, `confirm` (`Proceed? [y/N]`, ohne Eingabe heißt nein) und `read_secret` (die verborgene Abfrage im Terminal, sonst der gesamte stdin ohne einen abschließenden Zeilenumbruch; ein leerer Wert wird abgelehnt). `main.rs` ergänzt die verborgene Abfrage nur, wenn stdin ein Terminal ist.
- `execute(command, &Services, &mut Io) -> i32` führt einen geparsten Befehl aus und macht ein `Err(message)` zu `error: …` auf stderr und Exit-Code 1; `run(args, &mut Io)` parst, verbindet und führt aus (Exit-Code 2 bei einem Aufruffehler). `report::k8s` und `report::bao` liefern die Wörter `created`, `updated`, `unchanged`.

### Modulübersicht

| Modul | Inhalt |
|---|---|
| `cli` | clap-Derive: `Cli`, `Settings`, `Command`, `AgentCommand`, `SecretCommand`, `TrustDomainCommand`, … |
| `services`, `io`, `report` | siehe oben |
| `doctor` | Zwei Abschnitte (`PREREQUISITES`, `SETUP`); ein `Report` aus `Check { section, check, status, reason, hint }`; nur lesend, Exit-Code 1 bei jedem `fail` |
| `oidc` | `oidc install`: der OIDC-Discovery-Provider in seinem eigenen Namespace und sein `ClusterSPIFFEID` |
| `openbao_setup` | `openbao setup`: die JWT-Authentifizierungsmethode (mit der `jwks_url` des Providers), der KV-v2-Mount und die Policy `ahornblatt-k8-ops`; `openbao token`. Die Policy ist eine Tabelle aus `Rule { path, capabilities }` (`rules(settings)`, von `policy` gerendert), abgeleitet aus den Admin-Aufrufen von `ahornblatt-openbao` und den Lesevorgängen von `doctor`; **ein neuer OpenBao-Aufruf braucht dort eine Regel** (der Test `every_command_works_with_the_restricted_token` scheitert sonst) |
| `agent` | Namen (`role_name`, `kv_prefix`), Labels, die Soll-Objekte (`namespace_object`, `service_account_object`, `cluster_spiffe_id_object`, `config_map_object`, `render_config`), `add`, `list`, `remove` |
| `secret` | `secret set/get/list/delete` unter `<kv>/agents/<agent>/<key>`, Feld `value` |
| `check` | `agent check`: der Job, der `ahornblatt credentials check` ausführt |
| `harness` | `agent deploy --harness` (ADR-0128, Entscheidung 6): liest die Harness-Datei über `Harness::parse_named`; `agent.rs` führt ihre `image`, `port`, `env`, `replicas`, `resources`, `data_size` und `ingress` mit den Flags zusammen (`one_source` lehnt beides ab) |
| `deploy` | `agent deploy/status/logs/undeploy`: `prepare` (jede Prüfung und jeder Lesevorgang vor dem ersten Schreiben), dann das Anwenden, das `ahornblatt_agent_deploy::render` aufruft und die Objekte, die es aus dem Ergebnis ausgewählt hat, nach Art und Name schreibt; die Objekte selbst, der Baum des Agenten als ConfigMap (`agent_files`), der reine Teil der Aufrufer und die Egress-Richtlinie liegen in `ahornblatt-agent-deploy` (von `callers`, `egress`, `agent` wieder exportiert) |
| `callers`, `caller_spec` | `agent allow/deny/callers`: die ConfigMap `ahornblatt-callers` (`Callers`, `read_callers`, `callers_object`), die NetworkPolicy `ahornblatt-mtls-callers` (`policy_object`, `sync_policy`, `policy_state`), `ports_of`, die Bereinigung für `agent remove` (`allowing`, `forget`); die Prüfung der Aufrufe einer Spec an andere Agenten (`spec_documents`, `check` → `Findings`), genutzt von `deploy` und `doctor` |
| `egress` | `agent deploy --egress` (ADR-0110, Stufe 6): `derive` (die Ziele des Baums über `ahornblatt-egress`, mit `--env`, der OpenBao-Adresse und dem `--otel`-Endpunkt aufgelöst), `plan` (die NetworkPolicy `ahornblatt-egress` und wovor gewarnt werden soll), `sync`, `remove`, `summary_of` (von `status` und `doctor` aus den Annotationen zurückgelesen) |
| `identity` | `identity install/status/uninstall/allow/deny` (ADR-0111 Fragen 3 und 4): der Identitätsdienst im Namespace `identity` (`ClusterSPIFFEID`, Deployment, Service, die Richtlinien-ConfigMap `ahornblatt-identity-policy` mit `parse_policy`/`policy_text`, die NetworkPolicy `ahornblatt-identity-ingress`, ihr Egress über `egress::plan`) und die OpenBao-Seite (Transit-Mount und Schlüssel über `Bao::ensure_transit`/`ensure_transit_key`, `openbao_policy`, die JWT-Rolle); `for_agents`, `url_of`, `destination_of` und `hint_for` dienen `agent deploy --identity`, `status`, `check` und `doctor`. Der Pod trägt die Labels eines Agenten-Pods (`ahornblatt.io/agent=ahornblatt-identity`), damit `deploy::wait_ready` und `egress::plan` greifen; der Namespace hat kein Agenten-Label |
| `spire` | Die Trust Domain in einer Funktion (`spire::trust_domain`), `trust_domain_sources` (jede Stelle, die eine hält), Serverversion, Replikas, `spiffe_id` |
| `hcl`, `x509`, `consumers` | Helfer für `trust-domain`: ein Extraktor und ein zeilenweiser Umschreiber der Trust Domain für HCL und YAML (ohne HCL-Bibliothek), die SPIFFE-Trust-Domains der CA-Zertifikate in einem PEM-Bündel über einen minimalen DER-Durchlauf (ohne X.509-Bibliothek), die TOML-Datei `--consumers` und die Ersetzungsregel (`replace_domain`) |
| `trust_domain`, `restore` | `trust-domain set` (Plan, Sicherung, Änderung, Prüfung) und `trust-domain restore <backup>`, das die Schritte des ersten wiederverwendet (`plan_recreate`, `spire_restarts`, `rewrite_configs`, `recreate_server`, `restart`, `verify`) |

### Konventionen

- **Wiederholbar.** Jeder Befehl kann erneut laufen und ändert nur, was abweicht; jedes Objekt gibt eine Zeile aus, die auf `created`, `updated` oder `unchanged` endet. K8s-Objekte laufen über `Cluster::ensure`, OpenBao-Objekte über `ensure_*`. Ein Test je Befehl führt ihn zweimal aus und prüft, dass sich nichts ändert (`fake.writes()`, `env.bao_writes()`).
- **Vor dem ersten Schreiben alles prüfen.** `secret set` prüft Name, Schlüssel und Variable und findet den Namespace, bevor es etwas speichert; `agent deploy` prüft zuerst Agent, Mengenangaben, `--env` und den Baum.
- **Zerstörende Befehle nennen, was sie tun, und brauchen `--yes`.** `agent remove`, `agent undeploy --purge-data` und `trust-domain set/restore --apply` listen den Plan auf und fragen dann mit `io.confirm()`, außer mit `--yes`; ohne Terminal und ohne `--yes` brechen sie ab. `trust-domain set` ohne `--apply` gibt nur den Plan aus (ein Test prüft, dass kein Schreibvorgang den Cluster oder OpenBao erreicht).
- **Geheimnisse nur über stdin oder die verborgene Abfrage**, nie über ein Argument oder die Umgebung, und nie in Ausgaben oder Fehlern (Fehler nennen nur Agent und Schlüssel). Die einzige Ausnahme ist `secret get <agent> <key> --reveal`, das nur den Wert ausgibt und ohne `--reveal` ablehnt.
- **Nur anfassen, was uns gehört.** Ein Namespace wird nur angefasst, wenn er `ahornblatt.io/agent=<name>` und `app.kubernetes.io/managed-by=ahornblatt-k8-ops` trägt (`AGENT_LABEL`, `MANAGED_BY`); `agent add` lehnt einen vorhandenen Namespace ohne Label ab, `agent remove` löscht nie einen, und `agent list` lässt Namespaces aus, die beendet werden.
- **`--json`** gibt es dort, wo eine Maschine die Ausgabe liest (`doctor`, `agent list`, `agent status`, `secret list`). Baue einen `serde_json::Value` und gib ihn mit `io.line` aus.
- **Jeder OpenBao-Aufruf braucht eine Regel in der Policy.** Das Werkzeug muss mit einem Token funktionieren, das nur die Policy `ahornblatt-k8-ops` hat (`openbao_setup::rules`). Der Fake-OpenBao aus `tests/common/mod.rs` erzwingt eine Policy Pfad für Pfad (`env.restrict_to("ahornblatt-k8-ops")`, dieselbe Präfix-Regel des längsten Treffers wie OpenBao, `sudo` für Schreibvorgänge unterhalb von `sys/auth/`; `denied` listet, was er abgelehnt hat), und `tests/restricted_token.rs` führt jeden Befehl so aus (außer `trust-domain`, dessen OpenBao-Lesevorgänge die Rollenlesevorgänge von `agent add` sind). Ergänze dort den neuen Aufruf, danach die Regel.
- **Doctor-Zeilen tragen einen Hinweis.** Eine Zeile ist `ok`, `warn` oder `fail` mit einem Grund und, wo es einen gibt, `next: <der Befehl oder Schritt, der es behebt>`. `Report::ok/warn/fail` nehmen den Abschnitt, einen Prüfnamen, einen Grund und (bei warn, fail) einen Hinweis. Ein fehlendes Token ist bei den Prüfungen, die eines brauchen, eine Warnung, kein Fehler.
- **Früh scheitern, den Weg zurück sichern.** Mehrstufige Änderungen schreiben zuerst eine Sicherung (`create_new`, Modus 0600, nie überschrieben), nennen den fehlgeschlagenen Schritt und die Sicherungsdatei und werden durch erneutes Ausführen desselben Befehls abgeschlossen (Fortsetzen: Stellen, die den neuen Zustand schon haben, bleiben unberührt).

### Einen Befehl ergänzen

Angenommen, `agent scale <name> <n>`:

1. **Zuerst der Test**, in `tests/commands.rs` (oder der passenden Datei). `common::env()` liefert einen Fake-Cluster mit installiertem SPIRE und einen Fake-OpenBao hinter dem Proxy-Hook; `env.prepare().await` führt `oidc install` und `openbao setup` aus; `env.run(&["agent", "scale", …], "stdin text").await` liefert ein `Run { code, out, err }`. Prüfe die Ausgabe, den Exit-Code, `env.fake.writes()`, und dass ein zweiter Lauf nichts schreibt.
2. **clap:** Füge eine Variante mit Dokumentationskommentaren (sie werden zum Hilfetext) zur passenden Enum in `cli.rs` hinzu. Ist ein Argument ein Geheimnis, ist es kein Argument: Lies es mit `io.read_secret`.
3. **Verteilung:** Füge den Zweig in `agent::run` hinzu (oder `execute` in `lib.rs` für einen neuen Befehl der obersten Ebene) und schreibe `pub async fn scale(services: &Services, io: &mut Io<'_>, …) -> Result<…, String>` in einem Modul. Gib `Err(message)` bei Fehlern zurück; `execute` gibt sie aus. Nutze `services.cluster` für Kubernetes und `services.admin()?` für OpenBao.
4. **Ausgabe:** Eine Zeile je geändertem Objekt mit `report::k8s(outcome)`; `io.confirm()` für alles Zerstörende, mit einem Flag `--yes` in `cli.rs`.
5. **Doctor:** Erzeugt der Befehl etwas, dessen Fehlen den Agenten bricht, füge eine Prüfung in `doctor.rs` hinzu, mit einem Hinweis, der deinen Befehl nennt, und einen Fall in `tests/doctor.rs`.
6. **Doku:** die Befehlstabelle in der `AGENTS.md` des App-Crates, seine Invarianten, falls du eine ergänzt, [Kapitel 13 des Nutzerhandbuchs](../handbuch/13-cluster-einrichten.md), `README.md` und die ADR (neue Entscheidungen als neue ADR, Einzelheiten als Notiz in ADR-0120 oder ADR-0121).

### Aufrufer: `agent allow`, `deny` und `callers`

`callers.rs` ist die andere Hälfte der eingehenden Prüfung aus 9.2 (ADR-0109 Fragen 6 bis 9, ADR-0121). Niemand darf einen Agenten über den mTLS-Port aufrufen, bis dessen Eigentümer es erlaubt; die Befehle halten drei Dinge im Gleichklang:

- **Die ConfigMap der Aufrufer** `ahornblatt-callers`, Schlüssel `callers.json`, im Namespace des Ziels: `{ "<SPIFFE-ID>": "<user>" }`, die Datei, die `AHORNBLATT_SPIFFE_USERS` nennt. `allow <target> --from <caller> [--as <user>]` schreibt `spiffe://<trust domain>/ns/<caller namespace>/sa/<caller>` (die Trust Domain aus `spire::trust_domain`), zugeordnet zum Namen des Aufrufers oder zu `--as`; beide Agenten müssen existieren. `Callers`, `parse_callers`, `callers_object` und `read_callers` bilden den reinen Teil. Der Pod hängt die ConfigMap als **Verzeichnis** ein, nie über `subPath`: Nur ein Verzeichnis folgt der Aktualisierung über den `..data`-Tausch, den `CallerMap` beobachtet. Sie gehört nicht zum Vorlagen-Hash, sodass `allow` und `deny` den Pod nie neu starten.
- **Die NetworkPolicy** `ahornblatt-mtls-callers` (`policy_object`, `sync_policy`, `policy_state`): Sie wählt die Pods `ahornblatt.io/agent=<target>`, lässt den HTTP-Port von überall und den mTLS-Port aus den Namespace-Selektoren `kubernetes.io/metadata.name` der Aufrufer zu. Ohne Aufrufer fehlt die mTLS-Regel, statt mit einem leeren `from` geschrieben zu werden (eine Regel ohne `from` lässt jede Quelle zu). Die Ports kommen aus dem Deployment (`ports_of`, Standard 8080 und 8443). `sync_policy` vergleicht die aktive `spec` und patcht sie, weil die Hash-Annotation von `ensure` eine Änderung von Hand überdauert; `callers` meldet danach `matches`, `differs` oder `missing`.
- **Die eigene Spec des Aufrufers** (`caller_spec::check`): Für jeden Eintrag `agent_tools` und `mcp_servers`, dessen URL-Host `<name>.<ns>.svc[.cluster.local]` eines Agenten des Clusters ist, warnt `deploy --spec` (nie ein Fehler), wenn `auth.spiffe` fehlt oder nicht zur ID des Ziels passt, wenn die URL auf dem mTLS-Port nicht `https` ist (`jwt` geht auf den HTTP-Port und ist ausgenommen) und wenn das Ziel den Aufrufer nicht erlaubt hat. `doctor` führt dieselbe Prüfung auf den Specs in der ConfigMap `ahornblatt-agent` jedes Agenten aus und gibt je Agent eine Zeile `caller spec` aus, dazu Zeilen `callers` und `NetworkPolicy` und den ständigen Hinweis `NetworkPolicy enforcement` (die API nimmt eine Policy an, ob das Netzwerk-Plugin sie durchsetzt oder nicht).
- **Bereinigung.** `deny` entfernt auch die Einträge eines Agenten, den es nicht mehr gibt (erkannt an `/sa/<name>`). `agent remove` fragt `allowing`, welche anderen Agenten den entfernten erlauben, listet sie vor der Bestätigung und ruft `forget` für jeden auf, damit nichts hängen bleibt; `undeploy` behält die ConfigMap und die Policy.

Jeder Befehl ist wiederholbar und meldet je Objekt `created`, `updated` oder `unchanged`. Tests: `tests/callers.rs` (allow, deny, callers, die Bereinigung von remove) und `tests/caller_spec.rs`.

### Egress: `spec egress` und `agent deploy --egress`

Stufe 6 von ADR-0110 (Nachtrag B) leitet die Netzwerkregeln aus der Spec ab, statt sie von Hand zu schreiben.

- **Wo die Ableitung lebt.** `ahornblatt-egress` (Adapter) hält `derive_tree(&AgentTree, &Options)`: eine Funktion für die CLI (`spec egress`, `app/egress.json` von `spec generate --dockerfile`) und für `ahornblatt-k8-ops`. Das Spec-Modell weiß, wohin es zeigt, aber nicht die Standardadresse eines Anbieters, und das Betriebsprogramm darf nicht vom Host abhängen; deshalb hält das Crate die eine Tabelle der Standardadressen (`providers::PROVIDER_ADDRESSES`). `ahornblatt-host/tests/egress_addresses.rs` hält diese Tabelle gleich den `DEFAULT_BASE_URL`s der Anbieter-Adapter und `OPENAI_COMPATIBLE`; ein Anbieter mit einer anderen Adresse ist eine Änderung an beiden Stellen, und der Test scheitert, bis sie stimmt.
- **Ein neues Ziel in der Spec** ist ein neuer Fall in `derive.rs` (`collect_spec`) und ein Test in `tests/derive.rs`. Ein Ziel ist `{ scheme, host, port, any_port, purpose, pointer, phase, from_env }` (`any_port`: ein `fetch`-Host im Cluster, `target::is_cluster_host`, hat keinen festen Port, also ist `port` `None`; ein externer behält 443 und, mit `allow_http`, 80); `Collector` führt gleiche zusammen (Zwecke mit `; ` verbunden, Zeiger mit `, `) und sortiert sie (vor dem Bauen ausgeführt). Eine Adresse, die nur eine Variable kennt, hat keinen Host (nur `from_env`); eine Adresse mit Standardwert hat ihn, und `from_env` nennt die Variable, die sie ersetzen kann. `resolve_all(destinations, lookup)` füllt ein, was eine Bereitstellung weiß; es rät nie.
- **`agent deploy --egress`** (`egress.rs`) liest den Baum, leitet die Ziele mit der OpenBao-Adresse aus der `ahornblatt.toml` des Agenten ab, löst sie gegen `--env` und den `--otel`-Endpunkt auf, und `plan` macht aus jedem Ziel der Laufphase eines von: nichts (`localhost`), einem `ipBlock` (IP-Literale), einem Namespace und Port (`<service>.<namespace>.svc…`, ein nackter Name ist ein Service im Namespace des Agenten) oder einem externen Namen. Bei einem Service wird der **Pod**-Port aus dem Service gelesen (`target_port`; ein fehlender Service oder ein benannter Port ergibt eine Warnung und den Service-Port), weil eine NetworkPolicy nach der NAT des Service greift. Ein Ziel mit „beliebigem Port“ (`any_port`) ist auf den Pod-Ports aller Ports seines Services erlaubt (`service_pod_ports`); ein Muster (`*.<namespace>.svc`), ein fehlender Service oder ein benannter Zielport ergibt den ganzen Namespace ohne `ports` (eine Warnung für die letzten beiden; nichts zu erlauben würde einen von der Spec genannten `fetch` brechen, und ein erneutes Deployment verengt es, sobald der Service existiert). Externe Namen bekommen eine Regel: `0.0.0.0/0` außer den Cluster-Bereichen, auf der Vereinigung ihrer Ports; `--egress-strict` lässt sie weg. `sync` schreibt die Policy mit demselben Lesen-Vergleichen-Patchen wie die Policy der Aufrufer; `deploy` ohne `--egress` und `undeploy` rufen `remove`. Die Zusammenfassung, die `status` und `doctor` ausgeben, wird aus den Annotationen `ahornblatt.io/egress-*` der Policy zurückgelesen, braucht also keine Spec.
  Ein benannter Zielport (die Services, die `agent deploy` schreibt, nutzen `http` und `mtls`) wird zuerst über die Container-Ports der Deployments in diesem Namespace aufgelöst, deren Pod-Labels zum Selektor des Services passen (`named_port`); nur ein Name, den kein solches Deployment kennt, fällt wie beschrieben zurück.
  **Externe Namen hinter dem eigenen Ingress des Clusters** (`balanced_by`, Live-Prüfung zu ADR-0111): `plan` löst einen externen Host mit dem `Resolver` von `Services` auf (`System`: der Resolver der Maschine, auf der das Werkzeug läuft; `Fixed`: die Tabelle der Tests, `Env.dns`). Ein Service, dessen `status.loadBalancer.ingress[].ip` oder `spec.externalIPs` eine der Adressen enthält (und der einen Selektor hat), bekommt neben der externen Regel eine Regel: seinen Namespace, seinen Selektor als `podSelector`, die Pod-Ports hinter dem Zielport (`target_port`, benannte Ports wie oben). Der Hinweis `egress: <host> resolves to the LoadBalancer of <ns>/<service>; allowing its pods (port <p>)` wird ausgegeben. Er gilt für `identity install` und `agent deploy --egress` gleichermaßen; die Grenze: Die Maschine des Werkzeugs muss den Host wie der Cluster auflösen (Split-DNS), sonst entsteht nur die externe Regel. Bei `--egress-strict` gilt der Name nicht als gesperrt, wenn ein Service seine Adresse besitzt.
- **Grenzen von NetworkPolicies.** Die Ports eines externen `fetch`-Hosts werden angenommen (443, 80 mit `allow_http`); ein anderer Port wird gesperrt. Eine Policy wird vom CNI oder Policy-Controller asynchron angewendet, deshalb sind die ersten Sekunden eines neuen Pods vielleicht nicht abgedeckt (k3s: ein sofort gestarteter Probelauf erreichte Hosts, die die Policy sperrt; nach 20 s nicht mehr). Das ist eine Eigenschaft des Clusters, nicht von ahornblatt; das Nutzerhandbuch sagt es ([Kapitel 13](../handbuch/13-cluster-einrichten.md#begrenzen-was-ein-agent-erreichen-darf-egress)).
- **Die Pods.** Die Policy wählt die Pods mit dem Label `ahornblatt.io/agent=<agent>`. Der Check-Job von `agent check` trägt nur `app.kubernetes.io/name=ahornblatt`, die Policy erfasst ihn also nicht; der Init-Container `data-dirs` läuft im Pod des Agenten, braucht nichts Externes und wird von derselben Policy erfasst. Die Policy steht nicht in der Pod-Vorlage, daher ändert sich der Vorlagen-Hash nicht.
- Tests: `ahornblatt-egress/tests/derive.rs` (je Art), `ahornblatt-cli/tests/egress.rs` (alle Beispiel-Specs, `app/egress.json`), `ahornblatt-k8-ops-app/tests/egress.rs` (die Policy im Standard- und im Strict-Modus, der Zielport des Service, `fetch`-Hosts im Cluster (alle Ports eines Service, ein Muster, ein fehlender Service), ein Host hinter einer externen IP eines Service, der Lebenszyklus, `status`, `doctor`).

### Wie `agent deploy` einen Pod baut

`deploy.rs` ist das größte Modul des Programms und das, das die meisten der unten genannten Fallen trägt, deshalb lohnt es sich, den Aufbau zu kennen. Die Objekte entstehen in der reinen Funktion `ahornblatt_agent_deploy::render` (ADR-0128, H11) aus dem, was `prepare` gelesen hat; `deploy.rs` wendet sie nur an. `agent deploy --render` führt `prepare` aus, berechnet die Konfiguration mit der Zuordnung des Server-Tokens (`token_mapping`, ohne OpenBao anzufassen außer einem Lesevorgang), ruft `render` auf und gibt `ahornblatt_agent_deploy::yaml::to_yaml` auf stdout aus, den Bericht auf stderr. Ein Deployment (eine Replik, Strategie `Recreate`, weil ein PVC nur von einem Pod genutzt werden kann), ein ClusterIP-Service, optional ein Ingress (`--host`) und ein PVC (`--data-size`).
Der Pod ist nach dem eingeschränkten Pod Security Standard sauber (numerischer Benutzer 65532, seccomp `RuntimeDefault`, alle Capabilities entfernt, keine Rechteausweitung, kein Service-Account-Token, `fsGroup` 65532), hat das SPIFFE-CSI-Volume mit `SPIFFE_ENDPOINT_SOCKET`, hängt `ahornblatt-config` unter `/etc/ahornblatt` ein, mit `AHORNBLATT_CREDENTIALS` auf seine `ahornblatt.toml`, und hat Startup-, Bereitschafts- und Lebendigkeitsprüfungen auf `/health`. Mit `--spec` wird der Baum des Agenten mit `ahornblatt_agent_tree::AgentTree::read` gelesen und in der ConfigMap `ahornblatt-agent` abgelegt; was einen Build oder einen Abruf braucht (Tools mit Code, Tool-Pakete, Git-Skills), ein Baum über etwa 1 MB und Dateien, die der Agent in seinen Ordner schreibt, werden mit dem Hinweis abgelehnt, ein Image mit `spec generate --service --dockerfile` zu bauen. Der Pod läuft immer mit `AHORNBLATT_SPIFFE=1` (ADR-0109 Fragen 7 bis 9): der Container- und Service-Port `mtls` (`--mtls-port`), `AHORNBLATT_SPIFFE_USERS` zeigt in die ConfigMap `ahornblatt-callers`, die als **Verzeichnis** eingehängt wird (ein `subPath`-Mount würde Aktualisierungen nicht sehen: der Dienst lädt beim `..data`-Tausch neu) und **nicht im Vorlagen-Hash** steht, sodass `agent allow` und `deny` ohne Neustart greifen. `deploy` legt die Abbildung nur leer an, wenn sie fehlt, und hält die NetworkPolicy `ahornblatt-mtls-callers` auf ihren Ports. Bevor es schreibt, führt `deploy --spec` `caller_spec::check` auf den Specs des Baums aus (JSON-Dateien mit `spec_version`) und gibt Warnungen aus; `doctor` führt dieselbe Prüfung auf den Specs in der ConfigMap `ahornblatt-agent` aus. Zwei Fallen daraus: Eine Ingress-Regel ohne `from` lässt jede Quelle zu, deshalb hat eine Policy ohne Aufrufer keine Regel für den mTLS-Port; und `Cluster::ensure` vertraut seiner Hash-Annotation, die eine Änderung von Hand überdauert, deshalb vergleicht `sync_policy` die aktive `spec` und patcht sie.
Tracing gehört zum Pod und damit zum Hash: `--otel` (`DeployOptions::otel`, Endpunkt-Standard `DEFAULT_OTEL_ENDPOINT`) hängt `--otel` und `--otel-content` an den Befehl `spec serve` an und setzt `OTEL_EXPORTER_OTLP_ENDPOINT` und `OTEL_SERVICE_NAME` (den Namen des Agenten), was `OtelTracing::init_with` aus der Umgebung liest; es gibt keinen Zustand außerhalb des Deployments, deshalb entfernt ein Deploy ohne `--otel` alles davon, und `tracing_of(deployment)` liest es für `status` und `doctor` zurück (der Befehl hat `--otel`).
Ohne `--spec` gibt es keinen Befehl zu erweitern, weil das Image so läuft, wie es ist; der erzeugte Dienst liest `AHORNBLATT_OTEL=1` und `AHORNBLATT_OTEL_CONTENT=1` (ADR-0123), die `deploy` stattdessen setzt, und `tracing_of` liest auch diese zurück. `--env` lehnt die vier Namen nur bei `--otel` ab (`RESERVED_OTEL`).
`--events` (`DeployOptions::events`) funktioniert gleich: `--events` am Befehl `spec serve` oder `AHORNBLATT_EVENTS=1` für ein Image; `events_of(deployment)` liest es für `status` zurück; `--env AHORNBLATT_EVENTS` wird nur bei `--events` abgelehnt, und `agent logs --events-only` behält die Zeilen, die mit `{"event":` beginnen.
`doctor` sucht den Service nur in einem Endpunkt `http://<svc>.<ns>.svc…` (`collector_service`) und ruft den Collector nie auf. Die NetworkPolicy hat `policyTypes: ["Ingress"]`, deshalb schränkt ahornblatt den Egress zum Collector nicht ein.
Das Server-Token (32 Zufallsbytes aus `getrandom`, hex) wird nur in OpenBao angelegt, wenn es fehlt, und in der `ahornblatt.toml` auf `AHORNBLATT_SERVER_TOKEN` abgebildet (zuerst das Geheimnis, damit die Konfiguration nie ins Leere zeigt). Das Warten fragt alle 250 ms den Rollout des Deployments ab und danach `/health` über den Service-Proxy, scheitert sofort bei `CrashLoopBackOff`, `ImagePullBackOff` und ähnlichen wartenden Gründen, und gibt den Zustand des Pods und die letzten Logzeilen aus.

## 9.7 Fallen aus Live-Prüfungen

Jede davon wurde gegen einen echten Cluster gefunden, nachdem die automatisierten Tests grün waren. Die Korrektur und der Regressionstest stehen in der genannten ADR.

| Falle | Was passiert | Wo sie heute lebt |
|---|---|---|
| **Eingeschränkte Pod Security braucht eine numerische `runAsUser`** | Ein Pod, dessen Image-Benutzer per Name angegeben ist, wird abgelehnt („cannot verify user is non-root“) | Jeder Pod, den das Werkzeug erzeugt (`check.rs`, `deploy.rs`), setzt 65532; Tests `the_check_job_fits_the_restricted_standard` und die Deploy-Tests (ADR-0110, 0120) |
| **spire-controller-manager ignoriert `spire-system`** | Ein `ClusterSPIFFEID` wählt nie Pods im SPIRE-Namespace, der OIDC-Discovery-Provider bekam dort also keine Identität | `oidc install` legt den Provider in seinen eigenen Namespace, Standard `spire-oidc` (ADR-0110) |
| **Der Registrierungseintrag erscheint Sekunden nach dem Pod** | Erster Aufruf der Workload-API: `PERMISSION_DENIED` („no identity issued“) | Der Wiederholungsversuch von `WorkloadApiClient::jwt_svid` und `SPIFFE_FETCH_TIMEOUT` (9.2; ADR-0110); `agent deploy` setzt 2 Minuten |
| **Der Proxy des API-Servers verwirft `Authorization`** | Ein Aufruf eines Agenten über den Service-Proxy mit seinem Server-Token liefert 401, obwohl `/health` funktioniert | Im Werkzeug nicht behebbar. `deploy` wartet auf `/health` (ohne Token); token-geschützte Aufrufe gehen über den Ingress oder kommen von innerhalb des Clusters; dokumentiert in Kapitel 13 des Nutzerhandbuchs (ADR-0121) |
| **ConfigMap-Volumes projizieren Symlinks** | Ein Volume mit `items` macht jede Datei zu einem Symlink in ein verborgenes Verzeichnis, und die Skill-Prüfung von `ahornblatt-builtin-tools` lehnt einen Symlink ab, der aus seinem Skill-Ordner hinausführt | `agent_files` legt den Baum unter flachen Schlüsseln `<index>-<name>` ab und hängt **je Datei ein `subPath`** ein, das eine gewöhnliche Datei ist; eine Änderung startet den Pod über den Hash neu (ADR-0121) |
| **Eine Trust Domain steckt in einer längeren** | `test.agentswork.de` enthält `agentswork.de`, daher meldete die Suche nach Resten der alten Domain die umgeschriebenen Zeilen selbst | Die Suche nach Resten lässt die neue Domain aus; `consumers::replace_domain` ersetzt `spiffe://<old>` gefolgt von einem Trennzeichen und den genauen zitierten Zeichenketten, nie eine nackte Teilzeichenkette (ADR-0120) |
| **Endende Namespaces** | `agent list` zeigte noch Agenten, deren Namespace gelöscht wurde (und `restore` hätte ihre Rolle zurückgeschrieben) | `agent::agents` lässt Namespaces mit einem `deletionTimestamp` aus; `restore` überspringt die Rollen von Agenten, die nicht verwaltet werden oder gelöscht werden (ADR-0120) |
| **Zwei rustls-Provider** | kube nutzt `ring`, andere Crates `aws-lc-rs`; rustls paniziert beim ersten TLS-Client | `Cluster::connect` installiert ring (9.5; ADR-0120) |
| **Eine geänderte ConfigMap der Aufrufer kommt spät im Pod an** | Nach `agent allow` oder `deny` bleibt die alte Antwort 30 bis 90 s bestehen (das erste `403` nach einem `deny` kam nach etwa 40 s), weil der kubelet eine geänderte ConfigMap mit Verzögerung in den Pod kopiert; der Dienst liest die Datei danach innerhalb von 2 s ein | Nichts zu beheben: Es braucht keinen Neustart, der Pod wird also nicht neu gestartet. Tests des Neuladens nutzen einen Symlink-Tausch (`ahornblatt-server/tests/spiffe.rs`); Kapitel 13 des Nutzerhandbuchs nennt die Verzögerung (ADR-0109-Live-Prüfung) |
| **Eine NetworkPolicy schneidet offene Verbindungen nicht ab** | Nach `deny` erreicht ein aufrufender Agent mit einer gepoolten Verbindung den mTLS-Port noch eine Weile | Die Aufruferdatei ist die maßgebliche Prüfung und weist den Aufrufer mit `403` ab; die Policy ist die zweite Linie für neue Verbindungen (ADR-0109 Frage 9) |
| **Die Agentenkarte nennt einen Endpunkt je Port** | Ein Client, der die Karte über mTLS geholt hatte, wurde an den Klartext-Port geschickt, weil der mTLS-Port die Karte des HTTP-Ports auslieferte | `service::routers_with_history` baut A2A einmal je Port; die mTLS-Karte nennt `AHORNBLATT_SPIFFE_PUBLIC_URL`, das `deploy` auf `https://<name>.<ns>.svc:<mtls port>` setzt; Test in `ahornblatt-server/tests/spiffe_service.rs` (ADR-0109) |
| **Ein abgelehnter TLS-Handshake sieht aus wie ein Verbindungsfehler** | Ein falsches `auth.spiffe.id` sagte nur `no connection ... (refused or given up after 30 s)` | `ahornblatt_spiffe::tls_refusal` (9.2) in den A2A- und MCP-Clients: `TLS handshake with <url> failed: the server is <id>, expected <id>` (ADR-0109) |
| **Ein Aufrufer startet nicht, wenn sein Ziel nicht erreichbar ist** | Die Agentenkarte des Ziels wird beim Provisionieren des Aufrufers geholt; ein fehlendes `allow` (die NetworkPolicy verwirft die Verbindung), ein nicht bereitgestelltes Ziel oder eine falsche URL stoppt den Aufrufer beim Start, nicht beim ersten Aufruf | Im Aufrufer nicht behebbar: `deploy` warnt vorher (`caller_spec::check`), `doctor` listet die Aufrufer; zuerst das Ziel bereitstellen (ADR-0109-Live-Prüfung, Kapitel 13 des Nutzerhandbuchs) |

Zwei weitere sind keine Fallen des Werkzeugs, sondern des Clusters; sie stehen in [Kapitel 12 des Nutzerhandbuchs](../handbuch/12-zugangsdaten-aus-openbao.md): OpenBao nimmt eine `jwks_url` über Klartext-HTTP innerhalb des Clusters an, und `bound_issuer` ist nicht gesetzt, wenn der SPIRE-Server keinen `jwt_issuer` hat.

Das Muster hinter all dem: **der Fake ist ein Modell, und ein Modell hat kein TLS, keinen zweiten Krypto-Provider, keinen Admission-Controller und keinen Controller-Manager.** Was der Fake nicht zeigen kann, dafür ist eine Live-Prüfung da.

## 9.8 Tests und Live-Prüfungen

### Was die schnellen Tests abdecken

Alle laufen ohne Cluster, SPIRE oder OpenBao und gehören zu `cargo xtask check --affected`:

- `ahornblatt-spiffe`: der Client gegen `FakeWorkloadApi` (9.2).
- `ahornblatt-openbao`: die Aufrufe gegen wiremock (`tests/admin.rs`).
- `ahornblatt-credentials`: Parsen, die Dateiquelle und die Quelle `openbao` gegen wiremock mit `FakeIdentity` (`tests/openbao.rs`: Anmeldung, KV-Lesen, `403` und eine erneute Anmeldung, Token-Wiederverwendung, erneute Anmeldung bei Ablauf, Erneuern, ein fehlschlagendes Erneuern, Fehler ohne Werte). Der Host und die CLI testen die Verdrahtung (`ahornblatt-host` `tests/credentials.rs` und `credentials::tests`).
- `ahornblatt-k8s`: `tests/cluster.rs` gegen `FakeCluster`.
- `ahornblatt-k8-ops-app`: `tests/commands.rs` (oidc, openbao, agent, secret, check), `tests/doctor.rs` (jeder Doctor-Fall), `tests/deploy.rs` (deploy, status, logs, undeploy, die Deployment-Zeilen von `doctor`, der mTLS-Port und die Einhängung der Aufrufer), `tests/callers.rs` (allow, deny, callers, die Bereinigung von remove) und `tests/caller_spec.rs` (die Warnungen von deploy, die Zeilen der Aufrufer in `doctor`), `tests/trust_domain.rs` (Plan, Ablehnungen, Reihenfolge der Schreibvorgänge, Fortsetzen, Zeitüberschreitungen, Wiederherstellung, mit über `on_change` gespielten Controllern) und `tests/binary.rs` (die echte Binärdatei: Aufruffehler, eine fehlende Kubeconfig, die TLS-Panik). Die CA-Zertifikate in `tests/` werden mit openssl erzeugt.
- Architektur: `cargo xtask check-arch` (der Regeltest ist `xtask/tests/arch_rules.rs`).

### Eine Live-Prüfung

Die ADRs halten fünf Live-Prüfungen fest (ADR-0110, dreimal ADR-0120, ADR-0121). Das Vorgehen, ohne etwas, das zu einem bestimmten Cluster gehört:

1. **Ein Image dafür bauen.** Ein Cluster braucht das Binärprogramm der geprüften Revision: das ahornblatt-Image für `agent check` und `agent deploy`, aus dem Commit gebaut, und das Betriebsprogramm für deinen eigenen Rechner gebaut (`scripts/build-macos.sh --k8-ops` oder `cargo build -p ahornblatt-k8-ops-app`). Halte den Commit-Hash mit dem Ergebnis fest.
2. **Zuerst `doctor`, nur lesend.** Es muss die Voraussetzungen als ok melden (SPIRE, CSI-Treiber, CRD, Controller-Manager, OpenBao erreichbar und entsiegelt, ein Token mit den nötigen Rechten). Behebe diese von Hand; `ahornblatt-k8-ops` installiert SPIRE nicht.
3. **Ein Plan vor `--apply`.** Lies bei den Befehlen, die einen haben (`trust-domain set/restore`), den Plan gegen die echten Objekte: Er findet die richtigen ConfigMaps, den Volume-Claim, das Bündel, die Neustarts. Die meisten Befunde früherer Prüfungen kamen von hier.
4. **Einen Test-Agenten und eine Test-Domain nutzen** und Schreibbefehle als Hin- und Rückweg ausführen (die Trust Domain setzen und zurück, einen Agenten anlegen und entfernen), jeweils mit `--backup` und `--yes`.
5. **Von innen prüfen.** Nach einer Änderung `doctor` ausführen, dann `agent check` (der Job muss `resolved <VAR> from openbao (N bytes)` ausgeben), dann die Gegenproben, die zählen: Ein Agent darf den Pfad eines anderen nicht lesen (OpenBao antwortet `permission denied`), ein Pod unter einem anderen Service-Account muss ohne Wert in der Meldung abgewiesen werden.
6. **Aufrufe eines bereitgestellten Agenten** gehen aus einem kurzen Job im Namespace des Agenten unter dem eingeschränkten Standard (siehe die Proxy-Falle oben), das Token aus einem temporären Secret.
7. **Aufräumen.** Test-Agenten (`agent remove --purge-secrets --yes`), das Image, Build-Namespaces, temporäre Secrets und Jobs. Hinterlasse den Cluster so, wie du ihn vorgefunden hast, und schreibe in die ADR, was **nicht** geprüft wurde (der Ingress und der PVC von `agent deploy` wurden nicht live geprüft).
8. **Festhalten:** ein Abschnitt „Live-Prüfung (Datum, Image aus `<hash>`)“ in der ADR mit dem, was lief, was gefunden wurde (jeder Befund wird eine Korrektur mit Regressionstest) und was nicht geprüft wurde. Schreibe keine Clusternamen, Adressen oder Zugangsdaten hinein.

## 9.9 Delegation: `ahornblatt-identity`

Delegation ([ADR-0111](../adr/0111-delegation-with-transaction-tokens.md), Stufen 1 und 3) lässt jeden Agenten einer Kette – nachprüfbar – wissen, für welche Person er arbeitet, auch in unbeaufsichtigten Läufen auf einer Freigabe einer Person. Die Nutzersicht mit den Einrichtungsschritten, dem Laufablauf und den Fallstricken der Live-Prüfung steht im [Nutzerhandbuch, Kapitel 14](../handbuch/14-im-auftrag-von-personen.md). Hier geht es um: wo es lebt, die Invarianten, wie es getestet wird und wie man es erweitert.

### Über die Crates verteilt

| Wo | Was |
|---|---|
| `ahornblatt-tools` (`delegation.rs`, Domäne) | Der Port `Delegation` (`txn_token()`, vom Halter erneuert), der Task-lokale Gültigkeitsbereich `with_delegation(Option<Arc<dyn Delegation>>, future)`, `current_delegation()` und `delegation_header()`; der Headername `TXN_TOKEN_HEADER` (`Txn-Token`). Kein HTTP, kein Token-Format |
| [`ahornblatt-identity`](../../crates/adapters/ahornblatt-identity/AGENTS.md) | Das Txn-Token (`TxnClaims`, `issue`, `check`, `TxnTokenVerifier`), Personen-Tokens hinter `PersonTokenVerifier` (`EntraVerifier`), der Signierschlüssel hinter `TokenSigner` (`MemorySigner`, `TransitSigner`), `IdentityService` und `IdentityPolicy` (kein HTTP), der `IdentityClient` des Agenten und `RunDelegation`, sowie `DeviceLogin` (Gerätecode-Ablauf und Erneuern); Freigaben: `Grant`, `GrantStore` (`MemoryGrantStore`, `OpenBaoGrantStore`), `RefreshRedeemer` (`PublicClientRefresh`), `GrantsClient` und `call_agent` |
| `ahornblatt-openbao`, `ahornblatt-credentials` | Transit: `Bao::transit_key` und `transit_sign` für den Signierer, `ensure_transit` und `ensure_transit_key` für die Einrichtung; die OpenBao-Anmeldung des Dienstes mit seiner JWT-SVID ist der `OpenBaoClient` von `ahornblatt-credentials` (eine `TokenSource`) |
| `ahornblatt-host` (`identity.rs`) | Zusammenbau: `agent_client` (der `IdentityClient` aus `AHORNBLATT_IDENTITY_URL` mit einer `ClientAuth`), `service` (der `IdentityService` von `ahornblatt identity serve`: Entra-Einstellungen, `TransitSigner`, die beobachtete Richtlinie); Wiederexporte für CLI und Server |
| `ahornblatt-server` | `identity_router` und `serve_identity` (der Identitätsdienst über HTTP und mTLS), und bei jedem Agenten die Eingangs- und Sprunglogik aus `auth.rs` sowie `run_agent` |
| `ahornblatt-a2a`, `ahornblatt-mcp`, `ahornblatt-tools-web` | Die Weitergabe: der Header bei internen ausgehenden Aufrufen (A2A `post`, MCP `HttpTransport::post` und das `post` von HTTP+SSE, `fetch`) |
| `ahornblatt-k8-ops-app` (`identity.rs`, `schedule.rs`) | `identity install | status | uninstall | allow | deny | grants`, `agent deploy --identity`, die Doctor-Zeile, `schedule add | list | remove | run-now` |
| `ahornblatt-cli` (`commands/login.rs`, `commands/identity.rs`, `commands/grant.rs`, `commands/call.rs`) | `ahornblatt login | logout`, `ahornblatt identity serve`, `ahornblatt identity grant create | list | revoke` und `ahornblatt call` |

Die Ports und ihre Adapter:

```mermaid
classDiagram
  direction LR
  class Delegation {
    <<interface>>
    txn_token()
  }
  class TokenSigner {
    <<interface>>
    key_id()
    sign()
    public_keys()
  }
  class PersonTokenVerifier {
    <<interface>>
    verify()
  }
  class IdentityService {
    token()
    jwks()
    config()
  }
  class IdentityClient {
    is_person_token()
    exchange()
    renew()
    verify()
  }
  class RunDelegation
  class IdentityPolicy
  class TxnTokenVerifier
  class EntraVerifier
  class TrustingPeople
  class MemorySigner
  class TransitSigner
  class DeviceLogin
  class GrantStore {
    <<interface>>
    save()
    save_token()
    get()
    token()
    list()
    delete()
  }
  class RefreshRedeemer {
    <<interface>>
    redeem()
  }
  class MemoryGrantStore
  class OpenBaoGrantStore
  class PublicClientRefresh
  Delegation <|.. RunDelegation
  GrantStore <|.. MemoryGrantStore
  GrantStore <|.. OpenBaoGrantStore
  RefreshRedeemer <|.. PublicClientRefresh
  IdentityService --> GrantStore
  IdentityService --> RefreshRedeemer
  TokenSigner <|.. MemorySigner
  TokenSigner <|.. TransitSigner
  PersonTokenVerifier <|.. EntraVerifier
  PersonTokenVerifier <|.. TrustingPeople
  IdentityService --> TokenSigner
  IdentityService --> PersonTokenVerifier
  IdentityService --> IdentityPolicy
  RunDelegation --> IdentityClient
  IdentityClient --> TxnTokenVerifier
```

`Delegation` liegt in `ahornblatt-tools`, alles andere in `ahornblatt-identity`; `TrustingPeople` und `MemorySigner` sind für Tests da (`TrustingPeople` hinter dem Feature `testing`). `DeviceLogin` steht für sich: Es ist die Seite der Person und teilt mit den Agenten nichts außer dem Aussteller.

### Das Token und der Dienst

Ein Txn-Token ist ein ES256-JWT mit dem JOSE-`typ` `txntoken+jwt` und den Ansprüchen `iss`, `aud` (die Trust Domain), `sub` (die Entra-`oid` der Person), `name`/`upn`, `txn` (die Kette), `purp`, `azd`, `req_wl` (der Workload am Eingang), `iat`, `exp` und `chain_exp`. `chain_exp` ist ein Anspruch von ahornblatt, nicht im Entwurf für Transaction-Tokens: Erneuerungen behalten `txn`, `sub`, `purp`, `req_wl` und `chain_exp`, und `exp` geht nie über `chain_exp` hinaus (`MAX_CHAIN_LIFETIME`, 8 Stunden). Jeder Workload der Trust Domain des Tokens darf erneuern; die Richtlinie (`IdentityPolicy`) wird nur am Eingang gefragt und vor der Prüfung des Personen-Tokens. `IdentityService::token` entscheidet nach dem übergebenen `subject_token_type`, sonst nach dem ungeprüften `iss` (der eigene Aussteller heißt Erneuerung) – ungeprüfte Ansprüche wählen nur einen Codepfad. `IdentityError` wird zu `400`/`401`/`403`/`503` und enthält nie ein Token. `TransitSigner` hält die Versionen des Schlüssels für `TRANSIT_KEYS_TTL` (60 s) im Cache, signiert mit der neuesten (`kid` `<key>-v<version>`) und veröffentlicht alle, sodass eine Rotation in OpenBao sich überlappt.

### Eingang und Sprünge in einem Agenten

`SpiffeInbound::start` baut einen `IdentityClient` aus `AHORNBLATT_IDENTITY_URL` (`ahornblatt_host::identity::agent_client`: `https://` mit mTLS, `http://` mit einer JWT-SVID für `AHORNBLATT_IDENTITY_SPIFFE_ID`) und übergibt ihn an das `SpiffeGate`; Tests nutzen `SpiffeGate::delegating_to` oder `SpiffeInbound::delegating_to`. `auth::check` entscheidet dann, vor den Schritten aus [9.2](#mtls-und-eingehende-aufrufer-adr-0109-stufen-1-und-2):

- **Eingang.** Ein Bearer, der wie ein JWT aussieht und nicht das gemeinsame Token ist, wird an `IdentityClient::is_person_token` gefragt: Ein `sub` mit `spiffe://…` ist eine JWT-SVID (ohne Aufruf entschieden); sonst wird der ungeprüfte `iss` mit `person_issuer` aus `GET /api/identity/config` verglichen, einmal je Prozess geholt. Ein Personen-Token wird mit der eigenen Identität des Agenten getauscht (`exchange`); ein `403` des Identitätsdienstes (der Agent steht nicht in seiner Richtlinie) wird beim Agenten zu `403` (`IdentityError::Forbidden`), jede andere Ablehnung (`401`) wird `401`, ein nicht erreichbarer Dienst `503` (`refuse_delegation`). Ein JWT eines anderen Ausstellers fällt zur Prüfung der JWT-SVID durch.
- **Sprung.** Ein `Txn-Token`-Header wird nur angesehen, nachdem ein SPIFFE-Aufrufer (Peer-Zertifikat oder JWT-SVID) über die Aufruferdatei zugeordnet wurde (`admit_workload`); er wird mit `IdentityClient::verify` geprüft (zwischengespeichertes JWKS, `aud` = die eigene Trust Domain, `exp`). Ungültig ist `401`, nicht erreichbare Schlüssel `503`. Ein Txn-Token von einem anderen Aufrufer ist `403`; eines an einen Agenten ohne Identitätsclient `401`.

Beide legen `Caller::User(<oid>)` und `Delegated` (das geprüfte `TxnToken` und den Client) in die Request-Extensions. Jede Route führt den Agenten über `run_agent(agent, input, extras, user, delegated)` aus: Sie setzt `RunExtras.on_behalf_of` (`OnBehalfOf { oid, name, upn, txn }`, gemeldet in `agent_starting` und als Span-Attribute) und hüllt den Lauf in `with_delegation` mit einem `RunDelegation`, das innerhalb von `RENEW_BEFORE` (60 s) vor `exp` erneuert. Wenn du eine Route ergänzt, die einen Agenten ausführt, nimm `run_agent`, nie direkt `ServedAgent::run`. `ServiceConfig::from_env_with` und `spec serve` rufen `SpiffeServiceConfig::check_identity()` auf: `AHORNBLATT_IDENTITY_URL` ohne `AHORNBLATT_SPIFFE` ist ein Startfehler.

Der Codepfad eines Eingangs und eines Sprungs:

```mermaid
sequenceDiagram
  participant client as Client
  participant check as auth check
  participant ic as IdentityClient
  participant route as route and run_agent
  participant scope as with_delegation scope
  participant out as A2A client with ClientAuth
  participant next as next agent
  client->>check: POST /run, Bearer person's token
  check->>ic: is_person_token
  ic-->>check: true
  check->>ic: exchange
  ic-->>check: TxnToken, verified
  check->>route: extensions Caller User oid and Delegated
  route->>route: extras.on_behalf_of from the claims
  route->>scope: with_delegation, Some RunDelegation, around the run
  scope->>out: the model calls an agent_tools tool
  out->>scope: delegation_header
  scope->>ic: renew when exp is within RENEW_BEFORE
  ic-->>scope: Txn-Token
  scope-->>out: header name and token
  out->>next: POST /a2a over mTLS, header Txn-Token
  next->>next: admit_workload, then verify
```

### Weitergabe

Das Muster ist das der Trace-Header (ADR-0123): Der HTTP-Client fragt den Gültigkeitsbereich, wenn er die Anfrage baut, sodass kein Token durch Tool-Argumente wandert und das Modell nie eines sieht. Der Unterschied: `delegation_header()` wird **nur angehängt, wenn der Client eine `ClientAuth` hat** – A2A `post`, MCP `HttpTransport::post` und das `post` von HTTP+SSE sowie `fetch` für einen Host mit einem Eintrag `auth` (je Weiterleitungssprung geprüft). Schlägt das Erneuern fehl, scheitert der Aufruf mit seinem Grund. Wie der Trace-Gültigkeitsbereich hält `with_delegation` über `.await` innerhalb des Futures; eine mit `tokio::spawn` gestartete Aufgabe erbt ihn nicht – `/run/stream` und das A2A-Streaming hüllen den Lauf innerhalb der gestarteten Aufgabe ein.

### Invarianten

- **Das Token erreicht nie das Modell, Logs oder Ereignisse.** Es ist kein Tool-Argument; das `Debug` von `TxnToken` lässt es weg; `OnBehalfOf` trägt `oid`, `name`, `upn` und `txn`, nie das Token; Texte von `IdentityError` enthalten keins. `agent_starting_names_the_person_and_no_event_carries_the_token` durchsucht jedes Ereignis nach dem Token.
- **Weitergabe nur über SPIFFE-authentifizierte Verbindungen.** Nur Clients mit einer `ClientAuth` rufen `delegation_header()`; externe Hosts bekommen den Header nie. Auf der Empfängerseite wird ein Txn-Token nur von einem SPIFFE-Aufrufer aus der Aufruferdatei angenommen.
- **`chain_exp` begrenzt jede Kette.** Eine Erneuerung behält es und deckelt `exp` damit; danach ist die Erneuerung `401` („the delegation chain has reached its maximum lifetime“).
- **`aud` ist die Trust Domain** als einfache Zeichenkette. Die Prüfung vergleicht sie mit der eigenen Trust Domain des Agenten, die Erneuerung prüft außerdem, dass der Aufrufer darin liegt; ein Token überschreitet nie Trust Domains.
- **Ungeprüfte Ansprüche wählen nur einen Pfad.** `is_person_token` und `IdentityService::token` schauen auf `iss`/`sub`; die Entscheidung über Vertrauen trifft eine Prüfung.

### Im Cluster und auf der Kommandozeile (Stufe 1, Teil B)

- **`ahornblatt-k8-ops identity install`** (Modul `identity`, siehe [9.6](#modulübersicht)) schreibt zuerst OpenBao (Transit-Mount, Schlüssel `ecdsa-p256` – wird nie ersetzt –, die Policy `ahornblatt-identity` mit genau `update transit/sign/<key>` und `read transit/keys/<key>`, die JWT-Rolle gebunden an `spiffe://<td>/ns/identity/sa/ahornblatt-identity`), dann die Kubernetes-Objekte, und wartet wie `agent deploy`. Die Richtlinien-ConfigMap wird als Verzeichnis eingehängt und nicht in den Pod-Hash aufgenommen: `IdentityPolicy::watch` des Dienstes übernimmt `identity allow/deny` ohne Neustart, sobald der kubelet die ConfigMap synchronisiert hat (60–90 s in der Live-Prüfung). Die Aufrufe sind durch neue Regeln in `openbao_setup::rules` abgedeckt (`sys/mounts/transit`, `transit/keys/*`, die Policy und Rolle `ahornblatt-identity`); `tests/identity.rs` führt die Befehle unter der eingeschränkten Policy aus. `--pull-secret` kopiert das Geheimnis wie `agent deploy` und lässt ein gleiches an Ort und Stelle.
- **`agent deploy --identity`** ergänzt `AHORNBLATT_IDENTITY_URL` und `AHORNBLATT_IDENTITY_SPIFFE_ID` im Pod (im Hash), nimmt den Dienst in die Egress-Ziele auf, und `--env` darf keines von beiden je setzen. Der Eingang der Identitätsseite lässt den mTLS-Port aus jedem Namespace mit `ahornblatt.io/agent` zu, weil jeder Agent einer Kette erneuert; die Richtliniendatei entscheidet, wer hineinkommt. Der eigene Egress des Dienstes nennt den Schlüssel-Host nur nach Host und Port, deshalb braucht ein Schlüssel-Host hinter dem eigenen Ingress des Clusters eine zusätzliche NetworkPolicy (Nutzerhandbuch, Kapitel 14, Fallstricke).
- **`ahornblatt login`** (`ahornblatt-cli`, `commands/login.rs`) ist eine dünne Hülle um `ahornblatt_identity::DeviceLogin` (von `ahornblatt_host::identity` wieder exportiert): `start`, `wait` (`authorization_pending`, `slow_down` + `SLOW_DOWN_STEP`, `expired_token`, `access_denied`, die lokale Frist), `refresh` (behält das alte Refresh-Token, wenn der Server keines schickt). Die Formularkörper werden von Hand kodiert (das reqwest des Workspace hat kein Feature `form`). Der Cache wird in eine neue Datei mit Modus 0600 geschrieben und umbenannt; die CLI hat keinen Befehl, der einen Agenten aufruft, deshalb ist `--print-token` die Übergabe an `curl`.

### Freigaben und Zeitpläne (Stufe 3)

Die Entscheidungen des Eigentümers (16.11.2026, Fragen 1 bis 10 in ADR-0111) im Code:

- **Das Modell** (`grant.rs`): `Grant::new` prüft die SPIFFE-IDs, `valid_until` (Standard 30 Tage, höchstens 90, fünf Minuten Uhrentoleranz) und `max_run` (Standard 4 h, zwischen 60 s und dem `max_chain_lifetime` des Dienstes). `is_grant_id` (`grt_` + 32 Kleinbuchstaben-Hex) sichert jeden Speicherpfad, sodass eine Anfrage nie einen anderen KV-Pfad nennen kann.
- **Der Speicher** (`grant_store.rs`): `OpenBaoGrantStore` spricht KV v2 über den `Transport` von `ahornblatt-openbao`, mit einem Token je Aufruf aus der `TokenSource` des Dienstes (dieselbe Anmeldung wie der Transit-Signierer); Metadaten unter `identity/grants/<id>`, das Refresh-Token unter `identity/grant-tokens/<id>`; Löschen entfernt zuerst das Token. Jeder OpenBao-Fehler ist `Unavailable` (`503`).
- **Einlösen** (`refresh.rs`): `RefreshRedeemer::redeem` liefert ein neues Zugriffstoken und das zu speichernde Refresh-Token (rotiert oder das alte). `PublicClientRefresh` ist der öffentliche Client „ahornblatt CLI“ am Token-Endpunkt (explizit oder aus der Discovery des Ausstellers, einmal gelesen); ein `4xx` ist `Unauthorized`, ein Transportfehler oder `5xx` `Unavailable`. Das Zugriffstoken wird mit demselben `PersonTokenVerifier` geprüft wie Personen-Tokens, daher kommt die `oid` der Person aus einem geprüften Token.
- **Der Dienst** (`service_grants.rs`): `with_grants(store, redeemer)`; `create_grant` (`allows_grant` der Richtlinie, dann eine Einlösung, deren Person der Ersteller sein muss), `own_grants`, `revoke_grant` (die Freigabe einer anderen Person ist `NotFound`, wie eine fehlende). Ein Freigabelauf ist `token()` mit `subject_token_type` `GRANT_TYPE` (oder ein `grt_`-Subjekt ohne Typ) und `trigger`: die Prüfungen laufen in der Reihenfolge existiert (`401`) → Agent und Auslöser (`403`) → Richtlinie (`403`) → gültig (`401`) → einlösen (`401`/`503`) → gleiche `oid`; dann werden das rotierte Token und `last_used` gespeichert, `purp` sind die Zwecke mit Leerzeichen verbunden, `azd` = `{"grant": id}`, `chain_exp` = jetzt + `max_run`, und eine Prüfzeile wird ausgegeben. Die Erneuerung bleibt unverändert, behält also alles.
- **Der Agent** (`auth.rs`): `admit_workload` nimmt `Ahornblatt-Grant` erst, nachdem der SPIFFE-Aufrufer zugeordnet ist, und ruft `IdentityClient::grant(id, caller)`; das Ergebnis ist ein `Delegated` wie beim Eingang. Der Header von einem anderen Aufrufer ist `403`, zusammen mit `Txn-Token` `400`, an einen Agenten ohne Identitätsdienst `401`. `Delegated::on_behalf_of` liest `azd.grant` in `OnBehalfOf.grant` (`ahornblatt.grant` auf dem Span).
- **Die CLI**: `identity grant create` nutzt `DeviceLogin` mit den Einstellungen der Anmeldung für eine zweite Anmeldung und schreibt nie den Anmeldecache; `GrantsClient` übersetzt die Statuscodes des Dienstes zurück in `IdentityError`. `ahornblatt call` holt seine Zugangsdaten aus `ahornblatt_host::identity::caller_credential` und sendet über `call_agent`; Exit-Code 3 heißt abgelehnt.
- **Das Cluster-Werkzeug**: `identity::Policy` hat `callers`, `grant_agents` und `triggers`; `identity allow|deny --grants|--trigger`; `identity install --grant-client-id`; die OpenBao-Policy des Dienstes hat die zwei KV-Ordner; `identity grants` liest die Metadaten mit `Bao::kv_read` und nie die Daten der Tokens; `schedule.rs` baut Namespace, Service-Account, `ClusterSPIFFEID`, NetworkPolicy und CronJob, und `callers::admit|release` tragen den Zeitplan in die Aufrufer des Agenten ein.

### Wie testen

Alles läuft ohne Entra, SPIRE, OpenBao oder Cluster:

| Fake | Wofür er steht | Wo |
|---|---|---|
| `FakeEntra` (`ahornblatt_identity::testing`, Feature `testing`) | ein Entra-Mandant: zur Testzeit erzeugte RSA-Schlüssel, `jwks()`, `token(oid, name)`, `sign(claims)` für falsche Ansprüche, `rotate(kid)`; Refresh-Tokens mit Rotation (`refresh_token(oid, name)`, `redeemer()`, `is_valid_refresh_token`) und `disable(oid)` | `tests/entra.rs`; über wiremock bereitgestellt in `ahornblatt-server/tests/identity_service.rs` und `delegation.rs` |
| `TrustingPeople` | ein `PersonTokenVerifier`, der die Person aus ungeprüften Ansprüchen nimmt (lehnt `"bad": true` ab) | Tests der Teile um die Prüfung herum |
| `MemorySigner` | ein `TokenSigner` mit einem P-256-Schlüssel im Speicher | die Tests des Dienstes und der Agenten |
| `FakeIdentity`, `FakeWorkloadApi` (`ahornblatt-spiffe`) | die SVIDs des Workloads und die Workload-API | JWT-SVID-Aufrufer und die Authentifizierung des Identitätsclients |
| `FakeKv` (`ahornblatt_identity::testing`) | OpenBao KV v2 im Speicher, `set_down` für ein nicht erreichbares OpenBao | `tests/grant_store.rs` |
| `MemoryGrantStore` | der Freigabespeicher | `tests/grants.rs`, die Tests von Server und CLI |
| der Fake-OpenBao aus `ahornblatt-k8-ops-app/tests/common` (kennt Transit-Schlüssel, ganze KV-Geheimnisse in `kv_data`, `Env::store_grant`), `FakeCluster` (CronJobs, Jobs) | OpenBao und Kubernetes | `tests/identity.rs`, `tests/schedule.rs` |
| wiremock | Transit-Endpunkte, die Endpunkte für Gerätecode und Token | `tests/transit_signer.rs`, `tests/device.rs`, `ahornblatt-cli/tests/login.rs` |

- `ahornblatt-identity`: `tests/txn.rs`, `entra.rs`, `service.rs`, `transit_signer.rs`, `agent.rs`, `device.rs` (ausstehend, verlangsamen, abgelaufen, abgelehnt, erneuern), `grant_store.rs`, `grants.rs` (anlegen, auflisten, widerrufen, ein Freigabelauf und jede Ablehnung: falscher Auslöser oder Agent, ein Zweck außerhalb der Richtlinie, abgelaufen, widerrufen, deaktivierte Person), `refresh.rs`; Unit-Tests des Freigabemodells und des Abschnitts `grants` der Richtlinie.
- Freigaben Ende zu Ende: `ahornblatt-server/tests/delegation.rs`
  `a_trigger_starts_a_run_on_a_grant_and_the_reviewer_sees_the_person_in_the_same_chain` und
  `grant_runs_are_refused_with_the_status_of_the_reason`; `identity_service.rs` (die Routen `/grants`); `ahornblatt-cli/tests/grants.rs` (anlegen mit einem gemockten Endpunkt für den Gerätecode gegen einen echten Identitäts-Router, auflisten, widerrufen, Ablehnungen) und `tests/call.rs` (die Binärdatei mit einem `FakeWorkloadApi`); `ahornblatt-k8-ops-app/tests/identity.rs` (der Abschnitt Freigaben, `--grant-client-id`, `identity grants`) und `tests/schedule.rs`.
- `ahornblatt-k8-ops-app/tests/identity.rs` (install, Richtlinie, allow/deny, status, uninstall, doctor, `agent deploy --identity`, das eingeschränkte Token), `ahornblatt-cli/tests/login.rs` (der Ablauf mit einem Mock-Server auf eigener Laufzeit, der Cache mit 0600, `--status`, `--print-token` mit Erneuerung, `logout`), `ahornblatt-openbao/tests/admin.rs` (die Transit-Admin-Aufrufe).
- `ahornblatt-server/tests/identity_service.rs` (die HTTP-Seite des Dienstes) und `tests/delegation.rs`: Eingang, `401`/`403`/`503` am Eingang, ein gültiger Sprung, manipulierte, abgelaufene, falsches `aud`-Token und Tokens fremder Schlüssel, die `403`-Fälle, Freigaben nur durch die Person selbst, `on_behalf_of` in `agent_starting`, das Token in keinem Ereignis, und Ende zu Ende `a_coordinator_passes_the_person_on_to_the_reviewer_in_one_chain` (Alices Token beim Koordinator, dessen A2A-Tool trägt das Txn-Token zum Prüfer, eine `txn`).
- Weitergabe mit wiremock oder den Servern im selben Prozess: `ahornblatt-a2a/tests/auth.rs`, `ahornblatt-mcp/tests/delegation.rs` (`SseTestServer::post_header`), `ahornblatt-tools-web/tests/spiffe.rs` (ein Test-`Resolver` bildet einen Identitäts-Host und einen externen Host ab).

### Wie erweitern

- **Ein neuer ausgehender Transport** (ein anderes Protokoll, ein anderer HTTP-Client) fügt `ahornblatt_tools::delegation_header()` **nur dort hinzu, wo er eine `ClientAuth` hat**, also dort, wo der Aufruf per SPIFFE authentifiziert ist. Den Gültigkeitsbereich fragt man, wenn die Anfrage gebaut wird (nicht, wenn das Tool erstellt wird), der Aufruf scheitert, wenn das Erneuern scheitert, und ein Test prüft, dass der Header mit `auth` gesendet wird und ohne nicht. Ein Transport, der Aufgaben startet, muss den Gültigkeitsbereich innerhalb der Aufgabe öffnen.
- **Ein weiterer Freigabespeicher** (eine Datenbank) implementiert `GrantStore`; das Refresh-Token bleibt außerhalb von `Grant` und außerhalb jedes Fehlers, und IDs werden mit `is_grant_id` geprüft, bevor sie einen Pfad erreichen.
- **Der Zustimmungsablauf von ADR-0125** (der Dienst als vertraulicher Client) ist ein weiterer `RefreshRedeemer` plus eine Route `/grants`, die einen Autorisierungscode empfängt; der Freigabelauf ändert sich nicht.
- **Ein neuer Aussteller von Personen-Tokens** (ein anderer OIDC-Anbieter) kommt hinter `PersonTokenVerifier` und liefert eine `Person`; die Seite der Txn-Tokens und die Agenten bleiben, wie sie sind. Der Agent erkennt ein Personen-Token an `person_issuer`, deshalb braucht ein zweiter Aussteller auch eine Änderung an `GET /api/identity/config` und `is_person_token`.
- **Eine neue Route, die einen Agenten ausführt,** nutzt `run_agent`, bekommt also `on_behalf_of` und den Gültigkeitsbereich.
- **Ein neuer Signierer** (ein HSM, ein eingehängter Schlüssel) implementiert `TokenSigner`: `key_id`, `sign` (JWS `r || s` für ES256) und `public_keys` mit jeder Version, die noch prüfen darf.

### Eine Live-Prüfung der Delegation

Die Schritte spiegeln [Nutzerhandbuch, Kapitel 14](../handbuch/14-im-auftrag-von-personen.md#schritt-für-schritt-einrichtung); es gelten die allgemeinen Regeln aus [9.8](#eine-live-prüfung) (ein Image des Commits, zuerst `doctor`, aufräumen, in der ADR festhalten).

1. `openbao setup` mit einem Admin-Token (die neuen Regeln), dann `doctor`.
2. Die Anwendungen registrieren (`examples/delegation/entra-local-apps.sh`) und von innerhalb des Clusters prüfen, dass der JWKS-Host des Ausstellers antwortet (Probe-Pod unten) – die erste Live-Prüfung scheiterte hier.
3. `identity install` (mit `--pull-secret` für eine private Registry), `identity status`.
4. `agent add`, `agent allow reviewer --from coordinator`, `agent deploy … --identity --events`, `identity allow coordinator`.
5. `ahornblatt login`, dann den Koordinator **über den Ingress oder aus einem Probe-Pod** aufrufen, nie über den Proxy des API-Servers (er verwirft `Authorization`).
6. `agent logs <agent> --events-only` beider Agenten lesen: dieselbe `txn`, `caller` beim Prüfer.
7. Gegenproben (ADR-0111 Frage 7): ein Token einer anderen Zielgruppe (`401`), ein manipuliertes Txn-Token von einem zugeordneten Aufrufer (`401`), `identity deny coordinator` und nach einer Minute `403` mit dem Grund aus der Richtlinie; danach wieder `identity allow`.
8. Aufräumen: `identity uninstall --yes` (der Transit-Schlüssel bleibt), Test-Agenten, Probe-Pods und ihre Secrets, `ahornblatt logout`.

**Der Probe-Pod.** Ein kurzer Pod mit `curl` ruft einen Agenten von innerhalb des Clusters mit dem Token der Person auf. Das Token kommt in ein temporäres Secret, nicht in die Pod-Spec, und beides wird danach gelöscht:

```sh
kubectl -n default create secret generic probe-token \
  --from-literal=token="$(ahornblatt login --print-token)"
kubectl -n default apply -f - <<'YAML'
apiVersion: v1
kind: Pod
metadata:
  name: delegation-probe
spec:
  restartPolicy: Never
  securityContext:
    runAsNonRoot: true
    runAsUser: 65532
    seccompProfile: { type: RuntimeDefault }
  containers:
    - name: curl
      image: curlimages/curl:8.11.1
      env:
        - name: TOKEN
          valueFrom: { secretKeyRef: { name: probe-token, key: token } }
      command: ["sh", "-c", "curl -sS --max-time 280 -w '\\nHTTP %{http_code}\\n' http://coordinator.coordinator.svc:8080/run -H \"Authorization: Bearer $TOKEN\" -H content-type:application/json -d '{\"input\": \"Review: the sky is green.\"}'"]
      securityContext:
        allowPrivilegeEscalation: false
        capabilities: { drop: ["ALL"] }
YAML
kubectl -n default logs -f delegation-probe
kubectl -n default delete pod delegation-probe && kubectl -n default delete secret probe-token
```

Der HTTP-Port des Agenten ist für jeden Namespace offen, der Probe-Pod kann also überall laufen; derselbe Pod mit einer anderen URL prüft den JWKS-Host des Ausstellers (`curl <jwks_uri>`) oder die Endpunkte des Identitätsdienstes `http://ahornblatt-identity.identity.svc:8080/api/identity/config`.

## Kernpunkte

- Fünf Crates: `ahornblatt-spiffe` (Identität), `ahornblatt-openbao` (Broker-API), `ahornblatt-credentials` (Quellen als `Env`), `ahornblatt-k8s` (Kubernetes) und das Programm `ahornblatt-k8-ops-app`. Die Laufzeit des Agenten bindet die ersten drei ein (Feature `credentials`), nie Kubernetes.
- Identität ist ein Port (`WorkloadIdentity`); der Workload-API-Client ist eigen und minimal auf `h2`; eine noch nicht ausgestellte Identität wird bis `SPIFFE_FETCH_TIMEOUT` wiederholt. mTLS und die Prüfung eingehender Aufrufe sind offene Stufen von ADR-0109 und erweitern diesen Port.
- Eine Zugangsdaten-Quelle ist ein weiteres `Env`. Zugeordnete Variablen müssen in `VARIABLES` stehen, dürfen nicht in der Umgebung gesetzt sein, und eine Quelle, die beim Start scheitert, lässt den Start scheitern. Werte erscheinen nie in Fehlern, `Debug` oder Logs, und ein Test mit einem Markierungswert belegt das.
- `Bao<T: Transport>` und `ensure_*` (lesen, vergleichen, schreiben) machen Einrichtungsaufrufe wiederholbar; `Cluster::ensure` tut dasselbe für Kubernetes mit der Annotation `ahornblatt.io/applied-hash`.
- `FakeCluster` mit seinen Hooks (`on_change`, `set_deployment_outcome`, `on_proxy`) ist die Art, wie jeder Befehl getestet wird; was er nicht abbilden kann (TLS, Controller, Admission), findet eine Live-Prüfung.
- Ein Befehl ist wiederholbar, gibt `created`/`updated`/`unchanged` aus, prüft vor dem Schreiben, nimmt Geheimnisse nur von stdin, verlangt `--yes` für zerstörende Schritte und hat eine Doctor-Zeile mit einem Hinweis.
- Delegation (9.9): ein Txn-Token vom Identitätsdienst, am Eingang getauscht, an jedem Sprung nur von einem zugeordneten SPIFFE-Aufrufer geprüft und nur von den HTTP-Clients angehängt, die eine `ClientAuth` haben. Jede Route führt Agenten über `run_agent` aus; das Token erreicht nie das Modell, Logs oder Ereignisse. `ahornblatt-k8-ops identity install` betreibt den Dienst, `agent deploy --identity` verbindet Agenten, `ahornblatt login` meldet Personen über den Gerätecode-Ablauf an.

Zurück zur [Übersicht des Entwicklerhandbuchs](README.md).
