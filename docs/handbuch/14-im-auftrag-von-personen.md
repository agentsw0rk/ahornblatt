# Kapitel 14: Im Auftrag von Personen handeln

Mit [Kapitel 12](12-zugangsdaten-aus-openbao.md) weiß ein Agent, **wer er ist**, und mit SPIFFE-Aufrufern ([Kapitel 9](09-betrieb.md#agenten-rufen-agenten-mit-spiffe)) weiß er, **welcher Agent** ihn aufruft. Noch nicht bekannt ist, **für wen** die Agenten handeln. Dieses Kapitel schließt diese Lücke: was Delegation ist, was du dafür brauchst, wie du sie Schritt für Schritt einrichtest, wie sie zur Laufzeit funktioniert und was du tust, wenn etwas scheitert.

## Überblick

In einer Kette `Anna → coordinator → reviewer` sieht jeder Agent nur den vorherigen, und eine `user_id` im Anfrage-Body ist eine Angabe, nie ein Beleg: Wer aufrufen darf, kann dort jeden beliebigen Namen eintragen.

Delegation ([ADR-0111](../adr/0111-delegation-with-transaction-tokens.md)) macht „im Auftrag von Anna“ überprüfbar. Anna meldet sich mit Entra ID an; am Eingang wird ihr Token gegen ein **Txn-Token** getauscht, ein kurzlebiges Token, das der **Identitätsdienst** der Vertrauensdomäne signiert. Es wandert unverändert mit jedem internen Aufruf des Laufs mit, und jeder Agent prüft es zusammen mit der SPIFFE-Identität des Aufrufers. Die Person darin wird zum Benutzer der Anfrage: Gespräche, Langzeitgedächtnis, benutzerbezogene Tools und Freigaben gehören Anna, und die Ereignisse nennen sie.

Du brauchst Delegation, wenn mehrere Agenten für Menschen arbeiten und jede Stufe überprüfbar wissen soll, wer gefragt hat: für die Nachvollziehbarkeit, für gedächtnis- und gesprächsbezogene Daten pro Person und für Freigaben, die nur diese Person erteilen darf. Ohne Identitätsdienst ändert sich nichts: Agenten handeln wie bisher mit ihren eigenen Rechten.

Dies ist Stufe 1 von ADR-0111 – Eingang, Prüfung und Weitergabe, am 16.11.2026 live in einem k3s-Cluster mit Entra Local geprüft; die dabei gefundenen Fallstricke stehen unter [Fehlersuche und Fallstricke](#fehlersuche-und-fallstricke) – und Stufe 3: hinterlegte Grants für unbeaufsichtigte Läufe und Zeitpläne, die sie nutzen ([Unbeaufsichtigte Läufe](#unbeaufsichtigte-läufe-grants-und-zeitpläne)). Den Txn-Token gegen Tokens externer Systeme zu tauschen (Jira als Anna) ist eine spätere Stufe ([Grenzen dieser Stufe](#grenzen-dieser-stufe)).

## Begriffe

| Begriff | Was er ist |
|---|---|
| **Token der Person** | Ein Entra-Access-Token, das die Person durch Anmeldung erhalten hat (hier: mit `ahornblatt login`). Seine Zielgruppe (`aud`) ist die Anwendungs-ID der „ahornblatt identity API“, sein Scope (`scp`) enthält `access_as_user`. Nur der Identitätsdienst prüft es. |
| **Txn-Token** | Ein JWT (ES256, JOSE-`typ` `txntoken+jwt`), vom Identitätsdienst signiert. `sub` ist die Entra-Objekt-ID der Person (`oid`), `aud` die Vertrauensdomäne, `txn` die ID der Kette, `req_wl` die SPIFFE-ID des Eingangsagenten. Es lebt 15 Minuten und kann bis `chain_exp` erneuert werden, 8 Stunden nach dem Eingang. Es wandert im Header `Txn-Token`. |
| **Identitätsdienst** | `ahornblatt identity serve`, einer pro Vertrauensdomäne. Er tauscht Tokens von Personen gegen Txn-Tokens, erneuert sie und veröffentlicht die Schlüssel, die sie prüfen. Der Signaturschlüssel bleibt in OpenBao Transit. |
| **Eingangsagent** | Der Agent, den eine Person mit ihrem Token aufruft (`Authorization: Bearer`). Er tauscht das Token mit seiner eigenen Workload-Identität. Nur Eingangsagenten brauchen einen Eintrag in der Richtlinie. |
| **Hop** | Ein Aufruf von einem Agenten zum nächsten (A2A, MCP über HTTP, `fetch` zu einem Host mit `auth`). Er trägt das Txn-Token; das Ziel prüft es und läuft für die Person. |
| **Richtlinie** | Die Datei des Identitätsdienstes mit den Agenten (SPIFFE-IDs oder Präfixe), die Txn-Tokens im Auftrag von Personen anfordern dürfen: `identity allow` / `identity deny`. |
| **Aufruferdatei** | Die Liste der SPIFFE-IDs, die einen Agenten aufrufen dürfen (`agent allow`, [Kapitel 13](13-cluster-einrichten.md#agenten-sich-gegenseitig-aufrufen-lassen)). Ein Txn-Token wird nur von einem Aufrufer in dieser Liste akzeptiert; Delegation fügt einer Aufrufkette eine Person hinzu, sie öffnet einem Agenten nie neue Aufrufer. |

Die Teile und wer wem vertraut:

```mermaid
flowchart LR
  person(["Person, z. B. Alice"])
  cli["ahornblatt login<br/>oder ein anderer Client"]
  entra["Entra ID oder Entra Local<br/>Aussteller und JWKS"]
  subgraph k8s ["Cluster: eine Vertrauensdomäne"]
    spire["SPIRE<br/>SVIDs für jede Workload"]
    bao["OpenBao Transit<br/>Signaturschlüssel"]
    ids["Identitätsdienst<br/>Namespace identity"]
    coord["Eingangsagent<br/>coordinator"]
    rev["nächster Agent<br/>reviewer"]
  end
  person -->|meldet sich an| cli
  cli -->|"Device-Code-Flow"| entra
  cli -->|"Bearer: Token der Person"| coord
  coord -->|"Tausch über mTLS"| ids
  ids -->|"prüft mit dem JWKS"| entra
  ids -->|"signiert, Anmeldung per JWT-SVID"| bao
  coord -->|"A2A über mTLS, Header Txn-Token"| rev
  rev -.->|"jwks.json, zwischengespeichert"| ids
  spire -.->|SVID| ids
  spire -.->|SVID| coord
  spire -.->|SVID| rev
```

- Der **Identitätsdienst** vertraut der Signatur von Entra (Schlüssel aus dem JWKS des Ausstellers) und seiner eigenen Richtlinie.
- **Agenten** vertrauen dem Identitätsdienst: Sie sprechen mit ihm über ihre SPIFFE-Identität und prüfen Txn-Tokens mit seinen Schlüsseln.
- **Der nächste Agent** vertraut dem vorherigen nur, wenn dessen SPIFFE-ID in seiner Aufruferdatei steht.
- **OpenBao** signiert nur für den Identitätsdienst: Seine Rolle ist an die SPIFFE-ID des Dienstes gebunden, und seine Richtlinie erlaubt nichts außer dem Signieren mit einem Schlüssel und dem Lesen der öffentlichen Schlüssel.

## Voraussetzungen

| Voraussetzung | So prüfst du sie |
|---|---|
| Ein Cluster mit SPIRE (Server, Agenten, spire-controller-manager), dem SPIFFE-CSI-Treiber und dem OIDC-Discovery-Provider ([Kapitel 13](13-cluster-einrichten.md#was-du-brauchst)) | `ahornblatt-k8-ops doctor`: alle Zeilen `ok` |
| OpenBao initialisiert und entsiegelt, `ahornblatt-k8-ops openbao setup` erledigt – und **nach jedem Update von `ahornblatt-k8-ops` mit einem Admin-Token erneut ausgeführt**, damit die eingeschränkte Richtlinie `ahornblatt-k8-ops` den Transit-Mount und die Rolle `ahornblatt-identity` abdeckt | `doctor`; `identity install` mit dem eingeschränkten Token scheitert sonst mit einem Berechtigungsfehler |
| Ein Identitätsanbieter: Entra ID oder Entra Local, mit den drei Anwendungsregistrierungen „ahornblatt identity API“, „ahornblatt CLI“ und „ahornblatt identity service“ ([Schritt 1](#1-die-anwendungen-registrieren)) | Die IDs gibt `examples/delegation/entra-local-apps.sh` aus, oder sie stehen im Azure-Portal |
| **Der Cluster erreicht den JWKS-Host des Ausstellers** aus einem Pod heraus: DNS löst ihn zu einer Adresse auf, die von den Pods aus erreichbar ist | Ein Probe-Pod (unten) bekommt das JWKS; siehe den Fallstrick [503 „the identity service is not available“](#503-the-identity-service-is-not-available) |
| Ein Image-Pull-Secret, falls das ahornblatt-Image aus einer Registry mit Anmeldung stammt | `kubectl get secret -n <namespace> <name>`; du übergibst es als `--pull-secret <namespace>/<name>` |
| Die Agenten sind für Agent-zu-Agent-Aufrufe mit SPIFFE eingerichtet ([Kapitel 13](13-cluster-einrichten.md#agenten-sich-gegenseitig-aufrufen-lassen)): `agent add`, `agent allow` und `agent_tools`-Einträge mit `auth.spiffe` am mTLS-Port | Ein Aufruf des Coordinators mit seinem Server-Token erreicht den Reviewer; `doctor` listet die Aufrufer |
| Das Modell-Backend ist von den Agenten aus erreichbar (z. B. `OLLAMA_HOST`) | `agent deploy` wartet auf `/health`; ein Testaufruf antwortet |

Um den JWKS-Host von innerhalb des Clusters zu prüfen, startest du einen kurzen Probe-Pod (die Adresse ist die `jwks_uri`, die das Skript ausgibt, oder die `/.well-known/openid-configuration` des Ausstellers nennt):

```sh
kubectl run jwks-probe --rm -i --restart=Never --image=curlimages/curl:8.11.1 -- \
  curl -sS -o /dev/null -w '%{http_code}\n' --max-time 10 <jwks_uri>
```

`200` ist gut. Ein Timeout bedeutet, dass die Adresse, die der Cluster für den Host auflöst, von den Pods aus nicht erreichbar ist. Die eigenen Egress-Regeln des Identitätsdienstes sind eine zusätzliche Grenze (siehe den Fallstrick).

## Schritt für Schritt: Einrichtung

Der gesamte Ablauf mit Entra Local steht auch in [`examples/delegation/`](../../examples/delegation/README.md). Die Werte unten sind die der Live-Prüfung; ersetze sie durch deine eigenen.

```mermaid
flowchart TD
  s1["1. Anwendungen registrieren"] --> s2["2. identity install --pull-secret"]
  s2 --> s3["3. identity status und doctor"]
  s3 --> s4["4. agent add und agent allow"]
  s4 --> s5["5. agent deploy --identity"]
  s5 --> s6["6. identity allow für den Eingangsagenten"]
  s6 --> s7["7. ahornblatt login"]
  s7 --> s8["8. den Eingangsagenten aufrufen"]
  s8 --> s9["9. in den Ereignissen prüfen"]
  s9 -- "etwas scheitert" --> fix["Fehlersuche und Fallstricke"]
```

### 1. Die Anwendungen registrieren

Mit Entra Local führst du das Skript aus (die Admin-API von Entra Local ist nicht authentifiziert, siehe [Entra Local und ein echtes Entra ID](#entra-local-und-ein-echtes-entra-id)):

```sh
cd examples/delegation
export ENTRA_URL=https://entra.example.com            # dein Entra Local (erforderlich; oder in .env eintragen)
export BAO_ADDR=http://127.0.0.1:8200 BAO_TOKEN=...   # optional: speichert das Geheimnis des Dienstes
./entra-local-apps.sh
```

`ENTRA_URL` kommt aus der Umgebung, sonst aus `.env` im Wurzelverzeichnis des Repositorys (Vorlage: `.env.example`); das Skript liest nur diese eine Zeile der Datei und bricht mit einer Meldung ab, wenn keine von beiden sie hat.

Es legt die drei Anwendungen nur an, wenn sie fehlen, gibt ihre IDs aus und dann einen Befehl `identity install` und einen Befehl `ahornblatt login` mit den eingesetzten Werten:

```text
ahornblatt identity API      <api id>  (api://ahornblatt-identity, scope access_as_user)
ahornblatt CLI               <cli id>
ahornblatt identity service  <service id>
```

Mit einem echten Entra ID registrierst du dieselben drei Anwendungen im Azure-Portal ([unten](#entra-local-und-ein-echtes-entra-id)). In jedem Fall gilt: **Gib beide Zielgruppen an: die Anwendungs-ID (eine GUID) der „ahornblatt identity API“ (die Tokens nach v2.0 in `aud` tragen) und ihre URI `api://…` (Tokens nach v1.0, der Token-Generator von Entra Local)**.

### 2. Den Identitätsdienst installieren

```sh
ahornblatt-k8-ops identity install --image registry.example.com/ahornblatt:<version> \
  --pull-secret default/registry \
  --tenant 11111111-1111-1111-1111-111111111111 \
  --issuer https://entra.example.com/11111111-1111-1111-1111-111111111111/v2.0 \
  --audience <api id> --audience api://ahornblatt-identity \
  --jwks-url <jwks_uri, das das Skript ausgibt>
```

Lass `--pull-secret` weg, wenn das Image öffentlich ist, und `--jwks-url` bei einem echten Entra ID (die Schlüssel kommen dann aus der OpenID-Discovery des Ausstellers). Der Befehl gibt eine Zeile je Objekt aus (`created`, `updated`, `unchanged`), wartet auf den Rollout und endet mit:

```text
identity service: ready, /health answers ok
mTLS endpoint https://ahornblatt-identity.identity.svc:8443 (agents: `ahornblatt-k8-ops agent deploy <agent> --identity`)
keys http://ahornblatt-identity.identity.svc:8080/api/identity/jwks.json
no agent may act on behalf of people yet: `ahornblatt-k8-ops identity allow <agent>`
```

Was er anlegt, steht unter [Im Cluster mit ahornblatt-k8-ops](#im-cluster-mit-ahornblatt-k8-ops).

### 3. Prüfen

```sh
ahornblatt-k8-ops identity status
ahornblatt-k8-ops doctor
```

`identity status` muss `installed, ready` melden, die SPIFFE-ID `spiffe://<Vertrauensdomäne>/ns/identity/sa/ahornblatt-identity` zeigen, die Einstellungen, die Richtlinie (bisher `0 caller(s)`) und `OpenBao role ahornblatt-identity: exists, policy ahornblatt-identity: exists, Transit key transit/keys/ahornblatt-identity: …`. `doctor` hat eine Zeile `identity service`.

### 4. Agenten anlegen und einander aufrufen lassen

```sh
ahornblatt-k8-ops agent add coordinator
ahornblatt-k8-ops agent add reviewer
ahornblatt-k8-ops agent allow reviewer --from coordinator
```

Die Spec des Coordinators ruft den Reviewer am mTLS-Port mit `auth.spiffe` auf, wie in [Kapitel 13](13-cluster-einrichten.md#durchgang-coordinator-ruft-reviewer-auf) ([`13-koordinator.json`](beispiele/13-koordinator.json)). Ohne `auth.spiffe` wird das Txn-Token nicht weitergegeben.

### 5. Die Agenten mit `--identity` ausrollen

Zuerst das Ziel, dann der Aufrufer:

```sh
ahornblatt-k8-ops agent deploy reviewer --image registry.example.com/ahornblatt:<version> \
  --spec docs/handbuch/beispiele/13-pruefer.json \
  --env OLLAMA_HOST=http://ollama.ollama.svc:11434 --identity --events
ahornblatt-k8-ops agent deploy coordinator --image registry.example.com/ahornblatt:<version> \
  --spec docs/handbuch/beispiele/13-koordinator.json \
  --env OLLAMA_HOST=http://ollama.ollama.svc:11434 --identity --events --host coordinator.example.com
```

`--identity` setzt `AHORNBLATT_IDENTITY_URL` und `AHORNBLATT_IDENTITY_SPIFFE_ID`; `--events` schreibt die Ereignisse ins Pod-Log für Schritt 9; `--host` legt einen Ingress für den Aufruf der Person an. `agent status coordinator` zeigt danach `identity: on (https://ahornblatt-identity.identity.svc:8443)`.

### 6. Den Eingangsagenten zulassen

```sh
ahornblatt-k8-ops identity allow coordinator
```

```text
identity service allows spiffe://agentswork.de/ns/coordinator/sa/coordinator to act on behalf of people (purposes: any): created
```

Nur der Eingangsagent braucht den Eintrag: `reviewer` prüft und erneuert nur. Die Änderung erreicht den laufenden Dienst nach etwa einer Minute (siehe [Die Richtlinie ändern](#die-richtlinie-ändern)).

### 7. Anmelden

```sh
ahornblatt login --authority https://entra.example.com \
  --tenant 11111111-1111-1111-1111-111111111111 \
  --client-id <cli id> --scope api://ahornblatt-identity/access_as_user
```

Er gibt eine Adresse und einen Code aus (`To sign in, open … in a browser and enter the code ….`); melde dich dort an, z. B. als `alice@entralocal.dev`. Am Ende steht `logged in as … at tenant …; tokens cached in …/login.json`. `ahornblatt login --status` zeigt, wer angemeldet ist und wie lange das Token gültig ist.

### 8. Den Eingangsagenten aufrufen

```sh
curl -sS https://coordinator.example.com/run \
  -H "Authorization: Bearer $(ahornblatt login --print-token)" \
  -H 'content-type: application/json' -d '{"input": "Prüfe: Der Himmel ist grün."}'
```

Ruf über den Ingress auf (oder von innerhalb des Clusters), **nicht über `kubectl proxy`**: Der Proxy des API-Servers entfernt den Header `Authorization` ([Fallstrick](#401-token-missing-or-wrong-über-kubectl-proxy)). Die Antwort ist das `{ "output": … }` des Coordinators.

### 9. Überprüfen

```sh
ahornblatt-k8-ops agent logs coordinator --events-only
ahornblatt-k8-ops agent logs reviewer --events-only
```

Schau dir die Zeilen `agent_starting` an:

- in `coordinator`: `on_behalf_of` mit Alices `oid` und einer `txn`, und kein `caller` (Alice hat mit ihrem eigenen Token aufgerufen);
- in `reviewer`: dasselbe `on_behalf_of` mit **derselben `txn`** und `caller` `spiffe://agentswork.de/ns/coordinator/sa/coordinator`.

```json
{"event":"agent_starting","input":"…","caller":"spiffe://agentswork.de/ns/coordinator/sa/coordinator","on_behalf_of":{"oid":"<alices oid>","txn":"<dieselbe in jedem Agenten>"}}
```

`name` und `upn` erscheinen nur, wenn das Token der Person sie trägt (ein echtes Entra ID tut das, Entra Local nicht). Gegenproben: Ohne Token antwortet der Aufruf mit `401`; nach `identity deny coordinator` (und einer Minute) bekommt Alices Aufruf `403` mit „delegation refused: …“ im Body.


## Der Ablauf zur Laufzeit

### Anmelden

```mermaid
sequenceDiagram
  participant person as Person
  participant cli as ahornblatt CLI
  participant entra as Entra
  participant cache as login.json
  person->>cli: ahornblatt login
  cli->>entra: POST …/oauth2/v2.0/devicecode, client_id, scope plus offline_access
  entra-->>cli: device code, user code, Verifizierungsadresse
  cli-->>person: Adresse öffnen und den Code eingeben
  person->>entra: meldet sich im Browser an
  loop jedes Intervall, bis angemeldet, abgelehnt oder abgelaufen
    cli->>entra: POST …/oauth2/v2.0/token mit dem Device Code
    entra-->>cli: authorization_pending oder slow_down
  end
  entra-->>cli: Access-Token und Refresh-Token
  cli->>cache: schreiben mit Modus 0600
  person->>cli: ahornblatt login --print-token
  alt mehr als 60 s übrig
    cli->>cache: lesen
  else weniger als 60 s übrig
    cli->>entra: POST …/token mit dem Refresh-Token
    entra-->>cli: neue Tokens, das Refresh-Token kann rotieren
    cli->>cache: schreiben
  end
  cli-->>person: das Access-Token auf stdout
```

### Der Eingang

```mermaid
sequenceDiagram
  participant client as Client
  participant coord as Eingangsagent
  participant ids as Identitätsdienst
  participant entra as Entra JWKS
  participant bao as OpenBao Transit
  client->>coord: POST /run, Authorization: Bearer Token der Person
  coord->>ids: GET /api/identity/config, einmal pro Prozess
  ids-->>coord: person_issuer
  Note over coord: iss ist person_issuer und sub ist keine SPIFFE-ID, also ein Token einer Person
  coord->>ids: POST /api/identity/token über mTLS mit der X.509-SVID des Agenten
  ids->>ids: Richtlinie: darf dieser Agent für Personen handeln?
  ids->>entra: Schlüssel, zwischengespeichert und bei unbekannter kid neu geholt
  ids->>ids: Signatur RS256, tid, iss, aud, exp, nbf, scp
  ids->>bao: transit/sign/ahornblatt-identity, Token aus der Anmeldung per JWT-SVID
  bao-->>ids: Signatur
  ids-->>coord: Txn-Token: sub = oid, txn, req_wl, exp in 15 min, chain_exp in 8 h
  coord->>coord: mit jwks.json prüfen, Lauf mit Benutzer = oid
  coord-->>client: Antwort
```

Der Agent entscheidet den Weg nur anhand ungeprüfter Angaben (Claims); der Identitätsdienst prüft das Token. Die Richtlinie wird zuerst gefragt: Ein Agent außerhalb wird abgelehnt, bevor das Token der Person überhaupt angesehen wird.

### Ein Hop

```mermaid
sequenceDiagram
  participant coord as coordinator
  participant rev as reviewer
  participant ids as Identitätsdienst
  coord->>rev: A2A über mTLS, Header Txn-Token
  rev->>rev: SPIFFE-ID des Aufrufers in der Aufruferdatei? sonst 403
  rev->>ids: GET /api/identity/jwks.json, einmal, zwischengespeichert
  rev->>rev: Signatur ES256, typ, aud = eigene Vertrauensdomäne, exp
  Note over rev: user = oid, on_behalf_of mit derselben txn, caller = die ID des coordinators
  opt das Token läuft innerhalb von 60 s vor einem ausgehenden Aufruf ab
    rev->>ids: POST /api/identity/token mit dem Txn-Token
    ids-->>rev: neues Txn-Token, dieselbe txn, exp durch chain_exp begrenzt
  end
  rev-->>coord: Antwort
```

Jede Workload der Vertrauensdomäne des Tokens darf erneuern; die Richtlinie wird nur am Eingang gefragt. Scheitert eine Erneuerung, scheitert der ausgehende Aufruf mit ihrem Grund.

### Was der Agent antwortet

Die Entscheidungen eines Agenten mit Identitätsdienst, in der Reihenfolge, in der der Code sie trifft:

```mermaid
flowchart TD
  req(["Anfrage"]) --> t0{"Header Txn-Token oder Ahornblatt-Grant, Agent ohne AHORNBLATT_IDENTITY_URL?"}
  t0 -- ja --> r401a["401: dieser Agent akzeptiert weder Txn-Token noch Grant"]
  t0 -- nein --> tg{"beide Header?"}
  tg -- ja --> r400["400: entweder ein Txn-Token oder ein Grant"]
  tg -- nein --> p0{"Bearer-JWT, dessen iss der person_issuer ist?"}
  p0 -- "Konfiguration nicht erreichbar" --> r503a["503: the identity service is not available"]
  p0 -- ja --> p1{"zusätzlich ein Header Txn-Token oder Grant?"}
  p1 -- ja --> r403a["403: accepted only from a caller with a SPIFFE identity"]
  p1 -- nein --> p2{"Tausch beim Identitätsdienst"}
  p2 -- "nicht erreichbar, 5xx dort, Schlüssel des Ausstellers oder OpenBao nicht erreichbar" --> r503b["503: the identity service is not available"]
  p2 -- "Token dort abgelehnt (401)" --> r401b["401: delegation refused: der Grund"]
  p2 -- "Agent nicht in der Richtlinie (403)" --> r403x["403: delegation refused: der Grund"]
  p2 -- "Txn-Token" --> okEntry(["läuft für die Person"])
  p0 -- nein --> w0{"SPIFFE-Aufrufer: mTLS-Zertifikat oder JWT-SVID?"}
  w0 -- "JWT-SVID nicht gültig" --> r401c["401: the JWT-SVID is not valid for this agent"]
  w0 -- "Workload API nicht erreichbar" --> r503c["503: the workload identity service is not available"]
  w0 -- ja --> w1{"in der Aufruferdatei?"}
  w1 -- nein --> r403b["403: authenticated but not allowed to call this agent"]
  w1 -- ja --> g0{"Header Ahornblatt-Grant?"}
  g0 -- ja --> g1{"Grant-Eintrag beim Identitätsdienst<br/>(Grant, Aufrufer als Auslöser, eigene Identität)"}
  g1 -- "nicht erreichbar, OpenBao oder Entra nicht erreichbar" --> r503g["503: the identity service is not available"]
  g1 -- "falscher Auslöser oder Agent, außerhalb der Grant-Richtlinie (403)" --> r403g["403: delegation refused: der Grund"]
  g1 -- "unbekannt, abgelaufen, widerrufen; Anmeldung abgelehnt (401)" --> r401g["401: delegation refused: der Grund"]
  g1 -- "Txn-Token" --> okGrant(["läuft für den Eigentümer des Grants"])
  g0 -- nein --> w2{"Header Txn-Token?"}
  w2 -- nein --> okCaller(["läuft für den zugeordneten Benutzer"])
  w2 -- ja --> w3{"Txn-Token prüfen"}
  w3 -- "Schlüssel nicht erreichbar" --> r503d["503: the identity service is not available"]
  w3 -- "ungültig" --> r401d["401: delegation refused: der Grund"]
  w3 -- gültig --> okHop(["läuft für die Person im Token"])
  w0 -- "kein SPIFFE-Zugang" --> n0{"Header Txn-Token oder Grant?"}
  n0 -- ja --> r403c["403: accepted only from a caller with a SPIFFE identity"]
  n0 -- nein --> n1{"gemeinsames Token oder Benutzer-Token?"}
  n1 -- nein --> r401e["401: token missing or wrong"]
  n1 -- ja --> okToken(["läuft ohne Delegation als"])
```

| Anfrage | Antwort |
|---|---|
| Token einer Person, vom Identitätsdienst akzeptiert | Der Lauf handelt für die Person |
| Token einer Person, vom Identitätsdienst abgelehnt (Signatur, Mandant, Zielgruppe, Scope, Ablauf) | `401` `delegation refused: the identity service refused the token (…): <Grund>` |
| Token einer Person, der Agent steht aber nicht in der Richtlinie des Identitätsdienstes | `403` `delegation refused: the identity service refused the token (403 Forbidden): <Grund>` |
| Token einer Person, Identitätsdienst oder Schlüssel des Ausstellers nicht erreichbar | `503` `the identity service is not available` |
| Ein JWT eines anderen Ausstellers (z. B. eines anderen Mandanten) | Nicht als Token einer Person erkannt: als JWT-SVID behandelt, `401` `the JWT-SVID is not valid for this agent` |
| `Txn-Token` von einem zugeordneten SPIFFE-Aufrufer, gültig | Der Lauf handelt für die Person im Token |
| `Txn-Token` manipuliert, abgelaufen, für eine andere Vertrauensdomäne, mit einem anderen Schlüssel signiert | `401` `delegation refused: Txn-Token …` |
| `Txn-Token` von einem Aufrufer ohne SPIFFE-Identität (gemeinsames Token, Benutzer-Token, anonym, Token einer Person) | `403` |
| `Txn-Token` von einer nicht zugeordneten SPIFFE-ID | `403` (wie ohne Token) |
| `Txn-Token` an einen Agenten ohne `AHORNBLATT_IDENTITY_URL` | `401` |
| `Ahornblatt-Grant` von einem zugeordneten SPIFFE-Aufrufer | siehe [Was ein Grant-Lauf als Antwort bekommt](#was-ein-grant-lauf-als-antwort-bekommt) |

Ein `403` der Richtlinie des Identitätsdienstes erreicht den Aufrufer als `403` beim Agenten (ein abgelehntes Token einer Person bleibt `401`); der Body nennt den Grund (`… may not request tokens on behalf of people`). `gw_`-Benutzer-Tokens ([Kapitel 9](09-betrieb.md)) funktionieren in Aufbauten ohne Entra weiter; sie erzeugen nie ein Txn-Token.

**Freigaben** eines delegierten Laufs gehören der Person: Der Coordinator kann keine Tool-Freigabe erteilen, nach der der Reviewer bei Anna fragt. Anna gibt die Freigabe mit ihrem eigenen Entra-Token bei `POST /approvals/{id}` des Agenten, der fragt.

## Wohin das Txn-Token geht

Das Token wird automatisch an interne ausgehende Aufrufe angehängt, und nur an Aufrufe, die eine Workload-Identität verwenden:

| Aufruf | Trägt das `Txn-Token`, wenn … |
|---|---|
| `agent_tools` über A2A | der entfernte Agent `auth.spiffe` hat |
| MCP-Server über HTTP (Streamable HTTP und HTTP+SSE) | der Server `auth.spiffe` hat |
| `fetch` | der Host einen Eintrag in `builtin_tools.fetch.auth` hat; nie zu anderen Hosts, und nach jeder Weiterleitung erneut geprüft |
| Lokale Sub-Agenten (`agent`- und `for_each`-Knoten, lokale `agent_tools`) | immer: sie laufen im selben Prozess und im selben Lauf |

Ein Aufruf an einen externen Host trägt es nie. Werkzeuge an der Grenze (Jira, Confluence, git) verwenden in Stufe 1 ihre eigenen Zugangsdaten. Das Txn-Token erreicht nie das Modell, die Logs oder die Ereignisse.

## Der Identitätsdienst

`ahornblatt identity serve` läuft einmal pro Vertrauensdomäne, als eigenes Deployment aus dem CLI-Image ([CLI-Referenz](referenz-cli.md#ahornblatt-identity-serve)). Er braucht eine Workload-Identität (`SPIFFE_ENDPOINT_SOCKET`) und bietet an:

| Endpunkt | Wer | Zweck |
|---|---|---|
| `POST /api/identity/token` | Workloads (mTLS-Port oder ein JWT-SVID für ihre SPIFFE-ID) | Eingang (Token einer Person), Grant-Läufe (eine Grant-ID und der Auslöser) und Erneuerung (ein Txn-Token) |
| `POST /api/identity/grants` | Personen (Entra-Access-Token als Bearer) | Grant anlegen (mit dem Refresh-Token einer eigenen Anmeldung); `201` mit dem Grant |
| `GET /api/identity/grants` | Personen | eigene Grants, nie ein Token |
| `DELETE /api/identity/grants/{id}` | Personen | eigenen Grant widerrufen: `204`; `404` für einen unbekannten Grant oder den einer anderen Person |
| `GET /api/identity/jwks.json` | öffentlich | die Schlüssel, die Txn-Tokens prüfen |
| `GET /api/identity/config` | öffentlich | `issuer`, `trust_domain`, `person_issuer` |
| `GET /health` | öffentlich | `ok` |

Der Signaturschlüssel bleibt in **OpenBao Transit** (ein Schlüssel `ecdsa-p256`); der Dienst meldet sich bei OpenBao mit seinem JWT-SVID an und hält den Schlüssel nie selbst. Seine Konfiguration:

```sh
AHORNBLATT_IDENTITY_TENANT=11111111-1111-1111-1111-111111111111
AHORNBLATT_IDENTITY_ISSUER=https://entra.example.com/11111111-1111-1111-1111-111111111111/v2.0
AHORNBLATT_IDENTITY_AUDIENCE=22222222-2222-2222-2222-222222222222,api://ahornblatt-identity   # Anwendungs-ID und URI der API, durch Komma getrennt
AHORNBLATT_IDENTITY_PUBLIC_URL=https://ahornblatt-identity.identity.svc:8443   # iss der Txn-Tokens
AHORNBLATT_IDENTITY_POLICY=/etc/ahornblatt/identity-policy.json
AHORNBLATT_IDENTITY_TRANSIT_KEY=ahornblatt-identity
AHORNBLATT_IDENTITY_OPENBAO_ADDR=https://openbao.openbao.svc:8200
AHORNBLATT_IDENTITY_OPENBAO_ROLE=ahornblatt-identity
```

Alle Variablen und ihre Standardwerte stehen in der [CLI-Referenz](referenz-cli.md#umgebungsvariablen).

### Die Richtlinie

Die Richtlinien-Datei legt fest, welche Agenten Txn-Tokens im Auftrag von Personen anfordern dürfen – die Agenten am Eingang. Sie wird beim Start gelesen und alle 2 Sekunden auf Änderungen geprüft; eine kaputte neue Datei lässt die alte gelten (das Log sagt `policy not reloaded, keeping the old one`).

```json
{ "callers": {
    "spiffe://agentswork.de/ns/coordinator/sa/coordinator": { "purposes": ["review"] },
    "spiffe://agentswork.de/ns/frontends/*": {}
} }
```

Der Abschnitt `grants` (optional) legt fest, welche Eingangsagenten mit Grants laufen dürfen, mit welchen Zwecken, und welche Workloads solche Läufe starten dürfen:

```json
{ "callers": { … },
  "grants": {
    "agents": { "spiffe://agentswork.de/ns/coordinator/sa/coordinator": { "purposes": ["review"] } },
    "triggers": ["spiffe://agentswork.de/ns/schedules/*"]
} }
```

Sie wird beim Anlegen eines Grants und bei jedem Lauf erneut geprüft, sodass ein entfernter Eintrag bestehende Grants sofort unwirksam macht. Jeder Zweck eines Grants muss in der Liste seines Agenten stehen (ohne Liste: jeder Zweck).

Eine genaue ID gewinnt gegen ein Präfix (`…/*`, ganze Pfadsegmente), das längste Präfix gegen kürzere. Ein Eintrag ohne `purposes` erlaubt jeden Zweck; mit einer Liste muss der verlangte Zweck darin stehen. Bei interaktiven Eingängen sendet ein Agent keinen Zweck, daher schränkt eine Liste in `callers` noch nichts ein; Grant-Läufe tragen die Zwecke des Grants. Ein Agent außerhalb der Richtlinie bekommt `403` vom Identitätsdienst, den der Eingangsagent als `403` weitergibt. Agenten weiter hinten in der Kette brauchen keinen Eintrag: Sie prüfen und erneuern nur. Details: [Konfigurationsreferenz](referenz-konfiguration.md#die-richtliniendatei-des-identitätsdienstes).

## Was Agenten brauchen

Ein Agent nimmt mit zwei Variablen an der Delegation teil, neben seinen SPIFFE-Einstellungen:

| Variable | Bedeutung |
|---|---|
| `AHORNBLATT_IDENTITY_URL` | Der Identitätsdienst. `https://` bedeutet mTLS mit der X.509-SVID des Agenten; `http://` bedeutet ein JWT-SVID als Bearer |
| `AHORNBLATT_IDENTITY_SPIFFE_ID` | Die SPIFFE-ID des Dienstes: wird über `https://` geprüft (Standard: jede ID der eigenen Vertrauensdomäne), die Zielgruppe des JWT-SVID über `http://` (dort Pflicht) |

`AHORNBLATT_IDENTITY_URL` braucht `AHORNBLATT_SPIFFE`: Ein Txn-Token wird nur von SPIFFE-Aufrufern akzeptiert, und der Agent spricht mit dem Identitätsdienst über seine eigene Identität. Ohne `AHORNBLATT_SPIFFE` scheitert der Start mit `AHORNBLATT_IDENTITY_URL needs AHORNBLATT_SPIFFE`, in `spec serve` wie in generierten Diensten.

```sh
AHORNBLATT_SPIFFE=1
AHORNBLATT_SPIFFE_USERS=/etc/ahornblatt/callers.json     # der Coordinator ist hier zugeordnet
AHORNBLATT_IDENTITY_URL=https://ahornblatt-identity.identity.svc:8443
AHORNBLATT_IDENTITY_SPIFFE_ID=spiffe://agentswork.de/ns/identity/sa/ahornblatt-identity
ahornblatt spec serve reviewer.json --addr 0.0.0.0:8080
```

## Im Cluster mit ahornblatt-k8-ops

`ahornblatt-k8-ops` ([Kapitel 13](13-cluster-einrichten.md)) richtet all das ein, wie in den [Schritten oben](#schritt-für-schritt-einrichtung). `identity install` legt wiederholbar an:

| Wo | Was |
|---|---|
| Namespace `identity` | eingeschränkter Pod Security Standard, Label `ahornblatt.io/component=identity` (er ist kein Agent) |
| SPIRE | `ClusterSPIFFEID ahornblatt-identity`: der Dienst ist `spiffe://<Vertrauensdomäne>/ns/identity/sa/ahornblatt-identity` |
| Service-Account `ahornblatt-identity` | mit `--pull-secret <namespace>/<name>` wird das Secret in den Namespace `identity` kopiert und angehängt; ein gleiches Secret, das dort schon liegt (z. B. von Kyverno geklont), bleibt unberührt |
| Deployment und Service `ahornblatt-identity` | das CLI-Image mit `ahornblatt identity serve`, HTTP-Port 8080 (Health, Schlüssel, Konfiguration) und mTLS-Port 8443; jede Einstellung als Variable `AHORNBLATT_IDENTITY_*` |
| ConfigMap `ahornblatt-identity-policy` | die Richtlinie (`policy.json`), als Verzeichnis eingehängt und nicht Teil des Pod-Hashs: eine Änderung wirkt ohne Neustart, sobald der Kubelet sie synchronisiert hat (etwa 60–90 s) |
| NetworkPolicies | `ahornblatt-identity-ingress`: der mTLS-Port nur von Namespaces mit dem Label `ahornblatt.io/agent`, der HTTP-Port von überall; `ahornblatt-egress`: DNS, OpenBao und der Schlüssel-Host (`--jwks-url`, sonst der Aussteller) – ein externer Host-Name nur per Port, zu allen Adressen außerhalb der Cluster-Bereiche (`--cluster-cidr`) |
| OpenBao | der Mount `transit/`, der Schlüssel `ahornblatt-identity` (`ecdsa-p256`, `--transit-key`; wird angelegt, wenn er fehlt, nie ersetzt oder rotiert), eine Richtlinie, die nur damit signieren und seine öffentlichen Schlüssel lesen darf, und eine JWT-Rolle, die an die SPIFFE-ID des Dienstes gebunden ist |

Seine Optionen: `--tenant`, `--issuer`, `--audience` (wiederholbar), `--image` (Pflicht), `--pull-secret`, `--jwks-url` (Standard: die OpenID-Discovery des Ausstellers), `--scope` (Standard `access_as_user`), `--public-url` (`iss` der Txn-Tokens; Standard: die mTLS-URL im Cluster), `--policy <file>` (ersetzt die Richtlinie; ohne sie bleibt die Richtlinie erhalten), `--transit-key`, `--port`, `--mtls-port`, `--cluster-cidr`, `--egress-dns-namespace`, `--egress-dns-selector`, `--timeout` ([CLI-Referenz](referenz-cli.md)).

`agent deploy --identity` setzt `AHORNBLATT_IDENTITY_URL` (`https://ahornblatt-identity.identity.svc:8443`) und `AHORNBLATT_IDENTITY_SPIFFE_ID`; er bricht ab, wenn der Identitätsdienst nicht installiert ist, und `--env` darf keine der beiden Variablen setzen. Ein ausgerollter Agent läuft immer mit SPIFFE, sodass die Regel „`AHORNBLATT_IDENTITY_URL` braucht `AHORNBLATT_SPIFFE`“ von selbst gilt. Mit `--egress` ist der Identitätsdienst ein erlaubtes Ziel. `agent status` zeigt `identity: on (<url>)`; `agent check` und `doctor` melden, wenn ein Agent den Dienst nutzt und er fehlt oder nicht bereit ist.

`identity allow <agent> [--purpose <p>]…` trägt den Agenten in die Richtlinie des Dienstes ein (ohne `--purpose`: jeder Zweck; der Agent muss existieren), `identity deny <agent>` nimmt ihn heraus (auch die Einträge eines Agenten, der nicht mehr existiert).

## Auf der Kommandozeile anmelden: `ahornblatt login`

```sh
ahornblatt login --authority https://entra.example.com \
  --tenant 11111111-1111-1111-1111-111111111111 \
  --client-id <Anwendungs-ID der ahornblatt CLI> --scope api://ahornblatt-identity/access_as_user
```

`ahornblatt login` nutzt den Device-Code-Flow: Er gibt eine Adresse und einen Code aus, du meldest dich im Browser an, und er wartet, bis die Anmeldung abgeschlossen ist (oder der Code abläuft). Die Tokens – das Access-Token und, weil `offline_access` immer angefordert wird, ein Refresh-Token – werden in `<Konfigurationsverzeichnis>/login.json` mit Modus 0600 zwischengespeichert (Konfigurationsverzeichnis: `--config-dir`, `AHORNBLATT_CONFIG_DIR`, `$XDG_CONFIG_HOME/ahornblatt`, `~/.config/ahornblatt`). Die Einstellungen kommen aus den Flags, sonst aus `AHORNBLATT_LOGIN_TENANT`, `AHORNBLATT_LOGIN_AUTHORITY`, `AHORNBLATT_LOGIN_CLIENT_ID`, `AHORNBLATT_LOGIN_SCOPE`, sonst aus der letzten Anmeldung; der Aussteller ist standardmäßig `https://login.microsoftonline.com`. Die Endpunkte sind `<authority>/<tenant>/oauth2/v2.0/devicecode` und `…/token`.

| Befehl | Was er tut |
|---|---|
| `ahornblatt login --status` | wer angemeldet ist (Name, UPN, `oid`), der Mandant, wie lange das Access-Token gilt, ob ein Refresh-Token vorhanden ist; Exit-Code 1, wenn niemand angemeldet ist |
| `ahornblatt login --print-token` | nur das Access-Token auf stdout, vorher erneuert, wenn weniger als eine Minute übrig ist |
| `ahornblatt logout` | entfernt den Zwischenspeicher |

Kein Befehl der CLI ruft einen Agenten auf; du übergibst das Token also selbst, wie in [Schritt 8](#8-den-eingangsagenten-aufrufen).


## Unbeaufsichtigte Läufe: Grants und Zeitpläne

Ein Zeitplan lässt einen Agenten nachts oder jeden Morgen laufen, wenn niemand angemeldet ist. Um im Auftrag von Anna zu handeln, braucht er ihre Erlaubnis im Voraus: einen **Grant**. Anna legt ihn einmal an; der Zeitplan schickt danach nur die ID des Grants (`Ahornblatt-Grant: grt_…`), und der Identitätsdienst macht daraus ein Txn-Token für Anna – bei jedem Lauf wird erneut geprüft, dass Anna noch aktiv ist und noch zustimmt.

| Ein Grant enthält | Bedeutung |
|---|---|
| `id` | `grt_` und 32 Hex-Ziffern |
| `owner` | die `oid` von Anna, mit `name` und `upn`, wenn bekannt |
| `agent` | die SPIFFE-ID des Eingangsagenten, mit dem die Läufe beginnen |
| `trigger` | die SPIFFE-ID der Workload, die Läufe starten darf, z. B. `spiffe://<td>/ns/schedules/sa/morning` |
| `purposes` | wofür die Läufe sind; sie werden zum `purp` des Txn-Tokens |
| `valid_until` | Standard 30 Tage, höchstens 90 |
| `max_run` | wie lange ein Lauf dauern darf, Standard 4 h (höchstens die 8 h des Dienstes); er wird zum `chain_exp` der Kette |
| `created`, `last_used` | Unix-Sekunden |

Das Refresh-Token wird getrennt vom Grant gehalten und verlässt den Identitätsdienst nie.

### Ein unbeaufsichtigter Lauf

```mermaid
sequenceDiagram
  autonumber
  participant cron as CronJob morning<br/>(Namespace schedules)
  participant coord as coordinator
  participant ids as Identitätsdienst
  participant bao as OpenBao KV
  participant entra as Entra
  participant rev as reviewer
  cron->>coord: POST /run über mTLS (eigene SVID)<br/>Ahornblatt-Grant: grt_…
  coord->>coord: Aufruferdatei: morning ist ein Aufrufer
  coord->>ids: POST /api/identity/token über mTLS<br/>Grant-ID, trigger = SPIFFE-ID von morning
  ids->>bao: identity/grants/grt_… und das Refresh-Token lesen
  ids->>ids: Agent = coordinator? Auslöser = morning?<br/>Richtlinie grants? noch gültig?
  ids->>entra: Refresh-Token einlösen (Person noch aktiv?)
  entra-->>ids: Access-Token für Anna und ein rotiertes Refresh-Token
  ids->>bao: rotiertes Token und last_used speichern
  ids-->>coord: Txn-Token: sub = Anna, azd.grant, purp, chain_exp = jetzt + max_run
  coord->>rev: A2A über mTLS, Header Txn-Token
  rev-->>coord: Ergebnis (der Lauf gehört Anna, dieselbe txn)
  coord-->>cron: Ausgabe
```

Der Identitätsdienst protokolliert jede Nutzung in einer Zeile:
`ahornblatt identity: grant grt_… used: oid=… trigger=spiffe://…/sa/morning agent=spiffe://…/sa/coordinator txn=…`.
`agent_starting` nennt den Grant in `on_behalf_of.grant` (und der Agenten-Span in `ahornblatt.grant`), sodass sich ein Lauf auf einem Grant von einem interaktiven unterscheiden lässt.

### Schritt für Schritt

1. **Grants im Identitätsdienst aktivieren.** Grants brauchen den öffentlichen Client, dessen Refresh-Tokens sie halten – „ahornblatt CLI“, derselbe wie bei `ahornblatt login`:

   ```sh
   ahornblatt-k8-ops identity install … --grant-client-id <cli id>
   ```

   Der Dienst bekommt `AHORNBLATT_IDENTITY_GRANT_CLIENT_ID` und den KV-Mount; seine OpenBao-Richtlinie darf genau `<kv>/identity/grants/` und `<kv>/identity/grant-tokens/` verwenden. Führe `openbao setup` nach einem Update von `ahornblatt-k8-ops` mit einem Admin-Token erneut aus, damit seine eigene Richtlinie Grants für `identity grants` lesen kann.

2. **Den Eingangsagenten und den Auslöser** im Abschnitt `grants` der Richtlinie zulassen:

   ```sh
   ahornblatt-k8-ops identity allow coordinator --grants --purpose review
   ahornblatt-k8-ops identity allow --trigger morning      # spiffe://<td>/ns/schedules/sa/morning
   ```

3. **Anna legt den Grant an.** Sie ist angemeldet (`ahornblatt login --identity-url https://identity.example.org`, die öffentliche URL des Identitätsdienstes):

   ```sh
   ahornblatt identity grant create \
     --agent spiffe://agentswork.de/ns/coordinator/sa/coordinator \
     --trigger spiffe://agentswork.de/ns/schedules/sa/morning \
     --purpose review --valid 30d --max-run 4h
   ```

   Der Befehl verlangt eine **zweite Anmeldung per Device-Code**: Der Grant bekommt eine eigene Token-Familie mit `offline_access`, getrennt vom Anmeldungs-Zwischenspeicher. Die CLI schickt dieses Refresh-Token einmal an den Identitätsdienst (mit Annas Access-Token als Autorisierung) und behält keine Kopie; der Dienst löst es einmal ein, um zu prüfen, dass es Anna gehört, und lehnt einen Grant außerhalb der Richtlinie ab.

   ```text
   grant grt_5f0c… created
     agent:     spiffe://agentswork.de/ns/coordinator/sa/coordinator
     trigger:   spiffe://agentswork.de/ns/schedules/sa/morning
     purposes:  review
     valid to:  2026-12-16 08:12 UTC
     max run:   4 h
   ```

4. **Den Zeitplan anlegen:**

   ```sh
   ahornblatt-k8-ops schedule add morning --agent coordinator --grant grt_5f0c… \
     --cron "0 7 * * 1-5" --input "Fasse die Nacht zusammen." \
     --image registry.example.org/ahornblatt:latest --pull-secret default/registry
   ```

   Er legt den Namespace `schedules` (eingeschränkt), den Service-Account `morning` mit einer eigenen `ClusterSPIFFEID` (`spiffe://<td>/ns/schedules/sa/morning`), eine NetworkPolicy, die den Pods nur DNS und den mTLS-Port des Agenten erlaubt, und den CronJob an, der `ahornblatt call https://coordinator.coordinator.svc:8443/run --spiffe-id <coordinator> --grant grt_… --input …` ausführt, mit dem SPIFFE-CSI-Volume. Der Coordinator lässt `morning` als Aufrufer zu (Aufruferdatei und NetworkPolicy seines mTLS-Ports), so wie `agent allow` es tut. Die Ausgabe nennt, was der Identitätsdienst in seiner Richtlinie noch fehlt.

5. **Ausprobieren**, ohne auf die Cron-Zeile zu warten, und beobachten:

   ```sh
   ahornblatt-k8-ops schedule run-now morning
   kubectl -n schedules logs job/morning-manual-<n>
   kubectl -n identity logs deploy/ahornblatt-identity | grep "grant grt_5f0c"
   ```

6. **Verwalten:** `ahornblatt identity grant list` und `ahornblatt identity grant revoke grt_…` (Anna, ihre eigenen Grants); `ahornblatt-k8-ops identity grants [--revoke grt_…]` (Admins, alle Grants, nie ein Token); `ahornblatt-k8-ops schedule list | remove <name>`.

### Was ein Grant-Lauf als Antwort bekommt

| Lage | Antwort am Agenten |
|---|---|
| Der Auslöser gehört zum Grant, der Agent zum Grant, beide stehen in der Richtlinie, der Grant ist gültig, Anna ist aktiv | Der Lauf handelt für Anna |
| Ein anderer Auslöser (auch einer aus der Aufruferdatei), ein anderer Agent oder ein Agent oder Zweck außerhalb von `grants` in der Richtlinie | `403` `delegation refused: …` |
| Unbekannter, abgelaufener oder widerrufener Grant; das Refresh-Token wird abgelehnt (Person deaktiviert, Zustimmung widerrufen) | `401` `delegation refused: …` |
| Identitätsdienst, OpenBao oder Entra nicht erreichbar | `503` `the identity service is not available` |
| `Ahornblatt-Grant` von einem Aufrufer ohne SPIFFE-Identität (gemeinsames Token, Benutzer-Token, Token einer Person) | `403` |
| `Ahornblatt-Grant` von einer nicht zugeordneten SPIFFE-ID | `403` (nicht in der Aufruferdatei) |
| `Ahornblatt-Grant` und `Txn-Token` zusammen | `400` |
| `Ahornblatt-Grant` an einen Agenten ohne `AHORNBLATT_IDENTITY_URL` | `401` |

`ahornblatt call` endet mit 0, wenn der Lauf geantwortet hat, mit 3, wenn er abgelehnt wurde (`401`/`403`), und mit 1 bei allem anderen. So zeigt ein fehlgeschlagener CronJob-Lauf sich in `schedule list` und `kubectl get jobs`.

### Wo Grants gespeichert werden

| Pfad in OpenBao KV v2 (`--kv-mount`, Standard `kv`) | Inhalt | Wer |
|---|---|---|
| `kv/identity/grants/<id>` | die Metadaten des Grants (die Tabelle oben) | der Identitätsdienst schreibt; Admins lesen mit `identity grants` |
| `kv/identity/grant-tokens/<id>` | `refresh_token`, bei jedem Lauf rotiert | nur der Identitätsdienst liest und schreibt; `revoke` löscht es |

Es gibt keine Datenbank. Widerrufen löscht zuerst das Token, dann die Metadaten; ein Grant ohne Token kann nicht mehr laufen.

### Lange Läufe

Das Txn-Token eines Laufs lebt 15 Minuten und wird von jedem Hop still erneuert, wie bei interaktiven Läufen. Die Erneuerung behält `azd.grant`, `purp` und `chain_exp`: Keine Erneuerung geht über das `max_run` des Grants hinaus, gezählt ab dem Start des Laufs.

## Betrieb

### Die Richtlinie ändern

`identity allow` und `identity deny` bearbeiten die ConfigMap `ahornblatt-identity-policy`; `identity install --policy <file>` ersetzt sie. Der Dienst braucht keinen Neustart, aber **Kubernetes aktualisiert eine eingehängte ConfigMap erst beim nächsten Sync des Kubelets, etwa 60–90 Sekunden später**; der Dienst liest die Datei dann innerhalb von 2 Sekunden und protokolliert `policy … reloaded`. Der Befehl sagt das: `ConfigMap identity/ahornblatt-identity-policy: updated (Kubernetes passes it to the pod within about a minute or two; the service then reads it again)`. Bis dahin gilt die alte Richtlinie: Ein `deny` stoppt den nächsten Aufruf nicht sofort. `identity status` zeigt die Richtlinie in der ConfigMap, nicht die, die der Pod bereits geladen hat.

Ein `deny` stoppt nur neue Eingänge. Bereits ausgestellte Txn-Tokens bleiben bis zu ihrem Ablauf gültig, und die Agenten einer laufenden Kette können sie bis `chain_exp` erneuern.

### Den Signaturschlüssel rotieren

`ahornblatt-k8-ops` legt den Transit-Schlüssel an und rotiert ihn nie. Zum Rotieren verwendest du OpenBao mit einem Admin-Token (die eigene Richtlinie des Dienstes darf nur signieren und lesen):

```sh
bao write -f transit/keys/ahornblatt-identity/rotate
```

Dann passiert Folgendes:

- Der Dienst liest die Versionen des Schlüssels innerhalb einer Minute neu und signiert neue Txn-Tokens mit der neuesten Version (`kid` `ahornblatt-identity-v<version>`).
- `jwks.json` listet jede Version, die Transit noch hat, sodass Tokens mit der alten Version bis zu ihrem Ablauf gültig bleiben (Rotation mit Überlappung).
- Agenten holen die Schlüssel neu, wenn ein Token eine `kid` nennt, die sie nicht kennen (höchstens alle 10 Sekunden).
- Wenn du alte Versionen in Transit entfernst, bekommen Tokens, die mit ihnen signiert wurden, am nächsten Hop `401`; warte mindestens die längste Kette ab (`chain_exp`, 8 Stunden), bevor du das tust.

### Deinstallieren und aufräumen

```sh
ahornblatt-k8-ops identity uninstall            # fragt nach; --yes überspringt die Frage
```

Er entfernt den Namespace `identity` (Deployment, Service, Richtlinie, NetworkPolicies), die `ClusterSPIFFEID` und die OpenBao-Rolle und -Richtlinie `ahornblatt-identity`. **Der Transit-Schlüssel bleibt**, sodass eine spätere `identity install` mit demselben Schlüssel signiert; `--delete-key` löscht ihn ebenfalls, danach können die damit signierten Tokens nicht mehr geprüft werden. Er warnt vor Agenten, die noch mit `--identity` ausgerollt sind: Rolle sie ohne `--identity` neu aus, sonst bekommen Tokens von Personen `503`. Eine NetworkPolicy, die du von Hand für den Schlüssel-Host angelegt hast ([unten](#503-the-identity-service-is-not-available)), entfernst du zusammen mit dem Namespace – sie liegt dort – und den CoreDNS-Eintrag in `kube-system` von Hand. `ahornblatt logout` entfernt die zwischengespeicherten Tokens einer Person.

## Fehlersuche und Fallstricke

Gefunden in der Live-Prüfung vom 16.11.2026 (k3s, Entra Local hinter dem eigenen Ingress des Clusters).

### 503 "the identity service is not available"

**Symptom.** Der Aufruf der Person bekommt `503` mit `{"error": "the identity service is not available"}`; das Log des Identitätsdienstes (`kubectl -n identity logs deploy/ahornblatt-identity`) zeigt `error sending request for url (…/keys)`.

**Ursache.** Der Identitätsdienst kann die Schlüssel des Ausstellers nicht abrufen. In der Live-Prüfung löste sich der Host des Ausstellers auch im Cluster zu seiner öffentlichen IP auf, die von den Pods aus nicht erreichbar ist (kein Hairpin-NAT am Router).

**Abhilfe.** Geteiltes DNS im Cluster: Lass das DNS des Clusters den Host mit einer von innen erreichbaren Adresse beantworten, z. B. der internen Adresse des Ingress. Bei k3s fügst du einen Server-Block in die ConfigMap `coredns-custom` in `kube-system` ein:

```yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: coredns-custom
  namespace: kube-system
data:
  entra.server: |
    entra.example.com:53 {
      hosts {
        <interne Adresse des Ingress> entra.example.com
        fallthrough
      }
    }
```

Statt `hosts` leitet `forward . <interner DNS-Server>` den Namen an einen DNS-Server weiter, der die interne Adresse kennt. Starte CoreDNS neu, wenn es die Änderung nicht übernimmt (`kubectl -n kube-system rollout restart deployment coredns`), und prüfe dann mit dem Probe-Pod aus den [Voraussetzungen](#voraussetzungen).

**Und die Egress-Regel.** Wird der Host vom eigenen Ingress des Clusters ausgeliefert (seine LoadBalancer-IP oder sein Service), enden die Pakete bei den Pods des Ingress-Controllers: Verkehr zu einer LoadBalancer-IP wird im Cluster zu einem Pod umgeleitet. Diese Pods liegen in den Cluster-Bereichen, die `ahornblatt-egress` des Identitätsdienstes für einen externen Namen ausschließt. `identity install` behandelt das selbst: Er löst den Schlüssel-Host auf (den Host von `--jwks-url`, sonst den von `--issuer`), und liegt eine Adresse auf der LoadBalancer-IP oder einer externen IP eines Service im Cluster, erlaubt die Richtlinie zusätzlich die Pods dieses Service (seinen Selektor, seinen Namespace und die Pod-Ports hinter Port 443; ein benannter Zielport wird über die Deployments aufgelöst, die der Service auswählt), neben der Regel für externe Adressen. Die Ausgabe der Installation sagt es:

```text
egress: entra.example.com resolves to the LoadBalancer of kube-system/traefik; allowing its pods (port 8443)
```

Der Host wird von dem Rechner aufgelöst, auf dem `ahornblatt-k8-ops` läuft; er muss also dieselbe Adresse sehen wie der Cluster (das geteilte DNS oben). `agent deploy --egress` tut dasselbe für die Hosts von `fetch`, MCP-Servern und Modellen. Kann die Installation die Adresse nicht kennen (sie löst auf deinem Rechner anders auf, oder der Service hat keinen Selektor), bleibt die manuelle Richtlinie als Rückfall; NetworkPolicies addieren sich, daher erweitert sie `ahornblatt-egress`, ohne es zu verändern:

```yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: identity-to-ingress
  namespace: identity
spec:
  podSelector:
    matchLabels:
      ahornblatt.io/agent: ahornblatt-identity
  policyTypes: ["Egress"]
  egress:
    - to:
        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: kube-system
          podSelector:
            matchLabels:
              app.kubernetes.io/name: traefik
      ports:
        - protocol: TCP
          port: 8443
```

`identity install` richtet den DNS-Eintrag nicht ein.

### Das Image lässt sich nicht ziehen

**Symptom.** `identity install` wartet und meldet `ImagePullBackOff` oder `ErrImagePull`.
**Ursache.** Die Registry verlangt Zugangsdaten. **Abhilfe.** `identity install --pull-secret <namespace>/<name>`: Das Secret wird in den Namespace `identity` kopiert und an den Service-Account angehängt. Klont Kyverno (oder ein ähnliches Werkzeug) Pull-Secrets bereits in jeden Namespace, bleibt ein gleiches vorhandenes Secret unberührt, sodass beide nicht darum konkurrieren.

### 401 "token missing or wrong" über `kubectl proxy`

**Symptom.** Ein Aufruf mit dem Token der Person über `kubectl proxy` oder den Service-Proxy des API-Servers (`/api/v1/namespaces/…/services/…/proxy/…`) bekommt `401` `token missing or wrong`, obwohl `/health` funktioniert. **Ursache.** Der API-Server entfernt den Header `Authorization`, bevor er die Anfrage weiterleitet. **Abhilfe.** Ruf über einen Ingress auf (`agent deploy --host`) oder von innerhalb des Clusters, z. B. aus einem Probe-Pod.

### 401 wegen der Zielgruppe

**Symptom.** `401` `delegation refused: … access token is for another audience`. **Ursache.** Der Identitätsdienst vergleicht `aud` mit den Werten von `--audience`. Access-Tokens nach v2.0 tragen die **Anwendungs-ID (GUID)** der „ahornblatt identity API“ in `aud`; Tokens nach v1.0 und der Token-Generator von Entra Local verwenden `api://ahornblatt-identity`. **Abhilfe.** Gib beide an: `--audience <GUID> --audience api://ahornblatt-identity` (ein Token wird akzeptiert, wenn sein `aud` eines davon ist), und hol das Token mit `ahornblatt login` (Scope `api://ahornblatt-identity/access_as_user`).

### `invalid_grant` beim Erneuern des Tokens

**Symptom.** `ahornblatt login --print-token` scheitert mit `the refresh was refused (HTTP 400): invalid_grant …; run ahornblatt login again`. **Ursache.** Refresh-Tokens rotieren: Jede Erneuerung liefert ein neues und kann das alte ungültig machen. Ein kopierter Zwischenspeicher (ein anderer Rechner, ein altes Backup) enthält ein verbrauchtes Refresh-Token. **Abhilfe.** Führe `ahornblatt login` erneut aus; teile `login.json` nicht.

### Der Name fehlt in den Ereignissen

**Symptom.** `on_behalf_of` hat `oid` und `txn`, aber kein `name` oder `upn`; `ahornblatt login` sagt `logged in as oid …`. **Ursache.** Die Access-Tokens von Entra Local tragen weder `name`, `upn` noch `preferred_username`; die eines echten Entra ID tun es. **Abhilfe.** Nicht nötig: Die `oid` ist die Identität der Person.

### Die Richtlinie verweigert: der Agent antwortet mit 403

**Ursache.** Der Identitätsdienst antwortet einem Agenten außerhalb seiner Richtlinie mit `403`; der Agent gibt das als `403` weiter, während ein abgelehntes Token einer Person `401` bleibt (siehe [Was der Agent antwortet](#was-der-agent-antwortet)). Der Body nennt den Grund: `delegation refused: the identity service refused the token (403 Forbidden): spiffe://… may not request tokens on behalf of people`. **Abhilfe.** `identity allow <agent>` und eine Minute warten.

### Eine geänderte Richtlinie greift nicht sofort

**Ursache.** Der Kubelet synchronisiert eine geänderte ConfigMap erst nach etwa 60–90 Sekunden in den Pod. **Abhilfe.** Warten; siehe [Die Richtlinie ändern](#die-richtlinie-ändern).


## Entra Local und ein echtes Entra ID

Die Live-Prüfung nutzt Entra Local, ein Emulator eines Ausschnitts von Entra ID. Er unterstützt den Autorisierungscode-Flow mit PKCE, Client Credentials, Refresh-Tokens und den Device-Code-Flow, mit RS256-Tokens und einem JWKS – alles, was Stufe 1 braucht.

Er unterstützt **nicht**:

- **On-Behalf-Of (OBO).** Annas Token gegen ein Token einer anderen, von Entra geschützten API zu tauschen, ist Stufe 2 und wird gegen ein echtes Entra ID geprüft.
- **Föderierte Anmeldedaten (`client_assertion`).** Der Identitätsdienst kann sich nicht mit seinem JWT-SVID bei Entra ausweisen; wo er ein vertraulicher Client sein muss (ADR-0125, vorgeschlagen), verwendet er ein Client-Secret. Grants brauchen das nicht: Der Dienst löst ihre Refresh-Tokens als öffentlicher Client „ahornblatt CLI“ ein.

**Sicherheit:** Die Admin-API von Entra Local (`/admin/…`) ist nicht authentifiziert: Wer sie erreicht, kann Anwendungen und Tokens anlegen. Verwende Entra Local nur für interne Tests, und **lass den Ingress `/admin` nicht nach außen**: Blockiere diesen Pfad am Ingress, oder registriere die Anwendungen über ein `kubectl port-forward` und stelle nur die Token- und Discovery-Endpunkte bereit.

| | Entra Local | Echtes Entra ID |
|---|---|---|
| Anwendungen | `examples/delegation/entra-local-apps.sh` | Azure-Portal oder `az ad app create` ([Schritte](../../examples/delegation/README.md#with-a-real-entra-id)) |
| `--issuer` | wie vom Skript ausgegeben, `https://<entra local>/<tenant>/v2.0` | `https://login.microsoftonline.com/<tenant>/v2.0` (im Manifest der API `accessTokenAcceptedVersion` auf 2 setzen, sonst sind die Tokens v1.0 mit einem anderen Aussteller) |
| `--audience` | beide: die Anwendungs-ID der „ahornblatt identity API“ und `api://ahornblatt-identity` | ebenso: v2.0-Tokens tragen die Anwendungs-ID in `aud`, v1.0-Tokens die URI |
| `--jwks-url` | wie vom Skript ausgegeben | weglassen: die Schlüssel kommen aus der OpenID-Discovery des Ausstellers |
| `ahornblatt login --authority` | die Adresse von Entra Local | weglassen (Standard `https://login.microsoftonline.com`) |
| `name`, `upn` in den Ereignissen | fehlen | vorhanden |

Die drei Anwendungen sind die **ahornblatt identity API** (stellt den Scope `access_as_user` bereit; die Zielgruppe der Tokens von Personen), die **ahornblatt CLI** (ein öffentlicher Client mit Device-Code-Flow) und der **ahornblatt identity service** (ein vertraulicher Client, nur für den Zustimmungsfluss von ADR-0125 nötig; Grants nutzen den öffentlichen Client „ahornblatt CLI“). Für ein echtes Entra ID ist der Schlüssel-Host `login.microsoftonline.com`: Der Egress des Identitätsdienstes erlaubt dafür Port 443 zu allen Adressen außerhalb des Clusters, weil eine NetworkPolicy keine Host-Namen abgleichen kann.

## Grenzen dieser Stufe

- Noch kein Tausch an der Grenze: Die eingebauten Tools für Jira, Confluence und git verwenden die eigenen Zugangsdaten des Agenten, nicht die der Person (Stufe 2).
- Grants werden nur auf der Kommandozeile angelegt; eine Zustimmung über den Identitätsdienst als vertraulichen Client ist [ADR-0125](../adr/0125-grant-consent-through-the-identity-service.md) (vorgeschlagen). AgentWeaver-Zeitpläne nutzen Grants noch nicht.
- Keine Angabe `"delegation": { "required": true }` in der Spec und noch kein `requires_delegation` an Tools: Delegation ist optional.
- Interaktive Eingänge senden keinen Zweck, daher schränken `purposes` in `callers` noch nichts ein; Grant-Läufe werden durch `grants.agents` eingeschränkt.
- Ein widerrufener Grant oder eine deaktivierte Person stoppt den nächsten Lauf, nicht einen laufenden: Dessen Txn-Token lebt bis zum Ende seiner Kette (höchstens `max_run`).
- Die Aufruferdatei entscheidet, wer ein Txn-Token weitergeben darf; es gibt keine separate Liste von Agenten, die delegieren dürfen.
- `identity install` richtet kein geteiltes DNS für den Schlüssel-Host ein; es öffnet aber den Egress zum eigenen Ingress des Clusters, wenn der Host dorthin auflöst ([Fallstrick](#503-the-identity-service-is-not-available)).
- Ein `deny` widerruft bereits ausgestellte Txn-Tokens nicht; sie laufen mit ihrer Kette ab.

Zu den Interna (das Crate `ahornblatt-identity`, die Eingangs- und Hop-Logik in `ahornblatt-server`, die Weitergabe) siehe [Entwicklerhandbuch Kapitel 9](../entwickler/09-identitaet-zugangsdaten-und-cluster-werkzeug.md#99-delegation-ahornblatt-identity).
