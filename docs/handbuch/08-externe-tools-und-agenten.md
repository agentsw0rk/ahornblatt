# Kapitel 8: Externe Tools und andere Agenten

In [Kapitel 3](03-tools.md) hast du Tools selbst geschrieben. Doch viele nützliche Tools gibt es schon
fertig – als **MCP-Server**. Und manchmal ist das beste Werkzeug für eine Teilaufgabe ein ganz anderer
Agent. Dieses Kapitel zeigt beides:

- `mcp_servers` bindet Tools von fremden MCP-Servern ein, lokal gestartet oder im Netz.
- `agent_tools` macht andere Agenten zu Tools – deine eigenen Specs auf deinem Rechner oder entfernte
  Agenten, die das A2A-Protokoll sprechen.

Für das Modell sehen beide aus wie jedes andere Tool. Dein Ablauf braucht deshalb eine Tool-Schleife;
die Beispiele nutzen dafür die Vorlage `single_run` aus [Kapitel 4](04-ablaeufe.md).

## MCP-Server lokal starten

Das **Model Context Protocol** (MCP) ist ein offener Standard, über den Programme einem KI-Agenten Tools
anbieten – für Dateien, Git, Datenbanken, Webseiten und vieles mehr. Ein lokaler MCP-Server ist ein
Programm, das ahornblatt beim Start des Agenten startet und über Standardeingabe und -ausgabe (stdio) mit
ihm spricht:

```json
{
  "spec_version": 1,
  "name": "file_guide",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "You answer questions about files in the shared directory. Look things up with the tools instead of guessing.",
  "mcp_servers": {
    "files": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "."],
      "tools": ["list_directory", "read_text_file"]
    }
  },
  "strategy": { "kind": "single_run" }
}
```

Die Datei: [`beispiele/08-mcp-dateien.json`](beispiele/08-mcp-dateien.json). Für dieses Beispiel brauchst du
Node.js (`npx`).

| Feld | Bedeutung |
|---|---|
| Schlüssel (`files`) | Name des Servers, klein geschrieben (`[a-z][a-z0-9_]*`) |
| `command` | Programm, das den Server startet |
| `args` | Argumente für das Programm (Standard: keine) |
| `tools` | die Tools des Servers, die dein Agent benutzen darf (Pflicht) |

Der Server läuft im aktuellen Arbeitsverzeichnis – das `"."` in `args` meint hier also das Verzeichnis,
aus dem du `ahornblatt` aufrufst, nicht den Ordner der Spec.

```bash
ahornblatt spec run docs/handbuch/beispiele/08-mcp-dateien.json "Which chapters does the user guide have?"
```

Etwa so:

```text
The folder docs/user-guide contains the chapters 01-getting-started.md to 11-code-generation.md,
plus README.md and the examples folder.
```

**Warum Tools deklarieren?** Ein Server bietet oft viel mehr Tools an, als dein Agent braucht. ahornblatt
gibt dem Modell nur die aufgelisteten. Außerdem kann `spec validate` die Tool-Namen prüfen, ohne den
Server zu starten. Welche Tools ein Server hat, steht in seiner Dokumentation. Fehlt beim Start ein
deklariertes Tool, bricht ahornblatt ab und nennt die verfügbaren, etwa so:

```text
MCP server 'files' does not offer tool 'read_file' (available: read_text_file, list_directory, …)
```

**Sicherheit:** Deine eigenen Tools aus [Kapitel 3](03-tools.md) laufen in einer abgeschotteten Sandbox.
MCP-Server dagegen laufen als normale Programme mit deinen Rechten. Nutze nur Server, denen du vertraust,
und gib ihnen Zugriff nur auf das, was sie brauchen (hier: ein Verzeichnis).

### Einem lokalen Server die Identität des Agenten geben: `workload_api`

Ein stdio-Server ist ein Kindprozess des Agenten. Er bekommt die Einstellungen der Workload-API des Agenten
standardmäßig **nicht**: `SPIFFE_ENDPOINT_SOCKET` und `SPIFFE_FETCH_TIMEOUT` werden aus der Umgebung
entfernt, die er erbt. Ein Server, der sich mit SPIFFE bei einem internen Dienst anmeldet, kann sie
bekommen (ADR-0110):

```json
"mcp_servers": {
  "internal": { "command": "internal-mcp", "tools": ["search"], "workload_api": true }
}
```

