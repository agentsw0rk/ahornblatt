# CLI-Referenz

Alle Befehle und Optionen von `ahornblatt`. Erklärungen mit Beispielen stehen in den Kapiteln; die
Spalte „Kapitel“ verweist dorthin. `ahornblatt <befehl> --help` zeigt jederzeit die aktuelle Hilfe.

Alle Befehle schreiben Ergebnisse auf stdout und Meldungen, Rückfragen und Fehler auf stderr. Der
Exit-Code ist `0` bei Erfolg und `1` bei einem Fehler (`2` bei falschen Argumenten). Fehler in Specs nennen Datei und
JSON-Pointer, z. B. `spec.json:/graph/nodes/0/kind: unknown node kind 'llm_answer'`. Warnungen zu gültigen, aber verdächtigen Specs gibt jeder Befehl, der eine Spec lädt, einmal auf stderr aus, als `warning: <datei>:<pointer>: <meldung>`; sie ändern nie den Exit-Code.

## Überblick

| Befehl | Zweck | Kapitel |
|---|---|---|
| `ahornblatt spec validate <datei>` | Prüft eine Spec, einschließlich Provider-Namen, lokaler Skill-Verzeichnisse und des gesamten Baums lokaler Unteragenten (Zyklen und Unteragenten-Specs außerhalb des Verzeichnisses der Spec sind Fehler); meldet alle Fehler mit JSON-Pointer, sonst `<datei>: valid`; Warnungen (`warning: <datei>:<pointer>: …` auf stderr, siehe [Spec-Referenz](referenz-spec.md#validierungswarnungen)) ändern den Exit-Code nicht | [1](01-erste-schritte.md) |
| `ahornblatt spec graph <datei>` | Gibt den Ablauf als Mermaid-Diagramm aus (`flowchart TD`) | [4](04-ablaeufe.md) |
| `ahornblatt spec egress <datei> [--format text\|json] [--otel]` | Listet jedes Ziel, das der Agent und seine lokalen Unteragenten erreichen dürfen, abgeleitet aus den Specs: Modell-Hosts, MCP-Server über HTTP, entfernte Agenten, `fetch`-Hosts, Jira/Confluence, git, System One, Wissens-URLs, pgvector, OpenBao (aus einer `ahornblatt.toml` neben der Spec) und mit `--otel` den OTLP-Endpunkt. Eine Zeile pro Ziel oder ein JSON-Array mit `scheme`, `host`, `port`, `any_port` (ein `fetch`-Host innerhalb des Clusters hat `port: null` und `any_port: true`), `purpose`, `pointer`, `phase` (`run` oder `build`) und `from_env` | [13](13-cluster-einrichten.md#begrenzen-was-ein-agent-erreichen-darf-egress) |
| `ahornblatt spec schema` | Gibt das JSON-Schema des Spec-Formats aus | [Spec-Referenz](referenz-spec.md) |
| `ahornblatt spec build <datei>` | Baut Tool-Code zu WASM, für die Spec und ihre Unteragenten; eine Zeile `<name>: <hash>` pro Tool | [3](03-tools.md) |
| `ahornblatt spec run <datei> <eingabe>` | Führt den Agenten einmal aus | [1](01-erste-schritte.md) |
| `ahornblatt spec chat <datei>` | Chat: jede Zeile von stdin ist ein Lauf im selben Gespräch | [1](01-erste-schritte.md), [7](07-gespraeche-und-wissen.md) |
| `ahornblatt spec serve <datei>` | Agent als HTTP-Dienst (mit A2A und MCP) | [9](09-betrieb.md) |
| `ahornblatt spec mcp <datei>` | Agent als MCP-Server über stdin/stdout | [9](09-betrieb.md) |
| `ahornblatt spec resume <datei> --run-id <id>` | Setzt einen abgebrochenen Lauf am letzten Checkpoint fort | [9](09-betrieb.md) |
| `ahornblatt spec generate <datei> --out <verzeichnis>` | Erzeugt ein Rust-Crate aus der Spec | [11](11-code-erzeugen.md) |
| `ahornblatt harness generate <datei>` | Erzeugt das Projekt einer Harness-Datei (Crate, `Dockerfile`, `app/`) nach `build/<name>/`; `ahornblatt-k8-ops agent deploy --harness <datei>` deployt es | [11](11-code-erzeugen.md#ein-projekt-pro-harness-ahornblatt-harness-generate), [13](13-cluster-einrichten.md#aus-einer-harness-datei---harness) |
| `ahornblatt version [--json]` | Gibt `ahornblatt <version>` aus (wie `--version`). Mit `--json` ein JSON-Objekt `{"version": "<version>", "builder_image": "ghcr.io/agentsw0rk/ahornblatt-builder:<version>"}`: die Version der CLI und das Builder-Image, das `spec generate --dockerfile` standardmäßig verwendet, für Werkzeuge, die beides prüfen, ohne Text zu parsen | [9](09-betrieb.md#das-builder-image-offline-agenten-builds-in-minuten) |
| `ahornblatt spec create <anforderung> --model … --out …` | Lässt ein LLM eine Spec schreiben | [11](11-code-erzeugen.md) |
| `ahornblatt tools pull <ref>` | Holt ein Tool-Paket in den Cache und prüft es. OCI-Referenz: Digests und die Tool-Richtlinie (erlaubte Registries, vorgeschriebene Signatur). Git-Referenz `git+<url>[//<pfad>]@<commit>\|@tag:<tag>\|@branch:<branch>`: Host-Allowlist, SSH-Signatur, Abruf (`GIT_TOKEN`), Bau aus den Quellen (Rust-Toolchain, `--build-wrapper`); gibt `<ref> -> commit <40 hex>` und die Tools aus | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `ahornblatt tools push <verzeichnis\|layout> <ref> [--sign-key <schlüssel>] [--catalog <c>] [--no-catalog]` | Schiebt einen Paketordner (vorher gepackt) oder ein mit `tools pack` geschriebenes Layout in eine OCI-Registry; gibt `<ref>@sha256:…` aus. Mit `--sign-key` (ein privater Schlüssel aus `tools keygen`) wird das Paket ebenfalls signiert: eine cosign-kompatible Signatur wird daneben gepusht. Zugangsdaten: `AHORNBLATT_REGISTRY_AUTH`, sonst die Docker-Konfiguration. Trägt die gepushte Version in den Tool-Katalog ein (`--catalog`, sonst `AHORNBLATT_TOOLS_CATALOG`, sonst `<registry>/ahornblatt-catalog:latest`; der Signierschlüssel signiert auch den Index mit); `--no-catalog` überspringt das | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `ahornblatt tools pack <verzeichnis> [--out <verzeichnis>]` | Baut die Tools eines Paketordners und packt sie als OCI-Image-Layout (Standard `<verzeichnis>/dist`, mit Quellen; reproduzierbare Digests) | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `ahornblatt tools inspect <git-ref> [--allowed-signers <datei>]` | Git-Paket (Referenz wie bei `tools pull`): holt den Commit **ohne zu bauen**; zeigt Commit, Name, Version, ABI, Tools mit Argumenten, ob es im Cache liegt (dann mit Modul-Hashes) und die Signatur (`signed by <principal> (<fingerprint>)`, `unsigned`, `signature invalid: …` oder `signed, not checked` ohne Signierer), geprüft gegen `git_allowed_signers` der Tool-Richtlinie oder `--allowed-signers`. Die Host-Allowlist gilt; eine fehlende Signatur wird angezeigt, nicht abgelehnt | [3](03-tools.md#tool-pakete-aus-einem-git-repository) |
| `ahornblatt tools inspect <ref> [--key <pub>]…`; außerdem die Paket-Metadaten aus den Manifest-Annotationen (Beschreibung, Erstellung, Quelle, Revision, Lizenz, Autoren, ahornblatt- und rustc-Version) und pro Tool dessen `limits` | Zeigt Digest, Signaturstatus (`signed by <fingerprint>`, `unsigned`, `signature invalid`; geprüft mit den Schlüsseln der Tool-Richtlinie und jedem `--key`, einem PEM-Public-Key wie cosigns `cosign.pub`), ABI, Tools mit Argumenten und Module eines Pakets. Die Allowlist der Tool-Richtlinie gilt; eine fehlende Signatur wird angezeigt, nicht abgelehnt | |
| `ahornblatt tools validate <verzeichnis>` | Prüft einen Paketordner, ohne ihn zu bauen: `ahornblatt-tools.json` und `src/<tool>.rs` jedes Tools (die Regeln von `tools pack`, einschließlich verbotener Konstrukte); meldet jedes Problem, Exit-Code 1, wenn es eines gibt | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `ahornblatt tools keygen <name>` | Erzeugt ein Signaturschlüsselpaar `<name>.key` (PKCS#8-PEM, unverschlüsselt, Modus 0600: geheim halten) und `<name>.pub` (öffentlicher Schlüssel für `oci_keys` in der Tool-Richtlinie); legt einen fehlenden Ordner an (neue Ordner erhalten Modus 0700); überschreibt nie | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `ahornblatt tools build <verzeichnis> [--format text\|json] [--force]` | Baut die WASM-Module eines mit `spec generate --tool-sources` erzeugten Crates aus `tools/tools.json` und den Guest-Crates (Hash-Prüfung, isolierter Bau, Fehler pro Tool; JSON: `{ "tools": [ { "name", "kind", "ok", "skipped", "errors": [ { "message", "line"?, "column"? } ] } ] }`; `kind` ist `tool`, oder `code`, `condition`, `transform` für den Code von Graphen) | [11](11-code-erzeugen.md#tool-code-als-quellen---tool-sources-und-ahornblatt-tools-build) |
| `ahornblatt tools lock <spec>` | Löst die `tool_packages` einer Spec (OCI und Git) und die Git-Quellen ihrer `skills` auf und schreibt `ahornblatt.lock` daneben; erfasst auch die Unteragenten der Spec (eine Lockdatei pro Baum, Schlüssel der Unteragenten tragen ihren Spec-Pfad) | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `ahornblatt tools new <name> [--tool <tool>] [--dir <verzeichnis>]` | Legt einen Tool-Paketordner an: `ahornblatt-tools.json` mit Beschreibung, Lizenz, Autoren, Limits; `src/<tool>.rs` (Standard-Tool `hello`); dessen `cargo test`; ein README; einen GitHub-Actions-Workflow, der prüft, testet und packt und bei einem Tag `v*` signiert und im Image `ahornblatt-tools` pusht. Verweigert einen Ordner, der nicht leer ist | [15](15-der-tool-katalog.md#ein-repository-für-deine-tools-ahornblatt-tools-new) |
| `ahornblatt tools catalog list\|search <text>\|show <name> [--version <v>] [--catalog <c>] [--key <pub>]… [--json]` | Liest den Tool-Katalog (`--catalog <registry\|referenz>`, sonst `AHORNBLATT_TOOLS_CATALOG`): eine Tabelle oder Detailansicht der Einträge, jeweils mit dem Urteil deiner Tool-Richtlinie (`allowed`, `refused: <grund>`), und der Index-Signatur (`signed by <fingerprint>: valid`, `invalid`, `unsigned`; abgelehnt unter `require_signatures`, sofern nicht gültig) | [15](15-der-tool-katalog.md#tools-finden-catalog-list-search-show) |
| `ahornblatt tools catalog add <ref>\|remove <name>@<version>\|sync [--repository <repo>]… [--verbose] [--catalog <c>] [--sign-key <schlüssel>]` | Schreibt den Tool-Katalog: fügt den Eintrag eines Pakets hinzu oder aktualisiert ihn, entfernt eine Version oder baut den Index aus der Registry neu auf (`/v2/_catalog` oder die angegebenen Repositories; andere Artefakte werden übersprungen und in der Zusammenfassung gezählt, `--verbose` nennt sie). Bedingte Schreibvorgänge mit bis zu fünf Wiederholungen; `--sign-key` signiert den geschriebenen Index | [15](15-der-tool-katalog.md#schreiben-push-catalog-add-remove-sync) |
| `ahornblatt token <benutzer>` | Erzeugt ein Benutzer-Token für `spec serve --users` | [9](09-betrieb.md) |
| `ahornblatt login [--tenant <id>] [--authority <url>] [--client-id <id>] [--scope <scope>] [--config-dir <verzeichnis>]` | Meldet eine Person per Entra (oder Entra Local) mit dem Device-Code-Verfahren an und speichert die Tokens im Cache (Modus 0600); `--status` zeigt, wer angemeldet ist, `--print-token` gibt das Access-Token aus (bei Bedarf erneuert) | [14](14-im-auftrag-von-personen.md#auf-der-kommandozeile-anmelden-ahornblatt-login) |
| `ahornblatt logout [--config-dir <verzeichnis>]` | Entfernt die gespeicherten Tokens | [14](14-im-auftrag-von-personen.md#auf-der-kommandozeile-anmelden-ahornblatt-login) |
| `ahornblatt identity serve [--port <n>] [--mtls-port <n>]` | Der Identitätsdienst einer Trust Domain (ADR-0111): tauscht Entra-Tokens von Personen gegen Txn-Tokens für Aufrufer mit einer SPIFFE-Identität, erneuert sie und veröffentlicht die Schlüssel | [14](14-im-auftrag-von-personen.md) |
| `ahornblatt identity grant create\|list\|revoke …` | Die Grants einer Person für unbeaufsichtigte Läufe: anlegen (mit einer eigenen Anmeldung), auflisten, widerrufen | [14](14-im-auftrag-von-personen.md#unbeaufsichtigte-läufe-grants-und-zeitpläne) |
| `ahornblatt call <url> [--spiffe-id <id>] [--grant <grt_…>] [--input <text>] [--json] [--token <t>] [--timeout <s>]` | Ruft `/run` eines Agenten einmal mit der Workload-Identität (oder einem Token) auf und gibt die Ausgabe aus; der Befehl eines Zeitplans | [14](14-im-auftrag-von-personen.md#unbeaufsichtigte-läufe-grants-und-zeitpläne) |
| `ahornblatt credentials check <VAR>… [--all] [--config <datei>]` | Löst Variablen über die Zugangsdaten-Quellen auf und gibt eine Zeile pro Variable aus, `resolved <VAR> from <file\|openbao\|environment> (N bytes)`, nie den Wert | [12](12-zugangsdaten-aus-openbao.md) |

## Argumente der Befehle

| Befehl | Argumente und eigene Optionen |
|---|---|
| `spec validate`, `spec graph` | `<datei>` – Pfad zur Spec |
| `spec egress` | `<datei>`; `--format text\|json` (Standard `text`), `--otel` |
| `spec schema` | keine |
| `spec build` | `<datei>`; [Build-Optionen](#build-optionen) |
| `spec run` | `<datei>`, `<eingabe>` – Text für `input: string`, sonst JSON passend zum Eingabetyp; [Lauf-Optionen](#lauf-optionen); dazu `--attach`, `--run-id`, `--user` (unten). Ein Eintrag `harness:<name>` in `agent_tools` läuft als lokaler Unteragent der Root-Spec des Ziel-Harness, wenn die Spec in einem Arbeitsbereich liegt (dasselbe gilt für `chat`, `serve`, `mcp`; eine Zeile auf stderr pro Eintrag, [Kapitel 8](08-externe-tools-und-agenten.md)); außerhalb eines Arbeitsbereichs wird es abgelehnt |
| `spec chat` | `<datei>`; [Lauf-Optionen](#lauf-optionen). Endet mit EOF (Strg+D) oder `/exit`; leere Zeilen werden übersprungen; `/attach <datei>` hängt eine Datei an die nächste Eingabe an |
| `spec serve` | `<datei>`; [Lauf-Optionen](#lauf-optionen); dazu `--addr`, `--public-url`, `--users`, `--chat-api` (unten) |
| `spec mcp` | `<datei>`; [Lauf-Optionen](#lauf-optionen) |
| `spec resume` | `<datei>`, `--run-id <id>` (Pflicht), `--user <id>` (wie beim Start); [Lauf-Optionen](#lauf-optionen) |
| `spec generate` | `<datei>`, `--out <verzeichnis>` (Pflicht), `--ahornblatt-crates`, `--check`, `--service`, `--full-facade`, `--dockerfile`, `--builder-image`, `--allow-builder-mismatch`, `--tool-sources`; [Build-Optionen](#build-optionen) |
| `spec create` | `<anforderung>`, `--model` und `--out` (Pflicht), `--max-repairs`; [Build-Optionen](#build-optionen) |
| `harness generate` | `<datei>`, `--out-dir`; [Build-Optionen](#build-optionen) |
| `token` | `<benutzer>` |

### Optionen der einzelnen Befehle

| Option | Befehl | Standard | Bedeutung |
|---|---|---|---|
| `--attach <datei>` | `spec run` | – | Datei als Anhang zur Eingabe (mehrfach angebbar, höchstens 20 MB je Datei): Bilder `.png`, `.jpg`/`.jpeg`, `.gif`, `.webp`, PDF `.pdf`, Audio `.wav`, `.mp3`. Was der Provider nicht versteht, lehnt der Lauf vor der Anfrage ab (ADR-0081). |
| `--run-id <id>` | `spec run` | – | Speichert vor jedem Node einen Checkpoint unter dieser ID (Buchstaben, Ziffern, `-`, `_`). Nicht zusammen mit `--conversation`; mit `--user` nutzt der Lauf das Gedächtnis dieses Benutzers. |
| `--run-id <id>` | `spec resume` | – (Pflicht) | Lauf, der fortgesetzt werden soll |
| `--user <id>` | `spec run`, `spec resume` | – | Benutzer des Laufs: sein Bereich im Langzeitgedächtnis und – mit `--conversation` – sein Gespräch. Braucht `long_term_memory` in der Spec oder `--conversation`. |
| `--addr <adresse>` | `spec serve` | `127.0.0.1:8080` | Adresse des Dienstes. Nicht lokale Adressen nur mit `AHORNBLATT_SERVER_TOKEN` oder `--users`. |
| `--public-url <url>` | `spec serve` | gebundene Adresse | Öffentliche Basis-URL für die A2A-Agentenkarte, z. B. hinter einem Reverse-Proxy |
| `--users <datei>` | `spec serve` | – | Benutzerdatei `{ "<benutzer>": "sha256:<hex>" }` mit Einträgen aus `ahornblatt token` |
| `--spiffe` | `spec serve` | aus | Zweiter Port über mTLS mit dem SVID der Workload API (Client-Zertifikate nötig) und JWT-SVIDs am HTTP-Port (`AHORNBLATT_SPIFFE`, [Kapitel 9](09-betrieb.md#agenten-rufen-agenten-mit-spiffe)) |
| `--spiffe-port <port>` | `spec serve` | `8443` | Port des mTLS-Listeners (`AHORNBLATT_SPIFFE_PORT`) |
| `--spiffe-users <datei>` | `spec serve` | – | Datei `{ "<spiffe-id>" \| "<präfix>/*": "<benutzer>" }`, die Aufrufer auf Benutzer abbildet; wird neu gelesen, wenn sie sich ändert (`AHORNBLATT_SPIFFE_USERS`) |
| `--chat-api` | `spec serve` | aus | Bietet außerdem `POST /api/chat` und `GET /api/signature` ([Kapitel 9](09-betrieb.md#die-chat-api-apichat-und-apisignature)); liest `agent-signature.json` und `agent-names.json` neben der Spec, `OLLAMA_BASE_URL` ersetzt `OLLAMA_HOST` |
| `--out <verzeichnis>` | `spec generate` | – (Pflicht) | Zielverzeichnis des Crates |
| `--out-dir <verzeichnis>` | `harness generate` | `build` | Ordner der erzeugten Projekte; das Projekt landet in `<verzeichnis>/<name>/` und ersetzt ein früheres |
| `--ahornblatt-crates <verzeichnis>` | `spec generate` | Checkout dieser CLI | `crates/`-Verzeichnis eines ahornblatt-Checkouts, auf das das Crate verweist |
| `--check` | `spec generate` | aus | Prüft das erzeugte Crate mit `cargo check` (mit `--service`: mit Feature `service`) |
| `--service` | `spec generate` | aus | Schreibt außerdem `src/main.rs`, das HTTP-Dienst-Binary `agent` hinter dem Cargo-Feature `service` ([Kapitel 11](11-code-erzeugen.md#als-http-dienst---service)) |
| `--full-facade` | `spec generate` | aus | Hängt die Fassade mit allen ihren Features ab, unabhängig davon, was die Spec braucht, damit der Abhängigkeitsgraph für jede Spec gleich ist und vorgebaute Abhängigkeiten passen ([Kapitel 11](11-code-erzeugen.md#gleiche-abhängigkeiten---full-facade)) |
| `--tool-sources` | `spec generate` | aus | Schreibt den Tool-Code als Quellen (`tools/<name>/`, `tools/tools.json`, `build.rs`) statt ihn zu kompilieren; keine Rust-Toolchain nötig; `ahornblatt tools build <verzeichnis>` baut die Module ([Kapitel 11](11-code-erzeugen.md#tool-code-als-quellen---tool-sources-und-ahornblatt-tools-build)) |
| `--dockerfile` | `spec generate` | aus | Schreibt außerdem `Dockerfile` und `.dockerignore`, die den Dienst offline im Builder-Image bauen, und kopiert die Dateien, die die Spec liest, nach `app/`; setzt `--service`, `--full-facade` und `--ahornblatt-crates /opt/ahornblatt/crates` voraus ([Kapitel 11](11-code-erzeugen.md#ein-dockerfile-für-das-builder-image---dockerfile)) |
| `--builder-image <image>` | `spec generate` | `ghcr.io/agentsw0rk/ahornblatt-builder:<version der CLI>` | Builder-Image im `Dockerfile`; nur mit `--dockerfile` |
| `--allow-builder-mismatch` | `spec generate` | aus | Lässt die Versionsprüfung des `Dockerfile` weg, die den Bau abbricht, wenn das Builder-Image nicht zur Version dieser CLI gehört; nur mit `--dockerfile` |
| `--model <provider>:<modell>` | `spec create` | – (Pflicht) | LLM des Bauers und des erzeugten Agenten, z. B. `ollama:qwen3.5:9b` |
| `--out <datei>` | `spec create` | – (Pflicht) | Zieldatei der Spec |
| `--max-repairs <n>` | `spec create` | `3` | Höchstzahl der Reparaturen |

## `ahornblatt-tools`

Das Programm `ahornblatt-tools` (ADR-0118) führt die Tool-Befehle ohne die Agent-Laufzeit aus: `build`,
`pack`, `push`, `pull`, `inspect`, `lock`, `keygen`, `validate`, `new` und `catalog`, mit den Argumenten, Optionen,
Ausgaben und Exit-Codes von `ahornblatt tools <befehl>` (siehe die Tabelle oben und die Build-Optionen
unten; `--cache`, `--locked` und `--build-wrapper` funktionieren gleich). Es liest dieselben Umgebungsvariablen
(`AHORNBLATT_REGISTRY_AUTH`, `GIT_TOKEN`, `AHORNBLATT_TOOL_POLICY`, `AHORNBLATT_TOOLS_CATALOG`, `SOURCE_DATE_EPOCH`, `DOCKER_CONFIG`, `HOME`, `PATH`).
`ahornblatt-tools --version` gibt `ahornblatt-tools <version>` aus. Einziger Unterschied: `ahornblatt-tools
lock <spec>` liest die Spec und ihre lokalen Unteragenten nur mit dem Spec-Crate und sperrt sie; es prüft
nicht Provider, Skill-Verzeichnisse oder den Rest der Spec (das tut `ahornblatt spec validate`). Das Programm wird als Container-Image
(`ghcr.io/agentsw0rk/ahornblatt-tools`), im Builder-Image und mit `scripts/build-macos.sh --tools` ausgeliefert.

## `ahornblatt-k8-ops`

Das Programm `ahornblatt-k8-ops` (ADR-0120) richtet SPIRE und OpenBao für Agenten auf Kubernetes ein; siehe
[Kapitel 13](13-cluster-einrichten.md). Exit-Codes: 0 ok, 1 ein Fehler (bei `doctor` eine fehlgeschlagene Prüfung,
bei `agent check` eine fehlgeschlagene oder abgelaufene Prüfung, bei `agent deploy` ein Pod, der nicht rechtzeitig bereit ist, bei `agent build` ein fehlgeschlagener oder abgelaufener Bau), 2 ein Bedienungsfehler.

| Befehl | Was er tut |
|---|---|
| `doctor [--json] [--live [--keep] [--probe-image <image>]]` | Nur lesend: Voraussetzungen und Einrichtung, eine Zeile pro Prüfung (`ok`, `warn`, `fail`, Grund, nächster Schritt); JSON: `[ { "section", "check", "status", "reason", "hint" } ]`. Die Zeile `identity service`: installiert und bereit, nicht installiert (in Ordnung, solange kein Agent mit `--identity` deployt ist) oder nicht bereit. Pro Agent außerdem `callers` (die ConfigMap ist lesbar, hängende Einträge), `NetworkPolicy` (passt zu den Callers), `caller spec` (Aufrufe eines deployten Spec an andere Agenten: `auth.spiffe`, mTLS-Port, Berechtigung) und eine Warnung, dass sich die Durchsetzung der NetworkPolicy aus der API nicht erkennen lässt. `--live` ersetzt diese Warnung durch eine Messung und ist der einzige Weg, auf dem `doctor` schreibt: es legt den Namespace `ahornblatt-netpol-check` und einen Job mit einem Probe-Pod an (Image `--probe-image`, Standard `busybox:1.36`; `nc -z -w 3` gegen den HTTP- und den mTLS-Port jedes deployten Agenten mit der Policy), liest dessen Log und löscht beides wieder (`--keep` lässt es stehen); pro Agent `enforced`, `NOT enforced` (Prüfung `fail`, Exit-Code 1) oder `inconclusive` (`warn`); in `--json` hat die Zeile ein Array `agents` mit `{agent, namespace, verdict, message}`; [Kapitel 13](13-cluster-einrichten.md) |
| `oidc install` | Der SPIRE-OIDC-Discovery-Provider in einem eigenen Namespace, mit der Image-Version des laufenden SPIRE-Servers und seiner `ClusterSPIFFEID` |
| `openbao setup [--jwks-url <url>] [--bound-issuer <issuer>]` | Die JWT-Auth-Methode mit der `jwks_url` des Providers, den KV-v2-Mount und die Policy `ahornblatt-k8-ops` (genau das, was das Werkzeug braucht, einschließlich Transit-Mount und -Schlüssel sowie Rolle und Policy `ahornblatt-identity` von `identity install`; nach einem Update erneut ausführen) |
| `openbao token [--ttl <dauer>] [--renewable]` | Erzeugt ein Token nur mit der Policy `ahornblatt-k8-ops` (Standard `--ttl 8h`) und gibt es auf stdout aus, sonst nichts; braucht Root oder ein Admin-Token. Siehe [Ohne das Root-Token arbeiten](13-cluster-einrichten.md#ohne-das-root-token-arbeiten) |
| `agent add <name> \| --harness <datei> [--owner <owner>] [--adopt] [--namespace <ns>] [--pull-secret <ns>/<name>]` | Namespace (Pod Security Standard `restricted`) mit der Annotation `ahornblatt.io/owner`, Service Account, `ClusterSPIFFEID ahornblatt-agents`, ConfigMap `ahornblatt-config`, Server-Token, OpenBao-Rolle und Policy `agent-<name>`. `--harness` nimmt den Namen des Agenten im Cluster (`cluster_name`, sonst `[harness] name_prefix` + `name`), seinen `namespace` und seinen Owner (`<Projekt-Repository>#<Harness-Pfad>`) aus einer Harness-Datei; `--owner` gibt den Owner ohne eine solche Datei an; ein Namespace eines anderen Owners (oder ein markierter ohne Owner des Aufrufers) wird abgelehnt, bevor etwas geschrieben wird; `--adopt` ersetzt den Owner. Siehe [Name im Cluster und Owner](13-cluster-einrichten.md#der-name-des-agenten-im-cluster-und-sein-besitzer) |
| `agent list [--json]` | Die Agenten mit Namespace und SPIFFE-ID |
| `agent remove <name> [--purge-secrets] [--yes]` | Löscht den Namespace, die Rolle und die Policy (und die Secrets); entfernt den Agenten außerdem aus den Callers (`ahornblatt-callers`) und den NetworkPolicies der Agenten, die ihn erlaubt hatten |
| `agent check <name> --image <image> [--variable <NAME>]... [--timeout <s>]` | Führt `ahornblatt credentials check` für jede Variable aus, die in der Konfiguration des Agenten abgebildet ist (`--variable` grenzt ein), als einen Job, gibt dessen Log aus (eine Zeile pro Variable; bei `permission denied` ein Hinweis mit der Policy und dem versuchten Pfad; für einen mit `--identity` deployten Agenten ein Hinweis, wenn der Identitätsdienst fehlt oder nicht bereit ist), löscht den Job; Exit-Code 1, wenn eine Variable fehlschlägt |
| `agent build --harness <datei> [--project <verzeichnis>] [--namespace <ns>] [--kaniko-image <image>] [--registry-secret <name>] [--git-secret <name>] [--timeout <s>]` | Baut das Image eines Harness im Cluster mit Kaniko (ADR-0129): klont den committeten und gepushten Projektordner (Standard `build/<name>`; abgelehnt bei unkommitteten oder ungepushten Änderungen) in einem Job im Namespace `ahornblatt-builds` und pusht das `image` des Harness (sonst das Standard-Image von `[harness] registry`); gibt das Log von Kaniko laufend aus, dann `built and pushed <image>`; Exit-Code 0 bei Erfolg, 1, wenn Kaniko fehlschlägt oder `--timeout` (Standard 1800) abläuft. Die Secrets müssen existieren. Siehe [Kapitel 13](13-cluster-einrichten.md#ein-harness-image-bauen-agent-build---harness) |
| `build secret registry <name> --server <server> --username <user> [--namespace <ns>]` | Legt das Secret mit den Zugangsdaten einer Registry im Build-Namespace an oder aktualisiert es; das Token kommt von stdin oder aus einer verdeckten Eingabe, nie aus einem Argument, und wird nie ausgegeben |
| `build secret git <name> --username <user> [--namespace <ns>]` | Dasselbe für die Git-Zugangsdaten (Schlüssel `username` und `password`) eines privaten Repositorys |
| `agent deploy <name> --image <image> \| --harness <datei> [--image <image>] [--spec <datei>] [--env NAME=WERT]... [--host <host> [--tls-issuer <issuer>] [--ingress-class <class>]] [--port <n>] [--mtls-port <n>] [--data-size <menge>] [--cpu <menge>] [--memory <menge>] [--pull-secret <ns>/<name>] [--otel [--otel-endpoint <url>] [--otel-content]] [--events] [--identity] [--egress [--egress-strict] [--cluster-cidr <cidr>]... [--egress-dns-namespace <ns>] [--egress-dns-selector <schlüssel=wert>]] [--adopt] [--timeout <s>] [--render]` | Rollt den Agenten aus (mit `--render`: jede Prüfung und Lesung wie bei einem Deploy, dann die Objekte als YAML-Dokumente, getrennt durch `---`, auf stdout, und nichts geschrieben, weder in den Cluster noch in OpenBao; der Bericht geht auf stderr, mit einem Hinweis, wenn das Server-Token noch nicht existiert; siehe [Objekte rendern](13-cluster-einrichten.md#die-objekte-ohne-deployment-rendern---render)): Deployment (ein Replikat oder `replicas` des Harness), Service, mit `--host` ein Ingress (`--tls-issuer` setzt die Annotation `cert-manager.io/cluster-issuer` und einen TLS-Block mit dem Secret `<name>-tls`, `--ingress-class` setzt `ingressClassName`), mit `--spec` eine ConfigMap mit dem Agentenbaum und, für jedes relative `builtin_tools.root` und `tools_dir` des Baums, ein Verzeichnis des Datenvolumens, das an dieser Stelle unter `/app/spec` eingehängt wird (von einem Init-Container angelegt; ein absoluter Pfad bleibt, wie er ist, `..` wird abgelehnt), mit `--data-size` ein PVC; immer mit SPIFFE an: `AHORNBLATT_SPIFFE=1`, der mTLS-Port `--mtls-port` (Standard 8443) im Pod und im Service, die ConfigMap `ahornblatt-callers` als Verzeichnis eingehängt (leer angelegt, falls sie fehlt, sonst behalten, nicht Teil des Neustart-Hashs) und die NetworkPolicy `ahornblatt-mtls-callers`; legt das Server-Token an, falls es fehlt; mit `--otel` `spec serve --otel` (ein Image ohne `--spec`: `AHORNBLATT_OTEL=1`, mit `--otel-content` außerdem `AHORNBLATT_OTEL_CONTENT=1`) sowie `OTEL_EXPORTER_OTLP_ENDPOINT` (`--otel-endpoint`, Standard `http://lgtm.lgtm.svc:4318`) und `OTEL_SERVICE_NAME` (der Name des Agenten), `--otel-content` zeichnet Inhalte auf; ein Deploy ohne `--otel` schaltet es aus; mit `--events` `spec serve --events` (ein Image: `AHORNBLATT_EVENTS=1`): jedes Ereignis als JSON-Zeile auf stderr, also im Pod-Log; ein Deploy ohne `--events` schaltet es aus; mit `--identity` setzt er `AHORNBLATT_IDENTITY_URL` und `AHORNBLATT_IDENTITY_SPIFFE_ID` auf den Identitätsdienst aus `identity install` (ohne ihn abgelehnt; mit `--egress` ist er ein erlaubtes Ziel; siehe [Kapitel 14](14-im-auftrag-von-personen.md#im-cluster-mit-ahornblatt-k8-ops)); `--egress` (braucht `--spec`) die aus `spec egress` des Baums abgeleitete NetworkPolicy `ahornblatt-egress` (DNS, Cluster-Dienste nach Namespace und Pod-Port, IPs als /32, externe Namen nur nach Port; `--egress-strict` lässt sie weg; ein Deploy ohne `--egress` löscht die Policy; siehe [Egress begrenzen](13-cluster-einrichten.md#begrenzen-was-ein-agent-erreichen-darf-egress)); wartet auf den Rollout und `/health` (Standard 300 s); schlägt es fehl, gibt er die letzten 20 Log-Zeilen aus und endet mit 1. `--adopt` übernimmt den Agenten von einem anderen Owner (`ahornblatt.io/owner`, siehe [Kapitel 13](13-cluster-einrichten.md#der-name-des-agenten-im-cluster-und-sein-besitzer)); ein Deploy markiert einen unmarkierten Namespace mit dem Owner des Harness. Mit `--harness` schaltet `egress: true` der Datei `--egress` ein (das Flag wird daneben abgelehnt). `--harness <datei>` übernimmt den Namen im Cluster (`cluster_name`, sonst `[harness] name_prefix` + `name`) sowie `image`, `port`, `env`, `replicas`, `resources`, `data_size`, `ingress` aus einer [Harness-Datei](13-cluster-einrichten.md#aus-einer-harness-datei---harness) (kein Name daneben; ein Flag für eine Einstellung, die die Datei setzt, wird abgelehnt); mit `--harness` nimmt er den Aufrufer außerdem an jedem `harness:`-Ziel seines Spec-Baums auf und widerruft Grants entfernter Verweise (Zeilen `call grants of agent …`, [automatische Call-Grants](13-cluster-einrichten.md#ein-anderes-harness-aufrufen-harnessname)). Mehrfach angebbar; startet den Pod nur neu, wenn sich etwas geändert hat, das er liest. Siehe [Kapitel 13](13-cluster-einrichten.md#einen-agenten-ausrollen) und [Traces in Tempo](13-cluster-einrichten.md#traces-in-tempo) |
| `agent status <name> [--json]` | Deployt oder nicht, Pod (Phase, bereit, Neustarts, Grund des Wartens), Image, Endpunkt im Cluster, Host, `tracing: on (<endpunkt>)` oder `off`, `events: on` oder `off`, `identity: on (<url>)` oder `off` (`"identity"` im JSON), `egress: <n> destinations, <m> only port-restricted` oder `egress: off` (`"egress"` im JSON), die beschreibbaren Ordner (`writable /app/spec/work …`; `"writable"` im JSON), ob das Server-Token existiert (nie sein Wert) |
| `agent logs <name> [--follow] [--tail <n>] [--events-only]` | Das Log des Pods (Standard die letzten 100 Zeilen); `--follow` streamt; `--events-only` gibt nur die JSON-Ereigniszeilen aus (siehe [Events im Pod-Log](13-cluster-einrichten.md#ereignisse-im-pod-log)) |
| `agent allow <ziel> --from <aufrufer> [--as <benutzer>]` | Erlaubt `<aufrufer>`, `<ziel>` über den mTLS-Port aufzurufen: schreibt `spiffe://<trust domain>/ns/<namespace des Aufrufers>/sa/<aufrufer>` in die ConfigMap `ahornblatt-callers` (Schlüssel `callers.json`) des Ziels, abgebildet auf den Benutzer `--as` (Standard: der Name des Aufrufers), und lässt die NetworkPolicy `ahornblatt-mtls-callers` den Namespace des Aufrufers auf dem mTLS-Port zu (der HTTP-Port bleibt offen). Beide Agenten müssen existieren. Mehrfach angebbar; meldet `created`, `updated` oder `unchanged`. Siehe [Kapitel 13](13-cluster-einrichten.md#agenten-sich-gegenseitig-aufrufen-lassen) |
| `agent deny <ziel> --from <aufrufer>` | Nimmt es zurück: entfernt den Eintrag und den Namespace aus der Policy (keine Aufrufer mehr: keine Regel für den mTLS-Port); mehrfach angebbar |
| `agent callers <ziel> [--json]` | Die Caller-IDs mit ihren Benutzern, der Agent, zu dem jede gehört (oder `no such agent`), ob die NetworkPolicy den Namespace zulässt, und ob die Policy `matches`, `differs` oder `missing` ist; Einträge, die ein Deploy automatisch anlegt (Verweise `harness:`, ADR-0128 H13), sagen `granted automatically by harness <pfad>` (`granted_by` in `--json`) |
| `agent undeploy <name> [--purge-data] [--yes]` | Löscht Deployment, Service, Ingress, die Spec-ConfigMap und die NetworkPolicy `ahornblatt-egress`; behält Identität, Rolle, Secrets, die Callers (ConfigMap und NetworkPolicy) und das PVC; `--purge-data` löscht außerdem das PVC (fragt vorher nach, außer mit `--yes`) |
| `identity install --tenant <id> --issuer <url> --audience <aud>... --image <image> [--pull-secret <ns>/<name>] [--jwks-url <url>] [--scope <scope>] [--public-url <url>] [--policy <datei>] [--transit-key <name>] [--port <n>] [--mtls-port <n>] [--cluster-cidr <cidr>]... [--egress-dns-namespace <ns>] [--egress-dns-selector <schlüssel=wert>] [--grant-client-id <id>] [--timeout <s>]` | Der Identitätsdienst von ADR-0111 im Namespace `identity` (`restricted`): `ClusterSPIFFEID ahornblatt-identity`, Service Account, Deployment und Service `ahornblatt-identity` (`ahornblatt identity serve`, HTTP 8080, mTLS 8443), ConfigMap `ahornblatt-identity-policy` (ersetzt durch `--policy`, sonst behalten), NetworkPolicies `ahornblatt-identity-ingress` (mTLS nur von Agent-Namespaces) und `ahornblatt-egress` (DNS, OpenBao, der Schlüssel-Host); in OpenBao der Mount `transit/`, der Schlüssel (`ecdsa-p256`, Standard `ahornblatt-identity`), die Policy und die JWT-Rolle `ahornblatt-identity`. `--audience` kann mehrfach angegeben werden (zusammengefügt in `AHORNBLATT_IDENTITY_AUDIENCE`). `--pull-secret` kopiert dieses Image-Pull-Secret in den Namespace `identity` und hängt es an den Service Account, wie `agent deploy --pull-secret` es für einen Agenten tut (für ein Image aus einer Registry, die Zugangsdaten verlangt). `--grant-client-id` (der öffentliche Client „ahornblatt CLI“) schaltet Grants ein: der Dienst bekommt `AHORNBLATT_IDENTITY_GRANT_CLIENT_ID` und den KV-Mount, seine OpenBao-Policy außerdem die Ordner `<kv>/identity/grants/` und `<kv>/identity/grant-tokens/`. Wartet auf den Rollout und `/health`. Siehe [Kapitel 14](14-im-auftrag-von-personen.md#im-cluster-mit-ahornblatt-k8-ops) |
| `identity status [--json]` | Installiert oder nicht, bereit, Pod, Image, SPIFFE-ID, mTLS-Endpunkt, Keys-URL, die Einstellungen, die Aufrufer der Policy mit ihren Zwecken, der Grants-Abschnitt (Agenten und Trigger) sowie Rolle, Policy und Transit-Schlüssel in OpenBao |
| `identity uninstall [--delete-key] [--yes]` | Löscht den Namespace `identity`, die `ClusterSPIFFEID` sowie die OpenBao-Rolle und -Policy; behält den Transit-Schlüssel, außer mit `--delete-key`; warnt vor Agenten, die mit `--identity` deployt wurden |
| `identity allow <agent> [--grants] [--purpose <zweck>]...` | Erlaubt dem Agenten, Txn-Tokens im Auftrag von Personen anzufordern (ein Eintrag in `callers`; mit `--grants` in `grants.agents`: er darf auf Grants von Personen laufen; ohne `--purpose` jeder Zweck); mehrfach angebbar |
| `identity allow --trigger <zeitplan oder spiffe-id>` | Erlaubt einer Workload, Grant-Läufe zu starten (`grants.triggers`; ein Name ist der Zeitplan `spiffe://<td>/ns/schedules/sa/<name>`, eine ID darf auf `/*` enden) |
| `identity grants [--revoke <grt_…>] [--json]` | Alle Grants aller Personen aus OpenBao (Eigentümer, Agent, Trigger, Zwecke, Gültigkeit, letzte Nutzung; nie ein Refresh-Token) oder ein Grant widerrufen (Metadaten und Refresh-Token gelöscht). Braucht die Policy von `openbao setup` ab dieser Version (sie liest `<kv>/identity/grants/`) |
| `identity deny <agent> [--grants]`, `identity deny --trigger <zeitplan oder spiffe-id>` | Entfernt den Agenten (aus `callers`, oder mit `--grants` aus `grants.agents`) oder den Trigger aus der Policy |
| `schedule add <name> --agent <agent> --grant <grt_…> --cron "<cron>" --input <text> --image <image> [--pull-secret <ns>/<name>]` | Ein Zeitplan (ADR-0111 Stufe 3): Namespace `schedules` (`restricted`), Service Account `<name>` und `ClusterSPIFFEID ahornblatt-schedule-<name>` (`spiffe://<td>/ns/schedules/sa/<name>`), NetworkPolicy `ahornblatt-schedule-<name>` (Egress: nur DNS und der mTLS-Port des Agenten), der CronJob `<name>` (`ahornblatt call https://<agent>.<ns>.svc:<mtls>/run --spiffe-id <agent-id> --grant … --input …`, das SPIFFE-CSI-Volume, jeweils ein Lauf zur Zeit) und der Zeitplan als Aufrufer des Agenten (Benutzer `schedule-<name>`, Callers-Datei und NetworkPolicy). Nennt, was die Identity-Policy noch fehlt (`identity allow <agent> --grants`, `identity allow --trigger <name>`). Mehrfach angebbar. Siehe [Kapitel 14](14-im-auftrag-von-personen.md#unbeaufsichtigte-läufe-grants-und-zeitpläne) |
| `schedule list [--json]` | Die Zeitpläne: Cron-Zeile, Agent, Grant, letzter Lauf, letzter Erfolg |
| `schedule run-now <name>` | Ein Lauf jetzt: ein Job `<name>-manual-<zeit>` aus dem CronJob |
| `schedule remove <name>` | Löscht CronJob, NetworkPolicy, ClusterSPIFFEID und Service Account sowie den Eintrag des Zeitplans in den Callers des Agenten; der Grant bleibt |
| `secret set <agent> <key> [--variable <NAME>]` | Speichert einen Wert von stdin oder aus einer verdeckten Eingabe unter `kv/agents/<agent>/<key>` |
| `secret get <agent> <key> --reveal` | Gibt den Wert auf stdout aus und sonst nichts (ein Zeilenumbruch folgt); ohne `--reveal` verweigert er. Der einzige Befehl, der einen Wert ausgibt |
| `secret list <agent> [--json]` | Schlüssel und Versionen, nie Werte |
| `secret delete <agent> <key>` | Löscht ein Secret mit allen seinen Versionen |
| `trust-domain set <domäne> [--apply] [--yes] [--backup <datei>] [--consumers <datei>] [--from <alte domäne>] [--timeout <s>]` | Ändert die Trust Domain von SPIRE und alles, was sie nutzt. Ohne `--apply`: nur der Plan. Mit `--apply`: Bestätigung (`--yes` überspringt sie), Backup (Standard `trust-domain-backup-<UTC-Zeitstempel>.json`), Neuschreiben der Konfiguration, Neuanlegen der Daten des Servers, Warten auf das neue Bundle, Neustart der Agenten und des OIDC-Providers, OpenBao-Rollen, Verbraucher (`--consumers`: TOML mit `[[configmap]]` und `[[restart]]`), Prüfung; `--timeout` je Wartevorgang, Standard 300 s; `--from` beendet einen abgebrochenen Lauf. `<aktuelle domäne>` gibt `already <domäne>, nothing to do` aus. Siehe [Kapitel 13](13-cluster-einrichten.md#die-trust-domain-umstellen) |
| `trust-domain restore <backup> [--apply] [--yes] [--backup <datei>] [--timeout <s>]` | Bringt den Cluster in den Zustand des Backups von `trust-domain set` (oder einer früheren Wiederherstellung): die `from`-Domäne des Backups. Ohne `--apply`: nur der Plan (Zeilendiff der ConfigMap-`data`, Rollen, Neustarts; andere geänderte Zeilen werden gesondert aufgeführt). Mit `--apply`: Bestätigung (`--yes` überspringt sie), Backup des aktuellen Zustands (Standard `trust-domain-backup-<UTC-Zeitstempel>.json`), ConfigMap-`data`, Neuanlegen der Daten des Servers, falls seine CA die Domäne nicht kennt, Warten auf das Bundle, Neustarts, OpenBao-Rollen der noch bestehenden Agenten, Prüfung. Schon gleich: `already as in the backup, nothing to do`, kein Backup. Siehe [Kapitel 13](13-cluster-einrichten.md#aus-einem-backup-wiederherstellen) |

Globale Optionen (alle Befehle):

| Option | Standard | Bedeutung |
|---|---|---|
| `--kubeconfig <datei>` | `KUBECONFIG`, `~/.kube/config` | Kubeconfig |
| `--context <name>` | der aktuelle Kontext der Kubeconfig | Kubeconfig-Kontext; einer, der nicht existiert, ist ein Fehler, der die verfügbaren auflistet. `doctor` gibt in seiner ersten Zeile die Server-URL des Clusters und den verwendeten Kontext aus |
| `--spire-namespace <ns>` | `spire-system` | SPIRE-Server und -Agenten |
| `--oidc-namespace <ns>` | `spire-oidc` | OIDC-Discovery-Provider |
| `--openbao-namespace <ns>`, `--openbao-service <name:port>` | `openbao`, `openbao:8200` | OpenBao, erreicht über den Service-Proxy des API-Servers |
| `--openbao-addr <url>` | – | OpenBao stattdessen direkt erreichen |
| `--token-file <datei>` | Umgebungsvariable `OPENBAO_TOKEN` | Das OpenBao-Token (nie ein Argument) |
| `--jwt-mount <mount>`, `--kv-mount <mount>` | `jwt`, `kv` | OpenBao-Mounts |
| `--audience <audience>` | `openbao` | Audience der JWT-SVIDs der Agenten |
| `--agent-openbao-address <url>` | `http://<service>.<namespace>.svc:<port>` | OpenBao, wie die Agenten es sehen (in ihre ConfigMap geschrieben) |

## Build-Optionen

Für alle Befehle, die Tool-Code bauen: `build`, `run`, `chat`, `serve`, `mcp`, `resume`,
`generate`, `create`.

| Option | Standard | Bedeutung |
|---|---|---|
| `--cache <verzeichnis>` | `.ahornblatt/tools` | Cache-Verzeichnis für Guest-Crates und gebaute Artefakte (relativ zum Arbeitsverzeichnis) |
| `--locked` | aus | Tool-Pakete müssen in `ahornblatt.lock` stehen; schlägt fehl, statt die Lockdatei zu ändern, auch für einen Eintrag, den kein Agent des Baums nutzt (CI, Images). `tools lock` hat dieselbe Option |
| `--build-wrapper <teil>` | – | Präfix, unter dem `cargo` läuft (auch `tools lock` und `tools pull` eines Git-Pakets: sie bauen) (z. B. bwrap oder docker); mehrfach angebbar, einmal pro Teil: `--build-wrapper bwrap --build-wrapper --unshare-net` |

`tools pull`, `tools inspect`, `tools pack`, `tools push` und `tools lock` nehmen `--cache <verzeichnis>` (Standard `.ahornblatt/tools`); die
Pakete werden in dessen Ordner `packages/` gecacht, mit dem Digest als Schlüssel.

## Lauf-Optionen

Für `run`, `chat`, `serve`, `mcp` und `resume`; immer zusammen mit den Build-Optionen.

| Option | Standard | Bedeutung | Kapitel |
|---|---|---|---|
| `--stream` | aus | Text von streamenden Nodes (`llm_request_streaming`) sofort ausgeben | [4](04-ablaeufe.md) |
| `--events` | aus | Alle Ereignisse des Laufs als JSON-Zeilen auf stderr | [9](09-betrieb.md) |
| `--prices <datei>` | – | Preistabelle `{ "currency", "models": { "<provider>:<id>": { "input", "output", … } } }` pro Million Token; Ereignisse und Spans enthalten die Kosten | [2](02-modelle.md) |
| `--max-tokens <n>` | – | Beendet den Lauf, sobald er so viele Eingabe- und Ausgabe-Token verbraucht hat | [2](02-modelle.md) |
| `--max-cost <betrag>` | – | Beendet den Lauf, sobald er diese Kosten erreicht hat; braucht `--prices` | [2](02-modelle.md) |
| `--conversation <id>` | – | Setzt das Gespräch mit dieser ID fort und speichert es | [7](07-gespraeche-und-wissen.md) |
| `--conversations-dir <verzeichnis>` | `.ahornblatt/conversations` | Verzeichnis der Gesprächsverläufe | [7](07-gespraeche-und-wissen.md) |
| `--conversations-db <url>` | – | Datenbank statt eines Verzeichnisses, z. B. `sqlite://chats.db` oder `postgres://user@host/db` | [7](07-gespraeche-und-wissen.md) |
| `--llm-cache <verzeichnis>` | – | Beantwortet identische LLM-Anfragen aus Dateien in diesem Verzeichnis statt vom Provider (0 Token) | [2](02-modelle.md) |
| `--runs-dir <verzeichnis>` | `.ahornblatt/runs` | Verzeichnis der Checkpoints | [9](09-betrieb.md) |
| `--runs-db <url>` | – | Datenbank für die Checkpoints statt des Verzeichnisses, z. B. `sqlite://runs.db` | [9](09-betrieb.md) |
| `--otel` | aus | Exportiert Spans über OTLP/HTTP (Ziel aus `OTEL_EXPORTER_OTLP_*`) | [9](09-betrieb.md) |
| `--otel-content` | aus | Zeichnet außerdem Inhalte in den Spans auf; nur zusammen mit `--otel` | [9](09-betrieb.md) |
| `--confirm-tools <a,b>` | – | Fragt vor jedem Aufruf dieser Tools (durch Komma getrennt); im Dienst über `/run/stream` | [9](09-betrieb.md) |

### Welche Lauf-Option wirkt wo?

Nicht jede Lauf-Option wirkt bei jedem Befehl. Setzt du eine, die keine Wirkung hätte, bricht der Befehl ab,
statt sie stillschweigend zu ignorieren:

| Option | `run` | `chat` | `serve` | `mcp` | `resume` |
|---|---|---|---|---|---|
| `--stream` | ja | Fehler | Fehler | Fehler | ja |
| `--events`, `--prices`, `--max-tokens`, `--max-cost`, `--llm-cache` | ja | ja (je Zeile) | ja (je Anfrage) | ja (je Aufruf) | ja |
| `--conversation` | ja | ja (sonst Gespräch nur im Speicher) | Fehler (je Anfrage `conversation_id`) | Fehler | Fehler |
| `--conversations-dir`, `--conversations-db` | mit `--conversation` | mit `--conversation` | ja | Fehler | Fehler |
| `--runs-dir`, `--runs-db` | mit `--run-id` | Fehler | Fehler | Fehler | ja |
| `--otel`, `--otel-content` | ja | Fehler | ja | ja | ja |
| `--confirm-tools` | ja (Konsole) | ja (Konsole) | ja (`/run/stream`) | Fehler | ja (Konsole) |

„mit …“ heißt: nur zusammen mit dieser Option, sonst ein Fehler. Die Meldung nennt alle wirkungslosen
Optionen auf einmal, z. B.:

```text
no effect with spec serve: --stream, --conversation
no effect with spec run: --runs-dir (only with --run-id)
```

Dazu kommen spezifische Meldungen wie `--stream and --otel are not yet available in spec chat` oder
`--confirm-tools reads stdin and does not fit the stdio transport of MCP`.

### Unverträgliche Kombinationen bei `spec run`

| Kombination | Meldung |
|---|---|
| `--run-id` + `--conversation` | `--run-id and --conversation cannot be combined` |
| `--user` ohne `long_term_memory` und ohne `--conversation` | `--user needs a long_term_memory in the spec or --conversation` (bei `spec resume`: `--user needs a long_term_memory in the spec`) |
| `--max-cost` ohne `--prices` | `--max-cost needs --prices: without a price table the cost is unknown` |

## Endpunkte von `spec serve`

| Methode und Pfad | Zweck | Token nötig? |
|---|---|---|
| `GET /health` | Antwortet `ok` | nein |
| `POST /run` | `{ input, conversation_id?, user_id? }` → `{ output }` oder Status 500 mit `{ error }` | ja* |
| `POST /run/stream` | wie `/run`, Antwort als SSE: `agent`, `text`, `approval`, zuletzt `output` oder `error` | ja* |
| `POST /approvals/{id}` | `{ approved, reason?, user_id? }` → 204; unbekannt oder die eines anderen Benutzers → 404 | ja* |
| `GET /.well-known/agent-card.json` | A2A-Agentenkarte | nein |
| `POST /a2a` | A2A 1.0 über JSON-RPC: `SendMessage`, `SendStreamingMessage`, `GetTask`, `CancelTask` | ja* |
| `POST /mcp` | MCP über Streamable HTTP; der Agent als ein Tool, benannt nach der Spec | ja* |

\* nur, wenn `AHORNBLATT_SERVER_TOKEN` gesetzt ist oder `--users` angegeben wird. Dann `401` ohne gültiges
Token und `403`, wenn die `user_id` im Body nicht zum Benutzer-Token passt.

## `ahornblatt token`

```sh
ahornblatt token <benutzer>
```

Erste Zeile: das neue Token (`gw_` und 32 Hexadezimalzeichen) – nur jetzt sichtbar. Zweite Zeile:
`"<benutzer>": "sha256:<hex>"` für die Benutzerdatei von `spec serve --users`.

## `ahornblatt login`

```sh
ahornblatt login [--tenant <id>] [--authority <url>] [--client-id <id>] [--scope <scope>] [--config-dir <verzeichnis>]
ahornblatt login --status [--config-dir <verzeichnis>]
ahornblatt login --print-token [--config-dir <verzeichnis>]
ahornblatt logout [--config-dir <verzeichnis>]
```

Meldet eine Person per Device-Code-Verfahren (RFC 8628) an, unter `<authority>/<tenant>/oauth2/v2.0/devicecode`
und `…/token` (Entra ID und Entra Local), und speichert Access- und Refresh-Token in
`<config-verzeichnis>/login.json` (Modus 0600). `offline_access` wird zu `--scope` hinzugefügt.

| Option | Standard | Bedeutung |
|---|---|---|
| `--tenant <id>` | `AHORNBLATT_LOGIN_TENANT`, sonst die letzte Anmeldung | Der Tenant |
| `--authority <url>` | `AHORNBLATT_LOGIN_AUTHORITY`, die letzte Anmeldung, `https://login.microsoftonline.com` | Adresse von Entra ID oder Entra Local |
| `--client-id <id>` | `AHORNBLATT_LOGIN_CLIENT_ID`, sonst die letzte Anmeldung | Der öffentliche Client („ahornblatt CLI“) |
| `--scope <scope>` | `AHORNBLATT_LOGIN_SCOPE`, sonst die letzte Anmeldung | Der API-Scope, z. B. `api://ahornblatt-identity/access_as_user` |
| `--identity-url <url>` | `AHORNBLATT_LOGIN_IDENTITY_URL`, sonst die letzte Anmeldung | Die öffentliche URL des Identitätsdienstes, für `ahornblatt identity grant` gespeichert |
| `--config-dir <verzeichnis>` | `AHORNBLATT_CONFIG_DIR`, `$XDG_CONFIG_HOME/ahornblatt`, `~/.config/ahornblatt` | Wo `login.json` liegt |
| `--status` | – | Wer angemeldet ist und bis wann; Exit-Code 1, wenn niemand angemeldet ist oder die Anmeldung ohne Refresh-Token abgelaufen ist |
| `--print-token` | – | Nur das Access-Token auf stdout (vorher erneuert, wenn weniger als 60 s übrig sind), für `Authorization: Bearer` |

Keine andere Ausgabe zeigt ein Token. Siehe [Kapitel 14](14-im-auftrag-von-personen.md#auf-der-kommandozeile-anmelden-ahornblatt-login).

## `ahornblatt credentials check`

```
ahornblatt credentials check <VAR>… [--config <datei>]
ahornblatt credentials check --all [--config <datei>]
```

Löst die Variablen `<VAR>…` auf (mit `--all` jede Variable, die im Abschnitt `[credentials]` abgebildet ist), so wie ein Lauf es täte, über den Abschnitt `[credentials]` von `--config`, sonst von `AHORNBLATT_CREDENTIALS`, sonst von `./ahornblatt.toml`, und gibt eine Zeile pro Variable aus: `resolved <VAR> from <file|openbao|environment> (N bytes)` auf stdout oder den Fehler, der die Variable nennt, auf stderr. Eine Variable, die fehlschlägt, verdeckt die anderen nicht. Der Wert wird nie ausgegeben. Exit-Code 1, wenn eine Variable fehlschlägt (ihre Quelle ist nicht lesbar oder sie ist weder abgebildet noch gesetzt). Siehe [Zugangsdaten aus OpenBao mit SPIFFE](12-zugangsdaten-aus-openbao.md).

## `ahornblatt identity serve`

```
ahornblatt identity serve [--port <n>] [--mtls-port <n>]
```

Betreibt den Identitätsdienst (ADR-0111) auf dem HTTP-Port (`--port`, sonst `SERVER_PORT`, Standard
8080) und dem mTLS-Port (`--mtls-port`, sonst `AHORNBLATT_SPIFFE_PORT`, Standard 8443):
`POST /api/identity/token` (Aufrufer mit Client-Zertifikat oder einem JWT-SVID für die eigene SPIFFE-ID
oder `AHORNBLATT_SPIFFE_AUDIENCE`), `GET /api/identity/jwks.json`, `GET /api/identity/config` und
`GET /health` (öffentlich). Braucht `SPIFFE_ENDPOINT_SOCKET`, die `AHORNBLATT_IDENTITY_*`-Variablen unten
und einen OpenBao-Transit-Schlüssel. Mit `AHORNBLATT_IDENTITY_GRANT_CLIENT_ID` betreibt er außerdem Grants (Stufe 3):
`POST /api/identity/grants`, `GET /api/identity/grants` und `DELETE /api/identity/grants/{id}`
(Aufrufer: Personen mit ihrem Entra-Access-Token als Bearer), gehalten in OpenBao-KV. Siehe
[Im Auftrag von Personen handeln](14-im-auftrag-von-personen.md).

## `ahornblatt identity grant`

```
ahornblatt identity grant create --agent <spiffe-id> --trigger <spiffe-id> [--purpose <p>]… [--valid 30d] [--max-run 4h] [--identity-url <url>] [--config-dir <verzeichnis>]
ahornblatt identity grant list [--json] [--identity-url <url>] [--config-dir <verzeichnis>]
ahornblatt identity grant revoke <grt_…> [--identity-url <url>] [--config-dir <verzeichnis>]
```

Die Grants einer Person für unbeaufsichtigte Läufe (ADR-0111 Stufe 3), autorisiert durch die gespeicherte `ahornblatt login`-Anmeldung.
`create` startet eine eigene Device-Code-Anmeldung mit `offline_access` (gleicher Client und Scope wie die
Anmeldung, der Anmelde-Cache wird nicht angefasst), schickt das Refresh-Token dieser Anmeldung einmal an den
Identitätsdienst und behält keine Kopie; der Dienst löst es einmal ein, um zu prüfen, dass es deins ist.

| Option | Standard | Bedeutung |
|---|---|---|
| `--agent <spiffe-id>` | – | Der Eingangsagent, für den der Grant gilt |
| `--trigger <spiffe-id>` | – | Die Workload, die Läufe starten darf, z. B. `spiffe://<td>/ns/schedules/sa/morning` |
| `--purpose <p>` | keiner | Ein Zweck der Läufe (mehrfach angebbar); wird `purp` des Txn-Tokens |
| `--valid <dauer>` | `30d` | Wie lange der Grant gültig ist, höchstens `90d` (`d`, `h`, `m`, `s`) |
| `--max-run <dauer>` | `4h` | Wie lange ein Lauf dauern darf (maximale Lebensdauer seiner Kette), höchstens die 8 h des Dienstes |
| `--identity-url <url>` | `AHORNBLATT_LOGIN_IDENTITY_URL`, sonst `ahornblatt login --identity-url` | Die öffentliche URL des Identitätsdienstes |
| `--json` (bei `list`) | – | JSON ausgeben |

`list` zeigt deine Grants (nie ein Token), `revoke` löscht die Metadaten und das Refresh-Token eines Grants
sofort. Exit-Code 1, wenn der Dienst ablehnt (der Grund wird ausgegeben). Siehe
[Unbeaufsichtigte Läufe](14-im-auftrag-von-personen.md#unbeaufsichtigte-läufe-grants-und-zeitpläne).

## `ahornblatt call`

```
ahornblatt call <url> [--spiffe-id <id>] [--grant <grt_…>] [--input <text> | stdin] [--json] [--token <t>] [--timeout <s>]
```

Schickt `{"input": …}` an `/run` eines Agenten (bei einer nackten Adresse angehängt) und gibt `output` aus (Text unverändert, alles andere als JSON). Mit `SPIFFE_ENDPOINT_SOCKET` authentifiziert er sich mit der Workload-Identität: über `https://` mit mTLS (der Server muss `--spiffe-id` sein, sonst eine beliebige ID der eigenen Trust Domain), über `http://` mit einem JWT-SVID für die Audience `--spiffe-id` (dort Pflicht). `--token` sendet stattdessen ein Bearer-Token. `--grant` sendet `Ahornblatt-Grant`. `--json` sendet die Eingabe als JSON statt als Text; `--timeout` (Standard 600 s) begrenzt das Warten. Exit-Codes: 0 der Lauf hat geantwortet, 1 der Aufruf ist fehlgeschlagen (nicht erreichbar, Fehler des Agenten, ein anderer HTTP-Status), 3 abgelehnt (401 oder 403).

## Umgebungsvariablen

ahornblatt liest jede dieser Variablen an einer einzigen Stelle (`config::VARIABLES`, siehe Entwicklerhandbuch,
Kapitel 3); ein Dienst, der aus einem erzeugten Crate gestartet wird, und die CLI verwenden dieselben Namen.

| Variable | Wirkung | Kapitel |
|---|---|---|
| `OLLAMA_HOST` | Adresse von Ollama; Standard `http://localhost:11434` | [2](02-modelle.md) |
| `OLLAMA_THINK` | `true`/`1` oder `false`/`0`: den Denkmodus der Ollama-Modelle ein- oder ausschalten | [2](02-modelle.md) |
| `OPENAI_API_KEY` | Schlüssel für den Provider `openai` (für ihn nötig) | [2](02-modelle.md) |
| `OPENAI_BASE_URL` | Andere Basis-URL für `openai`, z. B. ein kompatibler Dienst | [2](02-modelle.md) |
| `ANTHROPIC_API_KEY` | Schlüssel für den Provider `anthropic` (für ihn nötig) | [2](02-modelle.md) |
| `GEMINI_API_KEY` | Schlüssel für den Provider `gemini` (für ihn nötig) | [2](02-modelle.md#google-gemini) |
| `GEMINI_BASE_URL` | Andere Basis-URL für `gemini`; Standard `https://generativelanguage.googleapis.com` | [2](02-modelle.md#google-gemini) |
| `AWS_ACCESS_KEY_ID` | Zugriffsschlüssel des Providers `bedrock`; braucht `AWS_SECRET_ACCESS_KEY` | [2](02-modelle.md#amazon-bedrock) |
| `AWS_SECRET_ACCESS_KEY` | Geheimer Schlüssel des Providers `bedrock` | [2](02-modelle.md#amazon-bedrock) |
| `AWS_SESSION_TOKEN` | Session-Token für temporäre AWS-Zugangsdaten (optional) | [2](02-modelle.md#amazon-bedrock) |
| `AWS_REGION` | Region des Providers `bedrock`; Standard `us-west-2` | [2](02-modelle.md#amazon-bedrock) |
| `AWS_DEFAULT_REGION` | Region von `bedrock`, wenn `AWS_REGION` nicht gesetzt ist | [2](02-modelle.md#amazon-bedrock) |
| `AWS_BEARER_TOKEN_BEDROCK` | Bedrock-API-Schlüssel; ersetzt die Zugriffsschlüssel und gewinnt, wenn beides gesetzt ist | [2](02-modelle.md#amazon-bedrock) |
| `BEDROCK_BASE_URL` | Andere Basis-URL für `bedrock` (Tests, VPC-Endpunkte, Proxys); Standard `https://bedrock-runtime.<region>.amazonaws.com` | [2](02-modelle.md#amazon-bedrock) |
| `<NAME>_API_KEY` | Schlüssel für einen OpenAI-kompatiblen Provider (für ihn nötig): `OPENROUTER_API_KEY`, `DEEPSEEK_API_KEY`, `MISTRAL_API_KEY`, `GROQ_API_KEY`, `DASHSCOPE_API_KEY`, `XAI_API_KEY` | [2](02-modelle.md#openai-und-kompatible-dienste) |
| `<NAME>_BASE_URL` | Andere Basis-URL für diesen Provider: `OPENROUTER_BASE_URL`, `DEEPSEEK_BASE_URL`, `MISTRAL_BASE_URL`, `GROQ_BASE_URL`, `DASHSCOPE_BASE_URL` (z. B. für eine andere Region), `XAI_BASE_URL` | [2](02-modelle.md#openai-und-kompatible-dienste) |
| `RKEV_BASE_URL` | Adresse des System-One-Dienstes (z. B. RKEV) für Entscheidungen mit `decider: system_one`; ohne sie startet eine solche Spec nicht | [4](04-ablaeufe.md#entscheidungen-verzweigen-nach-einer-frage) |
| `RKEV_API_KEY` | Optionaler Schlüssel für diesen Dienst (als `Authorization: Bearer …` gesendet) | [4](04-ablaeufe.md#entscheidungen-verzweigen-nach-einer-frage) |
| `ATLASSIAN_EMAIL`, `ATLASSIAN_API_TOKEN` | E-Mail-Adresse und API-Token für die eingebauten Tools `jira_*` und `confluence_*`; ohne sie startet eine solche Spec nicht | [3](03-tools.md#jira-confluence-und-git) |
| `GIT_TOKEN` | Zugriffstoken für die Tools `git_*` mit `git.use_token: true` (Benutzer `x-access-token`; ohne es startet eine solche Spec nicht) und für `tool_packages` mit `git`-Quellen (optional, ohne es anonym) | [3](03-tools.md#jira-confluence-und-git) |
| `GIT_AUTHOR_NAME`, `GIT_AUTHOR_EMAIL` | Autor der Commits von `git_commit`; Standard `ahornblatt agent`, `agent@ahornblatt.local` | [3](03-tools.md#jira-confluence-und-git) |
| `AHORNBLATT_REGISTRY_AUTH` | Zugangsdaten für Tool-Paket-Registries, eine JSON-Map Registry → `"user:token"` (Basis-Zugangsdaten, auch für die Token-Anfrage) oder ein nacktes Bearer-Token; ohne Eintrag wird die Docker-Konfiguration befragt (siehe `DOCKER_CONFIG`), danach werden Pakete anonym geladen | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `AHORNBLATT_TOOL_POLICY` | Pfad zur Richtliniendatei für Tool-Pakete (erlaubte Registries und Git-Hosts, vorgeschriebene Signaturen; gleiches Format wie `ahornblatt.toml`, Tabelle `[tool_packages]`). Sie gewinnt gegenüber einer `ahornblatt.toml` neben der Spec; ohne beides ist alles erlaubt und keine Signatur nötig. Gilt für jeden Befehl, der Tool-Pakete auflöst, und für `tools pull` | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `AHORNBLATT_TOOLS_CATALOG` | Der Tool-Katalog von `ahornblatt-tools catalog …` und von `push`: eine Registry (`registry.example.com` = `registry.example.com/ahornblatt-catalog:latest`) oder eine volle Referenz `registry/repository[:tag]`. `--catalog` gewinnt; ohne beides nutzen `catalog add` und `push` den Katalog der Registry des Pakets | [15](15-der-tool-katalog.md#welcher-katalog) |
| `SOURCE_DATE_EPOCH` | Build-Datum eines gepackten Tool-Pakets (`tools pack`, `tools push` eines Ordners) in Sekunden seit 1970, für reproduzierbare Builds; Standard: jetzt | [15](15-der-tool-katalog.md#was-ein-paket-über-sich-sagt) |
| `AHORNBLATT_CREDENTIALS` | Pfad zu einer Datei mit dem Abschnitt `[credentials]`, der Variablen auf Zugangsdaten-Quellen abbildet (`file:`, später `openbao:`); gleiches Format wie `ahornblatt.toml`. Sie gewinnt gegenüber einer `ahornblatt.toml` neben der Spec. Eine abgebildete Variable darf nicht zusätzlich in der Umgebung gesetzt sein | – |
| `SPIFFE_ENDPOINT_SOCKET` | Socket der SPIFFE Workload API des SPIRE-Agenten (`unix:///run/spire/sockets/agent.sock`). Wird vom Volume des SPIFFE-CSI-Treibers in Kubernetes gesetzt. Das JWT-SVID des Agenten, mit dem sich Zugangsdaten-Quellen bei OpenBao anmelden, kommt von dort; ohne sie ändert sich nichts | – |
| `SPIFFE_FETCH_TIMEOUT` | Wie lange beim Start auf die SPIFFE-Identität des Pods gewartet wird (`250ms`, `30s`, `1m`; Standard `30s`; `0s` versucht es einmal). Ein neuer Pod startet oft, bevor SPIRE seinen Registrierungseintrag synchronisiert hat; die Workload API antwortet dann `no identity issued`, und ahornblatt versucht es mit wachsender Pause bis zur Frist erneut | [12](12-zugangsdaten-aus-openbao.md) |
| `DOCKER_CONFIG` | Verzeichnis der Docker-`config.json`, auf die Tool-Paket-Registries hinter `AHORNBLATT_REGISTRY_AUTH` zurückgreifen (Standard `~/.docker`): `auths` (`auth`, `identitytoken`), `credHelpers` und `credsStore`; Helfer laufen als `docker-credential-<name> get` und werden im `PATH` gesucht; nur befragt, wenn eine Registry Zugangsdaten verlangt | [3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) |
| `AHORNBLATT_SERVER_TOKEN` | Gemeinsames Token für `spec serve` und für erzeugte Dienste | [9](09-betrieb.md) |
| `SERVER_PORT`, `A2A_PORT`, `A2A_BASE_PATH` | Port, zusätzlicher A2A-Port und dessen Pfadpräfix eines erzeugten Dienstes (`--service`) | [11](11-code-erzeugen.md#als-http-dienst---service) |
| `AHORNBLATT_USERS_FILE`, `AHORNBLATT_ALLOW_ANONYMOUS`, `AHORNBLATT_DATA_DIR`, `AHORNBLATT_PUBLIC_URL`, `AHORNBLATT_A2A_PUBLIC_URL` | Benutzerdatei, anonymer Zugriff, Basisverzeichnis und öffentliche URLs eines erzeugten Dienstes | [11](11-code-erzeugen.md#als-http-dienst---service) |
| `AHORNBLATT_SPIFFE`, `AHORNBLATT_SPIFFE_PORT`, `AHORNBLATT_SPIFFE_USERS`, `AHORNBLATT_SPIFFE_AUDIENCE`, `AHORNBLATT_SPIFFE_TRUST_DOMAINS`, `AHORNBLATT_SPIFFE_PUBLIC_URL` | SPIFFE-Aufrufer (ADR-0109, [Kapitel 9](09-betrieb.md#agenten-rufen-agenten-mit-spiffe)): `1`/`true` schaltet den mTLS-Port (`AHORNBLATT_SPIFFE_PORT`, Standard `8443`) und JWT-SVIDs am HTTP-Port ein; `AHORNBLATT_SPIFFE_USERS` ist die Datei, die SPIFFE-IDs auf Benutzer abbildet; `AHORNBLATT_SPIFFE_AUDIENCE` die Audience der JWT-SVIDs (Standard die eigene SPIFFE-ID); `AHORNBLATT_SPIFFE_TRUST_DOMAINS` weitere akzeptierte Trust Domains (für Föderation reserviert); `AHORNBLATT_SPIFFE_PUBLIC_URL` die URL des mTLS-Ports, die seine A2A-Agentenkarte nennt (Standard `https://localhost:<port>`). `spec serve` hat die Flags `--spiffe`, `--spiffe-port`, `--spiffe-users` |
| `AHORNBLATT_IDENTITY_URL`, `AHORNBLATT_IDENTITY_SPIFFE_ID` | Delegation in einem Agenten (ADR-0111, [Kapitel 14](14-im-auftrag-von-personen.md)): der Identitätsdienst, bei dem ein Entra-Bearer-Token gegen ein Txn-Token getauscht wird und dessen Schlüssel das Header-`Txn-Token` der Aufrufer prüfen; braucht `AHORNBLATT_SPIFFE`. `AHORNBLATT_IDENTITY_SPIFFE_ID` ist die SPIFFE-ID des Dienstes: geprüft über `https://` (mTLS; Standard jede ID der eigenen Trust Domain), die JWT-SVID-Audience über `http://` (dort Pflicht) |
| `AHORNBLATT_IDENTITY_TENANT`, `AHORNBLATT_IDENTITY_ISSUER`, `AHORNBLATT_IDENTITY_AUDIENCE`, `AHORNBLATT_IDENTITY_SCOPE`, `AHORNBLATT_IDENTITY_JWKS_URL` | `ahornblatt identity serve`: was die Entra-Tokens der Personen nennen müssen – Tenant (`tid`), Issuer (`iss`), Audience (`aud`, die ahornblatt-Identity-API: eine kommagetrennte Liste, z. B. ihre Application-ID und ihre `api://…`-URI; ein Token wird akzeptiert, wenn sein `aud` einer davon ist), Scope in `scp` (Standard `access_as_user`); die JWKS-URL (Standard aus dem OpenID-Discovery des Issuers) | [14](14-im-auftrag-von-personen.md) |
| `AHORNBLATT_IDENTITY_PUBLIC_URL`, `AHORNBLATT_IDENTITY_TRUST_DOMAIN`, `AHORNBLATT_IDENTITY_POLICY` | `ahornblatt identity serve`: die eigene URL (`iss` der Txn-Tokens), die Trust Domain (`aud`; Standard die ihrer SPIFFE-ID), die Richtliniendatei (welche Aufrufer Tokens im Auftrag von Personen anfordern dürfen, für welche Zwecke; wird neu gelesen, wenn sie sich ändert) | [14](14-im-auftrag-von-personen.md) |
| `AHORNBLATT_IDENTITY_TRANSIT_KEY`, `AHORNBLATT_IDENTITY_TRANSIT_MOUNT`, `AHORNBLATT_IDENTITY_OPENBAO_ADDR`, `AHORNBLATT_IDENTITY_OPENBAO_ROLE`, `AHORNBLATT_IDENTITY_OPENBAO_AUDIENCE`, `AHORNBLATT_IDENTITY_OPENBAO_MOUNT` | `ahornblatt identity serve`: der OpenBao-Transit-Schlüssel (`ecdsa-p256`), der die Txn-Tokens signiert, und sein Mount (Standard `transit`); die Adresse von OpenBao und die JWT-Anmeldung mit dem JWT-SVID des Dienstes (Rolle; Audience, Standard `openbao`; Mount, Standard `jwt`) | [14](14-im-auftrag-von-personen.md) |
| `AHORNBLATT_IDENTITY_GRANT_CLIENT_ID`, `AHORNBLATT_IDENTITY_GRANT_TOKEN_URL`, `AHORNBLATT_IDENTITY_GRANT_SCOPE`, `AHORNBLATT_IDENTITY_GRANT_KV_MOUNT` | `ahornblatt identity serve`, Grants: der öffentliche Client, dessen Refresh-Tokens Grants halten (ohne ihn hat der Dienst keine Grants), der Token-Endpunkt von Entra (Standard: aus dem OpenID-Discovery des Issuers), der Scope der Einlösung (Standard `<Audience-URI>/<scope> offline_access`) und der KV-v2-Mount der Grants (Standard `kv`) | [14](14-im-auftrag-von-personen.md) |
| `AHORNBLATT_LOGIN_TENANT`, `AHORNBLATT_LOGIN_AUTHORITY`, `AHORNBLATT_LOGIN_CLIENT_ID`, `AHORNBLATT_LOGIN_SCOPE`, `AHORNBLATT_LOGIN_IDENTITY_URL` | Standardwerte von `ahornblatt login` (die Flags gewinnen, die letzte Anmeldung ist der Rückfall); die Identity-URL liest auch `ahornblatt identity grant` | [14](14-im-auftrag-von-personen.md#auf-der-kommandozeile-anmelden-ahornblatt-login) |
| `AHORNBLATT_CONFIG_DIR` | Verzeichnis des Token-Caches von `ahornblatt login` (Standard `$XDG_CONFIG_HOME/ahornblatt`, `~/.config/ahornblatt`) | [14](14-im-auftrag-von-personen.md#auf-der-kommandozeile-anmelden-ahornblatt-login) |
| `AHORNBLATT_CONVERSATIONS_DIR`, `AHORNBLATT_CONVERSATIONS_DB` | Wo ein erzeugter Dienst seine Gespräche (`conversation_id`) hält: ein Verzeichnis (relativ zu `AHORNBLATT_DATA_DIR`) oder eine Datenbank-URL (`sqlite://…`, `postgres://…`; wird nie ausgegeben, braucht das Fassaden-Feature `sql`) statt des Speichers des Prozesses; beides gesetzt ist ein Startfehler (wie `spec serve --conversations-dir` / `--conversations-db`) | [11](11-code-erzeugen.md#als-http-dienst---service) |
| `AHORNBLATT_PRICES` | Pfad der Preistabelle eines erzeugten Agenten (die Datei von `--prices`), relativ zu `AHORNBLATT_DATA_DIR` / dem Basisverzeichnis; Ereignisse tragen dann `cost`, und `limits.max_cost` wirkt | [11](11-code-erzeugen.md) |
| `AHORNBLATT_CHAT_API` | `1` oder `true` schaltet `/api/chat` und `/api/signature` in einem erzeugten Dienst ein (wie `spec serve --chat-api`) | [9](09-betrieb.md#die-chat-api-apichat-und-apisignature) |
| `AHORNBLATT_OTEL`, `AHORNBLATT_OTEL_CONTENT` | `1` oder `true` lässt einen erzeugten Dienst seine Spans über OTLP/HTTP exportieren (wie `spec serve --otel`; Ziel und Dienstname aus `OTEL_EXPORTER_OTLP_*` und `OTEL_SERVICE_NAME`); `AHORNBLATT_OTEL_CONTENT=1` zeichnet außerdem Inhalte auf (wie `--otel-content`). `0`/`false`/leer ist aus, jeder andere Wert ist ein Startfehler, der die Variable nennt; ein Build ohne das Fassaden-Feature `otel` lehnt `1` ab mit `this build has no OpenTelemetry (feature `otel`)`. Ein eingehender `traceparent` wird fortgesetzt (ADR-0123) | [9](09-betrieb.md#opentelemetry), [13](13-cluster-einrichten.md#traces-in-tempo) |
| `AHORNBLATT_EVENTS` | `1` oder `true` lässt einen erzeugten Dienst jedes Ereignis seiner Läufe (und seiner Unteragenten) als eine JSON-Zeile auf stderr schreiben, wie `spec serve --events`, damit die Ereignisse im Pod-Log stehen. `0`/`false`/leer ist aus, jeder andere Wert ist ein Startfehler, der die Variable nennt | [9](09-betrieb.md#ereignisse-als-json-zeilen), [13](13-cluster-einrichten.md#ereignisse-im-pod-log) |
| `AGENT_SIGNATURE_PATH` | Signaturdatei für `/api/signature`; Standard `agent-signature.json` im Basisverzeichnis | [9](09-betrieb.md#die-chat-api-apichat-und-apisignature) |
| `OLLAMA_BASE_URL` | Im Chat-API-Modus: Adresse des Ollama-Servers, wenn `OLLAMA_HOST` nicht gesetzt ist | [9](09-betrieb.md#die-chat-api-apichat-und-apisignature) |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | Ziel des OpenTelemetry-Exports (`--otel`) | [9](09-betrieb.md) |
| `OTEL_EXPORTER_OTLP_HEADERS` | Header des Exports, z. B. für Zugangsdaten | [9](09-betrieb.md) |
| `OTEL_SERVICE_NAME` | Dienstname in den Spans; Standard `ahornblatt` | [9](09-betrieb.md) |
| `PGVECTOR_URL` | Übliche Name der Variable, die die PostgreSQL-URL (`postgres://user:password@host:5432/db`) von `knowledge.store` und `long_term_memory.vector_store` hält; die Spec nennt die Variable in `url_env`, also geht jeder Name. Braucht die Erweiterung pgvector | [7](07-gespraeche-und-wissen.md#wissen-und-gedächtnis-in-postgresql-mit-pgvector) |
| `PGVECTOR_TEST_URL` | PostgreSQL mit pgvector für die optionalen Datenbanktests von `ahornblatt-store-pgvector` (`cargo test -p ahornblatt-store-pgvector --test postgres`); ohne sie kehren sie früh zurück | [Entwicklerhandbuch](../entwickler/README.md) |
| `CARGO`, `RUSTC` | Programme für den Tool-Bau und `generate --check`; Standard `cargo` und `rustc` | [3](03-tools.md) |
| `PATH`, `HOME`, `CARGO_HOME`, `RUSTUP_HOME`, `RUSTUP_TOOLCHAIN` | Die einzigen Variablen, die der Tool-Bau an `cargo` weitergibt | [10](10-selbst-gebaute-tools.md#sicherheit) |
| beliebig, als `${VAR}` | Wird in `headers` von `mcp_servers` und `agent_tools` ersetzt; fehlt die Variable, ist das ein Fehler | [8](08-externe-tools-und-agenten.md) |

## Standardverzeichnisse

Alle relativ zum Arbeitsverzeichnis, in dem du `ahornblatt` startest:

| Verzeichnis | Inhalt | Option |
|---|---|---|
| `.ahornblatt/tools` | Cache gebauter Tools und geholter Tool-Pakete (`packages/`) | `--cache` |
| `.ahornblatt/conversations` | Gespräche (`<id>.json`, je Benutzer unter `users/<hex>/<id>.json`) | `--conversations-dir` |
| `.ahornblatt/runs` | Checkpoints (`<run-id>.json`) | `--runs-dir` |

Pfade *in* der Spec (`builtin_tools.root`, `knowledge.sources`, `tools_dir`, `code_file` …) sind dagegen
relativ zur Spec-Datei.
