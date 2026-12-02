# Konfigurationsreferenz: `ahornblatt.toml`

`ahornblatt.toml` wird aus dem Verzeichnis der Spec gelesen. Sie enthält zwei Tabellen: die
**Tool-Richtlinie** (`[tool_packages]`), die festlegt, welche Tool-Pakete ([Kapitel 3](03-tools.md#vertrauen-die-tool-richtlinie-und-signaturen))
benutzt werden dürfen. Die Umgebungsvariable `AHORNBLATT_TOOL_POLICY` nennt eine andere Richtliniendatei im
selben Format; sie gewinnt gegenüber `ahornblatt.toml`. Ohne beides ist alles erlaubt und nichts muss
signiert sein. Die Richtlinie gilt für jeden Befehl, der Tool-Pakete auflöst (`spec run|chat|serve|mcp|
resume|build|generate`, `tools lock|pull`; `tools inspect` wendet nur die Positivlisten an). Eine
Datei, die sich nicht lesen lässt, unbekannte Schlüssel und falsche Typen sind Fehler, die die Datei
nennen. Ein vollständig kommentiertes Beispiel: [`beispiele/03-richtlinie/ahornblatt.toml`](beispiele/03-richtlinie/ahornblatt.toml).

## `[tool_packages]`

| Schlüssel | Typ | Standard | Bedeutung |
|---|---|---|---|
| `allowed_registries` | Liste von Text | beliebig | OCI-Registries (`ghcr.io`) oder Präfixe aus Registry und Repository (`ghcr.io/acme`; ganze Pfadteile), die benutzt werden dürfen. Eine leere Liste erlaubt keine |
| `allowed_git_hosts` | Liste von Text | beliebig | Git-Hosts (`github.com`) oder Host-/Pfad-Präfixe (`github.com/acme`), die benutzt werden dürfen. Eine leere Liste erlaubt keine |
| `require_signatures` | Wahrheitswert | `false` | Jedes Paket muss eine gültige Signatur tragen, geprüft mit `oci_keys` (OCI) oder `git_allowed_signers` (git). Braucht mindestens einen der beiden Schlüssel |
| `oci_keys` | Liste von Pfaden | `[]` | PEM-Public-Keys (P-256), die die cosign-kompatiblen Signaturen von OCI-Paketen prüfen; Dateien dürfen mehrere Schlüssel enthalten. Erzeugt mit `ahornblatt tools keygen` oder cosign. Relativ zur Richtliniendatei |
| `git_allowed_signers` | Pfad | – | Datei im Format von git `gpg.ssh.allowedSignersFile` (`principals [namespaces="…"] keytype key`): wer Commits und Tags von git-Paketen signieren darf; die Principals werden gegen die E-Mail-Adresse des Committers oder Taggers abgeglichen. Relativ zur Richtliniendatei |

Details und Durchgang: [Vertrauen: die Tool-Richtlinie und Signaturen](03-tools.md#vertrauen-die-tool-richtlinie-und-signaturen).

## `[credentials]`

Quellen für Zugangsdaten: Variablen, die aus einer Datei oder aus OpenBao statt aus der Umgebung
kommen ([Kapitel 12](12-zugangsdaten-aus-openbao.md)). Sie werden aus derselben `ahornblatt.toml` gelesen
oder aus der Datei, die `AHORNBLATT_CREDENTIALS` nennt (diese gewinnt). Relative `file:`-Pfade sind relativ
zu dieser Datei.

```toml
[credentials.openbao]
address = "https://openbao.internal:8200"
auth = { spiffe = { audience = "openbao", role = "ahornblatt-agents", mount = "jwt" } }
refresh = "5m"

[credentials.variables]
ATLASSIAN_API_TOKEN = "openbao:kv/agents/reviewer#jira"
OPENAI_API_KEY      = "file:/run/secrets/openai/api-key"
```

| Schlüssel | Typ | Standard | Bedeutung |
|---|---|---|---|
| `openbao.address` | Text | – | Basisadresse von OpenBao oder Vault. Pflicht bei einer `openbao:`-Quelle |
| `openbao.auth.spiffe.audience` | Text | – | Zielgruppe der JWT-SVID; die `bound_audiences` der Rolle |
| `openbao.auth.spiffe.role` | Text | – | Rolle der JWT-Authentifizierungsmethode |
| `openbao.auth.spiffe.mount` | Text | `jwt` | Mount der JWT-Authentifizierungsmethode |
| `openbao.refresh` | Dauer (`30s`, `5m`, `1h`) | `5m` | Intervall, nach dem alle zugeordneten Werte erneut gelesen werden |
| `variables.<NAME>` | Text | – | `openbao:<mount>/<pfad>#<feld>` (Alias `vault:`) oder `file:<pfad>`. `<NAME>` muss eine Variable der [Tabelle der Umgebungsvariablen](referenz-cli.md#umgebungsvariablen) sein, nicht eine, die direkt aus der Prozessumgebung gelesen wird (`PATH`, `HOME`, `OTEL_EXPORTER_OTLP_*`, …); eine Variable, die zugeordnet und zugleich gesetzt ist, ist ein Fehler |

Unbekannte Schlüssel und falsche Typen sind Fehler, die die Datei nennen. Die Anmeldung bei OpenBao
braucht `SPIFFE_ENDPOINT_SOCKET`.

## Die Richtliniendatei des Identitätsdienstes

Nicht Teil der `ahornblatt.toml`: die JSON-Datei, die `ahornblatt identity serve` aus
`AHORNBLATT_IDENTITY_POLICY` liest ([Kapitel 14](14-im-auftrag-von-personen.md#die-richtlinie)). Sie nennt die
Workloads, die Txn-Tokens im Auftrag von Personen anfordern dürfen – die Agenten am Eingang – und, unter
`grants`, welche Agenten auf Grants von Personen laufen dürfen und welche Workloads solche Läufe starten
dürfen.

```json
{ "callers": {
    "spiffe://agentswork.de/ns/coordinator/sa/coordinator": { "purposes": ["review"] },
    "spiffe://agentswork.de/ns/frontends/*": {}
} }
```

| Schlüssel | Typ | Standard | Bedeutung |
|---|---|---|---|
| `callers.<SPIFFE-ID>` | Objekt | – | Ein Workload, der Tokens anfordern darf. Ein Schlüssel, der auf `/*` endet, ist ein Präfix ganzer Pfadsegmente; die genaue ID gewinnt gegenüber einem Präfix, das längste Präfix gegenüber kürzeren |
| `callers.<…>.purposes` | Liste von Text | beliebig | Die Zwecke (`purp`), die er anfordern darf; ohne den Schlüssel ist jeder Zweck erlaubt |
| `grants` | Objekt | keiner | Grants für unbeaufsichtigte Läufe (ADR-0111, Stufe 3); ohne ihn können keine Grants angelegt oder benutzt werden |
| `grants.agents.<SPIFFE-ID>` | Objekt | – | Ein Eingangsagent, der auf Grants von Personen laufen darf; `/*`-Präfixe wie bei `callers` |
| `grants.agents.<…>.purposes` | Liste von Text | beliebig | Die Zwecke, die seine Grants haben dürfen; jeder Zweck eines Grants muss in der Liste stehen |
| `grants.triggers` | Liste von SPIFFE-IDs | `[]` | Die Workloads, die Grant-Läufe starten dürfen (z. B. `spiffe://<td>/ns/schedules/sa/morning` oder `spiffe://<td>/ns/schedules/*`) |

```json
{ "callers": {},
  "grants": {
    "agents": { "spiffe://agentswork.de/ns/coordinator/sa/coordinator": { "purposes": ["review"] } },
    "triggers": ["spiffe://agentswork.de/ns/schedules/*"]
} }
```

Beide Abschnitte sind optional. `grants` wird beim Anlegen eines Grants und bei jedem Lauf erneut
geprüft; wer einen Agenten oder einen Auslöser entfernt, stoppt dessen bestehende Grants sofort
([Kapitel 14](14-im-auftrag-von-personen.md#unbeaufsichtigte-läufe-grants-und-zeitpläne)).

Unbekannte Schlüssel, ungültige SPIFFE-IDs und falsche Typen sind Fehler: Beim Start stoppen sie den
Dienst, später bleibt die alte Richtlinie in Kraft und der Fehler wird protokolliert. Die Datei wird alle
2 Sekunden auf Änderungen geprüft (auch ein Austausch des Symlinks einer ConfigMap). Zum Erneuern eines
Txn-Tokens braucht es keinen Eintrag: Jeder Workload der Vertrauensdomäne des Tokens darf erneuern.