- Nur für `command`-Server; mit `url` ist es ein Validierungsfehler (`WorkloadApiWithoutStdio`).
- Ohne `SPIFFE_ENDPOINT_SOCKET` in der Umgebung des Agenten startet der Agent nicht; der Fehler nennt den
  Server (`MCP server 'internal': \`workload_api\` needs a workload identity, but
  SPIFFE_ENDPOINT_SOCKET is not set`).
- **Das Kind bekommt die Identität des Agenten.** Der Kubernetes-Attestor von SPIRE unterscheidet die
  Prozesse eines Pods nicht; alles, was der Agent mit seinen SVIDs darf, darf also auch das Kind. Eine
  eigene Identität für das Kind braucht den Unix-Attestor von SPIRE (Selektoren für Benutzer-ID oder
  Binärpfad): Clusterkonfiguration, die ahornblatt nicht vornimmt. Nutze `workload_api` nur für Server, denen
  du genauso vertraust wie dem Agenten.

## MCP-Server im Netz

Viele MCP-Server laufen als Dienst im Internet. Statt `command` gibst du dann `url` an; ahornblatt spricht
sie über den Transport „Streamable HTTP“ an:

```json
"mcp_servers": {
  "deepwiki": {
    "url": "https://mcp.deepwiki.com/mcp",
    "tools": ["read_wiki_structure", "ask_wiki_question"]
  }
}
```

Die vollständige Datei: [`beispiele/08-mcp-http.json`](beispiele/08-mcp-http.json).

```bash
ahornblatt spec run docs/handbuch/beispiele/08-mcp-http.json \
  "How is the repository tokio-rs/axum structured?"
```

Die Antwort fasst etwa die Wiki-Struktur des Repositorys zusammen.

**Ältere Server (HTTP+SSE):** Manche Server sprechen nur den älteren Transport der Protokollversion
2024-11-05, bei dem der Client mit `GET` einen Ereignisstrom öffnet und seine Nachrichten mit `POST` an
eine Adresse schickt, die der Server ankündigt. Wähle ihn ausdrücklich mit `transport` (Standard:
`streamable_http`; `transport` funktioniert nur zusammen mit `url`):

```json
"mcp_servers": {
  "legacy": {
    "url": "http://127.0.0.1:8931/sse",
    "transport": "sse",
    "tools": ["reverse"]
  }
}
```

Die vollständige Datei: [`beispiele/08-mcp-sse.json`](beispiele/08-mcp-sse.json). ahornblatt rät den
Transport nicht: Wenn du `streamable_http` auf einen alten Server richtest (oder `sse` auf einen neuen),
schlägt die Verbindung mit dem HTTP-Status des Servers fehl. Zum Ausprobieren ohne eigenen Server startest
du den Beispielserver des Repositorys (ein Tool, `reverse`):
`cargo run -p ahornblatt-mcp --features test-sse-server --example serve_sse_mcp`. Hat ein AgentWeaver-`mcp-server`
den Transport `sse`, nimm `"transport": "sse"`.

Braucht ein Server Zugangsdaten, gibst du **Header** unter `headers` an. Schreibe das Geheimnis nicht in die
Spec, sondern als `${VARIABLE}`; ahornblatt setzt beim Start den Wert der Umgebungsvariable ein:

```json
"mcp_servers": {
  "docs": {
    "url": "https://mcp.example.com/mcp",
    "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" },
    "tools": ["search"],
    "resources": true
  }
}
```

```bash
DOCS_TOKEN=secret ahornblatt spec run my-spec.json "…"
```

Fehlt die Variable, bricht der Start mit `missing environment variable DOCS_TOKEN` ab.

**Ressourcen:** Neben Tools bieten manche Server auch **Ressourcen** an – lesbare Inhalte mit einer Adresse
(URI), etwa Dokumente oder Datensätze. Mit `"resources": true` bekommt der Agent dafür zwei zusätzliche
Tools, benannt nach dem Server:

- `docs_list_resources` listet die Ressourcen mit URI, Name, Beschreibung und Typ,
- `docs_read_resource` liest eine Ressource (Argument `uri`).

`resources` ist für lokale und entfernte Server verfügbar.

### Die Verbindung mit SPIFFE absichern

