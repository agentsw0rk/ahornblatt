# 13 Cluster einrichten mit ahornblatt-k8-ops

[Kapitel 12](12-zugangsdaten-aus-openbao.md) erklärt, wie ein Agent seine Zugangsdaten mit seiner SPIFFE-Identität aus OpenBao bekommt, und das [Beispiel](../../examples/spire-openbao/README.md) listet die manuellen Schritte auf. `ahornblatt-k8-ops` erledigt diese Schritte für dich: Es ist ein kleines Programm (getrennt von `ahornblatt`, damit der Kubernetes-Client nicht in die Laufzeit des Agenten kommt), das mit deiner kubeconfig mit dem Cluster spricht und mit einem Admin-Token mit OpenBao. Jeder Befehl lässt sich erneut ausführen; er ändert nur, was sich unterscheidet, und meldet für jedes Objekt `created`, `updated` oder `unchanged`.

Was es **nicht** tut: SPIRE, spire-controller-manager, den SPIFFE-CSI-Treiber oder OpenBao installieren. `doctor` prüft nur, dass sie vorhanden sind.

## Das Modell: ein Agent, ein Namespace

Ein Agent namens `reviewer` bekommt

- einen Namespace `reviewer` (mit `--namespace` änderbar) mit den Labels `ahornblatt.io/agent=reviewer` und `app.kubernetes.io/managed-by=ahornblatt-k8-ops` sowie dem erzwungenen restricted Pod Security Standard;
- ein Service-Konto `reviewer`, sodass seine Pods die SPIFFE-ID `spiffe://<Trust Domain>/ns/reviewer/sa/reviewer` bekommen (ein `ClusterSPIFFEID` namens `ahornblatt-agents` wählt alle Namespaces mit dem Agent-Label aus);
- eine OpenBao-Rolle und -Policy `agent-reviewer`: Die Rolle akzeptiert genau diese SPIFFE-ID, die Policy liest nur `kv/data/agents/reviewer/*` – der Agent kann die Geheimnisse eines anderen Agenten nicht lesen;
- eine ConfigMap `ahornblatt-config` mit dem Abschnitt `[credentials]` seiner `ahornblatt.toml` (siehe [Kapitel 12](12-zugangsdaten-aus-openbao.md) und die [Konfigurationsreferenz](referenz-konfiguration.md)).

Das Werkzeug fasst nie einen Namespace ohne diese Labels an: `agent add` verweigert einen bestehenden Namespace, der nicht dem Agenten gehört, und `agent remove` löscht nur den eigenen.

## Was du brauchst

