# 11 Code erzeugen

Bisher hat ahornblatt deine Specs **interpretiert**: `spec run`, `spec chat` und `spec serve` lesen die
JSON-Datei und führen sie aus. Zwei Befehle gehen einen Schritt weiter:

- `ahornblatt spec generate` macht aus einer Spec eine eigenständige **Rust-Crate** (ein Rust-Paket), die du
  in deine eigenen Programme einbauen kannst – vom Compiler typgeprüft, mit fertig gebauten Tools.
- `ahornblatt spec create` geht den umgekehrten Weg: Ein LLM schreibt dir aus einer Beschreibung in Worten
  eine gültige Spec.

Beide Befehle brauchen die Rust-Toolchain (wie der Bau der Tools in [Kapitel 3](03-tools.md)).

## Eine Spec als Rust-Crate

Das Beispiel ist ein Agent mit einem eigenen Tool
([`beispiele/11-wortzaehler.json`](beispiele/11-wortzaehler.json)):

```json
{
  "spec_version": 1,
  "name": "word_counter",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "You count words with the tool count_words and state the result in one sentence.",
  "tools": [
    {
      "name": "count_words",
      "description": "Counts the words of a text.",
      "args": {
        "type": "object",
        "properties": { "text": { "type": "string" } },
        "required": ["text"]
      },
      "code": "let text = args[\"text\"].as_str().ok_or(\"text is missing\")?;\nOk(text.split_whitespace().count().to_string())"
    }
  ],
  "strategy": { "kind": "single_run" }
}
```

```bash
ahornblatt spec generate docs/handbuch/beispiele/11-wortzaehler.json --out word_counter
```

Ausgabe, etwa so:

```text
docs/handbuch/beispiele/11-wortzaehler.json: crate written to word_counter
```

`generate` prüft die Spec, baut zuerst alle Tools (wie `spec build`, mit demselben Cache) und schreibt dann:

```text
word_counter/
├── Cargo.toml              package "word_counter" (the name of the spec) with the ahornblatt crates
├── src/lib.rs              the agent as Rust code
└── tools/count_words.wasm  the built tool, embedded into the crate
```

Unter anderem enthält die Datei `src/lib.rs`:

| Funktion | Zweck |
|---|---|
| `graph()` | der Ablauf als typgeprüfter Graph |
| `model()`, `prompt()` | Modell und System-Prompt aus der Spec |
| `tools()` | die Tools der Spec, ausgeführt in der Sandbox |
| `run(executor, input)` | führt den Agenten in einem frischen Kontext aus |
| `run_observed(…, features)` | wie `run`; die Features sehen alle Ereignisse (wie `--events` bei `spec run`) |
| `run_app(base_dir, input)` | mit Feature `app`: richtet alles ein wie `spec run` (siehe unten) |
| `subgraph_<name>()` | eine Funktion je Subgraph |

Benannte Typen aus `types` ([Kapitel 5](05-strukturierte-daten.md)) werden zu Rust-Structs, und `run` nimmt
genau diese Typen entgegen und gibt sie zurück. Braucht die Spec Tools von außen – MCP-Server, Wissen,
Gedächtnis-Tools, Unteragenten oder eingebaute Tools –, enthält die Crate zusätzlich `EXTERNAL_TOOLS` (die
benötigten Namen) und `run_with_tools(executor, input, external)`; dein Programm stellt diese Tools bereit.
Wie du die Crate aus Rust benutzt, zeigt das [Entwicklerhandbuch](../entwickler/06-generator.md).

### Alles an einem Ort: Feature `app`

Wenn du nichts selbst verdrahten willst, aktiviere das Cargo-Feature `app` der Crate. Dann bekommst du
`run_app(base_dir, input)`, das alles selbst einrichtet wie `ahornblatt spec run`: Anbieter und Schlüssel aus
der Umgebung (`OLLAMA_HOST`, `ANTHROPIC_API_KEY`, …), MCP-Server, Wissen, eingebaute Tools, Unteragenten und
das Langzeitgedächtnis. Pfade aus der Spec (z. B. `root`, `sources`, `store`) sind relativ zu `base_dir`.

```toml
[dependencies]
word_counter = { path = "word_counter", features = ["app"] }
```

```rust
let answer = word_counter::run_app(Path::new("."), "Count the words in note.txt".into()).await?;
```

Für einen bestimmten Benutzer – sein Bereich im Langzeitgedächtnis und sein Schlüssel-Wert-Speicher, wie
`spec run --user` – und um die Ereignisse zu verfolgen, gibt es `run_app_with`. Seine Optionen sind zweigeteilt:
`ProvisionOptions` gehören zum Agenten (die Umgebung, aus der er seine Einstellungen liest, ein eigener
Entscheider, Beobachter, eine Preistabelle), `RunOptions` zu einem einzelnen Lauf (der Benutzer, die Features,
die die Ereignisse sehen, und alles andere, was ein Lauf von `spec run` haben kann, siehe unten):

