# 16 – ahornblatt studio: Specs zeichnen

> **Enterprise** – ahornblatt studio ist nicht Teil der Open-Source-Distribution; sein Code steht nicht im öffentlichen Repository. Dieses Kapitel dokumentiert es für Nutzer der Enterprise-Edition.

ahornblatt studio ist ein visueller Editor für deine Specs. Du zeichnest den Ablauf eines Agenten auf einer Zeichenfläche – Knoten aus der Palette, Kanten dazwischen – und das Studio schreibt die Spec-JSON, die du aus den vorigen Kapiteln kennst. Nichts wird übersetzt: Die Zeichenfläche bearbeitet die Spec-Datei direkt, also ist das, was du siehst, genau das, was `ahornblatt spec run` ausführt.

Dieses Kapitel behandelt Teil 1 und 2a des Studios: lokale Workspaces – eigenständige Projekte, jedes ein Ordner mit Specs –, das Zeichnen und das Ausführen einer Spec direkt im Studio mit Live-Ereignissen, Freigaben, API-Schlüsseln und Modelllisten, in einer IDE-ähnlichen Oberfläche mit Reitern, Bereichen und einer Befehlspalette – und das gemeinsame Zeichnen mit einem Coding-Agenten wie Claude Code, der dieselben Specs über MCP bearbeitet, während du zusiehst. GitHub-Workspaces kommen später; der Kopfbereich zeigt sie deaktiviert an.

## Das Studio starten

Das Studio ist ein Programm, `ahornblatt-studio`, das den Editor in deinem Browser ausliefert. Baue den Editor einmal und starte das Studio:

```bash
cd studio/web && npm ci && npm run build && cd ../..
cargo run -p ahornblatt-studio -- serve --web studio/web/out
```

Öffne <http://127.0.0.1:8090>. Das Studio lauscht nur auf deinem eigenen Rechner; eine Anmeldung gibt es noch nicht. Es hält seine Workspaces in `~/ahornblatt-studio/workspaces` (`--root <Verzeichnis>` für einen anderen Ordner); `--workspace <Verzeichnis>` arbeitet nur mit diesem einen Ordner, `--addr` wählt eine andere Adresse, `--config-dir` einen anderen Ordner für deine API-Schlüssel (Standard `~/.config/ahornblatt/studio`), `--mcp-token` ein festes Token für Coding-Agenten (siehe [Gemeinsam mit einem Coding-Agenten zeichnen](#gemeinsam-mit-einem-coding-agenten-zeichnen)).

Das Skript `scripts/studio.sh` erledigt all das auf einmal: Es installiert die Pakete des Frontends, baut Backend und Frontend und startet das Studio auf `~/ahornblatt-studio/workspaces`. Beim ersten Mal legt es den Workspace „examples“ mit Kopien der Beispiel-Specs an (damit die Originale unberührt bleiben) – oder, wenn du das Studio schon früher benutzt hast, trägt dein altes `~/ahornblatt-studio-workspace` als „examples“ ein und lässt seine Dateien, wo sie sind:

```bash
scripts/studio.sh             # backend on :8090 and the editor with hot reload on http://127.0.0.1:3008
scripts/studio.sh --static    # static export, everything on http://127.0.0.1:8090
scripts/studio.sh --build-only
```

`--root <Verzeichnis>` wählt einen anderen Wurzelordner, `--workspace <Verzeichnis>` einen einzelnen Ordner, `--host 0.0.0.0` macht es von außerhalb eines Containers erreichbar; `--help` listet alle Optionen. Strg+C beendet alles.

## Workspaces

Ein Workspace ist ein eigenes Projekt: ein Ordner mit Specs, den Dateien, auf die sie verweisen, einer Tool-Richtlinie (`ahornblatt.toml`) und einer Lock-Datei (`ahornblatt.lock`). Validierung, Dateiverweise und Vorlagen funktionieren innerhalb des geöffneten Workspaces; ein anderer Workspace sieht seine Dateien nie.

Ohne geöffneten Workspace zeigt das Studio seine **Startseite**: jeden Workspace mit Name, Beschreibung, ob er *eigen* oder *registriert* ist, der Anzahl der Specs und dem Ordner.

- **Neuer Workspace** fragt nach einem Namen, einer Beschreibung und womit er beginnt: *Leer* (eine erste Spec, `agent.json`, sofort lauffähig), *Die Beispiele des Nutzerhandbuchs* (eine Kopie davon) oder *Eine Kopie eines anderen Workspaces*. Das Studio legt dafür einen Ordner im Wurzelordner an und öffnet ihn.
- **Ordner registrieren** macht einen bestehenden Ordner zu einem Workspace – ein eigenes Projekt oder `docs/user-guide/examples` selbst. Gib den Pfad (`/home/me/agents` oder `~/agents`) und, wenn du möchtest, einen Namen an. Die Dateien bleiben, wo sie sind, und das Studio schreibt nichts in den Ordner; es vermerkt den Ordner in `.registry.json` des Wurzelordners.
- **Umbenennen** (der Stift) ändert Name und Beschreibung; die ID in der Adresse bleibt.
- **Löschen** (der Papierkorb): Bei einem eigenen Workspace tippst du zur Bestätigung seine ID, und sein Ordner mit allen Dateien darin wird gelöscht. Ein registrierter Ordner wird nur aus der Liste entfernt; seine Dateien bleiben.

Der geöffnete Workspace ist Teil der Adresse, `http://127.0.0.1:8090/?w=examples`, sodass ein Neuladen oder ein Lesezeichen ihn wieder öffnet. Eine Adresse mit einem Workspace, den es nicht mehr gibt, zeigt die Startseite mit einem Hinweis.

Im Kopfbereich, neben *ahornblatt studio*, steht der **Umschalter**: der Name des geöffneten Workspaces, ein Menü mit den zuletzt geöffneten und *Alle Workspaces…* (die Startseite). Die Statusleiste zeigt, ob der Workspace eine Tool-Richtlinie (`policy:`) und eine Lock-Datei (`lock:`) hat. Beim Wechseln fragt das Studio zuerst, wenn ein Spec- oder Dateireiter ungespeicherte Änderungen hat, und schließt sie dann.

Mit `--workspace <Verzeichnis>` hat das Studio genau diesen einen Workspace (benannt nach dem Ordner): Die Startseite listet ihn, und Anlegen, Registrieren, Umbenennen und Löschen werden nicht angeboten.

## Zwei Ebenen: Übersicht und Ablauf

Eine Spec öffnet sich auf ihrer **Übersicht**: ein Knoten für den Agenten – Name, Modell mit seinen Ersatzmodellen, die Art des Agenten (nächster Abschnitt), der Anfang des System-Prompts, Grenzen – und ein Knoten für jede ihrer Ressourcen, mit ihm verbunden:

| Ressourcenknoten | Teil der Spec |
|---|---|
| Tool | ein Eintrag von `tools` |
| Tool-Datei, Tool-Ordner | ein Eintrag von `tool_files`, `tools_dir` |
| Tool-Paket | ein Eintrag von `tool_packages` |
| eingebaut: *Gruppe* | die Tools aus `builtin_tools` einer Gruppe (Dateien, git, kv, todo, …) |
| MCP *Name* | ein Eintrag von `mcp_servers` |
| Agent *Name* | ein Eintrag von `agent_tools` (eine lokale Spec oder ein A2A-Agent) |
| Wissen, Langzeitgedächtnis | `knowledge`, `long_term_memory` |
| Skills | ein Eintrag von `skills` |
| selbst gebaute Tools | `self_tools` |
| System One (RKEV) | aus dem Ablauf abgeleitet, kein Abschnitt der Spec: ein Knoten `decide` mit `decider: system_one` (siehe unten) |

Wähle eine Ressource aus, um ihren Teil der Spec rechts als JSON zu bearbeiten. Wähle den Agenten aus, um Name, Modell und System-Prompt zu bearbeiten.

Entscheidungen (Knoten `decide`) sind Schritte des Ablaufs und stehen deshalb **nicht** auf der Übersicht: Du findest sie im Reiter *Ablauf*.

### Die Art des Agenten

Das Abzeichen oben am Agentenknoten sagt, welche Art von Agent die Spec beschreibt (in Großbuchstaben wie die anderen Abzeichen):

| Angezeigt | Die Spec hat |
|---|---|
| **Agent** | eine fertige `strategy` (`single_run`, `react`, `chat`, `verified`) |
| **Graph-Agent** | einen eigenen `graph` ohne Planerknoten |
| **Planer-Agent** | einen eigenen `graph` mit einem Knoten `plan` oder `goap`, im Hauptgraphen oder in einem Subgraphen |