- Eine kubeconfig, mit der du Namespaces, ConfigMaps, Jobs und `ClusterSPIFFEID`s anlegen darfst (`doctor` prüft das mit Zugriffsprüfungen). `--kubeconfig <Datei>`, sonst `KUBECONFIG`, sonst `~/.kube/config`; `--context <Name>` wählt einen anderen Kontext als den aktuellen (ein nicht vorhandener Kontext ist ein Fehler, der die verfügbaren auflistet). `doctor` beginnt mit einer Zeile `Cluster <Server-URL> (context <Name>)`, damit du vor jeder Prüfung siehst, um welchen Cluster es geht; die anderen Befehle wiederholen sie nicht (ihre Ausgabe wird oft eingefügt oder mitgeschnitten).
- Ein laufendes SPIRE (Server, Agents, spire-controller-manager, SPIFFE-CSI-Treiber) und OpenBao, initialisiert und entsiegelt.
- Ein OpenBao-Token, das Auth-Methoden, Mounts, Policies und Rollen konfigurieren darf: `export OPENBAO_TOKEN=...` oder `--token-file <Datei>` (nie als Argument). Das Root-Token funktioniert, aber nach dem ersten `openbao setup` reicht ein eingeschränktes ([unten](#ohne-das-root-token-arbeiten)). Standardmäßig wird OpenBao über den Service-Proxy der Kubernetes-API erreicht (`/api/v1/namespaces/openbao/services/http:openbao:8200/proxy/`), sodass kein Ingress nötig ist; `--openbao-addr http://host:8200` erreicht ihn direkt.

Die Standardwerte passen zum [Beispiel](../../examples/spire-openbao/README.md): SPIRE in `spire-system`, der OIDC-Discovery-Provider in `spire-oidc`, OpenBao in `openbao` (Service `openbao:8200`), die Mounts `jwt` und `kv`, Audience `openbao`. Jeder Wert lässt sich mit einer globalen Option ändern (`--spire-namespace`, `--oidc-namespace`, `--openbao-namespace`, `--openbao-service`, `--jwt-mount`, `--kv-mount`, `--audience`; `--agent-openbao-address` ist die Adresse, die in die Konfiguration der Agenten geschrieben wird).

## Durchgang

```console
$ ahornblatt-k8-ops doctor
Prerequisites (not installed by ahornblatt-k8-ops)
  ok    cluster: reachable, Kubernetes v1.34.1+k3s1
  ok    rights on namespaces: get, list, create, delete allowed (agent add/remove)
  ...
  ok    SPIRE server: StatefulSet spire-system/spire-server ready (1/1)
  ok    OpenBao: reachable, initialized, unsealed (version 2.7.2)
  ok    OpenBao token: valid; may configure the auth method, mount, policies, roles and agent secrets
  warn  OpenBao token policy: working with the root token
        next: create a restricted one with `ahornblatt-k8-ops openbao token`
Setup (installed by ahornblatt-k8-ops)
  fail  OIDC discovery provider: Deployment spire-oidc/spire-oidc-discovery-provider not found
        next: run `ahornblatt-k8-ops oidc install`
  fail  JWT auth method: auth/jwt/ is not enabled
        next: run `ahornblatt-k8-ops openbao setup`
```

`doctor` ändert nichts. Es gibt eine Zeile pro Prüfung aus – `ok`, `warn` oder `fail` mit dem Grund und, wo vorhanden, dem nächsten Schritt – in zwei Abschnitten: die **Voraussetzungen** (was das Werkzeug nicht installiert: Cluster, Rechte, SPIRE, CSI-Treiber, CRD, Controller-Manager, OpenBao und dessen Gesundheit, die Rechte des Tokens) und die **Einrichtung** (was es installiert: der Discovery-Provider und seine Schlüssel, die JWT-Auth-Methode und ihre `jwks_url`, der KV-Mount, das `ClusterSPIFFEID`, die Trust Domain an jeder Stelle, die sie enthält, und für jeden Agenten sein Namespace, Service-Konto, Rolle, Policy und ConfigMap). Der Exit-Code ist 1, wenn eine Prüfung fehlschlägt; Warnungen zählen nicht. `--json` gibt ein Array von `{section, check, status, reason, hint}` aus.

```console
$ ahornblatt-k8-ops oidc install
trust domain agentswork.de, SPIRE 1.15.5; discovery provider in namespace spire-oidc
Namespace spire-oidc: created
...
$ ahornblatt-k8-ops openbao setup
auth method jwt/ (jwks_url http://spire-oidc-discovery-provider.spire-oidc.svc/keys): created
KV v2 mount kv/: created
OpenBao policy ahornblatt-k8-ops (what this tool needs, for `openbao token`): created
$ ahornblatt-k8-ops agent add reviewer
trust domain agentswork.de; identity spiffe://agentswork.de/ns/reviewer/sa/reviewer
namespace reviewer: created
service account reviewer/reviewer: created
ClusterSPIFFEID ahornblatt-agents: created
ConfigMap reviewer/ahornblatt-config: created
OpenBao policy agent-reviewer (reads kv/data/agents/reviewer/*): created
OpenBao role auth/jwt/role/agent-reviewer (subject spiffe://agentswork.de/ns/reviewer/sa/reviewer): created
$ ahornblatt-k8-ops secret set reviewer jira --variable ATLASSIAN_API_TOKEN
Value for reviewer/jira (hidden):
secret kv/agents/reviewer/jira#value: stored (version 1, 32 bytes)
variable ATLASSIAN_API_TOKEN -> openbao:kv/agents/reviewer/jira#value in reviewer/ahornblatt-config: updated
$ ahornblatt-k8-ops agent check reviewer --image registry.example.com/ahornblatt:1.0
running Job reviewer/ahornblatt-check-3fa9c1 (check of ATLASSIAN_API_TOKEN, image registry.example.com/ahornblatt:1.0)
Job ahornblatt-check-3fa9c1: deleted
agent reviewer: resolved ATLASSIAN_API_TOKEN from openbao (32 bytes)
```

1. **`oidc install`** installiert (oder übernimmt, wenn du ihn aus dem Beispiel angelegt hast) den SPIRE-OIDC-Discovery-Provider in seinem eigenen Namespace (spire-controller-manager ignoriert `spire-system`), mit der Image-Version des laufenden SPIRE-Servers und seinem eigenen `ClusterSPIFFEID`. Die Trust Domain kommt aus der Konfiguration des SPIRE-Servers, der einzigen Quelle der Wahrheit.
2. **`openbao setup`** aktiviert die JWT-Auth-Methode mit der `jwks_url` des Providers (`--jwks-url`, `--bound-issuer`, falls der SPIRE-Server `jwt_issuer` setzt) und den KV-v2-Mount und schreibt die Policy `ahornblatt-k8-ops` (siehe [Ohne das Root-Token arbeiten](#ohne-das-root-token-arbeiten)).
3. **`agent add <Name>`** legt an, was das Modell oben auflistet. `--pull-secret <Namespace>/<Name>` kopiert ein vorhandenes Image-Pull-Secret in den Namespace des Agenten und hängt es an das Service-Konto. Außerdem erzeugt er das Server-Token des Agenten in OpenBao, falls keines existiert (ein vorhandenes bleibt und wird nie ausgegeben), und ordnet `AHORNBLATT_SERVER_TOKEN` in der `ahornblatt.toml` des Agenten zu, was das Deploy des Studios braucht; ein erneuter Aufruf ändert nichts, und bei einem früher angelegten Agenten ergänzt er die Zuordnung. `agent list [--json]` zeigt die Agenten und ihre SPIFFE-IDs.
4. **`secret set <Agent> <Schlüssel>`** speichert einen Wert unter `kv/agents/<Agent>/<Schlüssel>` (Feld `value`). Der Wert wird von **stdin** gelesen (`printf %s "$TOKEN" | ahornblatt-k8-ops secret set ...`) oder, im Terminal, aus einer verdeckten Eingabe – nie aus einem Argument oder der Umgebung und nie ausgegeben. `--variable NAME` ordnet außerdem die Konfigurationsvariable `NAME` dem Geheimnis in der ConfigMap des Agenten zu. `secret list <Agent> [--json]` zeigt Schlüssel und Versionen, nie Werte; `secret delete <Agent> <Schlüssel>` entfernt alle Versionen.
5. **`agent check <Name> --image <Image>`** führt `ahornblatt credentials check` als Job im Namespace des Agenten unter dem restricted-Standard aus (numerischer Benutzer 65532, seccomp `RuntimeDefault`, alle Capabilities abgegeben), wartet (`--timeout`, Standard 120 s), gibt das Log aus und löscht den Job – auch wenn er fehlschlägt oder das Zeitlimit überschritten wird. Er prüft jede in der Konfiguration des Agenten zugeordnete Variable in einem einzigen Job und gibt eine Zeile pro Variable aus; `--variable <NAME>` (wiederholbar) grenzt die Prüfung ein. Schlägt eine Variable mit `permission denied` fehl, nennt ein Hinweis die Policy des Agenten (sie liest nur `kv/data/agents/<Name>/*`) und den versuchten Pfad. Der Exit-Code ist 1, wenn eine Variable fehlschlägt.
6. **`agent remove <Name>`** löscht den Namespace sowie die OpenBao-Rolle und -Policy und mit `--purge-secrets` die Geheimnisse unter `kv/agents/<Name>/`. Es nennt, was es entfernt, und fragt nach einer Bestätigung, außer `--yes` ist angegeben.

## Ohne das Root-Token arbeiten

Alles oben funktioniert mit dem Root-Token, aber das Werkzeug braucht weit weniger. `openbao setup` schreibt außerdem die Policy `ahornblatt-k8-ops`, die genau erlaubt, was die Befehle tun, und sonst nichts: die JWT-Auth-Methode und ihre Konfiguration (`sys/auth/jwt`, `auth/jwt/config`), den KV-Mount (`sys/mounts/kv`), die Policies und Rollen `agent-*` (und das Lesen der eigenen Policy), die Geheimnisse unter `kv/data/agents/*` und `kv/metadata/agents/*` sowie die wenigen Lesezugriffe von `doctor` (`sys/health`, `sys/capabilities-self`, `auth/token/lookup-self`, die alte Rolle `ahornblatt-agents`). Es gibt kein `sys/*`-Platzhalter, keinen Zugriff auf andere Geheimnisse und kein Recht, Token zu erzeugen. Die Pfade folgen `--jwt-mount` und `--kv-mount`.

So benutzt du es: Führe `openbao setup` **einmal** mit dem Root-Token (oder einem Admin-Token) aus, erzeuge ein eingeschränktes Token und arbeite ab dann damit:

```console
$ export OPENBAO_TOKEN=<root token>
$ ahornblatt-k8-ops openbao setup
...
OpenBao policy ahornblatt-k8-ops (what this tool needs, for `openbao token`): created
$ export OPENBAO_TOKEN=$(ahornblatt-k8-ops openbao token --ttl 8h)
token with the policy ahornblatt-k8-ops, valid for 8h; use it with `export OPENBAO_TOKEN=...` or --token-file
$ ahornblatt-k8-ops doctor
...
  ok    OpenBao token policy: the token has the policy ahornblatt-k8-ops
```

`openbao token [--ttl <Dauer>] [--renewable]` (Standard `--ttl 8h`) erzeugt ein Token, das nur diese Policy hat (nicht einmal `default`), und gibt es auf stdout aus, sonst nichts, damit eine Befehlsersetzung es erfasst; der Hinweis geht nach stderr. Dafür braucht es ein Token, das Tokens erzeugen darf (Root oder ein Admin-Token), und die vorhandene Policy (`openbao setup`). Das Token hat kein Eltern-Token, wenn das verwendete Token solche Tokens erzeugen darf (Root), es überlebt also dieses; sonst ist es ein Kind davon. `doctor` warnt `working with the root token` (nächster Schritt: ein eingeschränktes mit `ahornblatt-k8-ops openbao token` erzeugen), solange das verwendete Token die Policy `root` hat, und meldet `ok` für ein Token mit der Policy `ahornblatt-k8-ops`. Ändern sich die Bedürfnisse des Werkzeugs in einer späteren Version, führe `openbao setup` erneut mit dem Root-Token aus: Es aktualisiert die Policy (das eingeschränkte Token kann sie nicht schreiben).

## Einen Agenten ausrollen

`agent deploy` bringt einen Agenten mit Identität (`agent add`) in einen laufenden Dienst ([ADR-0121](../adr/0121-ahornblatt-k8-ops-agent-deploy.md)). Das Beispiel ist [`01-hallo.json`](beispiele/01-hallo.json), ein Agent, der mit einem Ollama-Server im Cluster spricht:

```console
$ ahornblatt-k8-ops agent deploy reviewer --image registry.example.com/ahornblatt:1.0 \
    --spec examples/01-hello.json --env OLLAMA_HOST=http://ollama.ollama.svc:11434 \
    --host reviewer.example.com
agent reviewer (namespace reviewer): image registry.example.com/ahornblatt:1.0, ahornblatt spec serve examples/01-hello.json
server token kv/agents/reviewer/server-token: created (read it with `ahornblatt-k8-ops secret get reviewer server-token --reveal`)
ConfigMap reviewer/ahornblatt-config (AHORNBLATT_SERVER_TOKEN -> the server token): updated
ConfigMap reviewer/ahornblatt-callers (no callers yet): created
ConfigMap reviewer/ahornblatt-agent (1 file(s), 1 KiB): created
Deployment reviewer/reviewer: created
Service reviewer/reviewer (ports 8080, 8443 mTLS): created
Ingress reviewer/reviewer (host reviewer.example.com): created
NetworkPolicy reviewer/ahornblatt-mtls-callers (port 8443 from nobody; port 8080 from anywhere): created
waiting for the rollout and /health (at most 300 s)
agent reviewer: ready, /health answers ok
endpoint http://reviewer.reviewer.svc:8080
mTLS endpoint https://reviewer.reviewer.svc:8443
host reviewer.example.com
$ ahornblatt-k8-ops agent status reviewer
agent reviewer (namespace reviewer): deployed, ready
pod reviewer-7d9f-x1: Running, ready, 0 restart(s)
image registry.example.com/ahornblatt:1.0
endpoint http://reviewer.reviewer.svc:8080
mTLS endpoint https://reviewer.reviewer.svc:8443
host reviewer.example.com
server token: exists
$ ahornblatt-k8-ops secret get reviewer server-token --reveal   # the bearer token of the service
$ ahornblatt-k8-ops agent logs reviewer --follow
$ ahornblatt-k8-ops agent undeploy reviewer
```

Rufe den Dienst mit `Authorization: Bearer <Server-Token>` auf, aus dem Cluster (über den Endpunkt) oder über den Ingress von `--host`. Der Service-Proxy der Kubernetes-API (`kubectl proxy`, der Pfad `…/services/http:<Name>:8080/proxy/`) ist kein Zugang für Aufrufe, die das Token brauchen: Der API-Server verwirft den Header `Authorization`, sodass der Dienst mit 401 antwortet. `/health` braucht kein Token und funktioniert darüber.

Was es im Namespace des Agenten erzeugt:

- **Ein Deployment** `<Name>` mit einem Replikat (Strategie `Recreate`, damit ein Volume nie von zwei Pods genutzt wird). Der Pod folgt dem restricted Pod Security Standard (numerischer Benutzer 65532, seccomp `RuntimeDefault`, alle Capabilities abgegeben, keine Rechteausweitung, kein Service-Konto-Token), hängt das SPIFFE-CSI-Volume ein (`SPIFFE_ENDPOINT_SOCKET`, `SPIFFE_FETCH_TIMEOUT=2m` für das Wettrennen beim Start) und die ConfigMap `ahornblatt-config` als `ahornblatt.toml` (`AHORNBLATT_CREDENTIALS` zeigt darauf) und hat eine Startup-, Readiness- und Liveness-Probe auf `/health`. `--cpu` und `--memory` setzen Anforderung und Limit. Ohne sie bekommt der Pod Standardwerte, die an einem leerlaufenden Agenten gemessen wurden (etwa 0,2 Millicores, 4 MiB): Anforderungen `cpu: 50m`, `memory: 64Mi` und das Limit `memory: 256Mi`, kein CPU-Limit. Nur `--cpu` angegeben behält die Speicherstandards; nur `--memory` behält die CPU-Anforderung und hat kein CPU-Limit (das Speicherlimit ist der angegebene Wert). Der Init-Container, der die beschreibbaren Ordner anlegt, bekommt dieselben Ressourcen.
- **Was läuft.** Mit `--spec <Datei>` ist das Image die ahornblatt-CLI, und der Pod führt `ahornblatt spec serve` auf der Spec und ihrem ganzen Agenten-Baum aus (Prompts, Skills, Unteragenten, Wissen und andere Dateien). `deploy` legt das in der ConfigMap `ahornblatt-agent` ab und hängt es schreibgeschützt unter `/app/spec` ein, eine einfache Datei je Eintrag. Ohne `--spec` ist das Image ein erzeugter Dienst (`spec generate --service --dockerfile`), der seine Spec enthält und seinen eigenen Einstiegspunkt behält; `--port` wird zu seinem `SERVER_PORT`. Das Arbeitsverzeichnis des Containers ist `/data`.
- **Aufrufer nach SPIFFE-ID** ([ADR-0109](../adr/0109-workload-identity-with-spiffe.md)). Der Pod läuft immer mit `AHORNBLATT_SPIFFE=1`: Neben dem HTTP-Port hat er einen zweiten Container-Port `mtls` (`--mtls-port`, Standard 8443, `AHORNBLATT_SPIFFE_PORT`), der ein Client-Zertifikat verlangt, und `AHORNBLATT_SPIFFE_PUBLIC_URL=https://<Name>.<Namespace>.svc:<mTLS-Port>`, den seine A2A-Agentenkarte nennt. Die ConfigMap `ahornblatt-callers` (leer angelegt, `{}`, falls sie fehlt, und nie durch ein späteres Deploy ersetzt) wird als **Verzeichnis** unter `/etc/ahornblatt/callers` eingehängt, und `AHORNBLATT_SPIFFE_USERS` zeigt auf `callers.json` darin. Ein Verzeichnis und kein `subPath` einer einzelnen Datei, weil nur ein Verzeichnis einer Aktualisierung der ConfigMap folgt und der Dienst die Datei bei Änderungen neu liest. Die Probes bleiben auf dem HTTP-Port. Die ConfigMap gehört nicht zum Hash unten: `agent allow` und `deny` wirken ohne Neustart. `deploy` hält außerdem die NetworkPolicy `ahornblatt-mtls-callers` auf den Ports dieses Deploys; siehe [Agenten sich gegenseitig aufrufen lassen](#agenten-sich-gegenseitig-aufrufen-lassen).
- **Der Service** `<Name>` (ClusterIP, Port `--port`, Standard 8080, und der Port `mtls`) und, mit `--host`, ein **Ingress** für diesen Host. Er hat keinen TLS-Block und keine Klasse: Die Standards des Clusters ergänzen sie (im Cluster des Eigentümers fügen Kyverno und cert-manager sie hinzu). Ohne `--host` ist der Agent nur im Cluster erreichbar, unter `http://<Name>.<Namespace>.svc:<Port>`. Ein `deploy` ohne `--host` entfernt einen Ingress aus einem früheren Lauf.
- **Daten.** `/data` ist standardmäßig ein `emptyDir` (geht mit dem Pod verloren); `--data-size 1Gi` macht daraus einen PersistentVolumeClaim `<Name>-data`, und ein erzeugter Dienst bewahrt dort seine Gespräche auf (`AHORNBLATT_CONVERSATIONS_DIR`).
- **Beschreibbare Ordner (`--spec`).** Der Spec-Ordner ist schreibgeschützt, aber ein Agent schreibt in einige seiner Ordner. Für jeden **relativen** Ordner des Baums (die Root-Spec und ihre Unteragenten, je relativ zur eigenen Spec), in den der Agent schreibt, hängt `deploy` ein Verzeichnis des Datenvolumes genau an diese Stelle unter `/app/spec`, damit die Spec unverändert bleibt: `builtin_tools.root` (`"root": "work"` ergibt `/app/spec/work`), `tools_dir` (für `self_tools` mit `save`) und der Ordner von `long_term_memory.store` und von `knowledge.index` (`"store": "state/memory.json"` ergibt `/app/spec/state`; eine Kopie der Datei, die ein lokaler Lauf im Spec-Ordner hinterlassen hat, wird nicht mitgeschickt, der Agent startet mit einem leeren Speicher und baut den Index neu). Das Verzeichnis ist `files/<Pfad>` des Datenvolumes, überlebt also einen Neustart mit `--data-size` und ist ohne sie ein `emptyDir`. Ein Init-Container legt die Verzeichnisse an, bevor der Agent startet (als Benutzer des Agenten; ein Verzeichnis, das kubelet für ein `subPath` anlegt, gehörte root und wäre nicht beschreibbar), mit denselben restriktiven Einstellungen und dem Image des Agenten, das `mkdir` braucht; das ahornblatt-Image hat es. Die Ausgabe zeigt pro Ordner eine Zeile `writable: …`, und `agent status` listet sie auf. Regeln: Ein **absoluter** Pfad bleibt, wie er ist, und muss im Image existieren oder unter `/data` liegen, sonst warnt `deploy`; ein Pfad, der den **Spec-Ordner verlässt** (`..`), wird abgelehnt; ein `root` ohne Wert oder `"."` ist der Spec-Ordner selbst, der nicht beschreibbar sein kann (nimm einen Unterordner). Ein Mount verdeckt nie Spec-Dateien: Ein `root`, das Dateien der Spec enthält, bleibt ein schreibgeschützter Ordner der Spec (mit einer Warnung, nimm für das, was der Agent schreibt, einen anderen Ort); ein `tools_dir`, das Tool-Dateien enthält, wird abgelehnt (sie müssen gebaut werden); ein `store` oder `index` wird abgelehnt, wenn die Datei im eigenen Ordner der Spec oder in einem Ordner mit anderen Dateien der Spec liegt (leg sie in einen eigenen Unterordner, etwa `state/memory.json`).
- **`--env NAME=WERT`** (wiederholbar) setzt Werte, die **nicht geheim** sind, etwa die Ollama-URL. Sie stehen im Deployment, nicht in einem Secret, und jeder, der das Deployment lesen darf, sieht sie. Ein Name, den die `ahornblatt.toml` des Agenten auf OpenBao abbildet, wird abgelehnt; ein Name, der keine Konfigurationsvariable von ahornblatt ist, löst nur eine Warnung aus. Geheimnisse laufen weiter über `secret set --variable`.
- **Das Server-Token.** Das erste Deploy erzeugt 32 zufällige Bytes (hex) unter `kv/agents/<Name>/server-token` und ordnet `AHORNBLATT_SERVER_TOKEN` in der `ahornblatt.toml` darauf zu, sodass der Dienst `Authorization: Bearer <Token>` verlangt (`/health` bleibt offen). Ein erneutes Deploy und `undeploy` behalten es; `secret get <Name> server-token --reveal` gibt es aus.
- **`--pull-secret <Namespace>/<Name>`** kopiert ein Pull-Secret und hängt es an das Service-Konto (wie `agent add` es tut).
- **`--otel`** schickt die Traces des Agenten an einen Collector; siehe [Traces in Tempo](#traces-in-tempo).

`deploy` lässt sich erneut ausführen: Es wendet nur an, was sich unterscheidet. Ein Hash aus Pod, Konfiguration und Dateien des Agenten ist eine Annotation der Pod-Vorlage, sodass der Pod genau dann neu startet, wenn sich Spec, Image, Umgebung, Port oder Konfiguration geändert haben (auch nach `secret set --variable`), sonst nicht. Danach wartet es (`--timeout`, Standard 300 s), bis der Rollout abgeschlossen ist und `/health` über den Service-Proxy der API-Server antwortet. Stürzt der Pod ab, kann er sein Image nicht ziehen oder wird nicht rechtzeitig bereit, nennt es den Grund und die letzten 20 Logzeilen und endet mit 1; `agent logs` und `agent status` sehen genauer hin. `agent undeploy` entfernt Deployment, Service, Ingress und die Spec-ConfigMap und behält die Identität, die Rolle, die Geheimnisse, die Aufrufer (ConfigMap und NetworkPolicy) und das Datenvolume (`--purge-data` löscht das Volume nach einer Bestätigung); `agent remove` entfernt trotzdem alles, deployed oder nicht. `doctor` hat eine Zeile je deployedem Agenten (bereit oder nicht, mit seinem Image) und für einen Agenten mit eingeschaltetem Tracing eine Zeile, die sagt, ob der Service des Collectors existiert.

**Was `--spec` ablehnt** (der Fehler sagt: Baue ein Image mit `spec generate --service --dockerfile` und deploye das ohne `--spec`): Tools mit Code, Code im Graphen, Tool-Pakete und Git-Skills (sie müssen gebaut oder geholt werden), ein `tools_dir`, das Tool-Dateien enthält, ein Pfad der Spec, der den Spec-Ordner verlässt (`..`), ein Baum größer als etwa 1 MiB (das Limit einer ConfigMap), und ein `long_term_memory.store` oder `knowledge.index`, das im eigenen Ordner der Spec oder in einem Ordner mit anderen Spec-Dateien liegt (der Fehler schlägt einen eigenen Unterordner vor).
### Aus einer Harness-Datei (`--harness`)

Eine [Harness-Datei](11-code-erzeugen.md#ein-projekt-pro-harness-ahornblatt-harness-generate) kann die Einstellungen eines erzeugten Dienstes statt Flags enthalten ([ADR-0128](../adr/0128-harness.md)):

```json
{ "version": 1, "name": "reviewer", "spec": "../agents/reviewer.json",
  "image": "registry.example.com/reviewer:1.0", "port": 8080,
  "env": { "OLLAMA_HOST": "http://ollama.ollama.svc:11434" } }
```

```console
$ ahornblatt harness generate harnesses/reviewer.harness.json      # build/reviewer/, build and push the image
$ ahornblatt-k8-ops agent deploy --harness harnesses/reviewer.harness.json
```

Der Agent heißt im Cluster wie das Harness (gib neben `--harness` keinen Namen an; siehe [der Name im Cluster](#der-name-des-agenten-im-cluster-und-sein-besitzer): `cluster_name`, `[harness] name_prefix`; sonst der Harness-`name`). `replicas` (Standard 1) ist die Zahl der Pods (Strategie `Recreate` bei einem, `RollingUpdate` bei mehreren; mehr als einer wird mit beschreibbaren Ordnern des Spec-Baums abgelehnt). `resources` (`cpu`, `memory`) und `data_size` ersetzen `--cpu`, `--memory` und `--data-size`; `ingress` (`host`, `tls_issuer`, `class`) ersetzt `--host`, `--tls-issuer` und `--ingress-class`; `egress` (`true`, Standard `false`) ersetzt `--egress` (das Flag daneben wird abgelehnt; mit dem Feld gelten `--egress-strict` und die anderen `--egress-*`-Optionen weiter; `--spec` bleibt nötig). `image`, `port` und `env` ersetzen `--image`, `--port` und `--env` (ohne `image`: `<Registry>/<Name>:<Version>` mit `[harness] registry` der nächsten `ahornblatt.toml`; ohne `port`: 8080; `image` ist eine Image-Referenz wie `registry.example.com/reviewer:1.0`, ohne URL-Schema: Ein Wert, der mit `https://` beginnt, wird bei `/image` abgelehnt); die Werte von `env` durchlaufen dieselben Prüfungen. Ein Flag für eine Einstellung, die die Harness-Datei setzt, wird abgelehnt (`--image: the harness file sets `image` already; …`), damit jeder Wert genau eine Quelle hat. Alle übrigen Flags (`--otel`, `--egress`, …) funktionieren wie bisher. Der Agent braucht zuerst seine Identität (`agent add reviewer`), wie ohne Harness.

### Der Name des Agenten im Cluster und sein Besitzer

Zwei Arbeitsbereiche oder zwei Projekte können beide ein Harness namens `agent` haben. Im Cluster ist der Name des Agenten seine Identität (Label `ahornblatt.io/agent`, Service-Konto, SPIFFE-ID, OpenBao-Pfad `agents/<Name>` und Rolle `agent-<Name>`, Aufrufer), sodass sie standardmäßig derselbe Agent wären ([ADR-0128](../adr/0128-harness.md), Nachtrag H12). Zwei Einstellungen halten sie auseinander:

- **Der Name.** Das Harness-Feld `cluster_name` setzt ihn. Ohne es ist der Name `name_prefix` gefolgt vom Harness-`name`, wobei `name_prefix` `[harness] name_prefix = "acme-"` in der nächsten `ahornblatt.toml` ist (mit seinem Bindestrich geschrieben: `acme-` + `agent` ergibt `acme-agent`; ohne Präfix: der Harness-Name, wie bisher). Das Präfix wird auf ein ausdrücklich gesetztes `cluster_name` nicht angewendet. Das optionale Harness-Feld `namespace` setzt den Namespace (Standard: der Cluster-Name, wie `agent add --namespace` es tut). Das Ergebnis muss ein DNS-Label mit höchstens 63 Zeichen sein, und das Präfix darf nur `a-z`, `0-9` und `-` enthalten und muss mit einem Buchstaben beginnen. Nur der Name *im Cluster* ändert sich: Der Projektordner `build/<Name>/`, das Image (`<Registry>/<Name>:<Version>`) und das Dockerfile behalten den Harness-`name`. `agent add`, `agent deploy`, das Deploy des Studios, der Ordner `k8s/` und dessen README verwenden alle denselben Namen.
- **Der Besitzer.** `agent add` und jedes Deploy schreiben die Annotation `ahornblatt.io/owner` auf den Namespace des Agenten: das Projekt-Repository (normalisiert, `github.com/<Besitzer>/<Repo>`) und den Pfad der Harness-Datei, z. B. `github.com/acme/agents#harnesses/agent.harness.json`. Auf der Kommandozeile ist das Repository das `origin` des Projektordners `build/<Name>`, sonst des Git-Checkouts, das die Harness-Datei enthält; der Pfad ist relativ zum Ordner der nächsten `ahornblatt.toml` (sonst zur Spitze des Checkouts). Ohne bekanntes Repository hat der Aufrufer keinen Besitzer. Im Studio ist der Besitzer das Projekt-Repository des Arbeitsbereichs und der Pfad relativ zum Arbeitsbereich.

```console
$ ahornblatt-k8-ops agent add --harness harnesses/agent.harness.json    # name, namespace and owner from the harness
$ ahornblatt-k8-ops agent add reviewer --owner github.com/acme/agents#harnesses/reviewer.harness.json
```

Was `agent add`, `agent deploy` und das Deploy des Studios tun, bevor sie etwas schreiben:

| Der Namespace | Der Aufrufer | Ergebnis |
|---|---|---|
| hat keinen Besitzer | hat einen | wird damit markiert (so bekommen Agenten, die vor H12 entstanden, ihre Markierung) |
| hat keinen Besitzer | hat keinen | nichts wird geschrieben |
| hat denselben Besitzer | – | in Ordnung |
| hat einen anderen Besitzer | – | abgelehnt: `agent agent belongs to github.com/other/x#h.json (annotation ahornblatt.io/owner on namespace agent); this is github.com/acme/agents#harnesses/agent.harness.json: pass --adopt to take agent agent over` |
| hat einen Besitzer | hat keinen | ebenfalls abgelehnt, und `--adopt` hilft nicht: Gib dem Aufrufer einen Besitzer (ein Harness in einem Projekt mit Repository oder `agent add --owner`) |

`--adopt` (`agent add`, `agent deploy`) ersetzt den Besitzer eines Agenten, den du übernimmst; seine Identität, Geheimnisse und Aufrufer bleiben. Das Studio zeigt dieselbe Ablehnung im Reiter KUBERNETES (Code `owned_elsewhere`) mit dem Besitzer und einer Schaltfläche **Übernehmen**, die um Bestätigung bittet und mit `adopt` erneut deployt. Das Anwenden von `build/<Name>/k8s/` mit `kubectl apply` umgeht die Prüfung; den Namespace legt `agent add` an, und das prüft. Einen Agenten im Cluster umzubenennen erzeugt einen neuen Agenten (neue Identität, neuer OpenBao-Pfad und neue Aufrufer); den alten entfernst du mit `agent remove`. `agent deploy --harness` lehnt ein Harness ab, dessen `namespace` nicht der Ort ist, an dem der Agent lebt.

### Die Objekte ohne Deployment rendern (`--render`)

`agent deploy … --render` (mit oder ohne `--harness`) führt alle Prüfungen und alle Lesezugriffe eines Deploys aus und gibt dann die Objekte, die es anwenden würde, als YAML-Dokumente getrennt durch `---` auf stdout aus. Es schreibt nichts: weder in den Cluster noch nach OpenBao. Der Bericht geht nach stderr; existiert das Server-Token noch nicht, weist ein Hinweis darauf hin, dass `agent deploy` oder `agent add` es erzeugt.

```console
$ ahornblatt-k8-ops agent deploy --harness harnesses/reviewer.harness.json --render > reviewer.yaml
$ kubectl apply -f reviewer.yaml
```

Die Objekte sind die, die ein Deploy anwendet, in seiner Reihenfolge: die ConfigMaps `ahornblatt-config` (mit dem Server-Token nur *referenziert* in der `ahornblatt.toml`), `ahornblatt-callers` und mit `--spec` `ahornblatt-agent`, die PVC bei `--data-size`, das Deployment, der Service, der Ingress bei einem Host und die NetworkPolicies `ahornblatt-mtls-callers` und bei `--egress` `ahornblatt-egress`. Kein Secret wird je gerendert. `ahornblatt-callers` erscheint nur, wenn die ConfigMap noch nicht existiert: `agent allow` gehört sie, sodass ein Deploy (und das `kubectl apply` der Ausgabe) vorhandene Aufrufer nie ersetzt. Namespace, OpenBao-Rolle und SPIFFE-Registrierung legt `agent add` einmal an, und `--render` ersetzt das nicht. Die Reihenfolge der Schlüssel ist fest, sodass die Ausgabe committet und verglichen werden kann.

### Der Ordner, den ahornblatt studio nach einem Build schreibt

Nach einem erfolgreichen *Build & push* in ahornblatt studio ([Kapitel 16](16-ahornblatt-studio.md)) schreibt das Studio dieselben Objekte wie `--render` in das Projekt als `build/<Name>/k8s/`, mit dem Image, festgeheftet an seinen Digest (`repository@sha256:…`), und veröffentlicht den Ordner mit dem Projekt. Wende ihn aus dem Projektordner an, von Hand oder mit einem GitOps-Werkzeug:

```console
$ ahornblatt-k8-ops agent add reviewer     # once: namespace, service account, OpenBao role, server token
$ kubectl apply -f k8s/
```

`agent add` kommt zuerst, weil der Ordner weder einen Namespace noch ein Geheimnis enthält. Ein neuer Build mit demselben Tag hat einen neuen Digest, sodass ein erneutes Anwenden des Ordners das Deployment ausrollt. War der Agent beim Schreiben des Ordners durch das Studio nicht vorbereitet, sagt das README, dass Standardwerte verwendet wurden (Namespace = der Name, die Standardkonfiguration): Baue nach `agent add` erneut. `ahornblatt-callers` fehlt im Ordner, wenn es im Cluster schon existierte.

Statt `kubectl apply` wendet der Button **Deploy** des Studios die gleichen Objekte selbst an und verfolgt den Rollout im Reiter KUBERNETES ([Kapitel 16](16-ahornblatt-studio.md)). Er wendet genau an, was `agent deploy` anwendet (die ConfigMap der Aufrufer nur, wenn sie fehlt, und eine von Hand geänderte NetworkPolicy wird zurückgesetzt), und lehnt einen Agenten ab, den `agent add` nicht vorbereitet hat, und nennt dabei diesen Befehl. Derselbe Reiter listet je Agent, wer ihn aufrufen darf (die Einträge von `ahornblatt-callers`, so wie `agent callers` sie zeigt).

### Ein anderes Harness aufrufen: `harness:<name>`

Ein Eintrag `{ "url": "harness:billing" }` in `agent_tools` einer Spec dieses Harness ruft das Harness namens `billing` desselben Arbeitsbereichs auf (die `*.harness.json`-Dateien unterhalb des Ordners der nächsten `ahornblatt.toml`). `ahornblatt harness generate` schreibt den aufgelösten Eintrag in das Projekt: `https://<Cluster-Name>.<Namespace>.svc:8443` des Ziels (Identität nach H12, also zählen `[harness] name_prefix`, `cluster_name` und `namespace`; 8443 ist der mTLS-Port, den jedes Agent-Deployment verwendet) und `auth.spiffe` mit `/ns/<Namespace>/sa/<Cluster-Name>` des Ziels, beim Start ergänzt um die Trust Domain der eigenen SVID des Aufrufers – es ist derselbe Cluster, also muss keine Trust Domain konfiguriert werden. Die Egress-Policy eines Aufrufers mit `egress: true` schließt den Service des Ziels ein. Das Deployment des Aufrufers erlaubt den Aufruf automatisch (unten); siehe [Kapitel 8](08-externe-tools-und-agenten.md#ein-anderes-harness-des-arbeitsbereichs-harnessname).

**Automatische Aufrufgenehmigungen (ADR-0128 H13).** `agent deploy --harness` lässt den Aufrufer an jedem `harness:`-Ziel seines Spec-Baums zu (der Wurzel und ihrer lokalen Unteragenten), sobald die eigenen Objekte des Aufrufers angewendet sind: Die `ahornblatt-callers` des Ziels bekommt die SPIFFE-ID des Aufrufers (Benutzer: der Name des Aufrufers) und seine NetworkPolicy `ahornblatt-mtls-callers` den Namespace des Aufrufers – genau das, was `agent allow` tut. Das Deploy gibt eine Zeile je Ziel aus:

```
call grants of agent caller (harness: references):
  granted: billing allows spiffe://example.org/ns/caller/sa/caller as user caller (ConfigMap billing/ahornblatt-callers: created; NetworkPolicy billing/ahornblatt-mtls-callers: created)
  not granted: tax belongs to github.com/other/agents#tax.harness.json
  pending: shipping is not prepared yet
```

- *Besitzer.* Der Namespace des Ziels muss dasselbe Projekt-Repository tragen wie der Aufrufer (den Teil des Besitzers vor `#`); ein Ziel ohne Besitzer wird genehmigt, und die Zeile sagt das. Ein Ziel eines anderen Besitzers wird nie verändert (`--adopt` gilt nicht für fremde Agenten).
- *Ausstehend.* Ein Ziel, das noch nicht vorbereitet ist, wird nicht angefasst. Wird es vorbereitet (`agent add --harness`, das Prepare des Studios) oder deployt, lässt es jedes vorbereitete Harness des Arbeitsbereichs zu, das auf es verweist (dieselben Zeilen werden ausgegeben).
- *Zurückgenommen.* Entferne den Eintrag `harness:` und deploye den Aufrufer erneut: Die Genehmigungen, die er automatisch an Zielen desselben Besitzers erteilt hat, werden entfernt (`withdrawn: …`). Automatische Einträge tragen die Annotation `ahornblatt.io/granted-by` auf der `ahornblatt-callers` des Ziels (`agent callers` zeigt `granted automatically by harness <Pfad>`); mit `agent allow` angelegte Einträge werden nie zurückgenommen, und `agent allow` auf einen automatischen Eintrag macht ihn zu einem solchen.
- Eine fehlgeschlagene Genehmigung wird auf stderr gemeldet und macht das Deploy nicht rückgängig.

### Ein Harness-Image bauen: `agent build --harness`

Das Image eines Harness kann im Cluster gebaut werden, ohne Docker auf deinem Rechner ([ADR-0129](../adr/0129-building-harness-images-in-the-cluster.md)): Ein Kaniko-Job klont das erzeugte Projekt aus deinem Git-Repository und schiebt das Image in deine Registry. Derselbe Bau ist im Studio verfügbar; dieser Befehl funktioniert ohne es.

```console
$ ahornblatt harness generate harnesses/reviewer.harness.json      # build/reviewer/
$ git add build/reviewer && git commit -m "Generate reviewer" && git push
$ printf '%s' "$GHCR_TOKEN" | ahornblatt-k8-ops build secret registry ghcr --server ghcr.io --username arek
$ ahornblatt-k8-ops agent build --harness harnesses/reviewer.harness.json --registry-secret ghcr
...                                                               # Kaniko's log, line by line
built and pushed ghcr.io/arek/reviewer:0.1.0
$ ahornblatt-k8-ops agent deploy --harness harnesses/reviewer.harness.json
```

Der Projektordner ist `build/<Name>` des Arbeitsverzeichnisses (`--project <Verzeichnis>` nennt einen anderen). Er muss committet und gepusht sein: Der Bau klont diesen Commit, daher lehnt der Befehl einen Ordner mit uncommitteten Änderungen, einen Commit, der nicht auf dem Remote liegt, und ein Remote ab, das ein Cluster nicht klonen kann. Das gepushte Image ist das `image` des Harness, sonst `<Registry>/<Name>:<Version>` mit `[harness] registry` der nächsten `ahornblatt.toml`; fehlt beides, gibt es nichts zu pushen, und der Befehl sagt das. Der Job läuft im Namespace `ahornblatt-builds` (`--namespace`), den der Befehl anlegt (nicht auf dem restricted-Niveau der Pod Security: Kaniko läuft als root), mit dem Kaniko-Image von `--kaniko-image`; er wird nach dem Ende gelöscht und gibt nach `--timeout` Sekunden auf (Standard 1800). Exit-Code 0, wenn das Image gepusht ist, 1, wenn Kaniko fehlschlug oder die Zeit abgelaufen ist.

Das Builder-Image, mit dem das erzeugte `Dockerfile` `FROM` beginnt, ist `ghcr.io/agentsw0rk/ahornblatt-builder:<Version>`, sofern `ahornblatt.toml` kein anderes nennt, etwa eines, das du in deine eigene Registry gebaut hast:

```toml
[harness]
registry = "registry.example.com"
builder_image = "registry.example.com/ahornblatt-builder:0.3.1"
```

`ahornblatt harness generate` und das Generieren des Studios lesen beides. `registry` und `builder_image` sind Image-Referenzen ohne URL-Schema: `registry = "https://registry.example.com"` wird mit `<Datei>: [harness] registry has no scheme: write registry.example.com without https://` abgelehnt.
`[harness] name_prefix = "acme-"` ist der dritte Schlüssel des Abschnitts: Er steht vor jedem Harness-Namen und ergibt den Namen des Agenten im Cluster ([oben](#der-name-des-agenten-im-cluster-und-sein-besitzer)); er ist keine Image-Referenz und wirkt sich nicht auf das Image aus.

**`[harness] ollama_host`** ist der vierte Schlüssel: die Adresse des Ollama-Servers, so wie der Cluster sie erreicht, eine URL wie `http://ollama.ollama.svc:11434` oder `http://192.168.178.10:11434` (sie behält ihr Schema, anders als die Image-Schlüssel; kein Pfad; nicht `localhost`, `127.*` oder `::1` – in einem Pod ist das der Pod selbst, daher ist `<Datei>: [harness] ollama_host 'http://localhost:11434' …` ein Fehler). Ein Harness, dessen Spec-Baum (die Wurzel-Spec und ihre lokalen Unteragenten) den Provider `ollama` verwendet, für ein Modell oder für Embeddings, bekommt sie als `OLLAMA_HOST` in der Umgebung des Pods, wenn `agent deploy --harness` oder das Studio es rendert, und die Egress-Policy eines solchen Harness erlaubt diese Adresse. Dein eigenes `OLLAMA_HOST` im `env` des Harness gewinnt immer (ein leerer wird abgelehnt); die Harness-Datei wird nicht umgeschrieben, also wirkt eine Änderung des Standards bei jedem solchen Harness mit dem nächsten Deploy. Ist nirgends ein Wert gesetzt, gibt `agent deploy --harness` auf stderr `the spec uses Ollama but OLLAMA_HOST is not set for the cluster: the agent would reach localhost inside its pod` aus; das Deploy läuft weiter.

Zugangsdaten sind Geheimnisse des Build-Namespace, angelegt mit `build secret` und benannt mit `--registry-secret` und `--git-secret` (ein Secret, das nicht existiert, ist ein Fehler, der es nennt):

- `build secret registry <Name> --server <Server> --username <Benutzer>`: die Push-Zugangsdaten einer Registry.
- `build secret git <Name> --username <Benutzer>`: für ein privates Repository.

Das Token wird von stdin oder einer verdeckten Eingabe gelesen, nie aus einem Argument, und nie ausgegeben. Führe den Befehl mit einem neuen Token erneut aus, um es zu ersetzen (`created`, `updated` oder `unchanged`).

### Ereignisse im Pod-Log

`agent deploy --events` schreibt jedes Ereignis der Läufe des Agenten als eine JSON-Zeile auf stderr, sodass die Ereignisse im Pod-Log stehen, wo ein Log-Sammler (zum Beispiel Loki) sie aufnimmt. Es ist die Cluster-Seite von `--events` bei `spec serve` ([Kapitel 9](09-betrieb.md#ereignisse-als-json-zeilen)): Mit `--spec` führt der Pod `ahornblatt spec serve … --events` aus; für ein Image ohne `--spec` bekommt der erzeugte Dienst `AHORNBLATT_EVENTS=1` ([Kapitel 11](11-code-erzeugen.md#als-http-dienst---service)), was auch seine Unteragenten abdeckt. Ereignisse enthalten Eingabe und Ausgabe des Agenten, Prompts und Tool-Argumente: Sie können personenbezogene Daten enthalten, und das Pod-Log ist kein Ort für Geheimnisse.

```console
$ ahornblatt-k8-ops agent deploy reviewer --image registry.example.com/ahornblatt:1.0 --events
…
events: on, JSON lines on stderr (the pod log)
$ ahornblatt-k8-ops agent logs reviewer --events-only | jq -c '{event, path}'
{"event":"agent_starting","path":null}
…
```

- **Wie jede andere Option ist es nur eingeschaltet, solange es angegeben ist.** Ein Deploy ohne `--events` entfernt das Flag oder die Variable wieder; die Einstellung ist Teil der Pod-Vorlage, sodass der Pod genau dann neu startet, wenn du sie ein- oder ausschaltest.
- **`--env AHORNBLATT_EVENTS=…`** wird zusammen mit `--events` abgelehnt; ohne `--events` geht es wie jedes andere `--env` durch.
- **`agent logs --events-only`** gibt nur die Zeilen aus, die JSON-Ereignisse sind (sie beginnen mit `{"event":`), ohne die übrigen Logzeilen; `agent logs` selbst ist unverändert.
- **`agent status`** zeigt `events: on` oder `events: off`; `status --json` hat `events` (`true`/`false`).
- Images, die mit einem älteren ahornblatt gebaut wurden, kennen `AHORNBLATT_EVENTS` nicht und ignorieren es; baue das Image erneut.

### Traces in Tempo

Mit `--otel` exportiert der Pod seine Traces ([Kapitel 9](09-betrieb.md#opentelemetry), ADR-0049) über OTLP/HTTP. So siehst du in einem Grafana Tempo, welcher Agent welchen aufgerufen hat und wer der Aufrufer war:

```console
$ ahornblatt-k8-ops agent deploy reviewer --image registry.example.com/ahornblatt:1.0 \
    --spec examples/01-hello.json --otel
agent reviewer (namespace reviewer): image registry.example.com/ahornblatt:1.0, ahornblatt spec serve examples/01-hello.json
tracing: on, OTLP/HTTP to http://lgtm.lgtm.svc:4318
…
$ ahornblatt-k8-ops agent status reviewer
…
tracing: on (http://lgtm.lgtm.svc:4318)
```

| Option | Bedeutung |
|---|---|
| `--otel` | Der Pod führt `ahornblatt spec serve … --otel` mit `OTEL_EXPORTER_OTLP_ENDPOINT=<Endpunkt>` und `OTEL_SERVICE_NAME=<Name des Agenten>` aus. Für ein Image ohne `--spec` bekommt der Dienst stattdessen `AHORNBLATT_OTEL=1` in seiner Umgebung. |
| `--otel-endpoint <URL>` | Die OTLP/HTTP-Basis-URL des Collectors; das SDK ergänzt `/v1/traces`. Standard `http://lgtm.lgtm.svc:4318`: der Port `otel-http` eines Service `lgtm` im Namespace `lgtm`, wie ihn ein Grafana-LGTM-Stack (Loki, Grafana, Tempo, Mimir) oft hat. Gib deine eigene URL an, wenn der Collector woanders läuft; `--help` zeigt den Standard. |
| `--otel-content` | Zeichnet außerdem Prompts, Antworten sowie Tool-Argumente und -Ergebnisse in den Spans auf (ein Image: `AHORNBLATT_OTEL_CONTENT=1`). Sie können personenbezogene Daten enthalten. |

- **Wie jede andere Option ist Tracing nur eingeschaltet, solange es angegeben ist.** Ein Deploy ohne `--otel` entfernt das Flag und beide Variablen wieder. Die Einstellungen sind Teil der Pod-Vorlage, sodass der Pod genau dann neu startet, wenn du Tracing ein- oder ausschaltest oder den Endpunkt bzw. `--otel-content` änderst, und bei einer Wiederholung nicht.
- **`--env` und die reservierten Variablen.** Mit `--otel` werden `--env OTEL_EXPORTER_OTLP_ENDPOINT=…`, `--env OTEL_SERVICE_NAME=…`, `--env AHORNBLATT_OTEL=…` und `--env AHORNBLATT_OTEL_CONTENT=…` abgelehnt (nutze `--otel-endpoint`; der Dienstname ist der Name des Agenten). Ohne `--otel` gehen sie wie jedes andere `--env` durch, und `OTEL_EXPORTER_OTLP_HEADERS` geht immer durch: Es wird wie jeder `--env`-Wert im Deployment gespeichert, ist also kein Ort für ein Geheimnis.
- **Ein Image ohne `--spec`** funktioniert auch: Ein erzeugter Dienst (`spec generate --service`) hat keine Flags, also setzt `--otel` `AHORNBLATT_OTEL=1` (und mit `--otel-content` `AHORNBLATT_OTEL_CONTENT=1`) in seiner Umgebung ([Kapitel 11](11-code-erzeugen.md#als-http-dienst---service)). Images, die mit einem älteren ahornblatt gebaut wurden, kennen die Variable nicht und ignorieren sie, sie exportieren also nichts; baue das Image erneut.
- **Das Netzwerk.** Die NetworkPolicy `ahornblatt-mtls-callers` schränkt nur den *Eingang* ein (ihr `policyTypes` ist `Ingress`), der Weg des Pods hinaus zum Collector wird davon nicht berührt. Hat dein Cluster eine eigene Standardsperre für den Egress, erlaube dort den Port des Collectors.
- **`status`** zeigt `tracing: on (<Endpunkt>)` (mit `, with contents`, wenn `--otel-content` eingeschaltet ist) oder `tracing: off`; `status --json` hat `tracing` mit `endpoint` und `content` oder `null`. **`doctor`** hat die Zeile `agent <Name>: tracing` für einen Agenten mit eingeschaltetem Tracing. Ist der Endpunkt `http://<Service>.<Namespace>.svc[…][:Port]`, ist sie `ok`, wenn dieser Service existiert, und eine Warnung, wenn nicht (die Traces gingen verloren). Sie kontaktiert den Collector nie; eine andere URL wird nicht geprüft.

**Was du in Tempo siehst.** Jede Anfrage an den Agenten ist ein Trace mit dem Span `invoke_agent reviewer` (der Dienst ist der Name des Agenten), darunter die Spans `node …`, `chat <Modell>` und `execute_tool …`. Hat ein anderer Agent über SPIFFE aufgerufen ([nächster Abschnitt](#agenten-sich-gegenseitig-aufrufen-lassen)), hat der Span `invoke_agent` das Attribut `ahornblatt.caller` mit der SPIFFE-ID des Aufrufers. In Grafanas Explore mit der Tempo-Datenquelle findet TraceQL diese Aufrufe:

```
{ span.ahornblatt.caller = "spiffe://agentswork.de/ns/coordinator/sa/coordinator" }
```

Ohne Filter listet `{ resource.service.name = "reviewer" && span.ahornblatt.caller != nil }` jeden Aufruf, der von einem anderen Agenten kam.

**Ein Trace vom Aufrufer zum Ziel.** Ein Aufruf von einem Agenten zum anderen ist ein Trace, nicht zwei: Der aufrufende Agent schickt den W3C-Header `traceparent` mit seiner A2A- oder MCP-Anfrage ([Kapitel 9](09-betrieb.md#opentelemetry)), und der Span `invoke_agent` des aufgerufenen Agenten setzt den Trace fort. Deploye beide Agenten mit `--otel` (an denselben Collector). Im Trace hat `invoke_agent coordinator` den Span `execute_tool reviewer` darunter, und `invoke_agent reviewer` ist ein Kind dieses Spans. Die Dienste bleiben getrennt (`coordinator`, `reviewer`), sodass eine strukturelle TraceQL-Abfrage die Traces findet, die von dem einen zum anderen reichen:

```
{ resource.service.name = "coordinator" } >> { resource.service.name = "reviewer" }
```

`ahornblatt.caller` steht weiterhin auf `invoke_agent reviewer`, die Suche oben funktioniert also wie zuvor. Ein Agent ohne `--otel` sendet und setzt keinen Trace fort; seine Ziele starten dann eigene Traces.

## Begrenzen, was ein Agent erreichen darf (Egress)

Ein Harness schaltet die Policy mit `egress: true` ein: `agent deploy --harness` verhält sich dann wie mit `--egress` (das Flag daneben wird abgelehnt), und das Deploy des Studios sowie `build/<Name>/k8s/` nehmen die Policy auf. Ohne das Feld ändert sich nichts.

Alles, was ein Agent erreichen darf, folgt aus seiner Spec: die Modell-Hosts, die MCP-Server und entfernten Agenten, die `fetch`-Hosts, Jira, Git, OpenBao. `ahornblatt spec egress` listet diese Ziele, und `agent deploy --egress` macht daraus eine NetworkPolicy `ahornblatt-egress`, sodass ein `fetch` zu einem Host, der nicht in der Spec steht, oder ein direkter Verbindungsversuch vom Cluster blockiert wird.

```sh
ahornblatt spec egress reviewer.json
```

```text
run   http://localhost:11434  model (ollama)  [/model/provider]  (from OLLAMA_HOST)
run   https://acme.atlassian.net:443  Jira  [/builtin_tools/jira/base_url]
run   http://peer.team.svc:8080  agent peer (A2A)  [/agent_tools/peer/url]
```

`--format json` gibt ein Array mit `scheme`, `host`, `port`, `any_port`, `purpose`, `pointer` (bei einem Unteragenten mit der Spec-Datei), `phase` und `from_env` aus; `spec generate --dockerfile` schreibt dasselbe nach `app/egress.json`. Die Regeln der Liste:

- **Nie geraten.** Eine Adresse, die nur eine Variable kennt (`RKEV_BASE_URL`, eine `url_env` von pgvector, der OTLP-Endpunkt bei `--otel`), hat keinen Host, nur `from_env`. Eine Adresse mit Standardwert (die eines Modell-Providers: `api.openai.com`, `localhost:11434` für Ollama, die Standardregion von `bedrock`) hat den Standard, und `from_env` nennt die Variable, die sie ersetzen kann (`OPENAI_BASE_URL`, `OLLAMA_HOST`, `AWS_REGION`, …).
- **Ein `fetch`-Host im Cluster hat keinen festen Port.** `fetch.allowed_hosts` nennt Hosts ohne Ports, daher nimmt die Liste für einen externen Host 443 an (und 80 mit `allow_http`). Ein Cluster-Host (`<Service>.<Namespace>.svc`, `*.<Namespace>.svc`) darf auf jedem Port erreicht werden, den sein Service hat, etwa dem mTLS-Port eines anderen Agenten: Sein Eintrag hat `"port": null` und `"any_port": true`, und das Textformat zeigt `https://target.target.svc:*`.
- `phase: build` markiert, was nur beim Bauen des Images gebraucht wird: Registries der Tool-Pakete sowie Git-Quellen von Paketen und Skills. Zur Laufzeit werden sie nicht gebraucht, und `deploy` erlaubt sie nicht.
- Doppelte Einträge werden zusammengeführt (die Zwecke werden verbunden), Hostnamen sind klein geschrieben, die Reihenfolge ist fest.

Mit `agent deploy --egress` (braucht `--spec`) löst `deploy` `from_env` mit dem auf, was es weiß: den `--env`-Werten, der OpenBao-Adresse der Konfiguration des Agenten und dem `--otel-endpoint`. Dann schreibt es die NetworkPolicy `ahornblatt-egress` für die Pods des Agenten:

| Ziel | Regel |
|---|---|
| DNS | UDP und TCP 53 zu den Pods mit dem Label `k8s-app=kube-dns` im Namespace `kube-system` (k3s; `--egress-dns-namespace` und `--egress-dns-selector` ändern das); immer |
| Im Cluster (`<Service>.<Namespace>.svc`) | Der Namespace (Label `kubernetes.io/metadata.name`) und der Port. Eine NetworkPolicy wirkt auf den **Pod**-Port, daher liest `deploy` den Service und erlaubt dessen `targetPort`; ist der Service nicht da, erlaubt es den Service-Port und warnt. Ein `fetch`-Host im Cluster hat keinen festen Port („beliebiger Port“): `deploy` erlaubt die Pod-Ports **aller** Ports seines Service; bei einem Muster (`*.<Namespace>.svc`) oder einem Service, der noch nicht existiert (mit Warnung), erlaubt es den ganzen Namespace ohne Portbeschränkung |
| IP-Adresse (zum Beispiel `OLLAMA_HOST=http://10.1.2.3:11434`) | `ipBlock` `/32` (`/128`) und der Port |
| `localhost` | Keine Regel: Es bleibt im Pod |
| Externer Hostname | Nur nach Port, siehe unten |

**Die Grenze: keine Namen.** Eine einfache NetworkPolicy passt auf Adressen, nicht auf Namen. Ein externer Host wie `acme.atlassian.net` lässt sich daher nicht allein erlauben. Standardmäßig erlaubt die Policy seinen Port (443) zu jeder Adresse außerhalb der Pod- und Service-Bereiche des Clusters (`--cluster-cidr`, Standard die k3s-Bereiche `10.42.0.0/16` und `10.43.0.0/16`), und `deploy` warnt mit den Namen, die nur nach Port eingeschränkt sind; `agent status` zeigt `egress: <n> destinations, <m> only port-restricted`, und `doctor` listet sie. Mit `--egress-strict` werden sie weggelassen und **blockiert**; deploy sagt, welche. Namen zu erkennen braucht eine Policy-Engine, die FQDNs kennt, oder ein Egress-Gateway.

Weitere Grenzen:

- **Ports externer `fetch`-Hosts.** Liste und Policy nehmen für einen externen `fetch`-Host 443 an (und 80 mit `allow_http`), weil `allowed_hosts` keine Ports hat. Ein `fetch` zu einem externen Host auf einem anderen Port ist nicht abgedeckt und wird blockiert.
- **Die ersten Sekunden eines Pods.** NetworkPolicies werden vom Netzwerk-Plugin oder vom Policy-Controller asynchron angewendet. Auf k3s war ein neuer Pod einige Sekunden nach dem Start unbeschränkt, bis der Controller die Regeln angewendet hatte: Eine sofort gestartete Probe erreichte `example.com:80` und andere Hosts, die die Policy blockiert, dieselbe Probe nach 20 Sekunden nicht. Die ersten Sekunden eines Pods sind also möglicherweise nicht abgedeckt. Das ist eine Eigenschaft des Policy-Controllers des Clusters, nicht von ahornblatt; starte keine Arbeit, die den Cluster in diesem Fenster nicht verlassen darf.

```sh
ahornblatt-k8-ops agent deploy reviewer --image registry.example.com/ahornblatt:1.0 \
  --spec reviewer.json --env OLLAMA_HOST=http://10.1.2.3:11434 --egress
```

```text
NetworkPolicy reviewer/ahornblatt-egress (4 destinations, 1 only port-restricted): created
note: egress: peer.team port 8080 is port 9090 of its pods: the policy allows 9090
warning: egress: 1 external destination(s) can only be restricted by port, not by name (NetworkPolicies match addresses): acme.atlassian.net:443; `--egress-strict` leaves them out
```

Die Policy gehört zu dem, was `deploy` synchron hält: Ein erneutes Deploy aktualisiert sie, eines ohne `--egress` löscht sie, `agent undeploy` entfernt sie, und `agent remove` entfernt sie mit dem Namespace. Sie gehört nicht zur Pod-Vorlage, daher startet das Ändern nichts neu. Sie gilt nur für die Pods des Agenten; die Policy `ahornblatt-mtls-callers` (wer den Agenten aufrufen darf) bleibt getrennt. Ein Ziel, dessen Adresse aus OpenBao stammt (eine zugeordnete Variable), oder das kein `--env` nennt, bleibt unbekannt: `deploy` warnt, und keine Regel erlaubt es. Ein Cluster, der NetworkPolicies nicht durchsetzt, ignoriert die Policy; `doctor` prüft das.

## Agenten sich gegenseitig aufrufen lassen

Ein Agent kann einen anderen Agenten des Clusters über A2A aufrufen oder ihn als MCP-Server nutzen, und das Ziel erfährt dann, **wer** aufruft: Der Aufrufer weist seine SPIFFE-ID mit einem Zertifikat nach (mTLS, [Kapitel 9](09-betrieb.md)), und das Ziel ordnet diese ID einem Benutzer zu ([ADR-0109](../adr/0109-workload-identity-with-spiffe.md), Entscheidungen Q7–Q9). Niemand darf einen Agenten aufrufen, bevor sein Besitzer es erlaubt.

### Durchgang: coordinator ruft reviewer auf

Zwei Agenten: `reviewer` (das Ziel, [`13-pruefer.json`](beispiele/13-pruefer.json)) und `coordinator` (der Aufrufer, [`13-koordinator.json`](beispiele/13-koordinator.json)), der Entwürfe an den Reviewer weitergibt. Die Agenten laufen in den Namespaces `reviewer` und `coordinator`, und die Trust Domain ist `agentswork.de`, wie überall in diesem Kapitel.

1. **Lege beide Agenten an** (Identität, Namespace, OpenBao-Rolle; siehe den Durchgang oben):

   ```console
   $ ahornblatt-k8-ops agent add reviewer
   $ ahornblatt-k8-ops agent add coordinator
   ```

2. **Erlaube dem Coordinator, den Reviewer aufzurufen:**

   ```console
   $ ahornblatt-k8-ops agent allow reviewer --from coordinator
   agent reviewer (namespace reviewer) allows spiffe://agentswork.de/ns/coordinator/sa/coordinator as user coordinator: created
   ConfigMap reviewer/ahornblatt-callers: created
   NetworkPolicy reviewer/ahornblatt-mtls-callers (port 8443 from namespace coordinator; port 8080 from anywhere): created
   ```

3. **Schreibe die Spec des Coordinators.** Der Eintrag in `agent_tools` hat die Dienstadresse des Reviewers auf dem **mTLS-Port über https** und die SPIFFE-ID des Reviewers, `spiffe://<Trust Domain>/ns/reviewer/sa/reviewer` (`agent list` gibt sie aus):

   ```json
   "agent_tools": {
     "reviewer": {
       "url": "https://reviewer.reviewer.svc:8443",
       "description": "Reviews a short text and names its main problems",
       "auth": { "spiffe": { "id": "spiffe://agentswork.de/ns/reviewer/sa/reviewer" } }
     }
   }
   ```

   Der Coordinator legt sein Zertifikat vor und akzeptiert den Server nur, wenn er genau diese ID hat.

4. **Deploye beide**, zuerst den Reviewer (ein Modellserver wie Ollama muss erreichbar sein, siehe [Einen Agenten ausrollen](#einen-agenten-ausrollen)):

   ```console
   $ ahornblatt-k8-ops agent deploy reviewer --image registry.example.com/ahornblatt:1.0 \
       --spec examples/13-reviewer.json --env OLLAMA_HOST=http://ollama.ollama.svc:11434
   $ ahornblatt-k8-ops agent deploy coordinator --image registry.example.com/ahornblatt:1.0 \
       --spec examples/13-coordinator.json --env OLLAMA_HOST=http://ollama.ollama.svc:11434
   ```

   Passte die Spec des Coordinators nicht (kein `auth`, eine falsche ID, `http://` oder Port 8080, oder kein `allow`), gibt das Deploy des Coordinators für jedes Problem eine Warnung aus, zum Beispiel
   `warning: coordinator: agent_tools.reviewer (agent reviewer) calls agent reviewer, which has not allowed coordinator (…)
   (run `ahornblatt-k8-ops agent allow reviewer --from coordinator`)`; das Deploy läuft weiter.

5. **Rufe den Coordinator** aus dem Cluster mit seinem Server-Token auf (`secret get coordinator server-token --reveal`), wie in [Einen Agenten ausrollen](#einen-agenten-ausrollen):

   ```console
   $ curl -s http://coordinator.coordinator.svc:8080/run -H "Authorization: Bearer $TOKEN" \
       -H 'Content-Type: application/json' -d '{ "input": "Review: our new login page is fast but ugly." }'
   ```

   Der Coordinator schickt den Text per A2A über den mTLS-Port an den Reviewer; die Antwort ist die Prüfung des Reviewers in zwei Sätzen.

6. **Sieh, wer aufgerufen hat.** Der Reviewer ordnet die ID des Coordinators dem Benutzer `coordinator` zu, sodass der Aufruf dort eigene Gespräche, ein eigenes Gedächtnis und eigene Freigaben hat, und das Ereignis `agent_starting` des Reviewers hat das Feld `caller` mit `spiffe://agentswork.de/ns/coordinator/sa/coordinator` ([Kapitel 9](09-betrieb.md#agenten-rufen-agenten-mit-spiffe)): in den `agent`-Ereignissen von `/run/stream`, bei `spec serve --events` und als Attribut `ahornblatt.caller` des Spans `invoke_agent` mit OpenTelemetry. Deploye beide Agenten mit `--otel`, um den Aufruf als einen Trace in Tempo zu sehen ([Traces in Tempo](#traces-in-tempo)): `{ span.ahornblatt.caller = "spiffe://agentswork.de/ns/coordinator/sa/coordinator" }`. `agent deploy` startet `spec serve` ohne `--events`, daher zeigt `agent logs` die Ereignisse nicht.

7. **Gegenproben.** `agent deny reviewer --from coordinator` und der nächste Aufruf schlägt fehl: Bei durchgesetzter NetworkPolicy läuft die Verbindung in ein Zeitlimit, sonst antwortet der Reviewer mit `403`. Ein Aufrufer, der nie erlaubt war, bekommt dasselbe. `ahornblatt-k8-ops doctor` listet die Aufrufer, die Policy und die Aufrufe des Coordinators (unten).

### Die Befehle

```console
$ ahornblatt-k8-ops agent allow reviewer --from coordinator
agent reviewer (namespace reviewer) allows spiffe://agentswork.de/ns/coordinator/sa/coordinator as user coordinator: created
ConfigMap reviewer/ahornblatt-callers: created
NetworkPolicy reviewer/ahornblatt-mtls-callers (port 8443 from namespace coordinator; port 8080 from anywhere): created
$ ahornblatt-k8-ops agent callers reviewer
agent reviewer (namespace reviewer): 1 caller(s)
  spiffe://agentswork.de/ns/coordinator/sa/coordinator  user coordinator  agent coordinator  network policy: admitted
NetworkPolicy reviewer/ahornblatt-mtls-callers: matches
$ ahornblatt-k8-ops agent deny reviewer --from coordinator
```

- **`agent allow <Ziel> --from <Aufrufer> [--as <Benutzer>]`** schreibt die SPIFFE-ID des Aufrufers (`spiffe://<Trust Domain>/ns/<Namespace des Aufrufers>/sa/<Aufrufer>`; die Trust Domain kommt wie überall im Werkzeug vom SPIRE-Server) in die ConfigMap `ahornblatt-callers` im Namespace des Ziels, Schlüssel `callers.json`: `{ "<SPIFFE-ID>": "<Benutzer>" }`. Der Benutzer ist der Name des Aufrufers, sofern `--as` nichts anderes sagt; er ist der Benutzer der Aufrufe in den Gesprächen, dem Gedächtnis und den Freigaben des Ziels. Beide Agenten müssen existieren (`agent add`). Der Befehl ist wiederholbar und meldet `created`, `updated` oder `unchanged`.
- **Die NetworkPolicy `ahornblatt-mtls-callers`** wird mit der Liste synchron gehalten. Sie wählt die Pods mit dem Label `ahornblatt.io/agent=<Ziel>` aus und hat zwei Eingangsregeln: den HTTP-Port (8080) von überall (der Ingress, die Probes, Menschen mit Tokens) und den mTLS-Port (8443) nur aus den Namespaces der Aufrufer (`kubernetes.io/metadata.name`). Ohne Aufrufer gibt es gar keine Regel für den mTLS-Port: Eine Regel ohne `from` würde jeden einlassen. Eine von Hand geänderte Policy wird vom nächsten `allow` oder `deny` korrigiert.
- **`agent deny <Ziel> --from <Aufrufer>`** entfernt den Eintrag und den Namespace aus der Policy, auch für einen Aufrufer, der nicht mehr existiert. Auch er ist wiederholbar.
- **`agent remove <Name>`** nimmt den Agenten auch aus den Aufrufern und NetworkPolicies der anderen Agenten heraus, die ihn erlaubt hatten, sodass kein Eintrag hängen bleibt: Die Bestätigung listet sie, und die Ausgabe sagt `ConfigMap <ns>/ahornblatt-callers: <name> removed from the callers of <other>`.
- **`agent callers <Ziel> [--json]`** listet die IDs mit ihren Benutzern, den Agenten, zu dem jede gehört (`no such agent` bei einem hängenden Eintrag), ob die Policy ihren Namespace zulässt, und ob die Policy `matches`, von dem abweicht, was die Aufrufer verlangen (`differs`), oder `missing` ist.

### Die Prüfung der aufrufenden Spec

Hat eine Spec, die `agent deploy --spec` in den Cluster bringt, einen Eintrag `agent_tools` oder `mcp_servers`, dessen URL `<Name>.<Namespace>.svc` (oder `….svc.cluster.local`) eines anderen mit diesem Werkzeug eingerichteten Agenten ist, gibt `deploy` eine Warnung aus, niemals einen Fehler, wenn

- der Eintrag kein `auth.spiffe` hat oder seine `id` (`ids`, `trust_domain`) nicht die SPIFFE-ID dieses Agenten ist;
- die URL nicht `https` auf dem mTLS-Port des Ziels ist (die Prüfung entfällt bei `"mode": "jwt"`, das zum HTTP-Port geht);
- das Ziel diesen Aufrufer nicht erlaubt hat (`agent allow`; nur für Einträge mit `auth.spiffe`).

`doctor` zeigt dasselbe je deployedem Agenten als Zeile `agent <Name>: caller spec`, gelesen aus der ConfigMap `ahornblatt-agent` des Agenten; ein Agent, der aus einem Image ohne `--spec` deployt wurde, hat keine solche ConfigMap, und die Zeile sagt, dass seine Aufrufe nicht geprüft werden. Weitere Zeilen je Agent: `callers` (die ConfigMap existiert und lässt sich lesen; eine Warnung für jeden Eintrag, der einen Agenten nennt, der nicht mehr existiert, oder eine andere Trust Domain) und `NetworkPolicy` (sie passt zu den Aufrufern). **`doctor` kann nicht erkennen, ob der Cluster NetworkPolicies durchsetzt**: Die API nimmt sie in beiden Fällen an, und ein Netzwerk-Plugin, das sie ignoriert, lässt jeden Pod an den mTLS-Port (der Dienst selbst antwortet einem unbekannten Aufrufer weiterhin mit `403` und lehnt einen Pod ohne Zertifikat ab). Deshalb endet es mit der Warnung `NetworkPolicy enforcement`; um sicher zu sein, starte einen Pod in einem Namespace, den kein Agent erlaubt, und probiere den Port aus: `nc -zv -w 3 <Agent>.<Namespace>.svc 8443` muss in ein Zeitlimit laufen, oder führe die Live-Prüfung aus: `ahornblatt-k8-ops doctor --live`.

**Die Live-Prüfung (`doctor --live`).** Anders als jede andere `doctor`-Prüfung schreibt sie in den Cluster, daher läuft sie nur, wenn du sie verlangst. Sie misst, was die API nicht sagen kann: Für jeden deployten Agenten, der die Policy `ahornblatt-mtls-callers` hat, startet sie einen kurzlebigen Pod, der kein erlaubter Aufrufer ist, und versucht den mTLS-Port und den HTTP-Port des Agenten. Der Pod läuft im Namespace `ahornblatt-netpol-check` (Labels `app.kubernetes.io/managed-by=ahornblatt-k8-ops` und `ahornblatt.io/component=netpol-check`, restricted Pod Security, nie der Namespace eines Agenten); ein Job führt `nc -z -w 3` aus `busybox:1.36` aus (`--probe-image` wählt ein anderes Image mit `sh` und `nc`), mit einem Pod, der den restricted-Standard erfüllt (numerischer Nicht-root-Benutzer, seccomp `RuntimeDefault`, keine Capabilities, kein Service-Konto-Token) und einer Frist von 60 Sekunden. Job und Namespace werden danach wieder gelöscht, auch wenn die Probe fehlschlägt oder das Zeitlimit überschreitet (`--keep` lässt sie stehen, damit du das Log des Pods lesen kannst). Ein Namespace dieses Namens ohne die beiden Labels gehört nicht uns und wird nie angefasst. Das Ergebnis ersetzt die Warnung `NetworkPolicy enforcement`, mit einer Zeile je Agent: Ist der mTLS-Port geschlossen und der HTTP-Port offen, ist das `enforced` (`ok`); ist der mTLS-Port offen, ist das `NOT enforced` (`fail`, Exit-Code 1: jeder Pod erreicht den Port); antwortet keiner der beiden Ports, ist das `inconclusive` (`warn`: der Probe-Pod hat vielleicht kein Netzwerk oder DNS). Ohne deployten Agenten gibt es nichts zu prüfen, und nichts wird angelegt. Die kubeconfig braucht das Recht, Namespaces anzulegen und zu löschen, Jobs anzulegen und Pods und deren Logs zu lesen.

**Wie schnell `allow` und `deny` wirken.** Kubernetes kopiert eine geänderte ConfigMap mit Verzögerung in einen laufenden Pod, meist 30–90 Sekunden, und der Dienst liest die Datei innerhalb von 2 Sekunden danach. In der Live-Prüfung kam bei einem `deny` die erste `403` nach etwa 40 Sekunden, ohne Neustart. Eine Änderung der NetworkPolicy kappt bereits offene Verbindungen nicht, etwa den Verbindungspool eines aufrufenden Agenten, sodass ein entfernter Aufrufer den Port noch eine Weile erreichen kann. Die Datei mit den Aufrufern lehnt ihn ab.

## Im Auftrag von Personen handeln

`ahornblatt-k8-ops identity install` startet den Identitätsdienst aus [ADR-0111](../adr/0111-delegation-with-transaction-tokens.md) im Namespace `identity` mit einer eigenen SPIFFE-Identität und einem OpenBao-Transit-Schlüssel, der die Txn-Tokens signiert; `agent deploy --identity` verbindet einen Agenten damit, und `identity allow <Agent>` erlaubt einem Eingangsagenten, Tokens für Personen anzufordern. [Kapitel 14](14-im-auftrag-von-personen.md#im-cluster-mit-ahornblatt-k8-ops) erklärt es, und [`examples/delegation/`](../../examples/delegation/README.md) führt es mit Entra Local und `ahornblatt login` durch. Nach einem Update von `ahornblatt-k8-ops` führe `openbao setup` erneut aus: Seine Policy deckt jetzt den Identitätsdienst ab.

## Die Trust Domain umstellen

`trust-domain set <Domain>` ändert die Trust Domain eines laufenden SPIRE samt allem, was sie enthält. Es ist die eine Änderung in diesem Kapitel, die sich nicht durch erneutes Ausführen eines Befehls rückgängig machen lässt: **jede SPIFFE-ID ändert sich** (`spiffe://alt/ns/reviewer/sa/reviewer` wird zu `spiffe://neu/ns/reviewer/sa/reviewer`), jede Workload bekommt eine neue SVID, und der SPIRE-Server startet mit einer leeren Datenbank und einer neuen CA, weil die CA einer Trust Domain nicht umbenannt werden kann. Alles, was noch die alte Domain nennt und nicht Teil der Änderung ist, **hört auf zu funktionieren**.

```console
$ ahornblatt-k8-ops trust-domain set agentswork.de --consumers trust-domain-consumers.toml
```

Ohne `--apply` gibt das nur den Plan aus und ändert nichts:

- wo die Domain jetzt steht (Konfiguration von SPIRE-Server, -Agent und -Controller-Manager, der OIDC-Provider, die CA im Bundle des Servers, der gebundene Subject jeder Rolle `agent-*` in OpenBao);
- jede ConfigMap mit den genauen Zeilen, die sich ändern (`- trust_domain = "alt"` / `+ trust_domain = "neu"`): in der Konfiguration von SPIRE-Server und -Agent nur die Zuweisung `trust_domain`, im Controller-Manager `trustDomain:`, im OIDC-Provider das `trust_domain` von `workload_api`; Zeilen, die danach noch die alte Domain nennen (etwa ein `jwt_issuer`), werden als Warnung aufgelistet und nicht angefasst;
- das Volume, das neu entsteht (das StatefulSet auf 0 skalieren, die PVC löschen, wieder hochskalieren), und das Warten auf das neue Bundle;
- die Neustarts (Agenten, OIDC-Provider, spire-controller-manager, falls es ein Deployment ist) und die OpenBao-Rollen mit altem und neuem Subject;
- die Verbraucher (unten), was unberührt bleibt, und was die Änderung bedeutet.

Mit `--apply` fragt es nach einer Bestätigung (`--yes` überspringt sie; ohne Terminal und ohne `--yes` bricht es ab) und führt dann diese Schritte in dieser Reihenfolge aus:

1. **Backup**: `--backup <Datei>` (Standard `trust-domain-backup-<UTC-Zeitstempel>.json` im Arbeitsverzeichnis; eine vorhandene Datei wird nie überschrieben, und kann sie nicht geschrieben werden, ändert sich nichts). Es enthält die vollständigen Objekte jeder ConfigMap, die neu geschrieben wird, des StatefulSets, der DaemonSets und Deployments, die neu gestartet werden, und die OpenBao-Rollen. Kein Secret wird gelesen, und kein Geheimniswert steht darin. Die Datei wird nur für ihren Besitzer lesbar angelegt.
2. **Die Konfiguration** wird wie im Plan neu geschrieben.
3. **Die Daten des Servers werden neu angelegt**: Das StatefulSet wird auf 0 skaliert (die Replikazahl bleibt währenddessen in der Annotation `ahornblatt.io/trust-domain-replicas`), das Werkzeug wartet, bis sein Pod weg ist, löscht die PVC des Datenvolumes, skaliert zurück und wartet, bis er bereit ist.
4. **Es wartet**, bis die Bundle-ConfigMap (die des Notifiers `k8sbundle`; Name und Namespace aus der Konfiguration des Servers, Standard `spire-bundle`) eine CA mit der URI-SAN `spiffe://<neu>` hat. Erst dann werden die SPIRE-Agenten (Neustart-Annotation am DaemonSet), spire-controller-manager (falls es ein Deployment ist) und der OIDC-Provider neu gestartet, jeweils mit Warten, bis sie bereit sind.
5. **OpenBao**: Das `bound_subject` jeder Agenten-Rolle wird auf die neue SPIFFE-ID gesetzt (lesen, ändern, schreiben: alle anderen Felder bleiben).
6. **Verbraucher** werden neu geschrieben und neu gestartet.
7. **Prüfung**: Jede Stelle hat die neue Domain (die Übereinstimmung, die `doctor` für die Trust Domain prüft). Der Exit-Code ist 1, wenn nicht, und der Fehler sagt, welcher Schritt fehlschlug und wo das Backup liegt.

`--timeout <Sekunden>` (Standard 300) gilt für jedes Warten; ein Zeitlimit ist ein Fehler, der nennt, worauf gewartet wurde.

Um zum Stand vor einer Änderung zurückzukehren, siehe [Aus einem Backup wiederherstellen](#aus-einem-backup-wiederherstellen).

**Es lehnt ab** (mit dem Grund, ohne etwas zu ändern), wenn sich die Daten des SPIRE-Servers nicht einfach neu anlegen lassen – der `DataStore "sql"` ist nicht `sqlite3`, oder seine Datei oder die Schlüssel des `KeyManager "disk"` liegen nicht auf einer Volume-Claim-Vorlage des StatefulSets – und wenn die Konfiguration Föderation enthält (`federation { ... }` oder `federates_with`): Das Ändern föderierter Trust Domains liegt außerhalb des Umfangs. Es lehnt auch ab, wenn der Cluster außer der neuen Domain mehr als eine weitere Domain hält, wenn ein Verbraucher nicht existiert und wenn ein StatefulSet auf 0 skaliert ist, ohne die Notiz.

**Einen Lauf wiederholen.** `trust-domain set <aktuelle Domain>` gibt `already <Domain>, nothing to do` aus. Ist ein Lauf mittendrin fehlgeschlagen (ein Zeitlimit, eine verlorene Verbindung), führe denselben Befehl erneut aus: Der Plan zeigt den gemischten Zustand (Stellen, die die neue Domain schon haben, bleiben unberührt), und `--apply` bringt die Sache zu Ende. Das Volume des Servers wird nur neu angelegt, solange seine Bundle-CA noch die alte Domain hat. Behalte das erste Backup: Ein zweiter Lauf schreibt ein neues, das schon einen Teil der Änderung enthält. Nennt nichts im Cluster mehr die alte Domain, aber ein Verbraucher wurde nicht fertig, übergib `--from <alte Domain>` mit der Verbraucher-Datei.

### Verbraucher

Auch andere Systeme halten die Trust Domain (eine ACL, die Agenten nach SPIFFE-ID benennt, die Konfiguration eines Servers). Das Werkzeug kennt sie nicht, daher listest du sie in einer TOML-Datei auf ([Beispiel für scion](../../examples/k8-ops/trust-domain-consumers.toml)):

```toml
[[configmap]]            # rewritten
namespace = "scion"
name = "scion-server"
keys = ["acl.toml", "scion-server.toml"]   # optional: all keys of the ConfigMap by default

[[restart]]              # restarted after the new bundle is in place
kind = "Deployment"      # Deployment | StatefulSet | DaemonSet
namespace = "scion"
name = "scion-server"
```

Im Text eines Verbrauchers werden nur `spiffe://<alt>`, gefolgt von `/`, einem Anführungszeichen, Leerraum oder dem Textende, sowie die genau zitierten Zeichenketten `"<alt>"` und `'<alt>'` ersetzt. Ein bloßes Vorkommen (`foo.<alt>`, `https://<alt>/`) bleibt, und der Plan listet solche Zeilen als Warnung, weil sie vielleicht eine Entscheidung von Hand brauchen. Die ConfigMaps werden neu geschrieben, nachdem das neue Bundle steht, und die Workloads danach neu gestartet.

**Fehlt ein Verbraucher in der Datei**, behält er die alte Domain: Seine ACLs passen nicht zu den neuen SPIFFE-IDs, und seine Workloads können die neuen SVIDs nicht prüfen, also bricht er, bis du ihn änderst. Suche vor dem Anwenden im Cluster nach der alten Domain (`kubectl get configmaps -A -o yaml | grep alt.example`).

### Aus einem Backup wiederherstellen

`trust-domain restore <Backup>` bringt den Cluster in den Zustand zurück, den ein Backup von `trust-domain set` festhält: die Trust Domain, die der Cluster vor diesem `set` hatte (das `from` des Backups).

```
$ ahornblatt-k8-ops trust-domain restore trust-domain-backup-20261114T153000Z.json
$ ahornblatt-k8-ops trust-domain restore trust-domain-backup-20261114T153000Z.json --apply
```

Optionen: `--apply`, `--yes`, `--backup <Datei>` (wohin das Backup des aktuellen Zustands kommt) und `--timeout <Sekunden>`, wie bei `set`. Ohne `--apply` gibt es nur den Plan aus; mit ihm fragt es nach (`--yes` überspringt die Frage; ohne Terminal und ohne `--yes` bricht es ab). Eine Datei, die kein Backup dieses Werkzeugs ist (kein JSON, von einem anderen Programm geschrieben, ein Format, das es nicht kennt, kein gültiges `from`), wird mit dem Grund abgelehnt.

**Der Plan** zeigt je ConfigMap des Backups und je Schlüssel die Zeilen, die sich vom Backup unterscheiden (`-` ist, was der Cluster jetzt hat, `+` das, was die Wiederherstellung schreibt), die Daten des SPIRE-Servers, falls sie neu angelegt werden müssen, die Neustarts und die OpenBao-Rollen mit den Feldern, die sich ändern. Eine Wiederherstellung schreibt ganze Schlüssel zurück, macht also auch jede andere Änderung an diesen Zeilen seit dem Backup rückgängig; solche Zeilen (die keine der beiden Trust Domains nennen) werden gesondert in einer Warnung aufgelistet, sieh sie dir an, bevor du anwendest.

**Was sie tut**, in dieser Reihenfolge (wie `set`, nur in die andere Richtung):

1. **Backup des aktuellen Zustands** (`--backup`, Standard `trust-domain-backup-<UTC-Zeitstempel>.json`; dasselbe Format, überschreibt nie eine Datei, und ändert nichts, wenn sie nicht geschrieben werden kann). Eine Wiederherstellung lässt sich durch Wiederherstellen *dieser* Datei rückgängig machen.
2. **ConfigMaps**: Nur das `data` der ConfigMaps im Backup wird geschrieben (ein Merge-Patch mit den Schlüsseln des Backups; Schlüssel, die im Cluster, aber nicht im Backup stehen, bleiben). Eine ConfigMap, die nicht mehr existiert, wird namentlich abgelehnt.
3. **Die Daten des Servers werden neu angelegt**, wenn seine CA die wiederhergestellte Domain nicht enthält (wie `set` es tut: auf 0 skalieren, die Volume-Claim löschen, zurückskalieren).
4. **Wartet** auf eine CA der wiederhergestellten Domain im Bundle und startet dann die SPIRE-Agenten, spire-controller-manager (falls vorhanden), den OIDC-Provider und die Verbraucher-Workloads aus dem Backup neu.
5. **OpenBao-Rollen**: Jedes Feld der Rollen im Backup wird zurückgeschrieben (lesen, ändern, schreiben), aber nur für Agenten, die noch existieren. Die Rolle eines inzwischen entfernten Agenten wird übersprungen (der Plan sagt es) und nicht zurückgegeben. Rollen seit dem Backup hinzugekommener Agenten bleiben, wie sie sind; die Prüfung meldet sie als Warnungen, und `agent add <Name>` bindet sie an die aktuelle Domain.
6. **Prüfung** wie bei `set`: die wiederhergestellte Domain an jeder Stelle, jede Rolle an das richtige Subject gebunden. Der Exit-Code ist sonst 1, mit dem fehlgeschlagenen Schritt und beiden Dateien: dem Backup, aus dem wiederhergestellt wird, und dem Backup des Zustands davor.

Es lehnt ab, was `set` dort ablehnt, wo es zutrifft: Föderation und (wenn die Daten des Servers neu angelegt werden müssen) einen Datenspeicher, der nicht SQLite auf einer Volume-Claim-Vorlage ist.

**Was sie nicht wiederherstellt:** Metadaten, Labels und Annotationen der ConfigMaps (nur `data`); Workloads außer durch einen Neustart; Secrets (keines ist in einem Backup); seit dem Backup hinzugekommene oder entfernte Agenten; und die alte Datenbank und CA des SPIRE-Servers: Die Daten werden neu angelegt, also bekommt jede Workload wieder eine neue SVID.

**Einen Lauf wiederholen.** Entspricht der aktuelle Zustand schon dem Backup (die Daten seiner ConfigMaps, seine Rollen und eine CA seiner Domain im Bundle), gibt es `already as in the backup, nothing to do` aus, endet mit 0 und schreibt kein Backup. Eine Wiederherstellung, die unterbrochen wurde (ein Zeitlimit, eine verlorene Verbindung), wird beendet, indem du sie mit derselben Backup-Datei und einer neuen `--backup`-Datei erneut ausführst; der Plan zeigt, was übrig ist.

Von Hand (etwa bei einem Backup, dessen ConfigMaps nicht mehr existieren): Das Backup ist einfaches JSON mit den Objekten, wie sie waren. Ziehe ein Objekt heraus (`jq '.configmaps[] | select(.metadata.name=="spire-server")' backup.json`), lege es an oder patche es (`kubectl patch configmap spire-server -n spire-system --type merge -p '{"data": {...}}'`), und führe `restore` erneut aus, oder starte die Workloads neu und schreibe die Rollen (`openbao_roles`: `mount`, `name`, `data`) mit `bao write auth/<mount>/role/<name> @-` zurück.

## Wenn etwas nicht stimmt

Führe `doctor` aus: Seine Hinweise nennen den Befehl, der die Zeile behebt. Typische Fälle: *die Trust Domain ist nicht überall gleich* (der Wert des SPIRE-Servers ist die Referenz; wurde ein `trust-domain set` unterbrochen, führe es erneut aus, um es zu beenden), *die Rolle eines Agenten ist an ein anderes Subject gebunden* (`agent add <Name>` erneut), *die alte gemeinsame Rolle `ahornblatt-agents`* (aus dem Beispiel: Sie erlaubt ihren Agenten, die Geheimnisse aller Agenten zu lesen; Rollen je Agent ersetzen sie).

Ein Aufruf eines anderen Agenten oder MCP-Servers mit falscher `auth.spiffe` scheitert so:

```text
A2A over HTTP: TLS handshake with https://reviewer.reviewer.svc:8443/.well-known/agent-card.json failed: the server is spiffe://agentswork.de/ns/reviewer/sa/reviewer, expected spiffe://agentswork.de/ns/intruder/sa/intruder; the call was not executed
```

Setze `auth.spiffe.id` auf die Identität, die die Meldung nennt (`ahornblatt-k8-ops agent list` zeigt sie). `no connection … (refused or given up …)` bedeutet dagegen, dass der Port nicht erreichbar ist: Der Agent ist nicht deployt, oder eine NetworkPolicy hält den Aufrufer draußen (`ahornblatt-k8-ops agent callers <Ziel>`).

## Grenzen dieser Stufe

- `trust-domain restore` stellt nur wieder her, was ein Backup von `trust-domain set` enthält (ConfigMap-Daten, Rollen); die alte Datenbank und CA des SPIRE-Servers kann es nicht zurückbringen.
- Das Programm ist noch nicht Teil der Container-Images.
- `trust-domain set` und `restore` schreiben die Rollen der Agenten neu, nicht die Rolle `ahornblatt-identity` des Identitätsdienstes: Führe danach `identity install` erneut aus (es bindet die Rolle an die aktuelle Trust Domain).
- Wofür ein Agent seine Identität außer zum Aufrufen von Agenten und MCP-Servern nutzen darf (`fetch.auth`, `git.auth`, `workload_api`), steht in der Spec ([Kapitel 3](03-tools.md)); `agent deploy` ändert dafür nichts, aber der Pod braucht den SPIFFE-Socket wie bei jeder Identitätsnutzung. [`examples/test-git-server/`](../../examples/test-git-server/README.md) enthält einen Test-Git-Server, um `git.auth` in deinem Cluster auszuprobieren.
- Nur ein Replikat; `agent deploy` skaliert nicht, richtet kein Autoscaling ein und verwaltet kein TLS.
- Ein wiederholter Lauf vergleicht mit dem, was das Werkzeug zuletzt angewendet hat (die Annotation `ahornblatt.io/applied-hash` auf jedem Objekt), bemerkt also keine Änderung, die von Hand an einem Objekt gemacht wurde, das es verwaltet; `doctor` prüft die Teile, die für den Zugriff wichtig sind (Rolle, Policy, Labels).

Zu den Interna (die Crates, `FakeCluster`, wie ein Befehl hinzukommt, die Fallen aus den Live-Prüfungen) siehe [Entwicklerhandbuch Kapitel 9](../entwickler/09-identitaet-zugangsdaten-und-cluster-werkzeug.md).