Innerhalb eines Clusters mit SPIRE brauchst du für einen eigenen Server kein Token. Gib dem Eintrag statt
`headers` einen `auth.spiffe` (die beiden schließen sich für `Authorization` aus); ahornblatt weist sich
dann mit einem kurzlebigen Zertifikat aus:

```json
"mcp_servers": {
  "tickets": {
    "url": "https://tickets-mcp.tools.svc:8443/mcp",
    "tools": ["search"],
    "auth": { "spiffe": { "id": "spiffe://agentswork.de/ns/tickets/sa/tickets-mcp" } }
  },
  "wiki": {
    "url": "https://mcp.example.com/mcp",
    "tools": ["search"],
    "auth": { "spiffe": { "mode": "jwt", "audience": "wiki-mcp" } }
  }
}
```

`mtls` (der Standard) legt das Zertifikat vor und akzeptiert den Server nur, wenn seine SPIFFE-ID die
angegebene `id` ist (oder eine aus `ids`, oder irgendeine ID von `trust_domain`); die URL muss `https` sein.
`"mode": "jwt"` sendet eine JWT-SVID für `audience` als `Authorization: Bearer`, für Server hinter einem
Ingress, der TLS beendet. `auth` braucht `SPIFFE_ENDPOINT_SOCKET` und funktioniert nicht mit `command`.

Die aufgerufene Seite muss die Aufrufer ebenfalls prüfen: Ein ahornblatt-Agent braucht `AHORNBLATT_SPIFFE=1`
und eine Aufruferdatei (`AHORNBLATT_SPIFFE_USERS`), die deinen Agenten auflistet – in einem mit
`ahornblatt-k8-ops` eingerichteten Cluster mit `agent allow <ziel> --from <dein Agent>`.

Zwei Fehler unterscheiden die Ursachen:

```text
MCP over HTTP: TLS handshake with https://tickets-mcp.tools.svc:8443/mcp failed: the server is spiffe://agentswork.de/ns/tickets/sa/other, expected spiffe://agentswork.de/ns/tickets/sa/tickets-mcp; the call was not executed
MCP over HTTP: no connection to https://tickets-mcp.tools.svc:8443/mcp (refused or given up after 30 s); the call was not executed
```