Ein Graph- oder Planer-Agent zeigt außerdem eine einzeilige Zusammenfassung seines Ablaufs, etwa `Graph: 5 nodes, 1 decision`; `1 decision`, `2 subgraphs` und `1 planner` erscheinen nur, wenn es welche gibt. Die Knoten der Subgraphen werden mitgezählt, das implizite `start` und `finish` nicht. Ein Klick auf die Zusammenfassung öffnet den Reiter *Ablauf*. Ein Agent mit einer Strategie zeigt stattdessen seine Strategie mit *Ablauf anzeigen* und *Als Graph bearbeiten* (siehe [Der Ablauf](#der-ablauf)). Der Inspektor zeigt dasselbe, wenn der Agent oder nichts ausgewählt ist.

### System One als Ressource

Hat ein Knoten `decide` des Hauptgraphen oder eines Subgraphen `decider: system_one` (siehe [Kapitel 4](04-ablaeufe.md)), zeigt die Übersicht eine Ressource, **System One (RKEV)**, in einer eigenen Farbe (pink), verbunden mit dem Anschluss **Ressourcen** des Agenten – ein externer Dienst, wie ein MCP-Server. Sie ist aus dem Ablauf abgeleitet und kein Abschnitt der Spec, daher lässt sie sich nicht trennen, parken oder löschen: Sie hat keine solchen Aktionen, der Hinweis sagt warum, und sie verschwindet, wenn kein Knoten `decide` System One mehr verwendet. Ihr Inspektor listet die Knoten `decide`, die es verwenden (ein Klick öffnet den Ablauf und wählt diesen Knoten aus), und nennt die Variablen `RKEV_BASE_URL` (erforderlich) und `RKEV_API_KEY` (optional), jede als *gesetzt* oder *nicht gesetzt* in der Umgebung des Studio-Prozesses angezeigt – nie der Wert.

### Ports

Der Agentenknoten hat für jede Gruppe von Ressourcen einen benannten Anschluss an seiner linken Kante:

| Anschluss | Nimmt |
|---|---|
| Tools | Tools, Tool-Dateien, den Tool-Ordner (`tools_dir`), eingebaute Tool-Gruppen, Tool-Pakete (`tool_packages`), selbst gebaute Tools |
| Agenten | `agent_tools`: andere Agenten, lokale Specs oder entfernte A2A-Agenten |
| Ressourcen | MCP-Server (`mcp_servers`), `knowledge`, `long_term_memory` |
| Skills | `skills` |

Darüber zeigt **Eingabe** den Typ der `input` der Spec; rechts **Ausgabe** den Typ ihrer `output`. Jede Ressource hat einen Ausgang, **Agent**. Jede Anschlussgruppe hat eine Farbe für ihre Buchse und die Verbindungen (Tools grün, Agenten orange, Ressourcen lila, Skills rosa); ein Ressourcenknoten behält die Farbe seiner Art (ein Tool-Paket ist limette, Wissen cyan, Gedächtnis bernstein). Eine Ressource verbindet sich nur mit dem Anschluss ihrer Gruppe: Ein Skill auf *Ressourcen* fallen zu lassen verbindet nichts, und das Studio sagt, welchen Anschluss er braucht („A skill does not connect to Resources: its port is Skills.“). Beim Ziehen einer Verbindung wird der passende Anschluss hervorgehoben. Entscheidungen (Knoten `decide`) gehören zum Ablauf und haben auf der Übersicht keinen Knoten.

### Verbinden, trennen, löschen

Die Verbindungen **sind** die Spec: Was mit dem Agenten verbunden ist, steht in der Spec-Datei.

- **Verbinden** eine Ressource, indem du vom Ausgang *Agent* zu ihrem Anschluss am Agenten ziehst (oder in dem Inspektor auf **Verbinden** klickst). Sie wird an ihrer Stelle in die Spec geschrieben – ein Tool in `tools`, ein MCP-Server unter seinem Namen in `mcp_servers` (`server_2`, wenn der Name vergeben ist), und so weiter.
- **Trennen**, indem du die Verbindung anklickst und Entf drückst, mit dem Kontextmenü der Verbindung oder der Ressource oder mit **Trennen** im Inspektor. Die Ressource verlässt die Spec, bleibt aber auf der Zeichenfläche, gestrichelt und grau, markiert als *nicht verbunden*. Ihre Konfiguration bleibt (*geparkt*) in der Layout-Datei erhalten, sodass Wiederverbinden genau das zurückschreibt, was sie war. Eine geparkte Ressource wird nicht validiert: Sie ist nicht Teil der Spec. Wähle sie aus, um ihre Konfiguration zu bearbeiten.
- **Löschen** einer Ressource (Entf auf dem ausgewählten Knoten, das Kontextmenü, **Löschen** im Inspektor), um sie aus Spec und Zeichenfläche zu entfernen.

Die Palette der Übersicht legt ein neues Tool, einen MCP-Server, einen Agenten als Tool, ein Tool-Paket, Wissen, Langzeitgedächtnis, Skills oder eine eingebaute Tool-Gruppe **unverbunden** dort ab, wo du es siehst – neben dem Agenten, wenn dieser Platz sichtbar ist, sonst an einer freien Stelle der sichtbaren Zeichenfläche (oder dort, wo du es ablegst) –, mit einer Vorlage zum Ausfüllen; Verbinden schreibt es in die Spec. Eine Spec hat nur ein `knowledge`, ein `long_term_memory` und ein `tools_dir`: Ein zweites wird abgelehnt, bis das erste getrennt oder gelöscht ist.

### Agenten des Workspaces

Unter den Ressourcen listet die Palette die anderen Specs des Workspaces. Zieh eine auf die Übersicht (oder klicke sie an): Sie wird zu einem Agentenknoten, noch nicht verbunden, und zeigt Name und Modell des referenzierten Agenten. Mit dem Anschluss **Agenten** verbunden, wird sie zu einem Eintrag von `agent_tools`, der diese Spec als Unteragenten ausführt – `{ "spec": "13-reviewer.json", "description": "…" }`, der Pfad relativ zur geöffneten Spec, wie in [Kapitel 8](08-externe-tools-und-agenten.md); die Beschreibung, die das Modell liest, bearbeitest du im Inspektor. Bestehende Einträge von `agent_tools` mit einer lokalen `spec` zeigen Name und Modell der Spec, die sie ausführen, sodass die Übersicht zeigt, wer wen aufruft; entfernte A2A-Agenten (`url`) behalten eine eigene Knotenart (*a2a agent*).

### Der Ablauf

Der **Ablauf** ist die zweite Ebene: der Reiter *Ablauf* über der Zeichenfläche oder ein Doppelklick auf den Agentenknoten. Er existiert nur für eine Spec mit einem eigenen `graph`, der dort zum Bearbeiten bereitliegt (nächste Abschnitte). Jeder Anschluss eines Ablaufknotens zeigt den Typ, der dort durchläuft (`string`, `message`, `tool_call`, `tool_results` oder ein Typ der Spec; `start` den Eingabetyp der Spec, `finish` ihren Ausgabetyp), und beim Ziehen einer Verbindung werden die Eingänge hervorgehoben, zu denen sie passt – also derselbe Typ oder ein Typ, den eine Bedingung dorthin umwandelt.

Eine Spec mit einer `strategy` (`single_run`, `react`, `chat`, `verified`) hat keinen Reiter *Ablauf*, und ein Doppelklick auf den Agenten öffnet keinen Ablauf. Der Agentenknoten (Abzeichen **Agent**) und der Inspektor zeigen die Strategie („Strategy: single_run“) und zwei Aktionen:

- **Ablauf anzeigen** öffnet einen Dialog mit dem Ablauf, den ahornblatt aus der Strategie baut, nur lesbar: Das Studio fragt ahornblatt danach, er ist also genau das, was läuft. Der Dialog sagt in einem Satz, was die Strategie tut, und hat auch die Schaltfläche **Als Graph bearbeiten**.
- **Als Graph bearbeiten** schreibt diesen Ablauf als gewöhnlichen `graph` in die Spec (mit den Typen, die die Strategie hinzufügt, etwa `Verification`) – die Spec verhält sich danach gleich und lässt sich Knoten für Knoten bearbeiten. Die Spec wird als ungespeichert markiert, und der Reiter *Ablauf* erscheint. Alle vier Strategien lassen sich umwandeln.

### Planer im Ablauf

Die Aktionen eines Planer-Knotens (`goap`, `plan`, [Kapitel 6](06-subgraphen-und-planer.md)) sind keine Kanten der Spec – der Planer wählt sie beim Ausführen aus. Der Ablauf zeigt sie trotzdem:

- **Gestrichelte Verbindungen** führen vom Planer-Knoten zu dem Subgraphen, den jede Aktion ausführt (oder zu einem gestrichelten Kasten `agent <Name>` bei einer Aktion mit `agent`), beschriftet mit den Namen der Aktionen. Gestrichelt heißt „darf laufen“, nicht „läuft immer“. Mehrere Aktionen mit demselben Subgraphen teilen sich eine Verbindung mit einer Beschriftung je Aktion (`06-goap`: `write_rough_draft` und `revise` führen beide `write` aus). Die Verbindungen dienen nur der Darstellung: Sie lassen sich nicht auswählen, löschen oder speichern. Die Subgraphen, die ein Planer des Hauptgraphen ausführt, stehen nebeneinander in einer Reihe unter ihm, sodass die Verbindungen von oben nach unten lesbar sind.
- **Der Planer-Knoten** zeigt den Startzustand (`state: draft=none, facts_checked=false`) und die Ziele; der volle Text steht im Hinweis.
- **Der erwartete Plan (nur GOAP).** Das Studio fragt den eigenen GOAP-Planer von ahornblatt, welchen Plan er für den Startzustand macht, und nummeriert die Aktionen in dieser Reihenfolge: ① write_rough_draft, ② revise, ③ check_facts. Ohne gültigen Plan (kein Ziel erreichbar oder ungültige Parameter) zeigt der Knoten „⚠ no valid plan“ und zählt es als Warnung; der Hinweis sagt warum. Der Eingabewert des Knotens ist vor einem Lauf nicht bekannt, daher startet ein `input_fact` leer. Ein LLM-Planer (`plan`) hat keinen erwarteten Plan: Seine eine Verbindung zum Schritt-Subgraphen trägt keine Nummer.
- **Beim Darüberfahren über eine Aktion** erscheinen ihre Vorbedingungen, Wirkungen und Kosten (`pre: draft=final`, `effects: facts_checked=true`, `cost: 3`) und ihre Beschreibung.
- **Der Inspektor** eines Planer-Knotens listet die Aktionen in einer Tabelle – Nummer im erwarteten Plan, Name, was sie ausführt, `pre`, `effects`, Kosten – mit dem erwarteten Plan oder dem Grund, warum es keinen gibt.

**Während eines Laufs** leuchten die Aktionen in der Reihenfolge auf, in der der Planer sie tatsächlich gewählt hat: Die Verbindung der laufenden Aktion glüht, und jede Aktion, die gelaufen ist, bekommt ein ✓ mit ihrer Laufnummer (`✓1`, `✓2` …). Neu geplante Schritte werden weiter in Laufreihenfolge nummeriert; führt der Planer dieselbe Aktion gleich darauf erneut aus (ein Wiederholungsversuch nach einem Fehler), behält die Wiederholung ihre Nummer – ①②②③, wenn `revise` zweimal lief. Die Knoten in einem Aktions-Subgraphen melden keine eigenen Ereignisse, daher bekommt der Subgraph seine Markierungen `start` und `finish`, nicht die inneren Knoten.

## Konfiguration des Deployments und des Workspace

Ein Workspace ist deploybar, wenn er seinen Cluster, sein Projekt-Repository und seine Registry kennt. Der Dialog **Deployment-Einrichtung** sammelt sie Schritt für Schritt: Schritte links mit ihrem Zustand (erledigt, braucht Eingabe, fehlgeschlagen), der aktuelle Schritt rechts, **Zurück** und **Weiter**. Er öffnet sich von selbst nach **Neuer Workspace** und **jedes Mal, wenn du einen Workspace öffnest, bis seine Einrichtung vollständig ist**; **Nicht jetzt** schließt ihn für diese Browser-Sitzung dieses Workspaces (er öffnet sich beim nächsten Öffnen des Workspaces oder Neuladen der Seite wieder; es gibt kein „nie wieder fragen“), und solange die Einrichtung unvollständig ist, zeigt die Statusleiste einen Chip **Einrichtung unvollständig**, der sie öffnet. Die Einrichtung ist vollständig, wenn jeder Schritt bestanden ist und du den Schritt *Fertig* erreicht hast; das Studio merkt sie dann in der Workspace-Konfiguration, und der Dialog öffnet sich nicht mehr von selbst. Ein Workspace ohne Harness kann ebenfalls abgeschlossen werden (Agenten und Vorbereiten gelten als bestanden: „no harness yet – nothing to prepare“); fügst du später ein Harness hinzu, führe Vorbereiten erneut aus. Ändert man den Kubeconfig oder Kontext des Workspaces im Kubernetes-Dialog, wird die Einrichtung wieder unvollständig, weil sich der Cluster geändert hat. **⚙ Einstellungen →
Deployment-Einrichtung…**, das Menü **Harness**, der Befehl *Deployment-Einrichtung…* und der Link **Einrichtung öffnen** eines abgelehnten Builds oder Deploys öffnen ihn jederzeit. **Schließen** (**Nicht jetzt**, solange unvollständig) behält, was du gespeichert hast; ein erneutes Öffnen zeigt den aktuellen Stand.

1. **Kubernetes** – wähle einen Kubeconfig, den das Studio schon speichert, oder füge einen neuen ein (er wird einmal gesendet und nie wieder angezeigt), wähle den Kontext, **Speichern & prüfen** (Server, Version, ob ein Build laufen darf).
2. **Git** – das GitHub-Token und das Projekt-Repository, dieselben Abschnitte wie im Dialog *GitHub…*; der Schritt gilt als bestanden, wenn das Repository eingerichtet ist.
3. **Registry und Builder-Image** – Registry-Server, Benutzer und Token (einmal gesendet), wohin die Harness-Images gehen, das Builder-Image und ein optionales Namenspräfix. **Speichern & prüfen** schlägt das Builder-Image über die Registry-API mit den gespeicherten Zugangsdaten nach und meldet, ob sein Manifest existiert und, bei einem Image-Index, ob er die Architektur der Knoten des Clusters hat. Solange **Speichern & prüfen** ausgegraut ist, steht der Grund darunter. Ein gespeichertes Token gilt nur für den Server und den Benutzer, für die es gespeichert wurde (der Server ohne Beachtung der Groß-/Kleinschreibung verglichen): Ändere eines von beiden, und das Studio fragt erneut nach einem Token und sagt das. Eine eingefügte URL im Serverfeld verliert beim Verlassen des Feldes ihr `https://` und das abschließende `/`; ein Pfad wird abgelehnt. Das Builder-Image wird ohne Schema geschrieben (`ghcr.io/me/ahornblatt-builder:1.0`, nicht `https://…`).

4. **OpenBao-Token** – ein Token je Kubeconfig-Kontext, weil jeder Cluster sein eigenes OpenBao hat. Gib es einmal ein und speichere mit **Speichern**; es wird im Konfigurationsordner des Studios (Modus 0600) abgelegt und nie wieder angezeigt. **Prüfen** fragt OpenBao über den API-Server des Clusters (gültig, Policies, Lebensdauer), **Entfernen** löscht es. Das eingeschränkte Token, das `ahornblatt-k8-ops openbao token` erzeugt, wird empfohlen (Kopierfeld); ein Root-Token funktioniert, wird aber markiert. Das Token kommt vor der Clusterprüfung, weil deren OpenBao-Punkte es brauchen. Ist OpenBao nicht erreichbar, zeigt die Prüfung den Grund als fehlgeschlagene Zeile, und du kannst trotzdem weitermachen.
5. **Clusterprüfung** – die Prüfungen von `ahornblatt-k8-ops doctor` gegen den Cluster des Workspaces, gruppiert in *Voraussetzungen* (SPIRE-Agenten, SPIFFE-CSI-Treiber, Pod Security Admission, Rechte auf dem Service-Proxy), *Clustereinrichtung* (Trust Domain, OIDC-Discovery-Provider, OpenBao-JWT-Auth und KV-Mount) und *Agenten*, jede mit ✓, ! oder ✗, ihrer Meldung und ihrer Behebung. Eine Behebung, die einen Befehl `ahornblatt-k8-ops` nennt, zeigt ihn in einem Kasten mit **Kopieren**; das Studio führt ihn nie selbst aus. Eine fehlgeschlagene Voraussetzung blockiert **Weiter** und sagt warum; Warnungen tun das nicht. **Erneut ausführen** wiederholt die Prüfung. Solange kein OpenBao-Token gespeichert ist, beginnt sie mit dem Hinweis „OpenBao checks need the token – step 4“ und einem Link zu diesem Schritt.
   Die Zeile *NetworkPolicy enforcement* (erscheint, wenn ein deployter Agent seine NetworkPolicy hat) warnt, dass die API nicht sagen kann, ob der Cluster sie durchsetzt, und hat eine Schaltfläche **Live-Prüfung ausführen** („starts a test pod in namespace ahornblatt-netpol-check for a few seconds and removes it“). Nach einer Bestätigung misst sie: Ein Probe-Pod, der kein erlaubter Aufrufer ist, versucht den mTLS- und den HTTP-Port jedes deployten Agenten mit der Policy. Während sie läuft, zeigt die Zeile einen Spinner; danach ✓ (enforced), ✗ (not enforced: der mTLS-Port ist von jedem Pod erreichbar) oder ! (inconclusive: die Probe erreichte keinen der Ports, vielleicht kein Netzwerk oder DNS), mit einer Zeile je Agent. Das Ergebnis bleibt bis **Erneut ausführen**, auch wenn die Prüfung wiederholt wird. Es ist der einzige Schreibzugriff auf den Cluster in diesem Schritt; Namespace und Job werden wieder entfernt, auch nach einem Fehler. Dieselbe Prüfung ist `ahornblatt-k8-ops doctor --live` (Kapitel 13).
6. **Agenten** – eine Tabelle jedes Harness des Workspaces: Cluster-Name, Namespace, SPIFFE-ID (kurz, die ganze beim Darüberfahren), OpenBao-Pfad, der Besitzerstatus (*frei*, *unseres*, *unmarkiert*, *anderem Besitzer* – der Besitzer beim Darüberfahren), ob es vorbereitet ist, und ein Problem, falls das Harness nicht vorbereitet werden kann. Cluster-Name und Namespace einer Zeile und das **Namenspräfix** des Workspaces (`[harness] name_prefix`) werden direkt in der Tabelle bearbeitet; eine Vorschauzeile zeigt Agentenname, Namespace, SPIFFE-ID, OpenBao-Pfad und Rolle, die sie ergeben, bevor du **Speichern** drückst. Das Speichern einer Zeile schreibt die Harness-Datei, das Speichern des Präfixes schreibt `ahornblatt.toml`; die Tabelle wird danach neu gelesen.
7. **Vorbereiten** – **Alle vorbereiten** oder **Vorbereiten** auf einer Zeile führt aus, was `ahornblatt-k8-ops agent add --harness` tut (Namespace mit Labels und Besitzer, Service-Konto, ClusterSPIFFEID, Server-Token, Konfiguration, OpenBao-Policy und -Rolle), und streamt jeden Schritt in ein Protokoll, mit einem Ergebnis je Harness. Ein Agent eines anderen Besitzers wird mit **Übernehmen…** angezeigt, das vorher fragt. Eine Ablehnung (kein OpenBao-Token, ein Vorbereiten läuft schon, kein Kubeconfig, Cluster nicht erreichbar) wird bei den Schaltflächen angezeigt. Ohne gespeichertes Token zeigt der Schritt je Harness statt der Schaltflächen für ein Terminal `OPENBAO_TOKEN=… ahornblatt-k8-ops agent add --harness <Datei>`. Erneutes Ausführen ändert nichts. Ein Deploy, das als *nicht vorbereitet* abgelehnt wird, hat einen Link **Einrichtung öffnen** zu diesem Schritt.
8. **Fertig** – jeder Schritt erledigt, offen oder fehlgeschlagen, und jedes Harness vorbereitet oder nicht. **Build & push als Nächstes** schließt den Dialog und zeigt die Pipeline-Leiste des ersten Harness; selbst wird nichts gebaut oder deployt.
   Ist ein vorbereitetes Harness das Ziel von `harness:`-Verweisen anderer Harnesse, lässt Vorbereiten auch diese Aufrufer zu (das Protokoll zeigt `[<harness>] call grant: granted: …`).

**Die Workspace-Konfiguration.** Alles, was der Dialog speichert, ist der Abschnitt `deployment` der Metadaten des Workspaces (`.ahornblatt-studio/workspace.json` eines eigenen Workspaces, der Eintrag in `.registry.json` des Wurzelordners für einen registrierten Workspace – ein fremder Ordner wird nie beschrieben):

```json
{
  "deployment": {
    "kubeconfig_id": "k3s-https-10-0-0-5-6443",
    "context": "k3s",
    "project_repository": { "repository": "acme/agents", "branch": "main" },
    "registry": { "server": "ghcr.io", "username": "me" },
    "openbao": { "namespace": "openbao", "jwt_mount": "jwt", "kv_mount": "kv" },
    "setup": { "opened_at": "2026-11-21T10:00:00Z", "steps": { "kubernetes": { "passed_at": "2026-11-21T10:01:00Z" } } }
  }
}
```

Er enthält kein Geheimnis. Kubeconfigs (mehrere, nach ID) und Registry-Tokens (nach Server und Benutzer) liegen im Konfigurationsordner des Studios (`kubernetes.json`, Modus 0600), das GitHub-Token wie bisher. Registry, Builder-Image und Namenspräfix stehen außerdem im Abschnitt `[harness]` der `ahornblatt.toml` des Workspaces (Kommentare und der Rest der Datei bleiben), weil die Kommandozeile sie ebenfalls braucht. Beim Wechsel des Workspaces wechseln Cluster, Repository und Registry mit. Ein Workspace ohne Konfiguration bekommt beim ersten Öffnen eine aus dem einen Kubeconfig und der einen Registry früherer Versionen des Studios. Die Dialoge *Kubernetes…* und *GitHub…* bearbeiten dieselben Daten.

## Harnesse und ihre Projekte

Ein **Harness** legt fest, wie ein Agent und seine lokalen Unteragenten als ein erzeugtes, deploybares Projekt ausgeliefert werden – eine Datei `<name>.harness.json` neben den Specs ([Kapitel 11](11-code-erzeugen.md#ein-projekt-pro-harness-ahornblatt-harness-generate), [ADR-0128](../adr/0128-harness.md)). Es gibt zwei Orte, an denen du mit ihnen arbeitest: die **Übersicht** einer Spec, die Wurzel eines Harness ist, und den Reiter **Workspace**; das Menü **Harness** der Menüleiste listet sie überall auf.

- Auf der **Übersicht** einer solchen Spec umrahmt ein blau gestrichelter Rahmen mit dem Titel *harness <name>* den Agenten und alles, was in sein Projekt eingebaut ist – Tools, MCP-Server, Wissen, lokale Unteragenten; entfernte (A2A-)Agenten bleiben außerhalb. Der Rahmen zeigt, wo die letzte Veröffentlichung steht (siehe unten). **Klicke auf den Titel** (oder das Abzeichen), um das Harness auszuwählen: Der Inspektor zeigt dann seine Eigenschaften in einklappbaren Gruppen – **Allgemein** (Name, Wurzel-Spec relativ zur Harness-Datei), **Container** (Image, Port, die Umgebung – Werte, die nicht geheim sind), **Ressourcen** (Replikate, CPU, Speicher, Datengröße, mit den Standardwerten in den Hinweisen), **Netzwerk** (Ingress-Host, TLS-Aussteller, Ingress-Klasse, *Egress einschränken*) und **Cluster** (Cluster-Name, Namespace); leere optionale Felder werden nicht in die Datei geschrieben. Welche Gruppen offen sind, wird gemerkt. Leere Felder für Image und Port zeigen den Standard: 8080 und `<registry>/<name>:<version>`, sobald `ahornblatt.toml` `[harness] registry = "…"` hat. Unten steht eine Statuszeile etwa *generated 12:03 · built @sha256:… · deployed 1/1* (oder der Fehler und der Veröffentlichungsstand mit seinem kurzen Commit); jeder Teil öffnet den Reiter BUILD oder KUBERNETES. **Es gibt keine Speichern-Schaltfläche:** Das Harness speichert sich etwa eine Sekunde nach deiner letzten Änderung und wenn du ein Feld verlässt oder etwas anderes auswählst; eine kleine Anzeige sagt *saving…*, *saved*, *unsaved* oder *error*. Ein Formular mit einem Fehler wird nicht geschrieben – die Meldung erscheint an seinem Feld (und markiert seine Gruppe); sie kommt aus der eigenen Prüfung des Studios oder der Formatprüfung des Backends. Damit die Historie des Projekt-Repositorys lesbar bleibt, wartet auch die Veröffentlichung (siehe *Das Projekt-Repository* unten). Klicke auf den Hintergrund der Zeichenfläche, um die Spec wieder auszuwählen.
- Der Inspektor der Spec hat einen Abschnitt **Harness**: ihre Harnesse (klicke auf eins, um es auszuwählen; der Veröffentlichungsstand steht daneben) oder **Neues Harness** mit dieser Spec als Wurzel, falls sie keins hat.
- **Projekt erzeugen** (Schritt ① der Pipeline-Leiste, das Menü Harness oder das Kontextmenü des Harness-Rahmens) schreibt das Projekt des gespeicherten Harness nach `build/<name>/` des Workspaces – das Service-Crate mit seinem `Dockerfile` und `app/`, so wie `ahornblatt harness generate` es tut. Ein Projekt ist nur Ausgabe: Erneutes Erzeugen ersetzt den Ordner. Der Dateibaum zeigt `build/`; die Spec-Liste lässt ihn aus.
- Das Menü **Harness** der [Menüleiste](#die-menüleiste) (der Befehl *Harnesse anzeigen* öffnet den Reiter Workspace) listet jedes Harness des Workspaces mit seinem Veröffentlichungsstand. Eine Harness-Datei, die ungültig ist oder deren Wurzel-Spec nicht existiert, zeigt den Grund in Rot. Ein Klick wählt das Harness für den Inspektor aus: Auf der Übersicht öffnet er die Wurzel-Spec des Harness mit ausgewähltem Harness, auf dem Reiter Workspace wählt er seinen Rahmen aus. Das Menü hat die workspaceweiten Einträge **Neues Harness…** und **Alle erzeugen** (Befehl *Generate all harness projects*: jedes gültige Harness; eine Zeile je Harness im Menü sagt, wo sein Projekt liegt, mit Warnungen, oder warum es fehlschlug). **GitHub…** und **Kubernetes…** stehen im Menü **⚙ Einstellungen** des Kopfbereichs.

### Die Workspace-Zeichenfläche

Der Reiter **Workspace** (der Befehl *Workspace anzeigen*) zeigt den ganzen Workspace auf einer Zeichenfläche. Ein Workspace mit Harnesen öffnet sich darauf. Jedes Harness ist ein blauer Rahmen um die Übersicht seiner Wurzel-Spec – der Agent, seine Ressourcen und seine lokalen Unteragenten, genau so gezeichnet und platziert wie auf der Übersicht dieser Spec, mit dem Veröffentlichungsabzeichen neben dem Titel. Eine Spec, die weder Wurzel eines Harness noch lokaler Unteragent einer anderen Spec ist, steht außerhalb der Rahmen mit nur ihrem Agenten, markiert *· no project*; ihr Rahmen hat **Neues Harness**.

- **Klicke auf einen Knoten**, um ihn in seiner Spec auszuwählen: Der Inspektor bearbeitet ihn wie auf dem eigenen Reiter der Spec (die Spec öffnet sich im Hintergrund als eigener Reiter, und Rückgängig und Wiederholen wirken auf die Spec, die du zuletzt ausgewählt oder hier geändert hast). **Klicke auf den Titel eines Rahmens**, um sein Harness auszuwählen.
- **Doppelklick auf einen Agenten** öffnet seine Spec – auf dem Ablauf oder, bei einer Strategie, auf der Übersicht.
- **Ziehe einen Knoten**, um ihn zu verschieben: Die Position wird in der Layout-Datei dieser Spec gespeichert, sodass auch die eigene Übersicht der Spec sie dort zeigt. **Ziehe einen Rahmen am Titel**, um den ganzen Rahmen zu verschieben; der Ort wird in `.ahornblatt-studio/workspace.layout.json` gespeichert (die Verschiebung der Übersicht des Rahmens, nach Harness-Datei, oder `spec:<Pfad>` für eine Spec ohne Harness). Rahmen ohne Ort werden in einer Reihe angeordnet.
- Änderungen einer Spec – deine, die eines Coding-Agenten, oder von der Festplatte – erscheinen sofort auf der Zeichenfläche.

Du bearbeitest die Agenten der Rahmen hier wie auf der Übersicht ihrer Spec; jede Bearbeitung ist ein Schritt Rückgängig der Spec, die sie ändert (Rückgängig und Wiederholen folgen der Spec, die du zuletzt berührt hast):

- **Verbinden**: Ziehe von einem Ausgang *Agent* einer Ressource zum passenden Anschluss des Agenten im selben Rahmen; die Ressource wird in die Spec geschrieben. Nur passende Anschlüsse leuchten auf, eine nicht passende Buchse wird mit einer Meldung abgelehnt, ebenso eine Ressource, die auf dem Agenten einer anderen Spec abgelegt wird. Zwei Agenten werden als [A2A-Aufruf](#a2a-kanten-zwischen-harnessen) verbunden.
- **Hinzufügen**: Wähle einen Eintrag der [Menüleiste](#die-menüleiste) oder klicke in der **Palette** auf eine Ressource, um sie unverbunden neben dem Agenten der Spec hinzuzufügen, die du zuletzt ausgewählt hast (klicke zuerst auf einen Knoten oder Rahmen), oder zieh sie in einen Rahmen, um sie dort abzulegen. Ziehst du eine Spec des Workspaces aus der Palette in einen Rahmen, wird sie als Agenten-Tool (lokaler Unteragent) der Spec dieses Rahmens hinzugefügt.
- **Parken und löschen**: Rechtsklick auf eine Ressource für *Trennen* (sie bleibt auf der Zeichenfläche, gestrichelt), *Verbinden* oder *Löschen*, auf eine Verbindung für *Trennen*; **Löschen** entfernt die ausgewählte Ressource.

#### A2A-Kanten zwischen Harnessen

Ein Eintrag von `agent_tools`, dessen `url` `harness:<name>` ist (ADR-0128 H13: er ruft den Agenten eines anderen Harness des Workspaces auf), wird als **gestrichelte bernsteinfarbene Kante** gezeichnet, beschriftet `A2A <Tool-Name>`, vom Agenten der Spec mit dem Eintrag zum Agenten im Rahmen des Ziel-Harness; sie wird nicht als Ressourcenknoten gezeichnet. Ein Eintrag, dessen Harness nicht im Workspace ist (oder dessen Spec nicht geladen werden kann oder der das eigene Harness der Spec nennt), hat keine Kante: Der Agent des Aufrufers zeigt eine rote Markierung, und ein Darüberfahren sagt warum.

- **Erstellen**: Ziehe vom *Ausgang* eines Agenten zum *Eingang* des Agenten in einem anderen Rahmen. Die Spec des ersten Rahmens bekommt `agent_tools.<Harness-Name> = { "url": "harness:<name>", "description": … }` – die Beschreibung ist die der Ziel-Spec, sonst ihr Name, und der Tool-Name ist der Harness-Name, eindeutig gemacht gegenüber den vorhandenen Tools (`name_2`) – als ein Schritt Rückgängig *add A2A agent <name>*. Abgelehnt mit einer Meldung werden: ein Zielrahmen ohne Harness (zuerst **Neues Harness** auf seinem Rahmen verwenden), ein Agent auf sich selbst, ein Aufruf dieses Harness, den die Spec schon hat, ein Ziel, dessen Harness die Spec des Aufrufers als Wurzel hat, und ein Aufruf, dessen Typen nicht zur Wurzel-Spec des Ziels passen (die Prüfung des Backends, `POST …/a2a/check`: dieselbe Meldung wie bei der Validierung, mit beiden Typen; eine Warnung – ein getippter Eingabewert des Ziels – lehnt nicht ab).
- **Prüfen**: Eine bestehende Kante, deren Typen nicht zur Wurzel-Spec des Ziels passen, wird **rot** gezeichnet (und der Agent des Aufrufers zeigt die Meldung), und der Inspektor listet die Probleme unter *Typen*; die Regel steht in [Kapitel 8](08-externe-tools-und-agenten.md#typen-eines-aufrufs-an-ein-anderes-harness).
- **Auswählen**: Klicke auf die Kante oder ihre Beschriftung; der Inspektor zeigt den Tool-Namen (Bearbeiten benennt den Eintrag um), die Beschreibung, die das aufrufende Modell sieht, das aufgelöste Ziel (Agentenname, Namespace und die Adresse `https://<name>.<namespace>.svc:8443`, aus den Cluster-Zeilen der Deployment-Einrichtung, wenn sie bekannt sind, sonst mit der Standardbenennung berechnet) und die Aufrufgenehmigung, die das letzte Deploy des Aufrufers gemeldet hat.
- **Entfernen**: **Löschen** auf der ausgewählten Kante, die Schaltfläche *A2A-Aufruf entfernen* oder Rechtsklick auf die Kante für *A2A-Aufruf entfernen* – ein Schritt Rückgängig.

**Neues Harness** (das Menü Harness, der Abschnitt Harness im Inspektor einer Spec, der Befehl *Neues Harness…*) fragt nach der Wurzel-Spec – einer Spec des Workspaces – und einem Namen, der aus dem Namen der Spec als DNS-Label vorgeschlagen wird, und schreibt `harnesses/<name>.harness.json` mit `{ "version": 1, "name": …, "spec": "../<spec>" }`; das neue Harness wird an seiner Wurzel-Spec geöffnet und ausgewählt. Ein Name, der kein DNS-Label ist, wird abgelehnt, und eine bestehende Harness-Datei wird nie ersetzt. Eine von Hand im Explorer geschriebene Harness-Datei erscheint im Menü Harness beim nächsten Laden des Workspaces.

**Das Image im Cluster bauen** ([ADR-0129](../adr/0129-building-harness-images-in-the-cluster.md)). **Kubernetes…** im Menü **⚙ Einstellungen** des Kopfbereichs (oder der Befehl *Kubernetes-Einstellungen…*) öffnet einen Dialog für das, was ein Build braucht; das Studio behält ihn auf diesem Rechner mit Modus 0600 und zeigt nie wieder einen Kubeconfig oder ein Token:

- **Kubeconfig:** einfügen und speichern; danach erscheinen nur noch *kubeconfig set* und eine Auswahl **Kontext**. **Prüfen** verbindet sich und meldet den Server, die Kubernetes-Version und entweder *ready to build* oder die fehlenden Rechte (oder warum der Cluster nicht erreichbar ist).
- **Registry:** Server, Benutzer und Token der Registry, in die das Image gepusht wird. Das Token-Feld ist nach dem Speichern leer, und der Dialog sagt *token set*; **Entfernen** löscht es.
- Eine Zeile sagt, ob das **GitHub-Token** gesetzt ist; Kaniko klont private Repositorys damit. Das Token selbst wird im GitHub-Dialog (unten) zusammen mit dem Projekt-Repository gesetzt.

**Das Projekt-Repository** ([ADR-0130](../adr/0130-project-repository.md)). Ein Workspace hat ein Projekt-Repository auf GitHub, und jedes Harness hat darin einen Ordner (`<name>/`, das Projekt seines Agentenbaums); `build/` des Workspaces ist ein Klon davon. Jedes Speichern einer Spec- oder Harness-Datei, die zu einem Harness gehört, erzeugt dessen Projekt neu, committet seinen Ordner und pusht ihn, im Hintergrund – ein Speichern wartet nie darauf und scheitert nie deswegen. Die Veröffentlichung wartet, bis das Harness (oder eine Spec seines Baums) 5 Sekunden unberührt geblieben ist; so macht das automatische Speichern des Harness-Formulars – ein Speichern etwa eine Sekunde nach jeder Tipp-Pause – einen Commit etwa sechs Sekunden nach deiner letzten Änderung, nicht einen je Speichern; **Projekt erzeugen** veröffentlicht sofort. Öffne **GitHub** (**GitHub…** im Menü **⚙ Einstellungen** oder der Befehl *GitHub…*); er enthält das Token und das Repository:

- **Token:** nur das Token (kein Benutzername), das das ganze Studio nutzt – für das Pushen der Harness-Projekte in das Projekt-Repository und für die Klone von Kaniko. Es braucht Schreibzugriff auf die Inhalte des Repositorys und Administration-Schreibzugriff für **Repository anlegen** mit einem Fine-grained-Token, oder den Scope `repo` eines klassischen Tokens. Beim Setzen fragt das Studio GitHub, wessen Token es ist (ein Token, das GitHub ablehnt, wird nicht gespeichert); das Feld ist danach leer, und der Dialog sagt *token of <Benutzer> (<Name>)*, und deine Commits werden unter diesem Namen gemacht; **Entfernen** löscht es. Ohne Token sagt der Dialog das dort, wo es gebraucht wird, und verweist auf diesen Abschnitt.
- **Projekt-Repository:** Trage das Repository als `owner/name` ein oder füge seine GitHub-URL ein (`https://github.com/owner/name`, `git@github.com:owner/name.git`, …; bisher wird nur GitHub unterstützt), den Branch (standardmäßig `main`) und **Speichern**. Das Repository wird als `owner/name` in den Einstellungen des Workspaces gehalten; darin steht kein Geheimnis.
- **Repository anlegen** legt das Repository auf GitHub an, privat, mit diesem Token; existiert es schon, passiert nichts. **Einrichten** klont es nach `build/` des Workspaces. Dateien, die schon in `build/` lagen, werden übernommen und mit dem ersten Push committet (der Dialog sagt *adopted existing build/ files*). Ist der Workspace selbst ein Git-Checkout, wird `/build/` zu seiner `.gitignore` hinzugefügt (*added /build/ to the workspace's .gitignore*), sodass die erzeugten Projekte nur im Projekt-Repository versioniert werden.
- **Entfernen** (fragt vorher) vergisst die Einstellung; nichts wird mehr gepusht, und das Repository und `build/` bleiben, wie sie sind.

Jedes Harness zeigt, wo seine letzte Veröffentlichung steht – auf seinem Rahmen auf der Übersicht, im Menü Harness, im Reiter BUILD (und kurz in der Statuszeile des Inspektors) und daneben im Abschnitt Harness des Spec-Inspektors: *queued*, *publishing…*, *published* mit dem kurzen Commit (ein Link darauf bei GitHub), *unchanged* (das Projekt hat sich nicht geändert, es gibt also keinen Commit), *failed* (der Grund beim Darüberfahren und im Inspektor) oder *not set up*, jeweils mit der Angabe, wie lange es her ist (*published a1b2c3d · 2 h ago*, das volle Datum beim Darüberfahren). Der letzte Zustand bleibt über Neustarts des Studios erhalten; wo er nicht gehalten wurde, wird der letzte Commit des Ordners des Harness im lokalen Projektklon als *last commit …* gezeigt, und nur ein Harness, von dem nichts bekannt ist, sagt *not published yet*. Die Zustände werden live nachgeführt. **Build & push** baut dann aus dem Projekt-Repository: Kaniko klont es am gepushten Commit und baut den Ordner des Harness.

**Build & push** (Schritt ② der Pipeline-Leiste, das Menü Harness, das Kontextmenü des Harness-Rahmens oder der Befehl *Build & push harness image* für das ausgewählte Harness) baut das gespeicherte, gültige Harness: Kaniko im Namespace `ahornblatt-builds` klont das Repository am Commit des Projekts und pusht das Image, das das Harness benennt (sein `image`, sonst der Standard aus `[harness] registry`). Der Projektordner `build/<name>/` muss also erzeugt, committet und gepusht sein – sonst wird der Build als *not buildable* abgelehnt, mit dem Grund (uncommittete Änderungen, nicht gepusht, kein Git-Repository, ein Remote, den ein Cluster nicht klonen kann). Weitere Ablehnungen: kein Image zum Pushen, kein Kubeconfig (mit einem Link zum Dialog) und ein Build desselben Harness, der noch läuft. Der Start eines Builds öffnet den Reiter **BUILD** des unteren Bereichs. Er zeigt die Quelle (Repository, Branch, kurzer Commit, Ordner), das Image und den Job, dann Kanikos Protokoll live über die volle Breite des Bereichs, und am Ende *succeeded*, *failed*, *timed out* oder *error* mit dem Grund. Der Kopf des Reiters zeigt außerdem das Projekt des Harness: das Veröffentlichungsabzeichen, den letzten Commit, den Fehler einer fehlgeschlagenen Veröffentlichung und den Link zum GitHub-Dialog. Der Inspektor zeigt nur die Statuszeile; *Build-Protokoll anzeigen* (Menü Harness, Kontextmenü, Befehl) öffnet den Reiter.

**Die Pipeline-Leiste.** Über den Reitern BUILD und KUBERNETES zeigt eine Leiste ① **Projekt erzeugen** → ② **Build & push** → ③ **Deploy** für das ausgewählte Harness (sonst das, dessen Build oder Deploy angezeigt wird), jeweils mit seinem Zustand darunter: die Zeit, der kurze Digest, `ready x/y` oder der Fehler. Ein Klick startet den Schritt und zeigt seinen Reiter. Ein Schritt ist deaktiviert, mit dem Grund als Tooltip, solange das Harness ungespeicherte Änderungen oder einen Fehler hat, solange ein Schritt läuft oder das Projekt noch veröffentlicht wird, bei Deploy bis ein Build erfolgreich war (*build & push first*; hat einer erfolgreich, bleibt Deploy aktiv, auch wenn der letzte Build fehlschlug oder ein neuer läuft, und deployt den neuesten erfolgreichen Build – der Tooltip des Buttons und die erste Zeile des Deploy-Protokolls nennen das Image), und nachdem ein Deploy als nicht vorbereitet abgelehnt wurde (*agent add first* – führe den im Reiter KUBERNETES gezeigten Befehl aus, dann **Erneut deployen**). **Deploy startet nie von selbst**, nicht nach einem Build und nicht nach einem Speichern. Dieselben drei Schritte, **Build-Protokoll anzeigen** und **Deployment anzeigen** stehen im Menü Harness unter dem Namen jedes Harness und im Kontextmenü (Rechtsklick) des Titels eines Harness-Rahmens auf dem Reiter Workspace und auf der Übersicht.

**Die Kubernetes-Objekte nach einem Build.** Kaniko beendet einen erfolgreichen Push mit `Pushed <repository>@sha256:<digest>`; das Studio liest den Digest daraus und zeigt `image <repository>@sha256:…` im Reiter BUILD und im Inspektor. Dann schreibt es die Objekte des Harness in den Projektordner als `build/<name>/k8s/` – das Image, mit diesem Digest festgeheftet, den Port des Harness, `env`, `replicas`, `resources`, `data_size` und `ingress` – und veröffentlicht sie wie jede Änderung des Projekts (ein Commit `Kubernetes objects for <image>@<kurzer Digest>`). Der Ordner hat eine Datei je Objekt in Anwendungsreihenfolge, benannt `<nn>-<kind>-<name>.yaml` (zum Beispiel `03-deployment-bot.yaml`), und eine erzeugte `README.md` (nicht von Hand bearbeiten: was der Ordner ist, das Image und der Build, aus dem er stammt, wie man ihn anwendet und die einmalige Vorbereitung). Der Reiter BUILD und der Inspektor zeigen „Kubernetes objects: build/<name>/k8s/ (n files)“ mit einer Schaltfläche, die die README im Dateieditor öffnet. Geheimnisse stehen nie in diesen Dateien: Das Server-Token und jede Variable werden nur aus OpenBao *referenziert*.

Das Studio liest Namespace, Konfiguration des Agenten und Aufrufer aus dem Cluster deines Kubeconfig. Ist der Agent dort noch **nicht vorbereitet** (kein Namespace, angelegt mit `ahornblatt-k8-ops agent add <name>`), oder kann der Cluster nicht gelesen werden, rendert es mit Standardwerten – Namespace = der Harness-Name, die Standardkonfiguration, eine leere `ahornblatt-callers` – und sagt das in der README und im Build-Protokoll; baue nach der Vorbereitung erneut, um aus dem echten Zustand zu rendern. Lässt sich eine Einstellung nicht rendern, wird nur die README geschrieben, mit dem Grund. Hat Kanikos Protokoll keine Digest-Zeile, werden keine Objekte geschrieben, und das Protokoll sagt warum. Nichts davon macht einen erfolgreichen Build je zu einem fehlgeschlagenen. *Projekt erzeugen* entfernt `build/<name>/` samt `k8s/`; der nächste Build schreibt ihn wieder. In einem Workspace ohne Projekt-Repository wird der Ordner geschrieben, aber nicht committet – committe ihn vor dem nächsten Build, der ein Projekt mit uncommitteten Änderungen ablehnt.

**Deploy und der Reiter KUBERNETES.** Nach einem erfolgreichen Build wendet **Deploy** (Schritt ③ der Pipeline-Leiste, der Menüs und des Befehls *Deploy harness*) dieselben Objekte wie `build/<name>/k8s/` auf den Cluster an – frisch gerendert aus den Fakten des Clusters, mit genau dem Image `<repository>@sha256:<digest>` des letzten erfolgreichen Builds des Harness – und öffnet den Reiter **KUBERNETES** des unteren Bereichs. Deploy ist nur für ein Harness mit einem erfolgreichen Build, der einen Digest hat, aktiv, und solange kein Deploy davon läuft. Der Reiter zeigt das Harness, das Image, den Namespace und den Zustand; jedes Objekt mit einer Markierung (`+` angelegt, `~` aktualisiert, `=` unverändert, `−` gelöscht); ein Live-Kasten für den Rollout (ready 1/1, jeder Pod mit seiner Phase, Neustarts und dem Wartegrund wie `ImagePullBackOff`); und das volle Protokoll, einschließlich der letzten Events der Pods, das wie das BUILD-Protokoll am Ende folgt (*Zum Ende springen*); all das ist das **Letzte Deploy** der Zeile des Harness. Die Beschriftung des Reiters hat einen blauen Punkt, solange ein Deploy läuft, und einen roten nach einem fehlgeschlagenen oder abgelaufenen letzten Deploy. Ein Deploy endet als *succeeded* (der Pod ist bereit und `/health` antwortet), *failed* (ein Objekt wurde abgelehnt, ein Pod kann nicht starten – `ImagePullBackOff`, `CrashLoopBackOff` – oder `/health` ist nicht ok) oder *timed out* (fünf Minuten).

**Aufrufgenehmigungen (ADR-0128 H13).** Ruft das Harness andere Harnesse auf (`"url": "harness:<name>"` in einem Eintrag von `agent_tools`), lässt Deploy es auch an jedem Ziel zu, so wie `ahornblatt-k8-ops agent allow` es täte, und das **Letzte Deploy** listet eine Zeile je Ziel über dem Protokoll: `granted: …`, `unchanged: …`, `pending: <Ziel> is not prepared yet`, `not granted: <Ziel> belongs to <Besitzer>` (ein Ziel eines anderen Projekts wird nie verändert) oder `withdrawn: …` (eine früher erteilte Genehmigung, deren Verweis weg ist). Ein Ziel, das noch nicht vorbereitet ist, lässt den Aufrufer zu, sobald es vorbereitet oder deployt wird. Eine Genehmigung, die fehlschlägt, wird im Protokoll gezeigt und lässt das Deploy nicht scheitern.

**Der Reiter KUBERNETES ist eine Übersicht des Clusters.** Außer dem Deploy zeigt er *jeden Agenten im Cluster des Workspaces* – jeden Namespace, den `agent add` angelegt hat – als Tabelle: **Agent** (sein Name im Cluster und das Harness dieses Workspaces, zu dem er gehört), **Namespace**, **Besitzer** (*dieses Projekt*, ein anderes Projekt mit dem Besitzer im Tooltip, oder *unmarkiert*), **Image** (der kurze Digest, die volle Referenz beim Darüberfahren), **Bereit** (`1/1`, grün wenn bereit, bernstein während des Starts, rot wenn ein Pod abstürzt), **Pods** (eine Zeile je Pod, z. B. `acme-656c964f97-cnf45: Running, 0 restarts`, der Wartegrund wie `CrashLoopBackOff` in Rot), **Aufrufer** (wer den Agenten aufrufen darf: die Anzahl und die ersten Namen – der Name des Agenten, wenn der Aufrufer ein Agent des Clusters ist, sonst der Benutzer; der Tooltip hat die SPIFFE-IDs und ob ein Deploy des Harness den Eintrag automatisch erteilt hat oder er von Hand mit `agent allow` gemacht wurde; die aufgeklappte Zeile listet sie vollständig), **Ingress** (ein Link, `https`, wenn er TLS hat), **Alter** und die **Aktionen**. Die Liste wird alle 10 Sekunden neu gelesen, solange der Reiter angezeigt wird, und mit *Aktualisieren*; *nur dieser Workspace* zeigt nur die Agenten dieses Projekts. **Protokolle** klappt die Zeile auf: die letzten 500 Zeilen eines Pods (eine Auswahl, wenn es mehrere gibt), *Folgen* streamt neue Zeilen, *Vorheriger Container* zeigt das Protokoll vor einem Neustart. Für einen Agenten eines deiner Harnesse hat die aufgeklappte Zeile außerdem **Letztes Deploy** (die Objekte, der Rollout und das unten gezeigte Deploy-Protokoll), und **Deploy** startet das Deploy dieses Harness; das Deploy der Pipeline-Leiste zeigt den Reiter mit aufgeklappter Zeile. **Deinstallieren** fragt vorher und entfernt dann, was `agent deploy` angelegt hat – Deployment, Service, Ingress, die Datei-ConfigMap des Agenten und die Egress-Policy – genau wie `ahornblatt-k8-ops agent undeploy`; Identität, OpenBao-Rolle und Geheimnisse, Namespace, Aufrufer und Datenvolume bleiben, sodass Deploy den Agenten zurückbringt. Ein Agent, der zu einem anderen Projekt gehört, wird nur mit **Übernehmen und deinstallieren** rückgängig gemacht, das zweimal fragt. Die Beschriftung des Reiters hat einen blauen Punkt, solange ein Deploy läuft, und einen roten, wenn ein Agent dieses Workspaces nicht bereit ist oder abstürzt.

**Ollama.** Ein Harness, dessen Spec-Baum den Ollama-Provider nutzt, braucht `OLLAMA_HOST` in seinem Pod, sonst erreicht der Agent `localhost:11434` im Pod. Trage die Adresse deines Ollama-Servers (`http://ollama.ollama.svc:11434`, nicht localhost) einmal unter *Einstellungen > Deployment-Einrichtung* ein (Schritt Kubernetes, Feld *ollama host*; es ist `[harness] ollama_host` der `ahornblatt.toml` des Workspaces, sodass `ahornblatt-k8-ops` es ebenfalls nutzt). Der Inspektor des Harness listet dann `OLLAMA_HOST` unter *Environment* in gedämpfter Schrift mit dem Hinweis *default from workspace* – Deploy und die `k8s/`-Objekte setzen es. *Überschreiben* macht die Zeile zu einem Eintrag im eigenen `env` des Harness (ein Schritt Rückgängig) mit dem Standard als zu bearbeitendem Wert; das Entfernen dieses Eintrags kehrt zum Standard zurück. Nutzt die Spec Ollama und gibt es nirgends eine Adresse, zeigt der Inspektor *the spec uses Ollama but OLLAMA_HOST is not set for the cluster: the agent would reach localhost inside its pod* mit einem Link zur Einrichtung, und Build- und Deploy-Protokolle wiederholen es als Warnung; Deploy wird nicht blockiert. Der Inspektor liest den Status, wenn das Harness ausgewählt wird; wähle es nach einer Änderung des Providers der Spec erneut aus.

**Der Name im Cluster und der Besitzer.** Build und Deploy benennen den Agenten im Cluster so, wie `agent add` es tut ([Kapitel 13](13-cluster-einrichten.md#der-name-des-agenten-im-cluster-und-sein-besitzer)): `cluster_name` des Harness, sonst `[harness] name_prefix` der `ahornblatt.toml` des Workspaces und der Harness-Name; die Felder *Cluster-Name* und *Namespace* des Inspektors des Harness setzen das erste und den Namespace. Das Image und `build/<name>/` behalten den Harness-Namen.

**Ressourcen, Ingress und Egress.** Ohne *CPU* und *Speicher* bekommt der Pod die Standardwerte eines leerlaufenden Agenten (Anforderungen 50m und 64Mi, Speicherlimit 256Mi, kein CPU-Limit; [Kapitel 13](13-cluster-einrichten.md#einen-agenten-ausrollen)). Es gibt keinen Ingress, außer das Harness hat einen *Ingress-Host*: Der Agent ist dann nur im Cluster erreichbar. Das Kontrollkästchen *Egress einschränken (NetworkPolicy)* (`egress: true`) fügt die NetworkPolicy `ahornblatt-egress` zu Deploy und zu `build/<name>/k8s/` hinzu, abgeleitet aus dem Spec-Baum genau wie `agent deploy --egress` es tut ([Egress begrenzen](13-cluster-einrichten.md#begrenzen-was-ein-agent-erreichen-darf-egress)), mit dem DNS-Resolver des Studio-Rechners und den Services des Clusters; lässt sich die Policy nicht ableiten (die Wurzel-Spec fehlt oder ist nicht lesbar, ein fehlerhaftes `env`), schlägt Deploy vor dem Schreiben fehl und sagt warum, und der Ordner `k8s/` hat nur seine README. Deploy schreibt die Annotation `ahornblatt.io/owner` auf den Namespace des Agenten – das Projekt-Repository des Workspaces und den Pfad der Harness-Datei im Workspace – und lehnt einen Agenten ab, den ein anderer Besitzer deployt hat: Der Reiter KUBERNETES zeigt *owned_elsewhere* mit diesem Besitzer und eine Schaltfläche **Übernehmen**. Sie fragt zur Bestätigung (die Besitzermarkierung wird ersetzt; Identität, Geheimnisse und Aufrufer bleiben) und deployt dann erneut. Ein Workspace ohne Projekt-Repository hat keinen Besitzer: Er darf auf einen unmarkierten Agenten deployen, nie auf einen markierten.

Deploy wird mit einer Meldung abgelehnt: kein Cluster eingerichtet (der Kubernetes-Dialog öffnet sich), *no successful build with an image digest yet: build & push first*, oder **nicht vorbereitet** – der Agent hat keinen Namespace mit seinen Labels, keine Konfiguration oder keine Zuordnung des Server-Tokens. Der Reiter zeigt dann den zu kopierenden Befehl `ahornblatt-k8-ops agent add <name>`: Das Studio spricht nie mit OpenBao, also werden OpenBao-Rolle und -Policy, die SPIFFE-Registrierung und das Server-Token einmal durch diesen Befehl angelegt. Ein Deploy eines Harness läuft jeweils nur einmal.

**Der letzte Lauf bleibt.** Die Pipeline-Leiste und die Reiter BUILD und KUBERNETES zeigen immer das letzte Projekt erzeugen, Build & push und Deploy jedes Harness, auch nach einem Neustart des Studios oder in einer neuen Browser-Sitzung: Das Studio hält sie in seinem eigenen Datenordner (`history/<Workspace-ID>/` neben `keys.json`, nie im Workspace, sodass nichts in Git oder das veröffentlichte Projekt gelangt), mit dem Protokoll des Builds und den Ereignissen des Deploys (die letzten 5000 Zeilen). Deploy funktioniert nach einem Neustart mit dem Image des letzten erfolgreichen Builds, auch wenn ein späterer Build fehlschlug. Ein Build oder Deploy, das lief, als das Studio stoppte, zeigt **! interrupted**: Der Kaniko-Job oder der Rollout läuft im Cluster vielleicht weiter, aber das Studio verfolgt ihn nicht mehr – baue oder deploye erneut, um ein Ergebnis zu bekommen. Die Historie gehört zum Pfad der Harness-Datei (Umbenennen der Datei beginnt eine neue) und wird mit dem Workspace gelöscht.

## Der Bildschirm

Das Studio ist wie ein Code-Editor aufgebaut (ADR-0126, Entscheidung 16):

- **Kopfbereich:** der Umschalter des Workspaces (der Name des geöffneten Workspaces; das Menü listet die zuletzt geöffneten und *Alle Workspaces…*), **Befehle** (die Befehlspalette), **Prüfen**, **Speichern**, **Diagramm**, **Ausführen** (zeigt den Bereich RUN und setzt den Cursor in sein Eingabefeld), **Agent** (einen Coding-Agenten verbinden, siehe [unten](#gemeinsam-mit-einem-coding-agenten-zeichnen)) und **⚙ Einstellungen** mit *GitHub…*, *Kubernetes…* und *API-Schlüssel…* (jeder öffnet seinen Dialog).
- **Menüleiste** über der Zeichenfläche, siehe [unten](#die-menüleiste).
- **Aktivitätsleiste** am linken Rand mit drei Ansichten für die Seitenleiste daneben:
  - **Explorer** – der Ordner des Workspaces als Dateibaum (siehe *Die Dateien des Workspace*). Specs sind mit einem Ablauf-Symbol und ihrem Namen markiert; ein Klick öffnet eine Spec auf der Zeichenfläche und jede andere Datei im Editor.
  - **Palette** – auf der Übersicht die Ressourcen und die anderen Specs des Workspaces, im Ablauf die Knotenarten. Sie stammen aus dem Knotenkatalog von ahornblatt, die Palette zeigt also genau die Arten, die deine Version von ahornblatt kennt, jede mit einer Beschreibung und ihren Typen (`string → message`); unter den Katalogarten stehen die Arten, die den Rest der Spec brauchen: `subgraph`, `plan`, `goap`, `parallel`, `for_each`, `code`.
  - **Suche** – Dateinamen, Spec-Namen und Knoten-IDs des ganzen Workspaces. Eine Datei öffnet sich im Editor, eine Spec auf der Zeichenfläche, ein Knoten im Ablauf seiner Spec, ausgewählt.

  Ein Klick auf die aktive Ansicht klappt die Seitenleiste ein; ein weiterer Klick holt sie zurück.

### Die Menüleiste

Über der Zeichenfläche des Reiters Workspace und der Übersicht einer Spec ergänzt eine Menüleiste (wie im AgentModler) das, was die Palette bietet, ohne Ziehen; ein Klick auf einen Eintrag tut, was ein Klick auf die Palette tut (auf dem Reiter Workspace: in der Spec, die du zuletzt ausgewählt hast – die Einträge sagen *Select a spec first*, bis du eine ausgewählt hast):

- **+ Agent** – *New spec…* (ein Dialog für den Namen – ein Pfad im Workspace wie `agents/support`, `.json` optional; er lehnt einen Namen ab, dessen Datei schon existiert), *A2A agent* und jede andere Spec des Workspaces als lokaler Unteragent.
- **+ Tools** – *Tool*, *Tool file*, jede eingebaute Tool-Gruppe (alle ihre Tools) und *Tool package*.
- **+ Resources** – *MCP server*, *Knowledge (RAG)*, *Long-term memory* und *Skills*.
- **Harness** – *New harness…*, *Generate all* mit den Ergebniszeilen des letzten Laufs und jedes Harness mit seinem Veröffentlichungsstand; ein Klick wählt das Harness für den Inspektor aus.

Über dem Ablauf hat die Leiste **+ LLM** (LLM-Anfragen und Modellknoten: `llm_*`, `set_model`, `compress_history`), **+ Tools** (`execute_tool`, `execute_multiple_tools`) und **+ Flow** (alle übrigen Arten des Katalogs und die strukturellen), die einen Knoten mitten in der Ansicht hinzufügen. Die **Palette** bleibt in der Seitenleiste, um eine Ressource oder einen Knoten an eine Stelle zu ziehen.

- **Editorbereich mit Reitern.** Jede Spec und jede Datei, die du öffnest, bekommt einen Reiter, sodass mehrere gleichzeitig offen sein können – zum Beispiel `08-coordinator.json` und `add.rs`. Ein Reiter mit ungespeicherten Änderungen ist mit **●** markiert; das **×** schließt ihn und fragt vorher, wenn ungespeicherte Änderungen da sind. Eine Spec behält ihren Zustand in ihrem Reiter (ungespeicherte Bearbeitungen, die Ansicht, die Auswahl), während ein anderer Reiter angezeigt wird. Jeder Spec-Reiter hat den Umschalter **Übersicht / Ablauf / JSON**:
  - *Übersicht* und *Ablauf* sind die beiden Ebenen der Zeichenfläche (siehe oben). *Ablauf* gibt es nur für eine Spec mit eigenem Graphen; eine Spec mit einer Strategie behält *Ablauf anzeigen* und *Als Graph bearbeiten*. Im Ablauf sind `start` und `finish` immer da; Subgraphen erscheinen als umrahmte Gruppen unter dem Hauptablauf. Ziehe den Hintergrund, um zu verschieben, und benutze das Mausrad zum Zoomen. **Aufräumen** links neben dem Umschalter ordnet die Ansicht neu an (siehe [Anordnung und Tidy up](#anordnung-und-tidy-up)).
  - *JSON* ist der Quelltext der Spec im Monaco-Editor, synchron mit der Zeichenfläche: Eine Bearbeitung erscheint auf der Zeichenfläche kurz nachdem du aufgehört hast zu tippen, und eine Änderung auf der Zeichenfläche oder im Inspektor erscheint im Text. Text, der kein gültiges JSON ist, wird im Editor markiert und unter PROBLEME aufgelistet; die Zeichenfläche behält die zuletzt gültige Spec, bis der Text wieder gültig ist. Strg+S (Cmd+S) speichert.
- **Inspektor** rechts, mit drei Reitern für das, was du ausgewählt hast (ist nichts ausgewählt, die Spec):
  - **Eigenschaften** – das Formular: Name, Modell, System-Prompt, Eingabe- und Ausgabetyp und die ganze Spec als JSON für alles, was die Zeichenfläche nicht zeichnet; für einen Knoten seine ID und Parameter, für eine Kante ihre Bedingung, für eine Ressource ihren Teil der Spec.
  - **Dateien** – die Dateien, auf die sich die Auswahl bezieht, mit **Öffnen** oder **Aus Vorlage erstellen**.
  - **JSON** – das JSON der Auswahl, nur lesbar, mit *Im JSON-Editor bearbeiten*.
- **Unterer Bereich** mit fünf Reitern, die meisten mit einer Anzahl:
  - **RUN** – der Lauf-Bereich: Eingabe, Protokoll, Freigaben, Verbrauch, Budget, Stopp und Chat sowie die Historie der Läufe der Spec (nächster Abschnitt). RUN, EVENTS und TOOLS zeigen immer den Lauf der Spec, deren Reiter aktiv ist.
  - **EVENTS** – eine Zeile je Ereignis des Laufs: die Eingabe (`›`), Start der Knoten (`▸ draft`) und Ende mit ihrer Zeit (`✓ draft 1.1 s`), Planschritte (`◆ planner → revise`), Tool-Aufrufe mit Ergebnis und Zeit (`⇢ translator ✓ 1.1 s`), das Modell jeder Anfrage, Freigaben, die Ausgabe und das Ende der Runde und des Laufs. Eine Zeile eines Knotens wählt ihn im Ablauf aus. Eine Änderung, die ein Coding-Agent an der Spec vorgenommen hat, bekommt ebenfalls eine Zeile (`✎ claude-code · add_node ask (llm_request)`).
  - **PROBLEME** – die Validierung der gezeigten Spec. Ein Klick auf ein Problem wählt seinen Knoten oder seine Kante im Ablauf aus oder öffnet die JSON-Ansicht an der Stelle des Problems.
  - **TOOLS** – die Tool-Aufrufe des Laufs, eingeklappt; aufgeklappt zeigen sie Argumente und Ergebnis.
  - **BUILD** – Build und Push des ausgewählten Harness (ohne ausgewähltes Harness der letzte Build des Workspaces) mit seinem Kopf und dem vollen Protokoll. Das Protokoll folgt dem Ende, während der Build läuft; scroll nach oben, um es anzuhalten, und drücke *Zum Ende springen*, um wieder zu folgen. Der Reiter zeigt einen blauen Punkt, solange ein Build läuft, und einen roten, wenn der letzte Build fehlschlug oder abgelaufen ist.

  Ziehe die obere Kante des Bereichs, um seine Höhe zu ändern (die Höhe wird im Browser gemerkt); der Pfeil rechts – oder ein Klick auf den aktiven Reiter – klappt ihn auf seine Reiterzeile zusammen.
- **Statusleiste** unten: *✓ valid* oder die Anzahl der Probleme (ein Klick öffnet PROBLEME), das Tool-Richtlinien-File (`ahornblatt.toml`) und die Lock-Datei (`ahornblatt.lock`) des Workspaces, ob das Modell-Backend des Providers der Spec erreichbar ist (zum Beispiel *ollama reachable*, angefragt über die Modellerkennung, wenn der Provider wechselt, und dann eine Minute gehalten – ein Klick fragt erneut), der Lauf der gezeigten Spec und, solange Läufe laufen, eine Liste wie *2 running: 04-decide, 07-chat* – ein Klick auf einen Namen wechselt zum Reiter dieser Spec; ist ein Coding-Agent verbunden, *MCP: connected (claude-code)*.

## Befehlspalette

**Strg+K** (⌘K auf dem Mac) oder **Befehle** im Kopfbereich öffnet die Befehlspalette über der Zeichenfläche. Tippe ein paar Buchstaben – die Liste wird unscharf gefiltert, sodass `add mcp` *Add MCP server to Resources* findet –, wähle mit ↑ und ↓, führe mit ↵ aus. Befehle mit *…* zeigen eine zweite Liste zur Auswahl (*Go to node…* listet die Knoten der Ansicht, die du siehst, *Open file…* die Dateien des Workspaces); Rücktaste in einer leeren zweiten Liste geht zurück. Esc schließt die Palette; solange sie offen ist, bleibt die Tastatur in ihr.

| Befehl | Tastenkürzel | Was er tut |
|---|---|---|
| *Ressource* zu *Anschluss* hinzufügen (z. B. *Add MCP server to Resources*) | | parkt eine neue Ressource aus ihrer Vorlage auf der Übersicht, sichtbar und ausgewählt |
| List tools of MCP server… | | wählt einen verbundenen MCP-Server aus und listet seine Tools im Inspektor |
| Go to node… | Strg+P / ⌘P | scrollt zu einem Knoten der Übersicht oder des Ablaufs und wählt ihn aus |
| Run with last input | Strg+↵ / ⌘↵ | führt die gezeigte Spec mit der Eingabe des letzten Laufs erneut aus (vorher speichern) |
| Rückgängig | Strg+Z / ⌘Z | nimmt deine letzte Änderung der gezeigten Spec zurück (siehe [Rückgängig und Wiederholen](#rückgängig-und-wiederholen)) |
| Wiederholen | Strg+Umschalt+Z / ⇧⌘Z, Strg+Y | macht sie wieder |
| Aufräumen | Umschalt+Alt+F / ⇧⌥F | ordnet den gezeigten Ablauf oder die Übersicht neu an (siehe [Anordnung und Tidy up](#anordnung-und-tidy-up)) |
| Speichern | Strg+S / ⌘S | speichert die gezeigte Spec oder Datei |
| Validate | | validiert die Spec |
| Switch view: Overview / Flow / JSON | | der Umschalter des Spec-Reiters |
| Open file… / Open workspace… | | öffnet eine Datei des Workspaces / wechselt den Workspace |
| Close the tab | | schließt den gezeigten Reiter (fragt, wenn ungespeichert) |
| Toggle the bottom panel, Show EVENTS / PROBLEMS / TOOLS / build log | | der untere Bereich |
| Toggle the side bar, Show Explorer / Palette / Search | | die Seitenleiste |
| Toggle the inspector | | der Inspektor |

Strg+P und Strg+K funktionieren auch, wenn der Cursor in einem Textfeld steht; die übrigen Tastenkürzel gehören dort dem Feld (Monaco speichert mit Strg+S selbst).

## Eine Spec ausführen

Der Reiter **RUN** des unteren Bereichs führt die gezeigte Spec im Studio aus – derselbe Interpreter wie `ahornblatt spec run`, im Prozess des Studios. Gib eine Eingabe ein und drücke **Ausführen** (oder Enter); *Mit letzter Eingabe ausführen* (Strg+↵) wiederholt die letzte:

- **Die gespeicherte Datei läuft.** Mit ungespeicherten Änderungen heißt die Schaltfläche **Speichern & ausführen** und speichert zuerst.
- **Das Protokoll** zeigt deine Eingabe, die Antwort (als Markdown dargestellt; eine strukturierte JSON-Ausgabe bleibt Text; Überlegungen, die ein lokales Modell in die Antwort leckt, wie `<think>…</think>`, werden darüber als eingeklappte *Reasoning* gefaltet – nur zur Anzeige; bei Ollama-Modellen ist der saubere Weg die Modelleinstellung `think` (`"think": false`, [Kapitel 2](02-modelle.md#temperatur-und-denken-temperature-think))), die Tool-Aufrufe (eingeklappt: klicken zeigt die Argumente und das Ergebnis, auf 4000 Zeichen gekürzt) und Hinweise wie ein Ersatzmodell oder `say_to_user`. EVENTS listet den Lauf Ereignis für Ereignis, TOOLS seine Tool-Aufrufe. Text erscheint Stück für Stück, wo die Spec streamt (`llm_request_streaming`); eine Strategie wie `single_run` antwortet in einem Stück, wenn sie fertig ist.
- **Die Zeichenfläche folgt dem Lauf:** Der Knoten, der läuft, hat einen leuchtenden Rahmen, Knoten, die gelaufen sind, bekommen ein kleines Häkchen – im Ablauf, zugeordnet über Knoten-ID und Subgraph; auf der Übersicht leuchtet der Agent, solange der Lauf dauert. Wenn ein Lauf beginnt und endet, wird der Ablauf in die Ansicht eingepasst, falls ein Knoten (etwa `finish`) außerhalb liegt; dazwischen bleibt die Ansicht, wo du sie hingelegt hast, sodass Verschieben während eines Laufs nie rückgängig gemacht wird. Nur die Knoten auf dem genommenen Weg werden markiert: Nach einem `decide` bleibt der nicht gewählte Zweig dunkel. Der implizite `start` bekommt sein Häkchen, wenn der Graph beginnt, und `finish`, wenn der Lauf seine Ausgabe hat; der eigene `start` und `finish` eines Subgraphen werden ebenso markiert, und sein Knoten im Hauptablauf leuchtet, solange er läuft.
- **Verbrauch und Kosten** stehen im Kopf des Bereichs (Tokens hinein und heraus; die Kosten, wenn eine Preistabelle mit `AHORNBLATT_PRICES` gesetzt ist).
- **Freigaben.** Ein Tool, das eine Freigabe braucht – `run_command` im Shell-Modus mit `approve_each_call`, das Bauen eines Tools mit `self_tools.confirm` – fragt im Protokoll mit **Freigeben** und **Ablehnen**; der Lauf wartet auf deine Antwort.
- **Stopp** beendet den Lauf sofort; seine Tools und MCP-Server enden mit ihm.
- **Chat.** Eine Spec mit der Strategie `chat` behält ihre Unterhaltung: Nach einer Antwort wartet der Bereich auf deine nächste Nachricht (**Senden**), bis du stoppst; die Markierungen auf der Zeichenfläche werden zu Beginn jeder Runde gelöscht, sodass jede Runde ihren eigenen Weg zeigt. Andere Specs antworten einmal; die nächste Eingabe startet einen neuen Lauf.
- **A2A-Kanten laufen lokal.** Eine Spec mit einer A2A-Kante (`"url": "harness:reviewer"` in `agent_tools`, auf dem Reiter Workspace gestrichelt gezeichnet) führt die Wurzel-Spec des Ziel-Harness als Unteragenten innerhalb des Laufs aus: Die Cluster-Adresse ist von deinem Rechner aus nicht erreichbar, und der Aufruf braucht kein mTLS. Das Protokoll beginnt mit einem Hinweis `reviewer: harness:reviewer runs locally as a sub-agent (reviewer/review.json); deployed it is an A2A call to https://reviewer.reviewer.svc:8443`. Die `auth` des Eintrags wird im Lauf ignoriert (der Hinweis sagt es); ein Harness, das zur laufenden Spec zurückführt, wird als Zyklus abgelehnt. Generieren und Deploy verwenden weiterhin die Cluster-Adresse.
- `ask_user` ist in Studio-Läufen noch nicht verfügbar; der Agent wird angewiesen, ohne Nachfrage zu antworten.

Der Lauf benutzt den Workspace als Arbeitsverzeichnis: Relative Pfade der Spec lösen sich darin auf, wie immer; Tool-Code wird nach `<workspace>/.ahornblatt/tools` gebaut, die Tool-Richtlinie ist die `ahornblatt.toml` des Workspaces und die Lock-Datei die neben der Spec. Die Tools sind genau die der Spec – `run_command` nur, wenn die Spec es aktiviert.

### Budget und Grenzen eines Laufs

Jede Runde eines Laufs hat ein Budget; das **Budget** im Bereich zeigt es und ändert es für den nächsten Lauf:

| Grenze | Standard | Maximum im Studio |
|---|---|---|
| Schritte (Knotenstarts, Subgraphen eingerechnet) | 100 | 1000 |
| Tokens (Ein- und Ausgabe des Agenten; das niedrigere `limits.max_tokens` der Spec gewinnt) | 200000 | 2000000 |
| Laufzeit in Sekunden (Laden und Warten auf Freigaben eingerechnet) | 300 | 3600 |

Eine Runde über ihrem Budget endet mit einem Fehler, der es nennt. Höchstens **zwei Läufe** laufen gleichzeitig; ein dritter wird mit „at most 2 runs at the same time“ abgelehnt, bis einer endet oder du stoppst (ein Chat-Lauf, der auf deine Nachricht wartet, zählt nicht).

### Läufe gehören zu ihrer Spec

Jede Spec hat ihre eigenen Läufe. **RUN**, **EVENTS** und **TOOLS** zeigen den Lauf der Spec, deren Reiter aktiv ist – den, der läuft, sonst den letzten. Eine Spec, die noch nicht gelaufen ist, zeigt *No run yet – type an input below and press Run*; nachdem du `04-tool-loop` ausgeführt und `01-hello` geöffnet hast, ist der Bereich leer, bis `01-hello` läuft. Die Läufe werden nach Workspace und Pfad gehalten, sodass das Schließen eines Reiters und das erneute Öffnen der Spec sie wiederfindet (bis die Studio-Seite neu geladen wird; dann wird die Historie unten aus der Liste der letzten Läufe des Studios gelesen).

- **Läufe laufen im Hintergrund weiter.** Ein Reiterwechsel stoppt weder einen Lauf noch seine Ereignisse. Eine Spec mit einem laufenden Lauf hat einen blauen Punkt auf ihrem Reiter, und die Statusleiste listet die laufenden Specs (*2 running: 04-decide, 07-chat*); ein Klick auf einen Namen zeigt diesen Reiter und den Bereich RUN. Die Grenze von zwei gleichzeitigen Läufen bleibt.
- **Probleme auf dem Reiter.** Eine Spec mit Validierungsfehlern zeigt deren Anzahl als kleine rote Zahl auf ihrem Reiter; PROBLEME listet sie für die aktive Spec.
- **Historie.** Unter dem Kopf von RUN zeigt ein eingeklappter Streifen *History (3)* den gezeigten Lauf (`#3 · completed · 1.5 s`); aufgeklappt listet er die letzten Läufe der Spec in höchstens vier Zeilen über dem Protokoll, nie darüber, und ein Auswählen klappt ihn wieder zu. Die Liste ist neueste zuerst, z. B. `#3 · completed · 2.1 s · 'Review this draft…'` (Nummer, Status, Zeit, Anfang der Eingabe). Ein Auswählen zeigt sein Protokoll und seine Ereignisse und Tools in EVENTS und TOOLS, nur lesbar; *Den letzten Lauf anzeigen* (oder der nächste Lauf) geht zurück. Das Studio behält die letzten 10 Läufe je Spec im Browser; der Studio-Server selbst listet nur seine letzten 20 Läufe des ganzen Workspaces, ältere sind dort möglicherweise verschwunden.
- **Die Zeichenfläche folgt dem gezeigten Lauf** für die aktive Spec: Knotenmarkierungen und Planschritte sind die des ausgewählten Laufs.

## API-Schlüssel

**⚙ Einstellungen > API-Schlüssel…** im Kopfbereich öffnet die **API-Schlüssel**: für OpenAI, Anthropic, Gemini, Bedrock (ein API-Schlüssel, `AWS_BEARER_TOKEN_BEDROCK`) und die OpenAI-kompatiblen Provider zeigt er *set*, *not set* oder *from env*. **Setzen** speichert einen Schlüssel, **Entfernen** löscht ihn (ein Schlüssel aus der Umgebung bleibt). Schlüssel werden auf diesem Rechner in `~/.config/ahornblatt/studio/keys.json` für dich gespeichert (Modus 0600, Ordner 0700; `--config-dir <Verzeichnis>` oder `AHORNBLATT_STUDIO_CONFIG_DIR` für einen anderen Ordner) und nie wieder angezeigt – nicht im Editor und nicht über die API. Läufe und die Modelllisten verwenden sie vor der Umgebung; sie gelangen nie in die Umgebung des Studio-Prozesses. Ollama braucht keinen Schlüssel.

## Modelle und MCP-Tools

Im Inspektor der Spec ist **model.provider** eine Liste und **model.id** ein Textfeld mit Vorschlägen: Fokussieren oder **Modelle auflisten** fragt den Provider – Ollama nach den Modellen, die installiert sind (`/api/tags` unter `OLLAMA_HOST`), OpenAI und die OpenAI-kompatiblen Provider, Anthropic und Gemini mit ihrem Schlüssel; ohne Schlüssel und für Bedrock eine kurze eingebaute Liste. Du kannst weiterhin jede beliebige ID eintippen. Ist der Provider nicht erreichbar, sagt der Inspektor das, z. B. „Ollama not reachable at http://localhost:11434“.

Ein MCP-Server auf der Übersicht hat **Tools auflisten** in seinem Inspektor: Das Studio verbindet sich mit dem Server so, wie der Eintrag steht (ein stdio-Server wird dafür gestartet und endet danach wieder, höchstens 20 Sekunden), und listet jedes Tool, das er anbietet. Hake die an, die der Agent verwenden soll; sie gehen in die `tools` des Eintrags.

## Die Dateien des Workspace

Der Ordner des geöffneten Workspaces ist das Dateisystem des Studios: Alles, worauf eine Spec verweist – Tool-Code (`code_file`, `tool_files`, `tools_dir`), der Code von `code`-Knoten, `on_code`-Bedingungen und Transformationen, Skills, Wissensdokumente –, liegt darin neben den Specs, und das Studio zeigt und bearbeitet es dort.

- **Der Baum** zeigt jede Datei und jeden Ordner des Workspaces außer den versteckten (`.git`, `.ahornblatt`), `node_modules` und `target`, und ohne die Layout-Dateien (`*.layout.json`), die zu ihrer Spec gehören. Auch die internen Dateien des Studios sind versteckt: die erzeugten Harness-Projekte (`build/`), der Ordner `harnesses/`, jede `*.harness.json`, `ahornblatt.toml` und `ahornblatt.lock`. Das Auge-Symbol neben *Neu laden* (oder der Befehl *Toggle internal files*) zeigt sie gedämpft an und blendet sie wieder aus; die Wahl wird im Browser gemerkt. Interne Dateien, die von anderswo noch offen sind (zum Beispiel *Open README* eines Builds), bleiben sichtbar. Symbole unterscheiden Specs, Tool-Code, Skills und Wissen; Dateien, auf die eine Spec verweist, bekommen die Rolle der Referenz (eine Wissensquelle und die Dokumente darin, ein Skill-Ordner).
- **Neue Spec, neue Datei, neuer Ordner** – die drei Schaltflächen über dem Baum; der neue Eintrag kommt in den ausgewählten Ordner (oder neben die ausgewählte Datei). Ein Name, der auf `.json` endet, unter *Neue Spec* bekommt eine Spec mit `start` und `finish`. Alle drei lehnen einen Namen ab, der schon als Datei oder Ordner existiert (oder den Workspace verlässt), und zeigen den Grund unter dem Eingabefeld, sodass eine bestehende Datei nie ersetzt wird.
- **Umbenennen** und **Löschen** erscheinen, wenn du auf einen Eintrag zeigst. Die Layout-Datei einer Spec wird mit ihr umbenannt und gelöscht; ein Ordner wird mit allem darin gelöscht, nachdem du bestätigt hast.
- **Der Editor** ist Monaco, mit Syntaxhervorhebung für Rust, Markdown und JSON (und Klartext für den Rest). Jede Datei öffnet sich in einem eigenen Reiter neben den Specs. Strg+S (Cmd+S) speichert; ● im Reiter und „unsaved“ markieren nicht gespeicherte Änderungen. Nach dem Speichern validiert das Studio die offene Spec erneut, sodass eine korrigierte Tool-Datei ihr Problem sofort löscht.
- **Vom Reiter Dateien des Inspektors:** Ein ausgewähltes Tool, eine Tool-Datei, ein Skill, Wissen, ein `code`-Knoten oder eine Kante mit Code listet seine Dateien. **Öffnen** öffnet eine Datei im Editor (ein Ordner im Baum). Eine Datei, die nicht existiert, ist als *missing* markiert und bietet **Aus Vorlage erstellen** an; ohne Auswahl listet der Reiter alle Dateien der Spec.
- **Aus PROBLEME:** Ein Problem mit einer fehlenden Datei (zum Beispiel `/tools/0/code_file: …/add.rs: No such file or directory`) bietet dasselbe **Aus Vorlage erstellen** an.

Die Vorlagen passen zu dem Platz, für den die Datei gedacht ist:

| Verweis | Vorlage |
|---|---|
| `code_file` eines Tools (auch in einer Tool-Datei) | der Rumpf von `fn tool(args)`: eine Variable je deklariertem Argument, mit dem passenden Zugriff gelesen (`as_str`, `as_f64`, `as_i64`, `as_bool`; Pflichtargumente mit einem Fehler, wenn sie fehlen), und eine Antwort, die sie zeigt |
| `code_file` eines `code`-Knotens | der Rumpf von `fn run(input: In) -> Result<Out, String>`, der einen Wert des Ausgabetyps zurückgibt |
| `code_file` von `on_code` | der Rumpf von `fn check(value: &In) -> bool`, der `true` zurückgibt |
| `code_file` einer `transform` | der Rumpf von `fn transform(value: In) -> Out` |
| ein Skill-Ordner (`skills[].dir`) | `<Ordner>/<Name>/SKILL.md` mit `name` und `description` (der erste von `names`, sonst `new-skill`) |
| eine Wissensquelle | ein Markdown-Dokument (die Quelle selbst oder `notes.md` in einem Quellordner) |

Jede Vorlage wird so, wie sie ist, validiert und gebaut, die Spec ist also direkt danach gültig; ersetze dann das `TODO` durch das, was der Code tun soll.

## Einen Ablauf zeichnen

1. Ziehe `llm_request` aus der Palette auf die Zeichenfläche (oder klicke es an).
2. Ziehe vom Ausgang von `start` (dem Punkt an seiner rechten Kante) zum Eingang des neuen Knotens (dem Punkt an seiner linken Kante), dann von dessen Ausgang zu `finish`.
3. Die Kante zu `finish` bekommt die Bedingung `on_assistant_message` von selbst: Das Studio wählt die Bedingung, die den Typ der Quelle (`message`) in den des Ziels (`string`) umwandelt. Eine Kante zu `execute_tool` bekommt `on_tool_call`, eine zu `execute_multiple_tools` `on_multiple_tool_calls`, Kanten, die von einem `decide`-Knoten ausgehen, `on_decision`.
4. Wähle einen Knoten aus, um seine ID oder seine Parameter zu ändern (als JSON; das Parameterschema wird unten gezeigt). Wähle eine Kante aus, um ihre Bedingung, deren Parameter oder eine Transformation zu ändern.
5. Zum Löschen einer Kante klickst du sie an und drückst Entf oder klickst sie rechts an und wählst *Kante löschen*; Knoten genauso.
6. Speichere mit **Speichern** oder Strg+S (Cmd+S).

Das Ergebnis ist dieselbe Spec, die du von Hand schreiben würdest, zum Beispiel die Tool-Schleife aus [Kapitel 4](04-ablaeufe.md).

## Validierung am Knoten

Das Studio validiert die Spec nach jeder Änderung, mit denselben Regeln wie `ahornblatt spec validate`. Ein Knoten mit einem Fehler bekommt einen roten Rand und eine Zahl, ein Knoten mit einer Warnung einen gelben, eine Kante mit einem Fehler wird rot. PROBLEME im unteren Bereich zeigt jedes Problem mit seinem JSON-Zeiger; ein Klick wählt den Knoten oder die Kante im Ablauf aus oder öffnet die JSON-Ansicht am Zeiger; die Statusleiste zählt sie. Auf der Übersicht markiert ein Problem die Ressource, zu der es gehört (ein MCP-Server, ein Tool …) oder, für das Modell, den Prompt oder die Strategie, den Agentenknoten.

**Diagramm** zeigt den Ablauf als Mermaid-Text, so wie `ahornblatt spec graph` ihn ausgibt, zum Kopieren in ein Dokument.

## Gemeinsam mit einem Coding-Agenten zeichnen

Das Studio ist auch ein MCP-Server: Ein Coding-Agent – Claude Code oder jeder andere MCP-Client – liest und ändert die Specs des geöffneten Workspaces, und du siehst jede Änderung auf der Zeichenfläche, sobald sie gemacht ist. Du zeichnest, der Agent zeichnet, niemand lädt etwas neu.

### Claude Code verbinden

Klicke im Kopfbereich auf **Agent** (oder führe *Connect a coding agent…* aus der Befehlspalette aus). Der Dialog zeigt

- den fertigen Befehl für Claude Code, z. B.

  ```bash
  claude mcp add --transport http ahornblatt-studio http://127.0.0.1:8090/mcp --header "Authorization: Bearer <token>"
  ```

  mit **Kopieren** – führe ihn in dem Projekt aus, in dem du Claude Code benutzt;
- die URL des Endpunkts (`/mcp` unter der Adresse des Studios) und das **Token**, verborgen, bis du auf **Anzeigen** klickst, mit **Kopieren**;
- einen Hinweis für andere MCP-Clients: Streamable HTTP unter dieser URL mit dem Header `Authorization: Bearer <token>`.

Das Token wird bei jedem Start des Studios neu erzeugt, und nur das Studio zeigt es; eine Anfrage ohne es bekommt `401`. Mit `--mcp-token <token>` (oder `AHORNBLATT_STUDIO_MCP_TOKEN`) gestartet, behält das Studio dieses Token, sodass du den Server nach einem Neustart nicht erneut hinzufügen musst.

Solange ein Agent verbunden ist, sagt die Statusleiste **MCP: connected (claude-code)**.

### Was der Agent kann

Der Agent arbeitet am Workspace, den du im Browser geöffnet hast, und an der Spec des aktiven Reiters, sofern er keine andere nennt. Seine Werkzeuge:

| Tool | Was es tut |
|---|---|
| `list_specs`, `read_spec` | die Specs des Workspaces; eine Spec, wie das Studio sie jetzt hat – ungespeicherte Änderungen eingeschlossen – mit ihrem Layout und den Validierungsproblemen |
| `list_node_kinds`, `get_schema`, `validate` | die Palette (Knotenarten, Bedingungen, Ressourcenarten), das Spec-Format, die Validierung |
| `add_node`, `remove_node`, `connect`, `disconnect`, `set_params`, `set_field` | der Ablauf: Knoten und Kanten, die Parameter eines Knotens, jedes Feld der Spec über einen JSON-Zeiger |
| `add_resource`, `remove_resource`, `move_node` | die Übersicht: Tools, MCP-Server, Agenten, Wissen, Gedächtnis, Skills …, mit ihrem Anschluss am Agenten verbunden; Positionen auf der Zeichenfläche |
| `create_spec`, `write_file`, `read_file`, `write_harness` | eine neue Spec mit einem gültigen ersten Ablauf und ihrem Layout; eine Textdatei des Workspaces (Tool-Code, `SKILL.md` …) geschrieben oder gelesen – der erzeugte Ordner `build/` und versteckte Ordner werden abgelehnt; eine Harness-Datei, gegen das Harness-Format geprüft |
| `list_workspace`, `describe_node_kind`, `describe_condition` | das Inventar des Workspaces (Specs mit ihren Ein- und Ausgabetypen, Tool-Dateien, MCP-Server, Skills, Wissen, Harnesse); eine Knotenart oder Bedingung vollständig |
| `save_spec` | schreibt die Spec auf die Festplatte |
| `run_spec` | führt die Spec aus, wie **Ausführen** es tut, und wartet auf Ausgabe, Status und Token-Verbrauch |

Wenn etwas nicht passt, erfährt der Agent den Grund: eine unbekannte Knotenart (mit den bekannten), zwei Anschlüsse, deren Typen nicht passen und für die keine Bedingung umwandelt (`when` übergeben), ein JSON-Zeiger, der ins Leere führt, eine Spec mit einer `strategy`, die keinen Graphen hat, an den Knoten angehängt werden könnten.

### Live, während ihr beide bearbeitet

Eine Änderung des Agenten erscheint sofort: auf dem Ablauf und der Übersicht, in der JSON-Ansicht und im Inspektor. Was er berührt hat, leuchtet kurz auf, und EVENTS bekommt eine Zeile je Änderung, z. B. `claude-code · add_node ask (llm_request)`; ein Klick auf eine Zeile wählt den Knoten aus. Deine Auswahl bleibt, wo sie war.

Du kannst weiter bearbeiten, während der Agent bearbeitet. Beide arbeitet auf derselben **Arbeitskopie**, die das Studio für jede offene Spec hält: Änderungen an verschiedenen Teilen der Spec – du verschiebst einen Knoten, der Agent setzt einen Prompt – bleiben beide erhalten. Ändert ihr beide denselben Wert, gewinnt die spätere Änderung, und das Studio sagt es dir; eine Änderung an etwas, das der andere inzwischen gelöscht hat, wird mit einem Hinweis verworfen.

Ein Lauf, den der Agent mit `run_spec` startet, erscheint in RUN und in der Historie seiner Spec wie deiner.

### Speichern

Nichts, was der Agent tut, wird von selbst gespeichert: Der Reiter zeigt ● und **Speichern** schreibt die Spec – deine und die Änderungen des Agenten zusammen. Ein Agent, den du zum Speichern aufgefordert hast, ruft `save_spec` auf. `run_spec` führt die gespeicherte Datei aus: Mit ungespeicherten Änderungen lehnt es ab, außer der Agent übergibt `save: true`.

Ein Schließen eines Reiters mit ungespeicherten Änderungen verwirft sie, auch die des Agenten. Ändert sich die Datei auf der Festplatte, während die Spec ungespeicherte Änderungen hat (ein `git checkout`), sagt das Studio es, und **Speichern** fragt, bevor es die Datei überschreibt; eine Spec ohne ungespeicherte Änderungen folgt einfach der Datei.

## Rückgängig und Wiederholen

**Strg+Z** (⌘Z auf dem Mac) nimmt deine letzte Änderung der gezeigten Spec zurück (auf dem Reiter Workspace der Spec, die du zuletzt ausgewählt oder deren Knoten du zuletzt verschoben hast), **Strg+Umschalt+Z** (⇧⌘Z) oder **Strg+Y** macht sie wieder. Die Pfeile im Kopfbereich tun dasselbe; ihr Tooltip nennt den Schritt, z. B. *Undo Move node ask*. Die Befehlspalette hat *Rückgängig* und *Wiederholen* ebenfalls.

| Was du getan hast | Ein Rückgängig nimmt zurück |
|---|---|
| einen Knoten oder eine Ressource gezogen | das ganze Ziehen (der Knoten geht dorthin zurück, wo er war) |
| eine Verbindung gezogen oder gelöscht | die Verbindung |
| eine Ressource aus der Palette hinzugefügt, verbunden oder getrennt, gelöscht | diesen einen Schritt (zuerst eine Verbindung rückgängig machen, dann die Ressource) |
| in ein Feld des Inspektors getippt | das Tippen, bis du etwa eine Sekunde pausiert hast oder das Feld verlassen hast |
| in der JSON-Ansicht bearbeitet | alles seit dem Betreten des Editors, sobald du ihn verlässt |
| *Als Graph bearbeiten*, Umbenennen, Hinzufügen oder Löschen eines Knotens | die ganze Aktion |

In einem Textfeld und im JSON-Editor ist Strg+Z das eigene Rückgängig des Feldes; das Rückgängig der Spec greift, wenn das Feld den Cursor nicht hat.

**Nur deine eigenen Änderungen.** Strg+Z nimmt nie zurück, was ein Coding-Agent (oder ein anderer Browser-Reiter) geändert hat: Sein Knoten bleibt. Deine Schritte passen trotzdem nach seinen Änderungen – du verschiebst einen Knoten, der Agent setzt den Prompt des Knotens, und das Rückgängig deines Verschiebens stellt den Knoten zurück, während der Prompt bleibt. Hat der Agent genau das geändert oder gelöscht, was ein Schritt ändern würde, lässt sich der Schritt nicht anwenden: Das Studio sagt *Could not undo 'Move node ask': changed by claude-code* und verwirft den Schritt.

**Eine Änderung des Agenten aus EVENTS rückgängig machen.** Jede Zeile einer Änderung, die der Agent gemacht hat, hat eine Schaltfläche **Rückgängig**, die genau diese Änderung zurücknimmt, z. B. den Knoten von `claude-code · add_node ask (llm_request)`. Die Zeile zeigt dann *undone*. Hat etwas sie seither verändert, sagt die Zeile das stattdessen.

Die Schritte werden je Spec gehalten, auch über **Speichern** hinweg, bis zu 200. **Zurücksetzen**, das Schließen des Reiters und das Neuladen der Spec von der Festplatte leeren sie.

Ein neuer Schritt von dir leert, was du wiederholen könntest.

## Reihenfolge der Schlüssel

Das Speichern behält die Reihenfolge der Schlüssel in der Spec-Datei: Eine Spec, die du mit `name` vorn und `graph` hinten geschrieben hast, wird so zurückgeschrieben, und *Als Graph bearbeiten* setzt `graph` dorthin, wo `strategy` stand.

## Anordnung und Tidy up

Das Studio ordnet Abläufe und die Übersicht mit dem Eclipse Layout Kernel (ELK) an: Der Ablauf läuft von links nach rechts in Schichten mit möglichst wenigen Kreuzungen, `finish` am Ende; Subgraphen sind Gruppen unter dem Hauptgraphen – die Subgraphen, die ein Planer ausführt, nebeneinander in einer Reihe unter ihm, die übrigen untereinander. **Kanten sind rechtwinklig** – gerade Stücke mit abgerundeten Ecken – und verlaufen um die Knoten herum, nie unter einem hindurch; ein Bedingungsetikett sitzt neben seiner Kante, auf eigenem Hintergrund, wo es keinen Knoten und kein anderes Etikett verdeckt. Die ausgewählte Kante ist heller, eine ungültige rot; die Verbindungen der Planer sind wie bisher gestrichelt.

Das geschieht von selbst nur für Knoten **ohne gespeicherte Position**: eine Spec ohne Layout-Datei oder ein Knoten, den du in der JSON-Ansicht oder ein Agent hinzugefügt hat. Ein neuer Knoten wird neben den Knoten platziert, mit denen er verbunden ist, dort, wo er nichts überlappt; Knoten mit einer Position bleiben, wo sie sind. Wenn du einen Knoten ziehst, werden seine Kanten um die Knoten herum geführt, wie sie jetzt stehen.

**Aufräumen** ordnet die ganze Ansicht, die du siehst – den Ablauf oder die Übersicht – neu an: der Button *Tidy up* neben *Übersicht / Ablauf / JSON*, der Befehl *Tidy up* in der Befehlspalette oder **Umschalt+Alt+F** (⇧⌥F auf dem Mac). Es ist ein Schritt: **Strg+Z** (⌘Z) bringt jeden Knoten dorthin zurück, wo er war. Danach, und wenn ein Ablauf sich öffnet oder ein Lauf startet, wird die Ansicht eingepasst – aber nicht unter 60 % Zoom, damit die Texte lesbar bleiben; ein breiterer Ablauf beginnt an seinem linken Ende, und du scrollst, um den Rest zu sehen.

## Wo die Positionen stehen

Die Positionen der Knoten sind nicht Teil der Spec. Das Studio hält sie in einer zweiten Datei daneben: `writer.json` bekommt `writer.layout.json`, mit den Positionen und der Ansicht des Ablaufs und der Übersicht sowie der Konfiguration geparkter (nicht verbundener) Ressourcen. Löschst du diese Datei, verlierst du nur die Positionen und die geparkten Ressourcen. Der Ablauf, der für eine Strategie gezeigt wird, wird jedes Mal neu angeordnet; seine Positionen werden nicht gespeichert.

Eine Spec ohne Layout-Datei – eine, die du von Hand geschrieben hast, eine aus `ahornblatt spec create`, eine, die Claude Code geschrieben hat – wird beim Öffnen automatisch angeordnet (siehe [Anordnung und Tidy up](#anordnung-und-tidy-up)). Fehlen in der Layout-Datei einige Knoten (weil du sie in der JSON-Ansicht hinzugefügt hast), werden nur diese platziert, neben ihren Nachbarn, dort, wo sie nichts überlappen; die übrigen behalten ihre Positionen. Das nächste Speichern schreibt alle Positionen. Die Verläufe der Kanten werden nicht gespeichert: Das Studio berechnet sie jedes Mal neu, wenn es zeichnet.

## Der Assistent

Das Studio hat einen Assistenten, der Specs mit einem LLM baut: Du schreibst, was du willst, er bearbeitet die offene Spec über dieselben Werkzeuge wie ein MCP-Client (vorheriger Abschnitt) – live auf der Zeichenfläche, als Herkunft `assistant`, jeder Stapel ein Schritt Rückgängig – und darf außerdem andere Specs, Tool-Dateien, Skills, Wissensdateien und Harnesse im Workspace anlegen. Er nutzt die API von Anthropic (Claude), OpenAI (Codex/GPT) oder Ollama mit den Schlüsseln des Studios (*API-Schlüssel*); sein Kontext wird aus dem Knotenkatalog, dem Spec-Format, dem Workspace und der offenen Spec erzeugt, er verwendet also nur, was es gibt. Höchstens 40 Tool-Aufrufe pro Runde.

**Das Panel.** Die Kopfschaltfläche **Assistent** (oder der Befehl *Assistant*) öffnet ein Panel zwischen Zeichenfläche und Inspektor; die Zeichenfläche bleibt sichtbar und zeigt jede Änderung in dem Moment, in dem sie passiert, der Inspektor funktioniert weiter. Die Antworten des Assistenten werden als formatierter Text gezeigt (Listen, Tabellen, Codeblöcke mit einer Kopierschaltfläche, Links, die in einem neuen Tab öffnen); rohes HTML und Bilder werden nie gezeigt. Ziehe seine linke Kante, um die Breite zu ändern; Zustand offen und Breite werden gemerkt. Oben: die Unterhaltung (eine Liste, und *+* für eine neue; die letzte wird wieder geöffnet), der Provider und das Modell der nächsten Nachricht (*Als Standard setzen* speichert sie für das Studio; *Einstellungen → Assistent…* setzt denselben Standard und zeigt, ob der Schlüssel des Providers gesetzt ist) und ein Chip mit dem Namen der Spec, an der er arbeitet – der, die offen ist. Enter sendet, Umschalt+Enter beginnt eine neue Zeile; während eine Runde läuft, ist die Eingabe deaktiviert, und **Stopp** beendet sie (die gemachten Bearbeitungen bleiben und lassen sich zurücknehmen).

**Neu laden und Neustart.** Lädst du die Seite neu oder verlässt den Workspace und öffnest ihn wieder, während der Assistent arbeitet, zeigt das Panel diese Runde wieder: was bisher geschah, Freigaben, die noch warten (hier beantwortbar, auch wenn das Studio in mehreren Tabs offen ist – eine Entscheidung in einem Tab zeigt sich in den anderen), **Stopp**, und dann den Rest live; **Senden** bleibt deaktiviert, bis sie endet. Ein Rückgängig einer so gesehenen Bearbeitung funktioniert nur, wenn diese Seite die Änderung in EVENTS aufgezeichnet hat; sonst ist die Schaltfläche deaktiviert und sagt warum. Hat das Studio selbst neu gestartet, während eine Runde lief, ist die Runde weg, und deine Nachricht zeigt „Interrupted: this message was not answered (the studio restarted or the turn was lost).“; sende sie erneut. Eine Nachricht, die das Studio nicht starten will (etwa weil schon zwei Läufe laufen), wird nicht gespeichert, sodass ein erneutes Senden sie genau einmal in der Unterhaltung lässt.

**Was der Chat zeigt**, je Runde und in Reihenfolge: die Tool-Aufrufe des Modells (eingeklappt; aufgeklappt Argumente und Ergebnis), jede Bearbeitung mit einer Schaltfläche **Rückgängig**, Dateien, die er angelegt oder geschrieben hat (ein Klick öffnet sie), das Ergebnis der Validierung, Speicherungen, Hinweise und Fehler, dann seine Antwort als Klartext und die verbrauchten Tokens. Rückgängig nimmt genau diesen Stapel über denselben Weg wie *Rückgängig* in EVENTS zurück, sodass deine späteren Änderungen bleiben; berührte eine spätere Änderung dieselbe Stelle oder hat diese Seite die Änderung nicht gesehen (die Spec wurde danach geöffnet oder neu geladen), ist die Schaltfläche deaktiviert und sagt warum – nutze dann *Rückgängig* im Kopfbereich.

**Wo er arbeitet, was ungespeichert bleibt.** Der Chip unter dem Modell nennt die Spec, von der der Assistent erfährt, dass du sie ansiehst: die gezeigte Spec auf einem Spec-Reiter, die Spec, die du zuletzt auf dem Reiter Workspace ausgewählt hast, keine auf einem Datei-Reiter (dann erfährt der Assistent, dass keine Spec offen ist, und nennt die Spec, die er geändert hat). Eine Ressource, die er hinzufügt, erscheint neben dem Agenten auf der Übersicht und leuchtet auf; wenn du den Ablauf oder eine andere Spec ansiehst, sagt ein Hinweis über der Zeichenfläche, was sich geändert hat, und hat eine Schaltfläche, um die Übersicht zu zeigen oder die Spec zu öffnen. Die Änderungen des Assistenten leben in der Arbeitskopie und bleiben ungespeichert, bis du speicherst: Unter seiner Antwort zeigt das Panel „N unsaved change(s) in agent.json“ mit einer Schaltfläche **Speichern** (dieselbe wie in der Werkzeugleiste; der Assistent selbst speichert nur, nachdem du `save_spec` freigegeben hast). Der Assistent wird angewiesen, dich nach Werten zu fragen, die nur du kennst (Repository-URLs, Hosts, Tokens, Modellnamen), statt sie zu erfinden; ein Wert, den er trotzdem geschrieben hat und der auf einen Beispiel-Host zeigt (`example.com`, `example.org`, `example.net`) oder auf ein Repository eines Besitzers namens `example` oder `your…`, wird als Hinweis angezeigt: „placeholder value at <pointer>, please replace“.

**Freigaben.** Der Assistent arbeitet nur mit deinem Einverständnis an deinen Dateien, und das Studio erzwingt es: *save_spec*, *write_harness* (das Studio erzeugt dann das Projekt des Harness neu und **pusht es nach GitHub**) und das Überschreiben einer **bestehenden** Datei stoppen die Runde mit einer Karte im Chat, die benennt, was geschieht, und den Pfad, und **zeigen die Änderung als Diff** (die Datei auf der Festplatte gegen genau den Text, der geschrieben würde; hinzugefügte Zeilen grün, entfernte rot, einige unveränderte Zeilen drumherum, lange unveränderte Teile gefaltet; „new file“, wenn es keinen alten Inhalt gibt). Eine Datei über 256 KiB oder eine, die kein Text ist, wird nicht gezeigt – die Karte sagt es, und du kannst trotzdem freigeben. Die Freigabe gilt für das, was du gesehen hast: Ändert sich die Datei oder die Arbeitskopie, bevor du antwortest, wird der Aufruf abgelehnt, und der Assistent muss erneut fragen. **Freigeben** führt ihn aus, **Ablehnen** sagt dem Modell, dass du abgelehnt hast. Der Diff wird nur gezeigt, während die Runde wartet; eine wieder geöffnete Unterhaltung behält Pfad, Bezeichnung und deine Entscheidung, nicht die Texte. Neue Dateien brauchen keine Freigabe (sie werden angekündigt), und ungespeicherte Bearbeitungen bleiben in der Arbeitskopie, bis du speicherst. Der Assistent ändert nie `ahornblatt.toml` oder `ahornblatt.lock` (die Tool-Richtlinie, die Zuordnung der Zugangsdaten) und schreibt Specs oder Layouts nicht als einfache Dateien; versteckte Ordner und `build/` werden abgelehnt.

**Was das Studio von einer Unterhaltung behält.** Die Unterhaltung, die du wieder öffnest (im Datenordner des Studios, Modus 0600, nie im Workspace), enthält deine Nachrichten und die Antworten des Assistenten, die Namen und Bezeichnungen dessen, was er getan hat (Tool-Namen, Pfade, IDs, kurze Argumente, Ergebnisse der Validierung, Fehler) und deine Entscheidungen zu Freigaben. Sie enthält **nicht** den Inhalt, den er geschrieben oder gelesen hat: Ein langes oder inhaltstragendes Argument (etwa der Text von `write_file` oder eines Harness) und das Ergebnis eines Lesevorgangs erscheinen als „[1234 characters not stored]“; eine Freigabe behält keinen Diff, und eine Bearbeitung behält keine Undo-Daten (ein *Rückgängig* einer vergangenen Runde funktioniert über EVENTS, wie oben beschrieben). Unterhaltungen, die ein früheres Studio gespeichert hat, werden beim Öffnen auf dieselbe Weise gekürzt und beim nächsten Senden zurückgeschrieben. Die eigene Historie des Modells – was dem Provider bei jeder Nachricht erneut gesendet wird, einschließlich seiner Tool-Argumente und Ergebnisse – wird getrennt im Datenordner gehalten (`assistant/<workspace>/llm/`, Modus 0600) und davon nicht verändert; das Löschen des Workspaces löscht beides.

**Was deinen Rechner verlässt.** Der Inhalt des Workspaces – die offene Spec und die Specs und Dateien, die der Assistent liest – wird an den gewählten Provider gesendet (das Panel sagt es); Ollama bleibt lokal.

Die API (siehe die OpenAPI-Beschreibung): `GET`/`PUT /api/v1/assistant/settings` (Provider und Modell, für das ganze Studio), `GET`/`POST /api/v1/workspaces/{id}/assistant/conversations` (die letzte Unterhaltung zuerst), `GET …/conversations/{cid}`, `POST …/conversations/{cid}/messages` (startet eine Runde), `GET …/assistant/turns/{turn_id}/events` (Server-Sent Events: Text, Tool-Aufrufe, Bearbeitungen mit ihrem Rückgängig, Freigaben, Validierung, Verbrauch), `POST …/assistant/turns/{turn_id}/approvals/{approval_id}` mit `{ "approve": true|false }` und `POST …/assistant/turns/{turn_id}:stop`. Unterhaltungen werden je Workspace im Datenordner des Studios gehalten, nie im Workspace.

## Grenzen

- Unteragenten in `agent_tools` werden nicht von der Zeichenfläche aus geöffnet; öffne ihre Spec-Datei aus dem Baum (der Inspektor der Agenten-Ressource bietet ebenfalls **Öffnen** an).
- Ein Workspace aus einem GitHub-Repository kommt mit Teil 2b.
- Ein Harness wird auf der Übersicht seiner Wurzel-Spec bearbeitet; die Übersicht eines Unteragenten sagt nicht, zu welchem Harness er gehört. Aufrufe zwischen Harnessen (A2A) kommen später.
- Ein Knoten, den du verschoben hast, behält seinen Platz, auch wenn er im Weg ist: Seine Kanten führen um ihn herum, aber nur *Aufräumen* verschiebt die Knoten selbst.
- Rückgängig und Wiederholen werden im Browser-Reiter gehalten: Ein Neuladen der Seite startet mit leeren Schritten.
- Läufe verwenden die gespeicherte Spec; `ask_user` funktioniert in ihnen noch nicht, und eine Spec in einem Unterordner verwendet die Lock-Datei neben ihr, nicht die oben im Workspace.
- Die Typprüfung von `agent`-Knoten gegen die Spec des Unteragenten und die Prüfung lokaler Skill-Ordner laufen bisher nur in `ahornblatt spec validate`.

Zur API, zum Wurzelordner und zur Registry, zur Layout-Datei im Detail und zum Bauen des Studios siehe `studio/README.md` (Enterprise, nicht im öffentlichen Repository).