```rust
use ahornblatt::config::ProcessEnv;
use ahornblatt::provisioning::ProvisionOptions;

let provision = ProvisionOptions::new(Arc::new(ProcessEnv));
let run = ahornblatt::app::RunOptions {
    user: Some("anna".into()),
    features: vec![Arc::new(ahornblatt::features::JsonlEventLog::new(std::io::stderr()))],
    ..Default::default()
};
let answer = word_counter::run_app_with(Path::new("."), "What do you know about me?".into(), provision, run).await?;
```

`run_app_with` richtet den Agenten (Anbieter, MCP-Server, Wissen, Unteragenten) bei jedem Aufruf neu ein. Wenn
du den Agenten oft laufen lässt, richte ihn einmal ein und führe ihn pro Anfrage aus:

```rust
let agent = word_counter::provision(Path::new("."), provision).await?;
let answer = word_counter::run_provisioned(&agent, "What do you know about me?".into(), run).await?;
```

Erzeugter Code läuft wie der Interpreter (ADR-0119). Die Felder von `RunOptions` sind:

| Feld | Bedeutung |
|---|---|
| `user` | Der Bereich des Benutzers im Langzeitgedächtnis und Schlüssel-Wert-Speicher |
| `features` | Features, die alle Ereignisse des Laufs sehen |
| `budget` | Grenzen dieses Laufs (`max_tokens`, `max_cost`, `max_tool_calls`, `max_prompt_tokens`); jedes hier gesetzte Feld gewinnt gegenüber den `limits` der Spec, wie `--max-tokens`/`--max-cost` |
| `conversation` | `(store, id)`: führt das Gespräch fort und speichert es (`ChatHistoryStore`) |
| `attachments` | Bilder, PDFs oder Audio für die Eingabe des Laufs |
| `approver` | Entscheidet über Tools, die eine Freigabe brauchen (`ToolApprover`); ohne ihn wird ein solcher Aufruf abgelehnt mit `tool '<name>' needs an approval that nobody can give here` |
| `frame_sink` | Empfängt die Frames streamender Knoten, also die Text-Deltas |
| `checkpoints` | `(store, run id)`: speichert den Zustand vor jedem Node |

Nach einem Absturz setzt `word_counter::resume_provisioned(&agent, store, "run-1", run).await?` den Lauf vom
letzten Checkpoint fort (die Eingabe ist die des Checkpoints; `RunOptions::resuming` tut dasselbe für deine
eigenen Einstiegspunkte). Tools, die eine Freigabe brauchen, sind `self_tools.tool` mit `confirm` und
`run_command` im Shell-Modus mit `approve_each_call`: `spec generate` nimmt solche Specs an, und die Crate
prüft die Aufrufe wie `spec run`.

Kosten kommen aus einer Preistabelle, derselben Datei wie `--prices` ([Kapitel 2](02-modelle.md)): Setze
`AHORNBLATT_PRICES` auf ihren Pfad (relativ zum Basisverzeichnis) oder übergib sie mit
`ProvisionOptions::with_prices`. Dann trägt `agent_completed` die `cost`, und `limits.max_cost` wirkt; eine
Spec mit `limits.max_cost` ohne Preistabelle schlägt in `provision` fehl, vor dem ersten Lauf.

So arbeitet ein erzeugter Dienst. `AppOptions` gibt es nicht mehr: Seine `user` und `features` sind jetzt
`RunOptions`, seine `decider`, `mcp_tools_observer` und `agent_features` gehören zu `ProvisionOptions`
(`with_decider`, `with_mcp_tools_observer`, `with_agent_features`).

Ohne `app` bleibt die Crate schlank und hängt nicht von der Fassade von ahornblatt ab.

Die Datei ist erzeugt – besser die Spec ändern und neu erzeugen.

### Als HTTP-Dienst: `--service`

Mit `--service` bekommt die Crate zusätzlich ein Cargo-Feature `service` und das Binary `agent`
(`src/main.rs`), das den Agenten wie `ahornblatt spec serve` bereitstellt: `/run`, `/run/stream`,
`/health`, A2A (Agentenkarte und `/a2a`) und MCP (`/mcp`). Das Binary wird nur mit dem Feature gebaut:

```bash
ahornblatt spec generate examples/specs/echo.json --out echo --service --check
cargo build --release --features service --manifest-path echo/Cargo.toml
OLLAMA_HOST=http://localhost:11434 AHORNBLATT_ALLOW_ANONYMOUS=true echo/target/release/agent
```

Das Binary heißt für jede Spec `agent`, damit Images den Namen der Spec nicht kennen müssen. Alles wird über
die Umgebung eingestellt:

| Variable | Bedeutung | Standard |
|---|---|---|
| `SERVER_PORT` | Port des Dienstes (gebunden an `0.0.0.0`) | `8080` |
| `AHORNBLATT_SERVER_TOKEN` | gemeinsames Token (`Authorization: Bearer …`) | – |
| `AHORNBLATT_USERS_FILE` | Benutzer-Tokens wie bei `spec serve --users` | – |
| `AHORNBLATT_ALLOW_ANONYMOUS` | `true` erlaubt den Zugriff ohne jedes Token; sonst startet der Dienst nicht ohne Token oder Benutzerdatei | – |
| `AHORNBLATT_DATA_DIR` | Verzeichnis, gegen das die Pfade der Spec (`knowledge`, Gedächtnis-`store`, `builtin_tools.root`, Tool-Cache) aufgelöst werden | Arbeitsverzeichnis |
| `AHORNBLATT_CONVERSATIONS_DIR` | Verzeichnis (relativ zu `AHORNBLATT_DATA_DIR`), in dem die Gespräche (`conversation_id`) liegen, je eine Datei, damit sie einen Neustart überstehen; wie `spec serve --conversations-dir` | im Speicher |
| `AHORNBLATT_CONVERSATIONS_DB` | Datenbank-URL für die Gespräche (`sqlite://chats.db`, `postgres://…`), wie `spec serve --conversations-db`; die URL wird nie ausgegeben. Braucht das Fassaden-Feature `sql` (enthalten bei `--full-facade`); ohne es startet der Dienst nicht. Beide Gesprächsvariablen zugleich zu setzen ist ein Fehler beim Start | im Speicher |
| `A2A_PORT` | A2A zusätzlich auf diesem Port (es ist immer auch am Hauptport erreichbar) | – |
| `A2A_BASE_PATH` | Pfadpräfix der A2A-Routen auf diesem Port, z. B. `/agents`; die Karte liegt dann unter `/agents/.well-known/agent-card.json` | keiner |
| `AHORNBLATT_CHAT_API` | `1` oder `true` bietet auch `POST /api/chat` und `GET /api/signature` ([Kapitel 9](09-betrieb.md#die-chat-api-apichat-und-apisignature)) an; mit `AGENT_SIGNATURE_PATH` oder `agent-signature.json` und `agent-names.json` in `AHORNBLATT_DATA_DIR`; `--dockerfile` kopiert diese beiden Dateien neben der Spec nach `app/` | – |
| `AHORNBLATT_OTEL`, `AHORNBLATT_OTEL_CONTENT` | `1` oder `true` exportiert die Spans jedes Laufs per OTLP/HTTP, wie `spec serve --otel` (Ziel aus `OTEL_EXPORTER_OTLP_ENDPOINT` und `OTEL_EXPORTER_OTLP_HEADERS`, Dienstname aus `OTEL_SERVICE_NAME`, Standard `ahornblatt`), und setzt einen eingehenden `traceparent` fort ([Kapitel 9](09-betrieb.md#opentelemetry)); `AHORNBLATT_OTEL_CONTENT` zeichnet auch Inhalte auf. Jeder andere Wert ist ein Fehler beim Start, der die Variable nennt. Crates mit `--service` enthalten das Fassaden-Feature `otel` (etwa 19 weitere Crates, die das Builder-Image ohnehin übersetzt) | aus |
| `AHORNBLATT_EVENTS` | `1` oder `true` schreibt jedes Ereignis jedes Laufs, auch der Unteragenten, als eine JSON-Zeile nach stderr, wie `spec serve --events` ([Kapitel 9](09-betrieb.md#ereignisse-als-json-zeilen)); `agent deploy --events` setzt sie im Cluster ([Kapitel 13](13-cluster-einrichten.md#ereignisse-im-pod-log)). Jeder andere Wert als `0`/`false`/leer ist ein Fehler beim Start, der die Variable nennt | aus |
| `AHORNBLATT_PUBLIC_URL`, `AHORNBLATT_A2A_PUBLIC_URL` | öffentliche URLs für die Agentenkarten | `http://localhost:<port>` |

Anbieter und ihre Schlüssel kommen aus den üblichen Variablen (`OLLAMA_HOST`, `OPENAI_API_KEY`, …). Bei
SIGTERM oder SIGINT nimmt der Dienst keine Verbindungen mehr an und beendet die laufenden Anfragen.

Ein erzeugter Dienst verhält sich wie `spec serve`: Der Benutzer (`user_id` oder Benutzer-Token → das
Langzeitgedächtnis und der Schlüssel-Wert-Speicher dieses Benutzers; jeder Benutzer hat seinen eigenen),
Gespräche (`conversation_id`, im Speicher des Prozesses gehalten, sofern nicht `AHORNBLATT_CONVERSATIONS_DIR` oder
`AHORNBLATT_CONVERSATIONS_DB` gesetzt ist), Anhänge, die Ereignisse und Text-Deltas eines Laufs auf `/run/stream` und
Freigaben (`event: approval` und `POST /approvals/{id}`, [Kapitel 9](09-betrieb.md)) erreichen alle den Lauf.
`/run`, A2A und MCP haben keinen Rückkanal, deshalb werden Tools, die eine Freigabe brauchen, dort abgelehnt.
Kosten brauchen `AHORNBLATT_PRICES`. Wie du das in einem Container betreibst, beschreibt
[Kapitel 9](09-betrieb.md#container-images).

### Gleiche Abhängigkeiten: `--full-facade`

Normalerweise hängt die Crate von der Fassade nur mit den Features ab, die die Spec braucht (Anbieter, MCP,
eingebaute Tools, …). Mit `--full-facade` hängt sie von der Fassade mit allen ihren Features ab, unabhängig
davon, was die Spec braucht. Der Abhängigkeitsgraph und die Feature-Sätze sind dann für jede Spec gleich, sodass
eine Build-Umgebung alle Abhängigkeiten einmal übersetzen und für jeden Agenten wiederverwenden kann (das
Builder-Image, [Kapitel 9](09-betrieb.md#container-images)). Der Preis ist ein längerer erster Bau.

### Ein Dockerfile für das Builder-Image: `--dockerfile`

```bash
ahornblatt spec generate spec.json --service --dockerfile --out agent
docker build --network none agent          # or kaniko
```

`--dockerfile` impliziert `--service` und `--full-facade` und nimmt die ahornblatt-Crates aus
`/opt/ahornblatt/crates`, wo sie das [Builder-Image](09-betrieb.md#container-images) ablegt (gib
`--ahornblatt-crates` an, um ein anderes Verzeichnis zu nutzen). Es schreibt neben die Crate:

- `Dockerfile`: baut `FROM ghcr.io/agentsw0rk/ahornblatt-builder:<Version der CLI>` (ändern mit
  `--builder-image`). Der erste Bauschritt ist eine **Versionswache**: Die Variable `AHORNBLATT_VERSION` des
  Builder-Images muss der Version der CLI entsprechen, die die Crate erzeugt hat; sonst schlägt der Bau fehl mit
  `crate generated by ahornblatt X, builder is Y - regenerate with ahornblatt Y or pass --builder-image with --allow-builder-mismatch`.
  Für ein bewusst anderes Builder-Image gib `--allow-builder-mismatch` an: Die Wache entfällt. Der Bau läuft dann
  `cargo build --release --offline --features service`, übersetzt also nur die Agent-Crate; die Laufzeitstufe ist
  distroless (`gcr.io/distroless/cc-debian12:nonroot`), oder Debian slim mit `git` und `ca-certificates` (ohne
  root), wenn die Spec Git-Tools benutzt. Das Image führt das Binary `agent` in `/app` als Benutzer 65532 aus und
  hört auf Port 8080 (`SERVER_PORT`).
- `.dockerignore`.
- `app/`: die Dateien, die der Dienst zur Laufzeit liest, kopiert aus dem Verzeichnis der Spec mit ihren
  relativen Pfaden: Wissensquellen und Index, der Gedächtnisspeicher, die Wurzel der Dateitools und die Specs
  lokaler Unteragenten mit ihren eigenen Dateien. Sie wird `/app` im Image, das Arbeitsverzeichnis und
  `AHORNBLATT_DATA_DIR`. Pfade außerhalb des Verzeichnisses der Spec werden nicht kopiert. Unteragenten laufen
  **offline**: `spec generate` löst den ganzen [Agentenbaum](08-externe-tools-und-agenten.md#agenten-als-tools-agent_tools) auf,
  und `app/` enthält auch, was sie brauchen – den gebauten Code ihrer Tools und die Tool-Pakete, die sie in
  `app/.ahornblatt/tools/` benutzen, sowie die `ahornblatt.lock` des Baums –, und der Dienst lädt sie mit `--locked`
  aus diesem Cache, ohne Netz, ohne Toolchain und ohne Git. Die Tool-Richtlinie wird beim Bau des Images angewandt.
- `app/egress.json`: jedes Ziel des Agentenbaums, so wie `ahornblatt spec egress --format json` es ausgibt (Lauf-
  und Bauphase, unterschieden durch `phase`; `any_port` kennzeichnet einen `fetch`-Host im Cluster ohne festen
  Port; der OTLP-Endpunkt steht nicht darin). Ein Ausrollen leitet seine Netzregeln daraus ab, siehe
  [Ausgang begrenzen](13-cluster-einrichten.md#begrenzen-was-ein-agent-erreichen-darf-egress).

Ohne `--tool-sources` wird der Tool-Code von `spec generate` selbst zu WASM übersetzt, bevor die Crate geschrieben
wird; die Bauphase braucht dafür dann nichts. Führe `spec generate` im Builder-Image aus (es enthält die CLI, die
Toolchain und die vendorisierten Abhängigkeiten), damit dieser Schritt auch offline funktioniert:

```bash
docker run --rm -v "$PWD:/work" -w /work ghcr.io/agentsw0rk/ahornblatt-builder:<version> \
  ahornblatt spec generate spec.json --dockerfile --out agent
```

### Ein Projekt pro Harness: `ahornblatt harness generate`

Ein **Harness** legt fest, wie ein Agentenbaum als ein ausrollbares Projekt verpackt wird
([ADR-0128](../adr/0128-harness.md)). Es ist eine eigene Datei, `<name>.harness.json`, neben den Specs – die Spec
sagt, was der Agent tut, das Harness, wie er ausgeliefert wird:

```json
{ "version": 1, "name": "support-bot", "spec": "../agents/support.json" }
```

- `version`: die Formatversion, `1`.
- `name`: ein DNS-Label (`a`–`z`, `0`–`9` und `-`, beginnend mit einem Buchstaben, nicht auf `-` endend,
  höchstens 63 Zeichen). Es benennt den Projektordner und später das Image, den Kubernetes-Namespace und den Dienst.
- `spec`: die Wurzel-Spec, relativ zur Harness-Datei. Ihre lokalen Unteragenten gehören zum selben Projekt.
- `image`, `port`, `env` (optional): wie das Projekt in Kubernetes läuft – gelesen von
  [`ahornblatt-k8-ops agent deploy --harness`](13-cluster-einrichten.md#aus-einer-harness-datei---harness).
  Ohne `port` hört der Dienst auf 8080. Ohne `image` ist der Standard
  `<registry>/<name>:<ahornblatt-Version>`, wenn die nächste `ahornblatt.toml` oberhalb der Harness-Datei eine
  Registry nennt:

  ```toml
  [harness]
  registry = "ghcr.io/agentsw0rk"
  ```

- `replicas` (optional, mindestens 1, Standard 1): wie viele Pods den Agenten ausführen. Mehr als ein Pod kann
  kein beschreibbares Datenvolumen teilen (es ist ReadWriteOnce), deshalb lehnt `agent deploy` `replicas` über 1
  zusammen mit beschreibbaren Ordnern des Spec-Baums ab; ein Pod wird mit der Strategie `Recreate` ausgerollt,
  mehrere mit `RollingUpdate`.
- `resources` (optional): `{ "cpu": "500m", "memory": "512Mi" }`, beides optional; Anforderung und Grenze des
  Containers (wie `--cpu` und `--memory`). Ein Wert, der keine Kubernetes-Menge ist, wird an
  `/resources/cpu` oder `/resources/memory` abgelehnt.
- `data_size` (optional, z. B. `"1Gi"`): die Daten auf einem PersistentVolumeClaim dieser Größe halten (wie
  `--data-size`). Das Volumen ist ReadWriteOnce, daher wird `replicas` über 1 zusammen damit an `/replicas`
  abgelehnt.
- `ingress` (optional): `{ "host": "agent.example.com", "tls_issuer": "letsencrypt", "class": "traefik" }` – ein
  Ingress für den HTTP-Port (der das Server-Token braucht). `host` ist im Objekt Pflicht (wie `--host`);
  `tls_issuer` (wie `--tls-issuer`) ergänzt die Annotation `cert-manager.io/cluster-issuer` und einen TLS-Block für
  den Host mit dem Secret `<name>-tls`; `class` (wie `--ingress-class`) setzt `ingressClassName`, sonst gilt die
  Standardklasse des Clusters. Secrets haben kein Feld: Sie kommen aus OpenBao.

  Baue und lade das Projekt unter diesem Namen hoch (`docker build build/bot -t
  ghcr.io/agentsw0rk/bot:<version>`). Ein neu gebautes Image derselben ahornblatt-Version behält seinen Namen, daher
  startet `agent deploy` den Pod nicht neu; gib einem neuen Bau ein `image` mit einem eigenen Tag.

```bash
ahornblatt harness generate harnesses/support-bot.harness.json   # writes build/support-bot/
docker build --network none build/support-bot
```

`harness generate` schreibt, was `spec generate --dockerfile` schreibt (Crate, `Dockerfile`, `.dockerignore`,
`app/`), in `<out-dir>/<name>/` (`--out-dir`, Standard `build`) und ergänzt `GENERATED.md`. Der Ordner dient nur
der Ausgabe: Erneutes Erzeugen ersetzt ihn vollständig, deshalb ändere die Harness-Datei oder ihre Specs statt der
erzeugten Dateien. Mehrere Harnesses ergeben mehrere Projekte nebeneinander. Fehler in der Harness-Datei nennen
die Datei und das Feld, etwa `support-bot.harness.json:/name: must be a DNS label …`. Die
[Bau-Optionen](referenz-cli.md#build-optionen) sind dieselben wie bei `spec generate`.

### Tool-Code als Quellen: `--tool-sources` und `ahornblatt tools build`

Mit `--tool-sources` übersetzt `spec generate` nichts und braucht keine Rust-Toolchain. Eine Crate, deren Spec
Tools hat, bekommt neben der Bibliothek:

- `tools/<name>/Cargo.toml` und `tools/<name>/src/lib.rs`: die Gast-Crate jedes Tools, genau das, was `spec build`
  übersetzt;
- `tools/tools.json`: die Formatversion und je Tool seinen Namen, die Moduldatei (`tools/<name>.wasm`) und den
  SHA-256 der beiden Dateien der Gast-Crate;
- dasselbe für den Code des Graphen ([Kapitel 4](04-ablaeufe.md#code-in-graphen-code-on_code-und-transform)):
  jeder `code`-Node, jede `on_code`-Bedingung und jedes `transform` einer Kante ist eine eigene Gast-Crate, benannt
  nach Node oder Kante (`code_main_score`, `condition_main_score_finish`, `transform_main_score_finish`), mit einem
  `"kind"` von `code`, `condition` oder `transform` im Manifest (Tools haben keines); erzeugte Crates führen diese
  Module wie Tools in der Sandbox aus, sie verhalten sich also genau wie der Interpreter;
- `build.rs` (nur die Standardbibliothek): bricht `cargo build` mit der Meldung ab
  `tool modules missing: tools/add.wasm - run \`ahornblatt tools build .\` in this directory first`, solange ein Modul fehlt.

Die erzeugte Bibliothek bettet weiterhin `tools/<name>.wasm` ein; die Dateien existieren noch nicht. Baue sie:

```bash
ahornblatt spec generate spec.json --tool-sources --service --out agent
ahornblatt tools build agent
cargo build --manifest-path agent/Cargo.toml --features service
```

`tools build <dir>` prüft den Hash jeder Gast-Crate gegen `tools/tools.json` (ein Tool, dessen Quellen bearbeitet
wurden, ist ein Fehler, der das Tool nennt: erzeuge die Crate stattdessen neu) und baut sie mit dem isolierten
Tool-Bau ([Kapitel 10](10-selbst-gebaute-tools.md); eigenes Zielverzeichnis, nur die erlaubten Crates, offline). Er
braucht die Rust-Toolchain mit dem Target `wasm32-unknown-unknown` und `serde_json` in den lokalen
Cargo-Quellen – das Builder-Image hat beides. Ein Modul, dessen Quell-Hash dem entspricht, aus dem es gebaut wurde
(Stempel `tools/<name>.wasm.src-sha256`), wird übersprungen; `--force` baut neu. Optionen: `--cache`,
`--build-wrapper` wie bei `spec build`.

Fehler werden je Tool gemeldet, mit Zeile und Spalte im Tool-Code der Spec:

```text
add: line 1, column 14: mismatched types
```

`--format json` gibt stattdessen einen Bericht auf der Standardausgabe aus (Exit-Code 1, wenn ein Tool scheiterte),
den Werkzeuge wie AgentWeaver dem Tool-Node zuordnen können:

```json
{ "tools": [ { "name": "add", "ok": false, "skipped": false,
               "errors": [ { "message": "mismatched types", "line": 1, "column": 14 } ] } ] }
```

`ok` ist `true` für gebaute und übersprungene Tools; `line` und `column` (ab 1) fehlen dort, wo der Compiler im
Tool-Code keine Position angibt.

Mit `--dockerfile` kopiert das `Dockerfile` zuerst `tools/` und führt
`ahornblatt tools build . --cache /tmp/tool-cache` in einer eigenen Schicht aus, dann kopiert es den Rest der Crate und
führt den offline `cargo build` aus. Solange sich die Tools nicht ändern, wird die Schicht wiederverwendet:

```bash
ahornblatt spec generate spec.json --tool-sources --dockerfile --out agent
docker build --network none agent          # or kaniko
```

Einschränkungen: `--tool-sources` funktioniert nicht mit `--check` (die Prüfung braucht die Module), und die
`tool_packages` der Spec werden abgelehnt: OCI-Pakete tragen gebaute Module, also erzeuge ohne `--tool-sources`
oder nutze eine git-Quelle; auch git-Pakete werden noch nicht als Quellen geschrieben.

### Prüfen mit `--check`

Mit `--check` führt ahornblatt danach `cargo check` für die Crate aus – mit Feature `app`, damit `run_app` mitgeprüft
wird (mit `--service`: mit Feature `service`, das `app` enthält, damit auch `src/main.rs` geprüft wird):

```bash
ahornblatt spec generate docs/handbuch/beispiele/11-wortzaehler.json --out word_counter --check
```

Etwa so:

```text
docs/handbuch/beispiele/11-wortzaehler.json: crate written to word_counter
docs/handbuch/beispiele/11-wortzaehler.json: cargo check (with feature app): no errors
```

Findet der Compiler Fehler, listet ahornblatt jeden mit Datei, Zeile und Spalte in der erzeugten Crate, z. B.
`docs/handbuch/beispiele/11-wortzaehler.json: word_counter/src/lib.rs:12:5: error: …`, und endet mit dem Exit-Code
1. Welches `cargo` aufgerufen wird, bestimmt die Umgebungsvariable `CARGO` (Standard: `cargo`).

### Woher kommen die ahornblatt-Crates?

Das erzeugte `Cargo.toml` verweist per Pfad auf die Crates einer ahornblatt-Quellkopie:

```toml
[dependencies]
ahornblatt-agents = { path = "/home/you/ahornblatt/crates/domain/ahornblatt-agents" }
ahornblatt-graph = { path = "/home/you/ahornblatt/crates/domain/ahornblatt-graph" }
# …
```

Der Standard ist die Quellkopie, aus der deine `ahornblatt`-CLI gebaut wurde. Eine andere wählst du mit
`--ahornblatt-crates` – du gibst ihr Verzeichnis `crates/` an:

```bash
ahornblatt spec generate docs/handbuch/beispiele/11-wortzaehler.json --out word_counter \
  --ahornblatt-crates /opt/ahornblatt/crates
```

So funktioniert die Crate überall, wo diese Kopie am selben Pfad liegt.

### Tools bauen: `--cache` und `--build-wrapper`

Wie bei allen Befehlen, die Tool-Code bauen, setzt du das Cache-Verzeichnis mit `--cache` (Standard
`.ahornblatt/tools`) und einen Wrapper um `cargo` mit `--build-wrapper` (siehe [Kapitel 10](10-selbst-gebaute-tools.md#sicherheit)).
Ein Compilerfehler im Tool-Code bricht ab und zeigt auf die Stelle in der Spec, etwa so:

```text
docs/handbuch/beispiele/11-wortzaehler.json:/tools/0/code:1:42: error: …
```

## Automatisches Gedächtnis

Hat die Spec ein `long_term_memory` mit `auto_recall`, `auto_remember` oder `remember_compressed`, bekommt die
Crate zusätzlich `run_with_memory(executor, input, [external,] memory)`. Mit einem Gedächtnis (`Some(…)`) ruft der
Agent vor dem Lauf passende Fakten ab und speichert danach neue – genau wie `spec run`. `run` und
`run_with_tools` laufen ohne Gedächtnis.

## Was (noch) nicht erzeugt werden kann

Manche Fähigkeiten brauchen die Laufzeit des Interpreters. Dafür lehnt `generate` die Spec ab:

| Spec-Feld | Grund |
|---|---|
| `tools_dir` | Das Tool-Verzeichnis wird nur zur Laufzeit gelesen. |
| `self_tools` | Selbst gebaute Tools brauchen Bau und Sandbox zur Laufzeit. |

Die Meldung sieht so aus:

```text
docs/handbuch/beispiele/10-werkzeugbauer.json: 'self_tools' is not yet supported by the generator – run the spec with `ahornblatt spec run`
```

Außerdem müssen benannte Typen auf Rust abbildbar sein: Jeder Typ ist ein Objekt (`"type": "object"`), seine Felder
haben die Typen `string`, `integer`, `number`, `boolean` oder `array` (mit `items`), und Feldnamen bestehen aus
Kleinbuchstaben, Ziffern und `_`. Sonst nennt `generate` die Stelle, z. B.:

```text
ticket.json: /types/Ticket/properties/meta: type not supported: supported are "string", "integer", "number", "boolean" and "array"
```

Felder, die nicht unter `required` stehen, werden optionale Felder.

Was der Interpreter zur Laufzeit mitbringt, nimmt die Crate als Optionen eines Laufs entgegen (`RunOptions`, siehe
oben): Budget, Gespräch, Anhänge, Freigaben, Checkpoints und Kosten. OpenTelemetry und die Gesprächsspeicher der CLI
richtest du in deinem eigenen Programm ein (oder nutzt `spec run`/`spec serve`).

## Das LLM Specs schreiben lassen

`ahornblatt spec create` nutzt den **Builder-Agenten**: Er bekommt deine Anforderung, das JSON-Schema des
Spec-Formats und alle Node-Arten und Bedingungen, schreibt eine Spec und prüft sie selbst.

```bash
ahornblatt spec create "An agent that converts temperatures from Celsius to Fahrenheit and uses a tool for it." \
  --model ollama:qwen3.5:9b --out temperature.json
```

Ausgabe, etwa so:

```text
temperature.json: spec 'temperature_converter' created (1 repair)
```

So arbeitet der Builder:

1. Das LLM schreibt einen Entwurf – über strukturierte Ausgabe, also immer syntaktisch gültiges JSON.
2. ahornblatt lädt und prüft ihn. Ist die Spec gültig, wird ihr Tool-Code ebenfalls übersetzt (mit `--cache` und
   `--build-wrapper` wie bei `spec build`).
3. Jedes Problem geht mit einem JSON-Pointer zurück an das LLM, z. B.
   `/tools/0/code: line 2, column 9: error: …` oder `/graph/edges/3/to: unknown node 'answer'`.
   Das LLM repariert es, und es geht zurück zu Schritt 2.
4. Ist alles in Ordnung, schreibt ahornblatt die Spec nach `--out` (fehlende Verzeichnisse werden angelegt).

| Option | Bedeutung |
|---|---|
| `--model <provider>:<model>` | LLM für den Builder, z. B. `ollama:qwen3.5:9b` oder `anthropic:claude-haiku-5-5`. Der erzeugte Agent läuft ebenfalls mit genau diesem Modell – es steht in seiner Spec. |
| `--out <file>` | Zieldatei der Spec |
| `--max-repairs <n>` | höchstens so viele Reparaturen, Standard `3` |
| `--cache`, `--build-wrapper` | wie beim Tool-Bau |

Die Zugangsdaten des Anbieters kommen wie immer aus der Umgebung ([Kapitel 2](02-modelle.md)). Fehlt der Doppelpunkt
in `--model`, meldet ahornblatt:

```text
--model expects <provider>:<model>, e.g. ollama:qwen3.5:9b, got: qwen3.5
```

Reichen die Reparaturen nicht, bricht `create` ab und listet die verbleibenden Probleme:

```text
no valid spec after 3 repairs:
/graph/nodes/1/kind: unknown node kind 'llm_answer'
```

Eine erzeugte Spec ist ein Ausgangspunkt, kein fertiges Produkt: Lies sie, prüfe sie mit
`spec graph` ([Kapitel 4](04-ablaeufe.md)) und probiere sie mit `spec run` aus, bevor du sie benutzt.

## Das Wichtigste in Kürze

- `ahornblatt spec generate <spec> --out <verzeichnis>` erzeugt eine Rust-Crate mit `graph()`, `run()` und den
  fertig gebauten Tools; `--check` prüft sie mit `cargo check`.
- `--service` fügt das HTTP-Dienst-Binary `agent` hinter dem Cargo-Feature `service` hinzu, konfiguriert über
  Umgebungsvariablen (`SERVER_PORT`, `AHORNBLATT_SERVER_TOKEN`, `A2A_PORT`, …).
- `--ahornblatt-crates` wählt die ahornblatt-Quellkopie, auf die die Crate verweist.
- `tools_dir` und `self_tools` lassen sich nicht erzeugen; ein automatisches Gedächtnis schon
  (`run_with_memory`). Benannte Typen müssen auf Rust abbildbar sein; ihre Felder sind `string`, `integer`,
  `number`, `boolean` oder `array`.
- `ahornblatt spec create "<Anforderung>" --model <provider>:<model> --out <datei>` lässt ein LLM eine gültige Spec
  schreiben und reparieren (`--max-repairs`, Standard 3).

Weiter mit der [CLI-Referenz](referenz-cli.md) und der [Spec-Referenz](referenz-spec.md).