Der erste bedeutet, dass der Server mit einer anderen Identität antwortet als `id`: korrigiere `id`. Der
zweite bedeutet, dass nichts lauscht oder eine NetworkPolicy dich aussperrt. Details: [Kapitel 9](09-betrieb.md#agenten-rufen-agenten-mit-spiffe),
[Kapitel 13](13-cluster-einrichten.md#agenten-sich-gegenseitig-aufrufen-lassen) und die Referenz
([`auth.spiffe`](referenz-spec.md#authspiffe-in-agent_toolsid-und-mcp_serversid)).

### Typische Fehler

```text
…:/mcp_servers/files: MCP server needs exactly one of `command` (local) and `url` (remote)
…:/mcp_servers/files/transport: `transport` only applies to a remote MCP server with `url`
…:/mcp_servers/files/tools/2: tool name 'read_text_file' is used more than once (the other one is the … at …)
```

Alle Tool-Namen einer Spec teilen sich einen Namensraum: Deine eigenen Tools, MCP-Tools, Unteragenten,
Such- und Gedächtnis-Tools dürfen nicht denselben Namen haben.

## Agenten als Tools: `agent_tools`

Statt einen Agenten alles machen zu lassen, baust du ein Team: kleine, spezialisierte Agenten, jeder mit
seiner eigenen Spec, seinem eigenen Modell und seinem eigenen System-Prompt. Ein **Koordinator** verteilt
die Arbeit, indem er die anderen wie Tools aufruft.

```json
{
  "spec_version": 1,
  "name": "coordinator",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "You coordinate requests to customer service. You pass bug reports on to create_ticket and translations into German to translator. Afterwards, briefly summarize the results for the user.",
  "agent_tools": {
    "translator": {
      "spec": "08-team/translator.json",
      "description": "Translates an English text into German"
    },
    "create_ticket": {
      "spec": "08-team/create_ticket.json",
      "description": "Turns a bug report into a ticket with title, priority and tags"
    }
  },
  "strategy": { "kind": "single_run" }
}
```

Die Datei: [`beispiele/08-koordinator.json`](beispiele/08-koordinator.json). Die beiden Unteragenten liegen in
[`beispiele/08-team/`](beispiele/08-team/):
[`uebersetzer.json`](beispiele/08-team/uebersetzer.json) ist ein einfacher Textagent,
[`ticket_erfassen.json`](beispiele/08-team/ticket_erfassen.json) liefert einen `Ticket`, wie in
[Kapitel 5](05-strukturierte-daten.md).

| Feld | Bedeutung |
|---|---|
| Schlüssel (`translator`) | Name des Tools, klein geschrieben wie jeder Tool-Name |
| `spec` | Spec-Datei des Unteragenten, relativ zu dieser Spec |
| `description` | wofür der Unteragent da ist; Pflicht bei `spec`, weil das Modell danach entscheidet |

So verhält sich ein Unteragent:

- **Argumente:** Ist sein `input` Text, bekommt das Tool ein Argument `request` mit der Aufgabe. Ist sein
  `input` ein eigener Typ, sind dessen Felder die Argumente.
- **Ergebnis:** Text kommt unverändert zurück, ein eigener Typ als JSON-Text.
- **Eigene Historie:** Jeder Aufruf beginnt neu, mit dem Modell und dem System-Prompt seiner Spec. Er sieht
  nicht, was der Koordinator bisher besprochen hat – formuliere Aufgaben deshalb vollständig.
- **Fehler** des Unteragenten werden dem Modell als Tool-Fehler gezeigt, und es kann darauf reagieren.
- Unteragenten dürfen selbst Tools, MCP-Server, Wissen und weitere Unteragenten haben; ahornblatt lädt
  alles beim Start.

Die Specs eines Agenten und seiner lokalen Unteragenten (`agent_tools` mit `spec`) bilden einen Baum, und
für den ganzen Baum gilt in jedem Befehl (`spec validate`, `spec build`, `tools lock`, `spec run`,
`spec serve`, `spec generate`) ein und dieselbe Regel:

- **Die Pfadregel.** Die Spec eines Unteragenten muss innerhalb des Verzeichnisses der Wurzel-Spec liegen
  (der, die du dem Befehl gibst): Ein Pfad, der mit `..` daraus herausführt, oder ein absoluter Pfad ist ein
  Fehler (`sub-agent spec outside the agent's directory`). So lässt sich der ganze Baum in ein Image kopieren.
  Pfade mit `..`, die innerhalb des Verzeichnisses bleiben, sind in Ordnung.
- **Zyklen** sind Fehler und nennen die Kette: `sub-agents form a cycle: a.json → b.json → a.json`.
  `spec validate` meldet sie wie ein Lauf es täte.
- **Rauten.** Nennen zwei Agenten dieselbe Spec eines Unteragenten, ist es ein Unteragent: einmal gelesen und
  zur Laufzeit einmal geladen und von beiden Eltern geteilt – ein Satz MCP-Server, ein Wissensindex.
- **Eine Lockdatei und eine Richtlinie.** Die `ahornblatt.lock` und die Tool-Richtlinie (`ahornblatt.toml` oder
  `AHORNBLATT_TOOL_POLICY`) neben der Wurzel-Spec gelten für jeden Agenten des Baums, sodass kein Unteragent eine
  lockerere Richtlinie mitbringt. Die Einträge der Tool-Pakete und Git-Skills eines Unteragenten stehen in der
  Lockdatei der Wurzel unter `<Spec-Pfad relativ zum Verzeichnis der Wurzel>#<Verweis>`, zum Beispiel
  `agents/writer.json#ghcr.io/acme/tools/math:1.0`; Einträge der Wurzel-Spec behalten den einfachen Verweis.
  Eine `ahornblatt.lock` neben der Spec eines Unteragenten wird nicht benutzt (eine Warnung sagt es).
  `spec build` und `tools lock` erfassen auch die Unteragenten. Ein Eintrag, den kein Agent des Baums mehr
  braucht (etwa nachdem du einen Unteragenten entfernt hast), ist veraltet: `--locked` schlägt fehl und nennt
  ihn, ohne `--locked` wird der Eintrag aus der Lockdatei entfernt.
- Ein entfernter Unteragent (`url`) ist ein Blatt: Er hat keine Spec-Dateien und keine Signaturprüfung.

`spec validate` prüft den ganzen Baum. Fehler darin werden mit dem Dateinamen des Unteragenten angezeigt:

```bash
ahornblatt spec validate docs/handbuch/beispiele/08-koordinator.json
```

Ein Lauf, etwa so:

```bash
ahornblatt spec run docs/handbuch/beispiele/08-koordinator.json \
  "When paying with PayPal, only a blank white page appears. Please also provide this in German for our service provider."
```

```text
I created a ticket: "Blank white page when paying with PayPal" (priority 1, tags: payment,
paypal, checkout). In German for the service provider: "Beim Bezahlen mit PayPal erscheint nur
eine weiße Seite."
```

Mit `--events` siehst du, wann der Koordinator welchen Unteragenten aufruft.

## Entfernte Agenten über A2A

**A2A** (Agent-to-Agent) ist ein offenes Protokoll, über das Agenten verschiedener Frameworks einander
Aufgaben geben. Jeder ahornblatt-Agent, den du mit `spec serve` startest, ist darüber erreichbar
([Kapitel 9](09-betrieb.md)) – und umgekehrt kann dein Agent entfernte A2A-Agenten als Unteragenten nutzen.
Statt `spec` gibst du dann `url` an:

```json
{
  "spec_version": 1,
  "name": "requester",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "You pass questions about the house rules on to caretaker and repeat its answer.",
  "agent_tools": {
    "caretaker": {
      "url": "http://127.0.0.1:8080",
      "headers": { "Authorization": "Bearer ${CARETAKER_TOKEN}" }
    }
  },
  "strategy": { "kind": "single_run" }
}
```

Die Datei: [`beispiele/08-a2a.json`](beispiele/08-a2a.json).

- `url` ist die Basisadresse des Agenten (ahornblatt lädt dann `/.well-known/agent-card.json`) oder direkt die
  Adresse seiner **Agentenkarte** – die Selbstbeschreibung des Agenten.
- `headers` funktioniert wie bei MCP, `${VAR}` eingeschlossen.
- `description` ist hier optional; fehlt sie, übernimmt ahornblatt die Beschreibung aus der Agentenkarte.
- Jeder Aufruf ist eine neue, eigenständige Nachricht ohne gemerkte Gesprächshistorie. Stellt der entfernte
  Agent eine Rückfrage, kommt sie als Ergebnis zurück, und das Modell kann darauf antworten.
- Bietet die Agentenkarte Streaming an (`capabilities.streaming`, bei ahornblatt-Diensten immer der Fall), holt
  ahornblatt die Antwort Stück für Stück. Lange Aufgaben brechen dann nicht nach zehn Minuten am Lesetimeout ab:
  Der gilt nur zwischen zwei Lebenszeichen des Agenten.

Zum Ausprobieren startest du den Wissensagenten aus [Kapitel 7](07-gespraeche-und-wissen.md) als Dienst und
rufst ihn in einem zweiten Terminal auf:

```bash
AHORNBLATT_SERVER_TOKEN=secret ahornblatt spec serve docs/handbuch/beispiele/07-wissen.json
CARETAKER_TOKEN=secret ahornblatt spec run docs/handbuch/beispiele/08-a2a.json \
  "May I leave my bike in the stairwell?"
```

Die Antwort lautet etwa: `No, bicycles belong in the bicycle cellar – the stairwell is an escape
route.`

### Die Verbindung mit SPIFFE absichern

Für einen Agenten deines eigenen Clusters ersetzt `auth.spiffe` das Bearer-Token. Die URL ist der
mTLS-Port des Ziels über `https`; bei einem Ziel hinter einem Ingress, der TLS beendet, nimm `jwt`:

```json
"agent_tools": {
  "reviewer": {
    "url": "https://reviewer.reviewer.svc:8443",
    "auth": { "spiffe": { "id": "spiffe://agentswork.de/ns/reviewer/sa/reviewer" } }
  },
  "archivist": {
    "url": "https://archivist.example.com",
    "auth": { "spiffe": { "mode": "jwt", "audience": "archivist" } }
  }
}
```

Der aufgerufene Agent braucht `AHORNBLATT_SPIFFE=1` und eine Aufruferdatei, die deinen Agenten nennt
(`AHORNBLATT_SPIFFE_USERS`); in einem Cluster erledigt `ahornblatt-k8-ops agent allow reviewer --from <dein Agent>`
beides, die Datei und die NetworkPolicy. Beachte, dass die Agentenkarte des Ziels beim Start deines Agenten
geholt wird: Ein Ziel, das sich nicht erreichen lässt, stoppt deinen Agenten schon beim Start.

Eine falsche `id` und ein nicht erreichbarer Port sehen unterschiedlich aus:

```text
A2A over HTTP: TLS handshake with https://reviewer.reviewer.svc:8443/.well-known/agent-card.json failed: the server is spiffe://agentswork.de/ns/reviewer/sa/reviewer, expected spiffe://agentswork.de/ns/intruder/sa/intruder; the call was not executed
A2A over HTTP: no connection to https://reviewer.reviewer.svc:8443/.well-known/agent-card.json (refused or given up after 30 s); the call was not executed
```

Der erste nennt die Identität, die der Server wirklich hat: Setze `id` darauf. Der zweite bedeutet, dass der
Port nicht erreichbar ist (Agent nicht ausgerollt, oder eine NetworkPolicy hält den Aufrufer fern). Siehe
[Kapitel 9](09-betrieb.md#agenten-rufen-agenten-mit-spiffe), [Kapitel 13](13-cluster-einrichten.md#agenten-sich-gegenseitig-aufrufen-lassen) und die
Referenz ([`auth.spiffe`](referenz-spec.md#authspiffe-in-agent_toolsid-und-mcp_serversid)).

### Ein anderes Harness des Arbeitsbereichs (`harness:<name>`)

Sind beide Agenten Harnesses desselben Arbeitsbereichs ([Kapitel 13](13-cluster-einrichten.md#aus-einer-harness-datei---harness)),
nennst du das Ziel über sein Harness statt seine Clusteradresse zu tippen:

```json
"agent_tools": {
  "billing": { "url": "harness:billing", "description": "Answers billing questions" }
}
```

Die Spec bleibt frei von Clusterdetails. `ahornblatt harness generate` und das Erzeugen der Studio lösen den
Verweis in die Kopie der Spec im Projekt auf (`build/<name>/`; deine geschriebenen Dateien bleiben unverändert):
Die URL wird zu `https://<Clustername>.<Namespace>.svc:8443` des Ziels (sein Name und Namespace wie in
[Kapitel 13](13-cluster-einrichten.md#der-name-des-agenten-im-cluster-und-sein-besitzer) – mit `name_prefix`, `cluster_name` und `namespace`
angewandt), und `auth.spiffe` erwartet die Identität des Ziels `/ns/<Namespace>/sa/<Clustername>` in der
Vertrauensdomäne des aufrufenden Agenten (demselben Cluster); die Vertrauensdomäne ergänzt der Agent beim Start
aus seiner eigenen SVID. `headers` sind nicht erlaubt; `auth.spiffe` darf fehlen oder die vollständige `id`
des Ziels nennen (sie muss passen).

Ein unbekannter Harness-Name, ein Harness, das der Aufrufer selbst ist, und ein Name, der kein DNS-Label ist,
sind Fehler an der `url` des Eintrags (in der Validierung der Studio, in `ahornblatt harness generate`).
`spec generate` und `agent deploy --spec` lehnen eine Spec mit einem `harness:`-Verweis ab („cannot be resolved
outside a workspace“); erzeuge oder rolle sie über ihr Harness aus. **Lokal ausführen** – das Ausführen der
Studio, `spec run`, `chat`, `serve` und `mcp` – funktioniert, wenn die Spec in einem Arbeitsbereich liegt
(ein Ordnerbaum mit einer `*.harness.json`, unterhalb der `ahornblatt.toml` oder der Git-Wurzel): Der Verweis
steht dann für die Wurzel-Spec des Ziel-Harness als lokaler Unteragent, als hättest du
`{ "spec": "<Pfad dieser Spec>", "description": … }` geschrieben, weil die Clusteradresse von deinem Rechner
aus nicht erreichbar ist. Eine Zeile je Eintrag sagt es auf stderr (in der Studio: als Hinweis im Lauf):
`billing: harness:billing runs locally as a sub-agent (agents/billing/billing.json); deployed it is an A2A call to https://billing.billing.svc:8443`.
Die `description` des Eintrags bleibt erhalten, `auth` wird lokal ignoriert (die Zeile sagt es), und ein Harness,
das auf das laufende zurückverweist (A → B → A), wird mit `sub-agents form a cycle: …` an der `url` des Eintrags
abgelehnt. Außerhalb eines Arbeitsbereichs lehnt `spec run` den Verweis ab und sagt, dass im Arbeitsbereich der
Lauf das Ziel lokal benutzt. Den Aufruf im Cluster zu erlauben (`agent allow`) machst du weiterhin von Hand; das
Ausrollen erledigt es in einem späteren Schritt automatisch.

#### Typen eines Aufrufs an ein anderes Harness

Die Typen des Ziels werden gegen dessen Wurzel-Spec geprüft (gelesen aus seinem Harness; nur diese Datei) in der
Validierung der Studio, in `ahornblatt harness generate` und im Bauen der Studio sowie auf dem Reiter Arbeitsbereich.
Ein Ablaufschritt (ein `agent`-Knoten oder ein `for_each`, dessen Rumpf ein Agent ist), der den Eintrag benutzt,
deklariert die Typen, die er erwartet, und diese müssen das `input` und `output` des Ziels sein, genau wie bei
einem lokalen Unteragenten: `harness:billing (billing/billing.json) has the input type 'Invoice', but the node at /graph/nodes/0/params declares 'string'`.
Ein Aufruf trägt nur Text, deshalb kann ein Ablaufschritt auch über A2A keinen typisierten Wert übergeben oder
empfangen: `harness:billing (billing/billing.json): an A2A call carries text only, but the node at /graph/nodes/0/params declares the input type 'Invoice'; declare 'string'`
(ein lokaler Lauf meldet das nicht, weil das Ziel dort ein lokaler Unteragent ist; ausgerollt würde der Aufruf fehlschlagen).
Beide sind Fehler an `/agent_tools/<id>`. Ein Ziel mit einer typisierten Eingabe ist eine Warnung für das Modell,
das den Eintrag als Tool aufruft: `harness:billing (billing/billing.json) has the input type 'Invoice': over A2A the calling model sends it as JSON text in `request`, not as typed arguments`.
Ungetypt (`string`) auf beiden Seiten oder ein Eintrag, den kein Ablaufschritt benutzt, ist immer in Ordnung.

### Typische Fehler

```text
…:/agent_tools/caretaker: sub-agent needs exactly one of `spec` (local) and `url` (remote, A2A)
…:/agent_tools/translator/description: local sub-agent needs a `description`
…:/agent_tools/Checker: 'Checker' is not a valid ID: allowed are lowercase letters, digits and '_', starting with a letter
```

## Was nehme ich wann?

| Du willst … | Nimm |
|---|---|
| ein fertiges Tool (Dateien, Git, Web, Datenbank) | einen MCP-Server, lokal über `command` |
| einen Dienst im Netz mit MCP-Schnittstelle | einen MCP-Server über `url` mit `headers` |
| denselben Dienst oder einen Agenten im eigenen Cluster, ohne gemeinsames Geheimnis | `auth.spiffe` am `url`-Eintrag |
| eine Teilaufgabe mit eigenem Prompt, Modell oder eigenen Tools | einen lokalen Unteragenten über `spec` |
| einen Agenten eines anderen Teams oder Frameworks | einen entfernten Unteragenten über `url` (A2A) |
| nur einen Teil des Ablaufs mit anderem Modell oder anderen Tools, aber in derselben Historie | einen Subgraphen ([Kapitel 6](06-subgraphen-und-planer.md)) |

## Das Wichtigste in Kürze

- `mcp_servers` nennt je Server entweder `command` (+ `args`) oder `url` (+ `headers` mit `${VAR}` und
  `transport`: `streamable_http` oder `sse`) und immer die benutzten `tools`; `resources: true` ergänzt
  `<server>_list_resources` und `<server>_read_resource`.
- MCP-Server laufen außerhalb der Sandbox mit deinen Rechten.
- `agent_tools` macht andere Agenten zu Tools: lokal mit `spec` und einer Pflicht-`description`,
  entfernt mit `url` (A2A) und optionalen `headers`.
- `"url": "harness:<name>"` ruft ein anderes Harness des Arbeitsbereichs; Adresse und Identität werden beim
  Erzeugen des Projekts eingetragen.
- Unteragenten arbeiten mit eigener, frischer Historie; Argument `request` für Texteingaben.
- Im Cluster mit SPIRE ersetzt `auth.spiffe` am `url`-Eintrag das Token: `mtls` mit `id`, oder `jwt` mit `audience`.
- Alle Tool-Namen teilen sich einen Namensraum.

Weiter mit [Kapitel 9: Betrieb](09-betrieb.md).
