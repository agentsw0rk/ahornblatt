# Kapitel 3: Tools

Ein Sprachmodell ist gut mit Worten, aber schlecht im Rechnen, und es sieht weder deine Dateien noch die aktuelle Uhrzeit. **Tools** schließen diese Lücke: Das sind Funktionen, die das Modell während eines Laufs aufrufen kann. In diesem Kapitel schreibst du eigene Tools, lagerst sie in eigene Dateien und Ordner aus und nutzt die eingebauten Tools für Dateien und Rückfragen an den Benutzer.

## Was ein Tool ist

Ein Tool hat drei Dinge, die das Modell sieht:

- einen **Namen** (snake_case, z. B. `multiply`),
- eine **Beschreibung**, an der das Modell erkennt, wofür das Tool gut ist,
- ein **Argumentschema** (JSON Schema), das sagt, welche Werte das Tool erwartet.

So läuft ein Tool-Aufruf ab: Das Modell antwortet nicht mit Text, sondern mit einem *Tool-Aufruf* („rufe `multiply` mit `a = 12.5`, `b = 8` auf“). ahornblatt führt das Tool aus und gibt das Ergebnis an das Modell zurück, das dann weitermacht – bis es eine Textantwort gibt. Die Strategie `single_run` aus Kapitel 1 tut genau das.

Tool-Namen gelten für den ganzen Agenten: Deine eigenen, eingebauten und externen Tools dürfen sich keinen Namen teilen, sonst meldet `spec validate` einen Fehler.

## Eigener Tool-Code

Dein eigenes Tool kommt in die Liste `tools`. Hier ein Rechner, der multiplizieren kann ([`beispiele/03-rechner.json`](beispiele/03-rechner.json)):

```json
{
  "spec_version": 1,
  "name": "calculator",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "Du bist ein Rechenassistent. Nutze für jede Multiplikation das Tool multiply und antworte auf Deutsch.",
  "tools": [
    {
      "name": "multiply",
      "description": "Multipliziert zwei Zahlen a und b",
      "args": {
        "type": "object",
        "properties": { "a": { "type": "number" }, "b": { "type": "number" } },
        "required": ["a", "b"]
      },
      "code": "let a = args[\"a\"].as_f64().ok_or(\"a is missing\")?;\nlet b = args[\"b\"].as_f64().ok_or(\"b is missing\")?;\nOk((a * b).to_string())"
    }
  ],
  "strategy": { "kind": "single_run" }
}
```

Alle vier Felder `name`, `description`, `args` und `code` sind Pflicht.

### Was in `code` steht

`code` ist der **Rumpf** einer Rust-Funktion mit dieser Signatur:

```rust
fn tool(args: serde_json::Value) -> Result<String, String>
```

Ausgeschrieben sieht der Code aus dem Beispiel so aus:

```rust
let a = args["a"].as_f64().ok_or("a is missing")?;
let b = args["b"].as_f64().ok_or("b is missing")?;
Ok((a * b).to_string())
```

Auch ohne Rust-Kenntnisse kommst du mit wenigen Bausteinen weit:

- `args["a"]` holt das Argument `a` aus dem JSON, das das Modell geschickt hat.
- `.as_f64()` liest es als Zahl, `.as_str()` als Text, `.as_bool()` als Wahrheitswert.
- `.ok_or("a is missing")?` bricht mit dieser Fehlermeldung ab, wenn der Wert fehlt oder den falschen Typ hat.
- `Ok(…)` gibt das Ergebnis als Text zurück, `Err(…)` einen Fehler. Beides landet beim Modell – es kann eine Fehlermeldung lesen und zum Beispiel mit besseren Argumenten noch einmal versuchen.
- `format!("{count} words")` baut Text aus Werten.

Der Typ `Value` aus `serde_json` ist bereits importiert.

### Die Sandbox

Tool-Code läuft nicht direkt auf deinem Rechner, sondern als WebAssembly-Modul in einer **Sandbox** – einer abgeschotteten Umgebung. Darin gilt:

- Nur die Standardbibliothek von Rust und `serde_json` sind erlaubt.
- Kein Netzwerk, kein Dateisystem, keine Umgebungsvariablen.
- Rechenzeit und Speicher sind begrenzt; jeder Aufruf beginnt frisch.
- Konstrukte, die beim Kompilieren auf deinen Rechner zugreifen oder die Schutzmechanismen schwächen könnten, lehnt ahornblatt vorab ab: `include!`, `include_str!`, `include_bytes!`, `env!`, `option_env!`, `mod`, `extern`, `unsafe` und Attribute (`#[…]`).

Für Dateien gibt es eingebaute Tools (weiter unten), für Netzwerkdienste MCP-Server ([Kapitel 8](08-externe-tools-und-agenten.md)).

### Ausführen

```sh
ahornblatt spec run docs/handbuch/beispiele/03-rechner.json "Was ist 12,5 mal 8?"
```

Etwa so:

```text
12,5 mal 8 ist 100.
```

Mit `--events` siehst du den Tool-Aufruf auf stderr, etwa so (gekürzt):

```text
{"event":"tool_call_starting","call":{"id":"call_1","tool":"multiply","args":{"a":12.5,"b":8}}}
{"event":"tool_call_completed","result":{"id":"call_1","tool":"multiply","content":"100"}}
```

## Bauen und Cache: `spec build`

Bevor ein Tool laufen kann, kompiliert ahornblatt den Code mit `cargo` zu WebAssembly. Dafür brauchst du die Rust-Toolchain und das Target `wasm32-unknown-unknown` (siehe [Kapitel 1](01-erste-schritte.md)); beim allerersten Bau lädt cargo außerdem `serde_json` aus dem Internet.

`spec run` baut fehlende Tools automatisch. Der erste Bau eines Tools dauert einige Sekunden bis etwa eine Minute. Mit `spec build` baust du vorab, z. B. bevor du einen Agenten vorführst:

```sh
ahornblatt spec build docs/handbuch/beispiele/03-rechner.json
```

Ausgabe, etwa (eine Zeile je Tool mit Name und Prüfsumme):

```text
multiply: 3f9c2a…
```

Gebaute Tools landen in einem **Cache**, standardmäßig `.ahornblatt/tools` im aktuellen Verzeichnis; `--cache <dir>` wählt ein anderes. Ein Tool wird nur neu gebaut, wenn sich sein Name, Code, Argumentschema oder die Rust-Version ändert – sonst kommt es direkt aus dem Cache.

`spec validate` kompiliert den Code **nicht**. Kompilierfehler zeigen sich erst bei `spec build` oder `spec run` – mit einem JSON-Pointer und Zeile/Spalte im Tool-Code, z. B.:

```text
docs/handbuch/beispiele/03-rechner.json:/tools/0/code:3:5: error: …
```

Für Dienste, die fremden Code bauen, kannst du cargo zusätzlich in eine Betriebssystem-Sandbox einpacken: `--build-wrapper` stellt einen Befehl davor (z. B. `bwrap`), einmal je Teil angegeben.

## Tool-Code in einer eigenen Datei: `code_file`

Code als JSON-Text mit `\n` und `\"` ist mühsam. Mit `code_file` liegt er in einer normalen Datei – mit Syntax-Hervorhebung im Editor ([`beispiele/03-code-datei.json`](beispiele/03-code-datei.json)):

```json
{
  "spec_version": 1,
  "name": "adder",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "Du bist ein Rechenassistent. Nutze für jede Addition das Tool add und antworte auf Deutsch.",
  "tools": [
    {
      "name": "add",
      "description": "Addiert zwei Zahlen a und b",
      "args": {
        "type": "object",
        "properties": { "a": { "type": "number" }, "b": { "type": "number" } },
        "required": ["a", "b"]
      },
      "code_file": "03-werkzeuge/addiere.rs"
    }
  ],
  "strategy": { "kind": "single_run" }
}
```

Die Datei [`beispiele/03-werkzeuge/addiere.rs`](beispiele/03-werkzeuge/addiere.rs) enthält nur den Rumpf:

```rust
let a = args["a"].as_f64().ok_or("a is missing")?;
let b = args["b"].as_f64().ok_or("b is missing")?;
Ok((a + b).to_string())
```

```sh
ahornblatt spec run docs/handbuch/beispiele/03-code-datei.json "Was ist 19 plus 23?"
```

Etwa so:

```text
19 plus 23 ist 42.
```

Regeln:

- Der Pfad ist **relativ zur Spec-Datei**, nicht zu dem Verzeichnis, aus dem du den Befehl startest.
- Ein Tool hat genau eines von `code` und `code_file`; beides zusammen meldet `/tools/0: give exactly one of "code" and "code_file"`.
- Fehlt die Datei, nennt die Meldung den Pointer und den Pfad, z. B. `/tools/0/code_file: …/missing.rs: No such file or directory (os error 2)`.
- Kompilierfehler zeigen weiter auf `/tools/<i>/code`; Zeilen werden ab dem Anfang der Datei gezählt.

## Ganze Tools in eigenen Dateien: `tool_files`

Wenn du ein Tool in mehreren Specs verwenden willst, lege die **ganze Definition** in eine eigene JSON-Datei – eine kleine Tool-Bibliothek. Die Datei [`beispiele/03-werkzeuge/zaehle_woerter.tool.json`](beispiele/03-werkzeuge/zaehle_woerter.tool.json) hat dasselbe Format wie ein Eintrag in `tools`:

```json
{
  "name": "count_words",
  "description": "Zählt die Wörter eines Textes",
  "args": {
    "type": "object",
    "properties": { "text": { "type": "string" } },
    "required": ["text"]
  },
  "code_file": "zaehle_woerter.rs"
}
```

Mit dem Code in [`zaehle_woerter.rs`](beispiele/03-werkzeuge/zaehle_woerter.rs):

```rust
let text = args["text"].as_str().ok_or("text is missing")?;
let count = text.split_whitespace().count();
Ok(format!("{count} words"))
```

Die Spec bindet sie über `tool_files` ein und kann daneben eigene `tools` haben ([`beispiele/03-tool-dateien.json`](beispiele/03-tool-dateien.json)):

```json
{
  "spec_version": 1,
  "name": "text_tools",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "Du hilfst bei Texten. Nutze die Tools, statt selbst zu zählen oder zu rechnen.",
  "tool_files": ["03-werkzeuge/zaehle_woerter.tool.json"],
  "tools": [
    {
      "name": "add",
      "description": "Addiert zwei Zahlen a und b",
      "args": {
        "type": "object",
        "properties": { "a": { "type": "number" }, "b": { "type": "number" } },
        "required": ["a", "b"]
      },
      "code_file": "03-werkzeuge/addiere.rs"
    }
  ],
  "strategy": { "kind": "single_run" }
}
```

```sh
ahornblatt spec run docs/handbuch/beispiele/03-tool-dateien.json "Wie viele Wörter hat der Satz: Der Igel schläft im Laub?"
```

Etwa so:

```text
Der Satz hat 5 Wörter.
```

Die Pfade in `tool_files` sind relativ zur Spec; ein `code_file` in einer Tool-Datei ist relativ zur **Tool-Datei**. Beim Laden hängt ahornblatt die Tools ans Ende von `tools` an; danach ist es eine gewöhnliche Spec. Das Schema aus `spec schema` kennt beide Felder: Für ein Tool genügt `code` oder `code_file`.

## Tools zur Laufzeit nachladen: `tools_dir`

Mit `tools_dir` nennst du ein Verzeichnis, aus dem ahornblatt **vor jedem Lauf** alle `*.json`-Dateien liest (nicht in Unterverzeichnissen). Ein neues Tool ist dann nur eine neue Datei – ohne die Spec zu ändern und ohne Neustart ([`beispiele/03-tool-ordner.json`](beispiele/03-tool-ordner.json)):

```json
{
  "spec_version": 1,
  "name": "toolbox",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "Du hilfst bei Texten. Nutze passende Tools, sofern vorhanden.",
  "tools_dir": "03-werkzeuge/ordner",
  "strategy": { "kind": "single_run" }
}
```

Das Verzeichnis enthält [`umdrehen.json`](beispiele/03-werkzeuge/ordner/umdrehen.json) im selben Format wie bei `tool_files` (mit `code` oder `code_file`):

```json
{
  "name": "reverse",
  "description": "Schreibt einen Text rückwärts",
  "args": {
    "type": "object",
    "properties": { "text": { "type": "string" } },
    "required": ["text"]
  },
  "code": "let text = args[\"text\"].as_str().ok_or(\"text is missing\")?;\nOk(text.chars().rev().collect::<String>())"
}
```

```sh
ahornblatt spec run docs/handbuch/beispiele/03-tool-ordner.json "Schreib 'ahornblatt' rückwärts."
```

Etwa so:

```text
Rückwärts geschrieben: flowuarg
```

So verhält sich das Verzeichnis:

- `spec run` liest es einmal, `spec chat` vor jeder Zeile, `spec serve` vor jeder Anfrage.
- Das Bauen funktioniert wie oben mit dem Cache: Nur neue oder geänderte Tools kosten Zeit.
- Unbrauchbare Dateien (kein JSON, fehlende Felder, ungültiger Name, Kompilierfehler) werden übersprungen und auf stderr mit `tool folder: …` gemeldet; der Lauf geht weiter.
- Ein Tool aus dem Verzeichnis darf kein Tool der Spec oder ein eingebautes oder externes Tool überdecken – auch das wird übersprungen.
- Ein fehlendes Verzeichnis zählt als leer.
- `spec validate` kann die Tools im Verzeichnis nicht prüfen, und ein eigener Graph kann sie nicht per Namen ansprechen. Die Strategien `single_run` und `react` bieten sie an; Subgraphen mit eigener Tool-Liste sehen sie nicht.


## Tool-Pakete aus einer Registry: `tool_packages`

Tools können auch fertig gebaut aus einer OCI-Registry kommen – demselben Server-Typ, der Container-Images hält (ghcr.io, Harbor, GitLab, eine lokale `registry:2`). Ein **Tool-Paket** ist ein versioniertes Bündel aus einem oder mehreren Tools: deren Definitionen (Name, Beschreibung, Argumentschema) und die kompilierten WASM-Module. Dafür brauchst du keine Rust-Toolchain, und das Modul, das läuft, ist genau das, das veröffentlicht wurde ([`beispiele/03-tool-pakete.json`](beispiele/03-tool-pakete.json)):

```json
{
  "spec_version": 1,
  "name": "pack_user",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "Du rechnest. Nutze für jede Rechnung die Tools des Pakets.",
  "tool_packages": [
    {
      "oci": "ghcr.io/example/ahornblatt-tools/math:1.0",
      "tools": ["add", "multiply"],
      "as": { "multiply": "times" }
    }
  ],
  "strategy": { "kind": "single_run" }
}
```

- `oci` ist `registry/repository[:tag][@sha256:<digest>]`. Der Registry-Host wird immer ausgeschrieben; ohne Tag und Digest ist der Tag `latest`. Bevorzuge einen Versions-Tag oder einen Digest.
- `tools` wählt Tools des Pakets aus (Standard: alle), `as` benennt sie um – nützlich, wenn zwei Pakete oder deine eigenen Tools denselben Namen verwenden. Namen müssen über alle Tools der Spec eindeutig sein.
- Die Tools laufen in derselben Sandbox wie deine eigenen: keine Dateien, kein Netzwerk.

Schau dir ein Paket an, bevor du es verwendest, und hol es vorab:

```sh
ahornblatt tools inspect ghcr.io/example/ahornblatt-tools/math:1.0
ahornblatt tools pull ghcr.io/example/ahornblatt-tools/math:1.0
```

`inspect` zeigt den Digest, die Tool-ABI-Version und je Tool Beschreibung, Argumentschema und Modul-Hash; `pull` holt das Paket, prüft es und legt es in den Cache (`.ahornblatt/tools/packages/`).

### Das Lockfile `ahornblatt.lock`

Beim ersten Lauf einer Spec mit `tool_packages` (`spec run`, `chat`, `serve`, `build`, `generate`) oder beim Sperren mit `ahornblatt tools lock spec.json` löst ahornblatt jede Referenz auf den **Digest** des Pakets auf und schreibt `ahornblatt.lock` neben die Spec: je Referenz, wie geschrieben, den Manifest-Digest und den SHA-256 jedes Moduls. Committe sie. Ab dann wird die Referenz per Digest geholt, nicht per Tag, sodass ein verschobener Tag nichts ändert; zum Aktualisieren löschst du den Eintrag (oder die Datei).

Ein Paket, dessen Digest im Cache liegt, wird nie erneut geholt, und jedes Modul wird bei jedem Laden gegen seinen Hash geprüft. In CI und bei Image-Builds verwende `--locked`: Der Befehl scheitert dann, statt die Sperrdatei zu ändern (ein fehlender oder veralteter Eintrag ist der Fehler; bei einem Agentenbaum ist ein Eintrag, den kein Agent des Baums nutzt, veraltet).

```sh
ahornblatt tools lock docs/handbuch/beispiele/03-tool-pakete.json
ahornblatt spec run spec.json "Was ist 17 mal 3?" --locked
```

Etwa so:

```text
docs/handbuch/beispiele/ahornblatt.lock: 1 locked (2 tools)
17 mal 3 ist 51.
```

### Tool-Pakete aus einem Git-Repository

Ein Paketordner (siehe [unten](#ein-eigenes-paket-veröffentlichen-tools-pack-und-tools-push)) kann auch direkt aus einem Git-Repository verwendet werden, ohne Registry ([`beispiele/03-tool-pakete-git.json`](beispiele/03-tool-pakete-git.json)):

```json
"tool_packages": [
  {
    "git": "https://github.com/example/ahornblatt-tools.git",
    "path": "text-and-math",
    "tag": "v1.0.0",
    "tools": ["add", "count_words"],
    "as": { "count_words": "word_count" }
  }
]
```

- `git` ist die Repository-URL: `https://`, oder `http://` nur für `localhost` und `127.0.0.1`. Kein Benutzername und kein Passwort in der URL; für ein privates Repository setze `GIT_TOKEN` (siehe unten).
- `path` ist der Ordner des Pakets im Repository (relativ, ohne `..`); ohne ihn ist das Wurzelverzeichnis des Repositorys der Paketordner.
- Genau eines von `rev` (ein Commit, vollständig oder auf mindestens 7 Hex-Ziffern gekürzt), `tag` oder `branch`. Ein Tag oder Branch wird einmal zu einem Commit aufgelöst und dann gesperrt; bevorzuge `rev` oder einen Tag.
- `tools` und `as` funktionieren wie bei `oci`.

ahornblatt holt diesen Commit (flach, wenn der Server es erlaubt), liest `ahornblatt-tools.json` und `src/<tool>.rs` aus dem Ordner und **baut die Module selbst** mit dem isolierten Tool-Build. Die Rust-Toolchain wird also beim ersten Mal gebraucht (siehe [die Build-Optionen](referenz-cli.md)). Vorgebaute `.wasm`-Dateien im Ordner werden ignoriert.

Das Lockfile hält den Commit und den Hash jedes Moduls unter einem Schlüssel, der die Angabe wie geschrieben ist: `git+<url>[//<path>]@<rev>`, `…@tag:<tag>` oder `…@branch:<branch>`, zum Beispiel `git+https://github.com/example/ahornblatt-tools.git//text-and-math@tag:v1.0.0`. Ein gesperrter Eintrag wird über seinen Commit geholt, nie über Tag oder Branch. Das gebaute Paket wird pro Commit und Pfad in `.ahornblatt/tools/packages/` zwischengespeichert; mit Cache und Lockfile braucht ein späterer Lauf weder Netzwerk noch Toolchain. Liegt der Cache nicht mehr vor und baut eine andere Toolchain andere Bytes, passt der Modul-Hash nicht mehr zur Sperre, und das Auflösen scheitert: Git-Pakete sind über den Commit reproduzierbar, nicht Bit für Bit. `--locked` verhält sich wie bei OCI.

`GIT_TOKEN` (dieselbe Variable wie für die [Git-Tools](#jira-confluence-und-git)) wird als HTTP-Basis-Authentifizierung (Benutzer `x-access-token`) nur an den Host der URL gesendet, nie in Meldungen oder Logs; ohne sie ist der Zugriff anonym. Weiterleitungen werden nicht gefolgt.

`tools pull` und `tools inspect` nehmen Git-Pakete ebenfalls an. Die Referenz ist der Sperrschlüssel, mit immer angegebener Revision (`git+<url>[//<path>]@<commit>`, `…@tag:<tag>` oder `…@branch:<branch>`); alles, was nicht mit `git+` beginnt, ist eine OCI-Referenz. Es gelten dieselben Regeln wie in einer Spec (`https`, `http` nur für `localhost` und `127.0.0.1`, keine Zugangsdaten in der URL, ein relativer Ordner):

```sh
ahornblatt tools inspect git+https://github.com/example/ahornblatt-tools.git//text-and-math@tag:v1.0.0
ahornblatt tools pull    git+https://github.com/example/ahornblatt-tools.git//text-and-math@tag:v1.0.0
```

`inspect` holt den Commit, **baut aber nichts** (keine Rust-Toolchain nötig). Er gibt den Commit, Paketnamen, Version und ABI aus, ob das Paket schon im Cache liegt (dann mit den Hashes seiner Module), die Tools mit Beschreibung und Argumenten sowie die Signatur: `signed by <principal> (<key fingerprint>)`, `unsigned` oder `signature invalid: …`. Die Signatur wird gegen `git_allowed_signers` der [Tool-Richtlinie](#vertrauen-die-tool-richtlinie-und-signaturen) geprüft oder gegen die Datei aus `--allowed-signers <file>`; ohne eines von beiden wird ein signierter Commit als `signed, not checked` gemeldet. Wie bei OCI wendet `inspect` die Erlaubnisliste (`allowed_git_hosts`) an, zeigt aber eine fehlende Signatur an, statt das Paket abzulehnen.

`pull` tut, was das Auflösen einer Spec für den Eintrag tut: die Richtlinie (Host-Erlaubnisliste und bei `require_signatures` die SSH-Signatur, bevor irgendetwas gebaut wird), holen, aus den Quellen bauen (Rust-Toolchain, `--build-wrapper` wie bei `spec build`) und im Cache speichern. Er gibt `<reference> -> commit <40 hex digits]` und die Tools aus. Eine Spec, die diesen Commit (`rev`) nennt, wird danach aus dem Cache aufgelöst, ohne Netzwerk und Toolchain; `tools lock` schreibt die Sperre von dort.

### Registries, Anmeldungen und Klartext-http

Öffentliche Pakete werden anonym geholt. Für eine Registry, die eine Anmeldung verlangt, setze `AHORNBLATT_REGISTRY_AUTH` auf eine JSON-Abbildung von Registry zu `"user:token"` (oder zu einem nackten Bearer-Token):

```sh
export AHORNBLATT_REGISTRY_AUTH='{"ghcr.io": "my-user:ghp_xxxxxxxx"}'
```

Bist du bereits bei Docker angemeldet (`docker login`), brauchst du nichts weiter: Verlangt eine Registry Zugangsdaten und hat `AHORNBLATT_REGISTRY_AUTH` dafür keinen Eintrag, liest ahornblatt die Docker-Konfiguration (`$DOCKER_CONFIG/config.json`, sonst `~/.docker/config.json`). Die Reihenfolge ist `AHORNBLATT_REGISTRY_AUTH`, dann die Docker-Konfiguration, wobei ein Credential-Helper Vorrang vor gespeicherten `auths` hat:

```json
{
  "auths": { "registry.example.com": { "auth": "bXktdXNlcjpteS10b2tlbg==" } },
  "credHelpers": { "ghcr.io": "pass" },
  "credsStore": "desktop"
}
```

- `auths.<registry>.auth` ist Base64 von `user:password`; `identitytoken` wird als Bearer-Token gesendet.
- `credHelpers.<registry>` und `credsStore` nennen einen Helper: ahornblatt führt `docker-credential-<name> get` aus (in `PATH` gefunden) mit der Registry auf stdin, wie Docker es tut. Das ist ein Programm, das du selbst eingerichtet hast; seine Ausgabe wird nie ausgegeben oder protokolliert. Ein fehlender Helper wird mit seinem Namen gemeldet.
- Zugangsdaten werden nur gesucht, wenn die Registry mit einer Anmeldeaufforderung antwortet; anonyme Pulls starten daher nie einen Helper. `docker.io` wird als `https://index.docker.io/v1/` verstanden.

Registries werden über https erreicht. Nur Registries auf `localhost` und `127.0.0.1` (mit beliebigem Port) verwenden Klartext-http, wie Dockers unsicherer Standard für lokale Registries – praktisch für eine lokale `registry:2`.

### Ein eigenes Paket veröffentlichen: `tools pack` und `tools push`

Ein **Paketordner** hat ein Manifest `ahornblatt-tools.json` und je Tool eine Datei mit dem Code-Rumpf in `src/`, im selben Format wie [`code_file`](#tool-code-in-einer-eigenen-datei-code_file). Der Ordner [`beispiele/03-paket`](beispiele/03-paket/ahornblatt-tools.json) enthält zwei Tools:

```text
03-paket/
  ahornblatt-tools.json      Name, Version und je Tool: Name, Beschreibung, Argumente
  src/add.rs               Code-Rumpf des Tools add
  src/count_words.rs       Code-Rumpf des Tools count_words
```

```json
{
  "name": "text-and-math",
  "version": "1.0.0",
  "tools": [
    { "name": "add", "description": "Addiert zwei Zahlen",
      "args": { "type": "object",
                "properties": { "a": { "type": "number" }, "b": { "type": "number" } },
                "required": ["a", "b"] } }
  ]
}
```

(`format`, `abi` und der Modul-Dateiname `<tool>.wasm` sind optional und werden abgeleitet.) `tools pack` baut jedes Tool im isolierten Tool-Build, daher wird hier die Rust-Toolchain gebraucht, und schreibt ein OCI-Image-Layout: ein Verzeichnis mit `oci-layout`, `index.json` und `blobs/sha256/…`, standardmäßig `<ordner>/dist`. Die Quellen werden als letzte Schicht aufgenommen, und derselbe Ordner ergibt immer dieselben Digests. `tools push` lädt das Layout hoch (oder einen Paketordner, der vorher gepackt wird):

```sh
ahornblatt tools pack docs/handbuch/beispiele/03-paket
ahornblatt tools push docs/handbuch/beispiele/03-paket/dist registry.example.com/team/text-and-math:1.0
```

Vor dem Packen kannst du einen Ordner prüfen, ohne etwas zu bauen: `ahornblatt tools validate docs/handbuch/beispiele/03-paket` liest `ahornblatt-tools.json` und den Code jedes Tools in `src/` mit den Regeln von `tools pack` (einschließlich der verbotenen Konstrukte im Tool-Code), meldet jedes Problem und endet mit 1, wenn es eines gibt.

#### Das schlanke Programm `ahornblatt-tools`

Alles unter `ahornblatt tools …` gibt es auch als eigenes Programm, `ahornblatt-tools`, für Tool-Autoren und CI-Pipelines, die Tools nur bauen, prüfen, packen und veröffentlichen: Es hat keine Modellanbieter, keine Sandbox, kein MCP und keinen HTTP-Server; dadurch ist es etwa 8 MB groß und baut in unter einer Minute. Die Befehle und Optionen sind dieselben, ohne das Wort `tools`:

```sh
ahornblatt-tools validate docs/handbuch/beispiele/03-paket
ahornblatt-tools pack docs/handbuch/beispiele/03-paket
ahornblatt-tools push docs/handbuch/beispiele/03-paket registry.example.com/team/text-and-math:1.0
```

Installiere es mit `cargo install --git https://github.com/agentsw0rk/ahornblatt ahornblatt-tools-app`, baue es auf einem Mac mit `scripts/build-macos.sh --tools`, oder nutze das Image `ghcr.io/agentsw0rk/ahornblatt-tools` (`docker/tools.Dockerfile`; es enthält die Rust-Toolchain mit dem WASM-Target, die zum Bauen von Tools nötig ist). `ahornblatt-tools lock <spec>` sperrt die Tool-Pakete und Git-Skills einer Spec und ihrer lokalen Sub-Agenten wie `ahornblatt tools lock`, prüft die Spec aber sonst nicht (Anbieter, Skill-Ordner); dafür nutzt du `ahornblatt spec validate`.

Etwa so:

```text
docs/handbuch/beispiele/03-paket/dist: packed sha256:a025e887… (4 blobs)
registry.example.com/team/text-and-math:1.0@sha256:a025e887…
```

Die letzte Zeile ist die vollständige Referenz über den Digest; nimm sie in eine Spec auf, um das Paket genau festzulegen. Blobs, die die Registry schon hat, werden nicht erneut hochgeladen; eine Referenz ohne Tag wird als `latest` gepusht, und eine Registry, die eine Anmeldung verlangt, bekommt die oben beschriebenen Zugangsdaten (mit Push-Berechtigung). Prüfe das Ergebnis mit `ahornblatt tools inspect <ref>`.

Ein Paket kann sich auch selbst beschreiben (`description`, `license`, `authors`, `source`) und für jedes Tool strengere Sandbox-`limits` verlangen. `push` trägt jede hochgeladene Version in den **Tool-Katalog** der Registry ein, und `ahornblatt-tools new` legt einen Paketordner mit Tests und einem CI-Workflow an – alles in [Kapitel 15](15-der-tool-katalog.md).

### Vertrauen: die Tool-Richtlinie und Signaturen

Ein Tool-Paket ist Code von Dritten. Die Sandbox begrenzt, was er tun kann, und eine **Tool-Richtlinie** begrenzt, woher er stammen darf und wer ihn bestätigt haben muss. Ohne Richtlinie ist alles erlaubt und nichts muss signiert sein. Die Richtlinie ist die Tabelle `[tool_packages]` einer `ahornblatt.toml` neben der Spec oder der Datei, die `AHORNBLATT_TOOL_POLICY` nennt (sie gewinnt). Pfade darin sind relativ zur Richtlinien-Datei ([`beispiele/03-richtlinie/ahornblatt.toml`](beispiele/03-richtlinie/ahornblatt.toml); alle Einstellungen in der [Konfigurationsreferenz](referenz-konfiguration.md)):

```toml
[tool_packages]
allowed_registries = ["registry.example.com/team", "ghcr.io/example"]
allowed_git_hosts = ["github.com/example"]
require_signatures = true
oci_keys = ["keys/team.pub"]
git_allowed_signers = "keys/allowed_signers"
```

- `allowed_registries` und `allowed_git_hosts` nehmen Hosts oder Präfixe (`github.com`, `github.com/example`; ein Präfix trifft ganze Pfadteile). Fehlt die Liste, ist alles erlaubt, eine leere Liste erlaubt nichts. Ein Paket aus einer anderen Quelle wird vor jeder Anfrage abgelehnt, **auch wenn es im Cache oder in der Sperrdatei steht**; eine verschärfte Richtlinie wirkt also sofort.
- `require_signatures` verlangt für jedes Paket, OCI wie Git, eine gültige Signatur.

**OCI-Pakete signieren.** Erzeuge einmal ein Schlüsselpaar, signiere beim Pushen und gib den Verbrauchern den öffentlichen Schlüssel:

```sh
ahornblatt tools keygen team                 # schreibt team.key (geheim halten) und team.pub
ahornblatt tools push docs/handbuch/beispiele/03-paket registry.example.com/team/text-and-math:1.0 \
  --sign-key team.key
mkdir keys && cp team.pub keys/            # wird in ahornblatt.toml unter oci_keys referenziert
```

Die Signatur ist eine cosign-kompatible (ECDSA P-256 über die einfache Signing-Payload des Paket-Digests, in der Registry neben dem Paket als `sha256-<digest>.sig` gespeichert), daher akzeptiert `oci_keys` auch öffentliche Schlüssel, die mit cosign erzeugt wurden. Keyless-Signierung wird noch nicht unterstützt. Wird ein Paket mit `require_signatures` geholt, sucht ahornblatt nach einer Signatur eines der `oci_keys` für genau diese Registry, dieses Repository und diesen Digest; die Signaturen werden mit dem Cache-Eintrag gespeichert, sodass die Prüfung auch offline wieder funktioniert, eine geänderte Schlüsselliste für gecachte Pakete ohne Netzwerk gilt, und mit `--locked` nichts geholt wird, um ein vorher gecachtes Paket zu prüfen. Ein unsigniertes Paket wird mit einer Meldung abgelehnt, die es nennt:

```text
error: `registry.example.com/team/text-and-math@sha256:a025e887…` does not satisfy the tool policy
(`require_signatures`): unsigned
```

`ahornblatt tools inspect <ref> [--key team.pub]` zeigt den Status, ohne abzulehnen: `signed by SHA256:…`, `unsigned` oder `signature invalid`. Für Git-Pakete siehe [oben](#tool-pakete-aus-einem-git-repository): `tools inspect git+… [--allowed-signers <file>]`.

**Git-Pakete signieren.** Der Commit (`rev`, `branch`) oder der Tag muss eine SSH-Signatur tragen, wie sie mit `git commit -S` bzw. `git tag -s` bei `gpg.format = ssh` entsteht. `git_allowed_signers` ist eine Datei im Format von gits `gpg.ssh.allowedSignersFile`:

```text
alice@example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI… alice
*@example.com namespaces="git" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI… team
```

Die Prinzipale werden mit der E-Mail-Adresse des Committers (oder Taggers) abgeglichen; `*` und `?` funktionieren. Die einzige unterstützte Option ist `namespaces` (muss `git` enthalten). GPG- und X.509-Signaturen werden nicht unterstützt. Ein Eintrag mit `rev` oder `branch` braucht einen signierten Commit, ein Eintrag mit `tag` einen signierten **annotierten** Tag oder sonst einen signierten Commit (ein leichter Tag auf einem unsignierten Commit wird abgelehnt). Die Prüfung passiert **bevor irgendetwas gebaut wird**. Die rohen Commit- und Tag-Objekte werden mit dem Cache-Eintrag gespeichert, sodass ein gecachtes Paket auch ohne Netzwerk erneut geprüft wird. Erfüllen sie eine geänderte Richtlinie nicht (oder wurden sie vor der Richtlinie gecacht), holt ahornblatt sie erneut, was `--locked` verbietet (die Meldung sagt das; löse einmal ohne `--locked` auf). Ein Git-Eintrag unter `require_signatures` braucht `git_allowed_signers`, sonst wird er mit diesem Hinweis abgelehnt.

### Generierte Crates und Images

`spec generate` holt die Pakete und bettet ihre Module wie lokale Tools ein; die erzeugte Crate und der Image-Build (`--dockerfile`) brauchen weder Registry noch Netzwerk. Verwende `--locked`, wenn du in CI erzeugst.

### Was wann geprüft wird

- `spec validate` prüft die Schreibweise der Referenz und die Namen, die es ohne Netzwerk kennt: die Tools, die du in `tools` aufführst, nach dem Umbenennen, untereinander und gegen deine anderen Tools. Es holt nie etwas. Nenne die gewünschten Tools in `tools`, wenn die Tool-Liste eines Subgraphen auf sie verweist.
- Beim Auflösen des Pakets: die Digests von Manifest und Modulen, dass es ein ahornblatt-Tool-Paket ist, die Tool-ABI-Version (nur `1` existiert), dass die gewählten Tools existieren und keine Namen kollidieren.
- Mit einer [Tool-Richtlinie](#vertrauen-die-tool-richtlinie-und-signaturen): zuerst die erlaubten Registries und Git-Hosts (vor Cache, Sperrdatei oder Netzwerk), dann bei `require_signatures` die Signatur.


## Skills: Anleitungen, die der Agent bei Bedarf lädt: `skills`

Ein *Skill* ist ein Ordner mit Anleitungen: eine `SKILL.md` und, wenn du möchtest, Dateien daneben (Referenzen, Vorlagen, Beispiele). Lange Anleitungen gehören nicht in den System-Prompt, wo sie den Kontext jeder Anfrage füllen würden. Mit Skills sieht der Agent nur eine Liste aus Namen und Beschreibungen und lädt die Anleitung eines Skills, wenn eine Aufgabe sie braucht.

```
03-skills/
  haiku-writer/
    SKILL.md
    references/signature.md
```

```markdown
---
name: haiku-writer
description: Schreibt ein Haiku und signiert es. Nutze es, wenn jemand ein Gedicht oder ein Haiku verlangt.
---
Antworte mit genau einem Haiku im Muster 5-7-5 Silben, eine Zeile pro Vers.
Füge nach dem Gedicht eine letzte Zeile mit der Signatur aus `references/signature.md` hinzu.
```

Der Front Matter braucht `name` (gleich dem Namen des Ordners) und `description`; der Rest der Datei sind die Anleitungen. Die Spec nennt die *Quellen* der Skills:

```json
{
  "system_prompt": "Du bist ein hilfreicher Assistent. Prüfe deine Fähigkeiten, bevor du antwortest.",
  "skills": [{ "dir": "03-skills" }]
}
```

(`beispiele/03-skills.json`, mit dem Skill-Ordner `beispiele/03-skills/`.) Jeder Unterordner von `dir`, der eine `SKILL.md` enthält, ist ein Skill; `"names": ["haiku-writer"]` nimmt nur einige davon. `dir` ist relativ zur Spec-Datei.

Was der Agent bekommt, sobald `skills` gesetzt ist:

- Einen Block am Ende seines System-Prompts: eine Zeile `- <name>: <description>` je Skill und den Hinweis, `load_skill` aufzurufen.
- Das Tool `load_skill { name }`: gibt die Anleitung ohne Front Matter und die Liste der übrigen Dateien des Skills zurück. Ein unbekannter Name ergibt einen Fehler, der die bekannten Skills auflistet.
- Das Tool `read_skill_file { name, path }`: gibt eine Textdatei des Skills zurück (höchstens 1 MiB; der Pfad bleibt im Skill-Ordner; Binärdateien werden mit einer Meldung abgelehnt).
- Das Ereignis `skill_loaded { name }` nach jedem erfolgreichen `load_skill` (bei `--events`, im JSONL-Log und als Span-Ereignis in den OpenTelemetry-Spans).

Die beiden Tools lesen nur. Skripte in einem Skill-Ordner werden von ihnen nie ausgeführt. Ihre Namen sind reserviert (ein eigenes Tool namens `load_skill` ist ein Validierungsfehler), und der Agent darf daneben noch Dateitools haben.

### Skills aus einem Git-Repository

```json
"skills": [
  { "dir": "03-skills" },
  { "git": "https://github.com/example/ahornblatt-skills.git", "path": "writing",
    "tag": "v1.0.0", "names": ["pirate-translator"] }
]
```

(`beispiele/03-skills-git.json`.) Eine Git-Quelle funktioniert wie ein Git-[Tool-Paket](#tool-pakete-aus-einem-git-repository): `https://` (`http://` nur für `localhost`), keine Benutzerangaben in der URL (private Repositorys verwenden `GIT_TOKEN`), `path` ist der Ordner mit den Skill-Ordnern (Standard: das Wurzelverzeichnis des Repositorys), und genau eines von `rev`, `tag` und `branch`. Der Commit wird im Abschnitt `skills` der `ahornblatt.lock` neben der Spec festgehalten, zusammen mit einem Hash der Dateien; `ahornblatt tools lock <spec>` schreibt ihn (derselbe Befehl sperrt auch `tool_packages`), und `spec run`, `spec serve` und die anderen lösen einen fehlenden Eintrag beim Start auf. Mit `--locked` wird die Sperrdatei nie geändert, und eine gesperrte Quelle wird aus dem Cache (`.ahornblatt/tools/packages/skills-<commit>…`) ohne Netzwerkzugriff gelesen; die Dateien im Cache werden bei jeder Verwendung geprüft. Die [Tool-Richtlinie](#vertrauen-die-tool-richtlinie-und-signaturen) gilt ebenfalls: `allowed_git_hosts` und mit `require_signatures` ein Commit oder Tag, der von einem der `git_allowed_signers` signiert ist.

### Was wann geprüft wird

- `spec validate`: die Form jeder Quelle (genau eines von `dir` und `git`, eine brauchbare URL oder ein Verzeichnis, gültige Namen) und bei lokalen Verzeichnissen die Ordner selbst: eine `SKILL.md` mit `name` und `description`, der Front-Matter-Name gleich dem Ordnernamen, jede Datei höchstens 1 MiB groß und kein symbolischer Link, der seinen Skill-Ordner verlässt. Skill-Namen müssen über alle Quellen eindeutig sein. Git-Quellen werden beim Holen geprüft.
- Ein Lauf, `spec serve` und `spec build` führen dieselben Prüfungen beim Start aus; ein kaputter Skill bricht sie vor der ersten Anfrage ab, mit dem Dateinamen.

### Generierte Crates und Images

Skills werden nicht in das Binary kompiliert. `spec generate --dockerfile` kopiert lokale Skill-Verzeichnisse nach `app/` (neben die Wissensquellen, gleicher relativer Pfad), sodass das Image sie nur lesend enthält. Git-Quellen werden zur Erzeugungszeit geholt (in CI mit `--locked`) und nach `app/skills-git/<n>/` kopiert; die Spec in der Crate nennt diese Kopien, daher brauchen der Image-Build und der laufende Dienst weder git noch Netzwerk. Dasselbe gilt für die Skills der Sub-Agenten (der ganze [Agentenbaum](08-externe-tools-und-agenten.md#agenten-als-tools-agent_tools) wird kopiert). Ohne `--dockerfile` liest eine erzeugte Crate lokale Skill-Verzeichnisse neben ihrer Spec wie der Interpreter, und Git-Quellen werden abgelehnt.


## Eingebaute Tools: `builtin_tools`

Einige Tools bringt ahornblatt fertig mit. Sie laufen nicht in der Sandbox, sondern mit den Rechten des ahornblatt-Prozesses – deshalb wählst du jedes einzeln aus.

| Tool | Argumente | Wirkung |
|---|---|---|
| `read_file` | `path` | eine Datei lesen |
| `list_directory` | `path` | den Inhalt eines Verzeichnisses auflisten (Verzeichnisse enden mit `/`) |
| `write_file` | `path`, `content` | eine Datei schreiben, fehlende Verzeichnisse anlegen |
| `edit_file` | `path`, `old`, `new` | `old` durch `new` ersetzen; `old` muss genau einmal vorkommen |
| `search_files` | `pattern`, optional `path`, `max_results` | Textdateien mit einem regulären Ausdruck durchsuchen |
| `say_to_user` | `message` | dem Benutzer etwas mitteilen |
| `ask_user` | `question` | den Benutzer etwas fragen und die Antwort zurückgeben |

Die ersten fünf sind **Dateitools** und brauchen `root`: das Verzeichnis (relativ zur Spec), in dem sie arbeiten dürfen. Pfade sind relativ zu diesem Verzeichnis; absolute Pfade, `..` und symbolische Links (Symlinks), die nach außen zeigen, werden abgelehnt. `search_files` gibt Treffer als `path:line: text` zurück, standardmäßig höchstens 50 (`max_results` bis 200), und überspringt versteckte Einträge, Symlinks, Binärdateien und Dateien über 1 MiB.

`say_to_user` und `ask_user` sind **Benutzer-Tools**: In der CLI schreiben sie nach stderr und lesen die Antwort als Zeile von stdin.

Ein Agent, der Notizen liest und nachfragt, wenn etwas unklar ist ([`beispiele/03-dateien.json`](beispiele/03-dateien.json)):

```json
{
  "spec_version": 1,
  "name": "notes_helper",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "Du hilfst bei den Notizen im Arbeitsordner. Schlage nach, bevor du antwortest, und frage nach, wenn etwas unklar ist. Antworte auf Deutsch.",
  "builtin_tools": {
    "tools": ["list_directory", "read_file", "search_files", "ask_user"],
    "root": "03-werkzeuge/arbeitsordner"
  },
  "strategy": { "kind": "single_run" }
}
```

```sh
ahornblatt spec run docs/handbuch/beispiele/03-dateien.json "Wann ist mein Zahnarzttermin?"
```

Etwa so:

```text
Dein Zahnarzttermin ist am Dienstag um 9 Uhr.
```

Die Spec gibt dem Agenten absichtlich nur lesende Dateitools. Schreibende Tools (`write_file`, `edit_file`) wählst du nur, wenn der Agent wirklich schreiben soll – und möglichst zusammen mit einer Bestätigungsabfrage (nächster Abschnitt).

`spec validate` prüft die Auswahl, etwa so:

```text
bt.json:/builtin_tools/tools/1: unknown tool 'shell'
bt.json:/builtin_tools/root: built-in file and key-value tools need `root` (directory relative to the spec)
```

## Denken, Webabrufe, Notizen und Aufgaben

Weitere eingebaute Tools helfen Agenten, die sich über mehrere Schritte vorarbeiten. Sie werden wie die anderen in `builtin_tools.tools` aufgelistet ([`beispiele/03-abruf-notizen.json`](beispiele/03-abruf-notizen.json)).

| Tool | Argumente | Wirkung |
|---|---|---|
| `think` | `thought` | gibt dem Modell Raum zum Nachdenken zwischen Tool-Aufrufen; antwortet `ok`, ändert nichts |
| `fetch` | `url`, optional `method`, `headers`, `body` | HTTP-Anfrage; braucht `builtin_tools.fetch` |
| `store_value` | `key`, `value` | einen Textwert im Schlüssel-Wert-Speicher ablegen (überschreibt) |
| `retrieve_value` | `key` | einen Wert lesen (`Key not found: <key>`, wenn es ihn nicht gibt) |
| `list_keys` | – | alle Schlüssel auflisten (`No keys stored`, wenn leer) |
| `add_task` | `title` | eine Aufgabe zur Aufgabenliste hinzufügen (`Added task #1: <title>`) |
| `complete_task` | `id` | eine Aufgabe als erledigt markieren |
| `remove_task` | `id` | eine Aufgabe entfernen |
| `list_tasks` | – | die Aufgaben als `#1 [x] <title>` auflisten (`No tasks`, wenn leer) |

**`fetch`** ist standardmäßig sicher, weil die Spec die Hosts nennen muss:

```json
"fetch": { "allowed_hosts": ["example.com", "*.wikipedia.org"], "allow_http": false }
```

- Ein Host ist erlaubt, wenn er genau aufgeführt ist oder auf `*.domain` passt (alle Subdomains, nicht die Domain selbst). Alles andere wird mit einer Meldung abgelehnt, die den Host nennt.
- Nur `https://` funktioniert, außer `allow_http` ist `true`.
- Weiterleitungen werden gefolgt (höchstens fünf), aber jedes Ziel wird erneut gegen die Liste geprüft.
- Der Host-Name wird zuerst aufgelöst, und die Verbindung geht an die geprüfte Adresse. Löst er zu einer privaten, Loopback- oder Link-Local-Adresse auf (etwa `127.0.0.1`, `10.x.x.x`, `169.254.169.254`), wird die Anfrage abgelehnt – es sei denn, genau dieser Host steht ausdrücklich in der Liste (`"localhost"`, `"10.0.0.5"`). So kann ein Agent nicht in deinen Cluster hineinreichen.
- Die Anfrage läuft nach 30 Sekunden in einen Timeout. Die Antwort ist die Statuszeile (`HTTP 200 OK`), die Header `content-type` und `content-length` und der Body als Text, nach 1 MiB abgeschnitten. HTML wird auf seinen Text reduziert (Skripte, Stile und Tags entfernt).
- `spec validate` meldet einen fehlenden Abschnitt (`MissingBuiltinSection`), eine leere Liste (`EmptyAllowedHosts`) und Einträge, die keine Hosts sind (`InvalidAllowedHost`).

### `fetch` mit SPIFFE: `fetch.auth`

Innerhalb eines Clusters mit SPIRE können interne Dienste prüfen, *welcher Agent* sie aufruft, statt eines gemeinsamen Tokens. Gib einem solchen Host eine Identität (ADR-0110):

```json
"fetch": {
  "allowed_hosts": ["reviewer.agents.svc", "*.tools.svc", "example.com"],
  "auth": {
    "reviewer.agents.svc": { "spiffe": { "id": "spiffe://agentswork.de/ns/agents/sa/reviewer" } },
    "*.tools.svc": { "spiffe": { "mode": "jwt", "audience": "tools" } }
  }
}
```

- Jeder Schlüssel von `auth` muss ein Eintrag von `allowed_hosts` sein (gleich geschrieben, Muster wie `*.tools.svc` eingeschlossen); der Wert hat die Form von [`auth.spiffe`](referenz-spec.md#authspiffe-in-agent_toolsid-und-mcp_serversid) (`mtls` als Standard oder `jwt` mit `audience`; bei `mtls` genau eines von `id`, `ids`, `trust_domain`).
- Eine Anfrage an einen solchen Host legt die X.509-SVID des Agenten vor und akzeptiert den Server nur, wenn seine SPIFFE-ID passt (`mtls`), oder sendet ein frisches JWT-SVID als `Authorization: Bearer` (`jwt`). Andere Hosts, wie `example.com` oben, werden ohne Identität abgerufen, und ebenso der nächste Hop einer Weiterleitung, die einen Identitäts-Host verlässt.
- **Identitäts-Hosts werden nur über `https://` angesprochen.** Eine URL mit `http://` wird abgelehnt (`'<host>' needs a workload identity (`auth`), which only works over https://`), auch mit `allow_http: true`: Es gibt keinen stillen Rückfall auf Klartext-HTTP. (`allow_http` gilt global, daher wird das pro Anfrage geprüft und nicht von `spec validate`.)
- Ein abgelehnter Handshake nennt den Grund, wie bei MCP-Servern und A2A: `TLS handshake with <host> failed: the server is <id>, expected <id>; the request was not sent`.
- Das Modell sieht nie ein Zertifikat oder ein Token: Der Host-Prozess stellt die Anfrage. Ohne `SPIFFE_ENDPOINT_SOCKET` startet der Agent nicht; der Fehler nennt `builtin_tools.fetch.auth.<host>`.

**Schlüssel-Wert-Speicher:** eine JSON-Datei `kv.json` in `root` (daher ist `root` nötig). Mit einem Benutzer (`--user` oder die Benutzer des Dienstes, wie beim Gedächtnis in [Kapitel 7](07-gespraeche-und-wissen.md)) bekommt jeder Benutzer eine eigene Datei `users/<hex>/kv.json`. Schlüssel dürfen höchstens 256 Byte, Werte 64 KiB groß sein; Schreibvorgänge sind atomar. Der Speicher hält genaue Werte unter genauen Schlüsseln und ist nicht das inhaltliche Langzeitgedächtnis (`remember`/`recall`). Die Datei ist für die Dateitools unterhalb desselben `root` sichtbar.

**Aufgabenliste:** Die Liste gehört dem Lauf und liegt im Speicher des Agenten; sie ist daher Teil der Checkpoints und bleibt nach einem `--resume` erhalten. IDs sind ganze Zahlen, die nie wiederverwendet werden.

## Jira, Confluence und Git

Drei weitere Gruppen eingebauter Tools arbeiten mit Systemen außerhalb des Rechners. Jede Gruppe braucht einen eigenen Abschnitt in `builtin_tools`; ein Tool aufzuführen, ohne den Abschnitt seiner Gruppe, ist ein Spec-Fehler (`MissingBuiltinSection`). Wie bei den anderen eingebauten Tools werden nur die Tools angeboten, die du aufführst.

| Gruppe | Tools | Abschnitt |
|---|---|---|
| Jira | `jira_search_issues { jql, max_results }`, `jira_get_issue { issue_key }`, `jira_create_issue { project_key, issue_type, summary, description }`, `jira_add_comment { issue_key, comment }`, `jira_transition_issue { issue_key, status_name }` | `"jira": { "base_url": "https://<site>.atlassian.net" }` |
| Confluence | `confluence_search_pages { cql, limit }`, `confluence_get_page { page_id }`, `confluence_create_page { space_key, title, body, parent_id }`, `confluence_update_page { page_id, title, body }` | `"confluence": { "base_url": "https://<site>.atlassian.net" }` |
| Git | `git_checkout { ref }`, `git_list_branches`, `git_create_branch { name }`, `git_commit { message }`, `git_push` | `"git": { "repo_url": "https://…", "directory": "repo", "push_policy": "new_branches", "use_token": true }` |

**Jira und Confluence (Atlassian Cloud).** `base_url` muss `https://` sein; nur Schema und Host zählen, daher funktioniert auch eine eingefügte Adresse mit `…/wiki`. Die Zugangsdaten kommen aus der Umgebung und werden vor dem Lauf gelesen: `ATLASSIAN_EMAIL` (die Adresse des Kontos) und `ATLASSIAN_API_TOKEN` (ein API-Token). Jedes Ergebnis ist `HTTP <status>` und ein Zeilenumbruch mit dem Body der Antwort – auch bei Fehlern, damit das Modell sieht, was schiefging. Vorgangsschlüssel (`ABC-123`) und Seiten-IDs (Ziffern) werden vor der Anfrage geprüft. Jira-Texte gehen als Atlassian Document Format hinaus: ein Absatz je Zeile. Jira Server und Data Center werden nicht unterstützt.

**Git.** Ein festes Repository je Spec: `repo_url` (`https://`, ohne Benutzername und Passwort) und `directory` (unterhalb von `root`, oder das Verzeichnis der Spec ohne `root`; Standard `repo`). Die Tools gehören zu ahornblatt (libgit2 mit eigenem HTTP-Transport); es wird kein Programm `git` benötigt, auch nicht im Container-Image. `git_checkout` klont beim ersten Aufruf und holt danach nach, dann wechselt es auf einen Branch (auf den Stand des Remotes vorgespult), einen Tag oder einen Commit-Hash (losgelöst). Es weigert sich, bei uncommitteten Änderungen zu laufen, einen Branch mit nicht gepushten Commits zu verlassen und wenn ein Branch vom Remote abgewichen ist – die Ablehnungen beginnen mit `Refused:` und sagen dem Modell, was zu tun ist. `git_create_branch` legt einen neuen Branch am aktuellen Commit an; `git_commit` stellt alles bereit und committet auf dem aktuellen Branch; `git_push` pusht den aktuellen Branch unter demselben Namen, nie mit Force.

- **Schreibgeschütztes Repository:** Liste nur `git_checkout` und `git_list_branches` auf.
- **`push_policy`:** `new_branches` (Standard) lässt `git_push` nur Branches pushen, die der Agent in diesem Prozess mit `git_create_branch` angelegt hat; `any` erlaubt jeden Branch.
- **`use_token`:** Mit `true` wird das Zugriffstoken aus `GIT_TOKEN` verwendet (vor dem Lauf gelesen). Es wird nur im Speicher als Header `Authorization` gesendet (Benutzer `x-access-token`), nur für Netzwerkbefehle und nur an Schema und Host von `repo_url`, und taucht nie in einer URL, einem Ergebnis oder einem Log auf. Commits verwenden `GIT_AUTHOR_NAME` und `GIT_AUTHOR_EMAIL` (Standard `ahornblatt agent`, `agent@ahornblatt.local`).
- **Wächter:** Bevor ahornblatt holt, auflistet oder pusht, prüft es, dass `.git/config` noch genau `repo_url` als `origin` nennt, ohne `pushurl` und ohne `url.*.insteadOf`. So kann ein Dateitool, das in dasselbe Verzeichnis schreibt, das Token nicht auf einen anderen Server umlenken; der Aufruf wird abgelehnt.
- **Weiterleitungen werden abgelehnt:** Die Tools folgen keiner HTTP-Weiterleitung (auch nicht auf denselben Host); ein Server, der mit einer antwortet – etwa bei einem verschobenen Repository –, liefert `Error: git <command> failed: the server answered with a redirect (HTTP 301); redirects are not followed`. Verwende die endgültige URL als `repo_url`. Nur Server, die das Smart-HTTP-Protokoll sprechen, funktionieren.
- Aufrufe auf einem Verzeichnis laufen nacheinander, Netzwerkaufrufe laufen nach 120 Sekunden in einen Timeout, und Fehler kommen als Text zum Modell zurück (`Error: git <command> failed: …`).

### git mit SPIFFE: `git.auth`

Liegt dein Git-Server hinter einem Proxy, der die SPIFFE-ID des Aufrufers prüft und sie einem Git-Benutzer zuordnet, können die Git-Tools die Identität des Agenten nutzen statt `GIT_TOKEN` (ADR-0110):

```json
"git": {
  "repo_url": "https://git.tools.svc:8443/team/service.git",
  "auth": { "git.tools.svc": { "spiffe": { "id": "spiffe://agentswork.de/ns/git/sa/git-proxy" } } }
}
```

- Der Schlüssel muss der Host von `repo_url` sein (oder ein Muster wie `*.tools.svc`, das ihn trifft; sonst `AuthHostNotRepository`); der Wert ist ein [`auth.spiffe`](referenz-spec.md#authspiffe-in-agent_toolsid-und-mcp_serversid)-Block.
- Clone, Fetch und Push legen die X.509-SVID vor (`mtls`, die ID des Servers wird geprüft) oder senden ein frisches JWT-SVID als `Authorization: Bearer` (`jwt`). Der Server antwortet mit `403` auf eine Identität, die er nicht zuordnet, und auf eine nur lesende Identität, die pusht (`access denied (HTTP 403)`).
- `auth` und `use_token` schließen sich aus (`GitTokenWithAuth`): Die Identität ersetzt `GIT_TOKEN`.
- Nur das eigene Repository der Tools ist abgedeckt. Die Git-Quellen von Tool-Paketen und Skills werden zur Build-Zeit aufgelöst, meist außerhalb des Clusters, und verwenden `auth` noch nicht.
- Zum Ausprobieren ohne eigenen Proxy bietet der Test-Git-Server in [`examples/test-git-server/`](../../examples/test-git-server/README.md) ein Repository über mTLS an, mit einer Zuordnungsdatei von SPIFFE-IDs zu Benutzern (nur für Tests).

Ein Agent, der an einem Ticket arbeitet ([`beispiele/03-jira-git.json`](beispiele/03-jira-git.json)):

```json
{
  "spec_version": 1,
  "name": "ticket_worker",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "Du arbeitest an Jira-Tickets. Lies das Ticket, hole das Repository, nimm die Änderung auf einem neuen Branch vor, committe und pushe sie und kommentiere dann das Ticket mit dem Branch-Namen. Antworte auf Deutsch.",
  "builtin_tools": {
    "tools": [
      "jira_get_issue", "jira_add_comment",
      "git_checkout", "git_list_branches", "git_create_branch", "git_commit", "git_push",
      "read_file", "write_file"
    ],
    "root": "work",
    "jira": { "base_url": "https://example.atlassian.net" },
    "git": {
      "repo_url": "https://github.com/example/service.git",
      "directory": "service",
      "push_policy": "new_branches",
      "use_token": true
    }
  },
  "strategy": { "kind": "react" }
}
```

```sh
export ATLASSIAN_EMAIL=me@example.com ATLASSIAN_API_TOKEN=… GIT_TOKEN=…
ahornblatt spec run docs/handbuch/beispiele/03-jira-git.json "Bearbeite Ticket ABC-42"
```

Ohne eine Variable startet der Lauf nicht:

```text
03-jira-git.json: the Jira tools need Atlassian Cloud credentials: ATLASSIAN_EMAIL is not set (ATLASSIAN_EMAIL is the account's e-mail address, ATLASSIAN_API_TOKEN an API token)
```

Diese Tools verändern Systeme Dritter. Gib dem Agenten nur die Tools, die er braucht, bevorzuge `push_policy: new_branches`, und erwäge `--confirm-tools` (nächster Abschnitt). Dienste, die aus einer solchen Spec entstehen, laufen im selben kleinen Image wie jeder andere Dienst.


## Befehle ausführen

Das eingebaute Tool `run_command` lässt den Agenten Programme starten, zum Beispiel `git`, `ls` oder `python3`. Es ist das einzige eingebaute Tool mit Nebenwirkungen auf Prozessebene, daher ist es ausgeschaltet, bis die Spec es ausdrücklich sagt: Führe `run_command` auf, setze ein `root` und füge einen Abschnitt `command` hinzu ([`beispiele/03-befehl.json`](beispiele/03-befehl.json)):

```json
{
  "spec_version": 1,
  "name": "file_counter",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "Du beantwortest Fragen zu den Dateien im Arbeitsordner. Nutze run_command mit den Programmen ls und wc; rate nicht. Antworte auf Deutsch.",
  "builtin_tools": {
    "tools": ["run_command"],
    "root": "03-werkzeuge/arbeitsordner",
    "command": {
      "allowed": ["ls", "wc"],
      "timeout_secs": 20,
      "max_output_bytes": 16384,
      "env": ["PATH", "LANG"]
    }
  },
  "strategy": { "kind": "single_run" }
}
```

**Erlaubnisliste-Modus (der Standard).** Das Modell ruft `run_command { program, args?, cwd? }` auf, zum Beispiel `{ "program": "wc", "args": ["-l", "README.md"] }`.

- Nur Programme aus `allowed` starten: ein nackter Name (in der `PATH` der geleerten Umgebung gesucht, siehe unten) oder ein absoluter Pfad, der genau aufgeführt ist. Alles andere wird mit einer Meldung abgelehnt, die die erlaubten Programme auflistet.
- Das Programm startet **direkt**, ohne Shell: `;`, `|`, `*` und `$HOME` in einem Argument bleiben wörtlicher Text.
- `cwd` ist relativ zu `root` und muss darin bleiben (kein absoluter Pfad, kein `..`, kein Symlink nach außen) – dieselben Regeln wie bei den Dateitools. Standard ist `root` selbst.
- Die Umgebung wird **geleert**: Das Programm sieht nur die Variablen, die in `env` stehen (Standard `["PATH"]`), mit ihren Werten aus dem Prozess. API-Schlüssel und Token bleiben unsichtbar, solange du sie nicht aufführst. Trage `PATH` ein, wenn nackte Programmnamen gefunden werden sollen.
- Die Standardeingabe ist geschlossen; Standardausgabe und Fehlerausgabe werden erfasst und je nach `max_output_bytes` abgeschnitten (Standard 65536, höchstens 10 MiB) mit einem Hinweis.
- Nach `timeout_secs` (Standard 60, höchstens 3600) wird die ganze Prozessgruppe beendet, einschließlich aller Kindprozesse.
- Das Ergebnis beginnt mit `exit code: N`, `terminated by signal N` oder `timed out after N s and was killed`, gefolgt von den Abschnitten `stdout:` und `stderr:`.
- Keine Freigabe nötig: Die Liste ist die Freigabe.

`spec validate` prüft den Abschnitt: Er ist für das Tool Pflicht (`MissingBuiltinSection`), `root` ebenso (`MissingBuiltinRoot`), `allowed` darf nicht leer sein (`EmptyAllowedCommands`), ein Programm ist ein nackter Name oder ein absoluter Pfad (`InvalidAllowedProgram`), `*` gibt es nur im Shell-Modus (`WildcardWithoutShell`), und die Grenzen müssen im Bereich liegen (`CommandLimitOutOfRange`).

**Shell-Modus (nur ausdrücklich und riskant).** Braucht das Modell Pipes, Globbing oder Variablen:

```json
"command": { "allowed": ["*"], "shell": true, "i_understand_shell": true }
```

Das Tool nimmt dann `{ command }` und führt es mit `sh -c` in `root` aus, mit derselben geleerten Umgebung, demselben Timeout und derselben Ausgabegrenze. Es ist eine Shell mit den Rechten des ahornblatt-Prozesses und ohne Betriebssystem-Sandbox: Das Modell kann Dateien löschen, soweit dein Benutzer das darf, lesen, was die Umgebung der Programme aus `PATH` lesen kann, und jeden Dienst erreichen, den dein Rechner erreicht. Deshalb sind drei bewusste Einstellungen nötig (`shell`, `allowed: ["*"]`, `i_understand_shell`; jede andere Kombination ist ein Validierungsfehler), und jede Prüfung mit `spec validate` sowie jeder Befehl, der die Spec lädt, gibt eine Warnung aus.

- **Freigabe je Aufruf.** Im Shell-Modus braucht jeder Aufruf eine Freigabe (Standard `"approve_each_call": true`). `spec run` und `spec chat` fragen vor jedem Aufruf an der Konsole (`The agent wants to run the shell command … Run? [y/N]`); `spec serve` fragt über `/approvals`, wie bei [`--confirm-tools`](#vor-tools-nachfragen---confirm-tools) beschrieben; ein Lauf ohne jemanden, der freigeben kann, lehnt den Aufruf ab und sagt es dem Modell. Unbeaufsichtigte Dienste können es mit `"approve_each_call": false` abschalten.
- **Generierte Crates** sichern die Shell wie den Interpreter ab (ADR-0119): Der Aufruf wird ohne Freigeber in `RunOptions` abgelehnt, und ein generierter Dienst fragt über `/approvals` auf `/run/stream`.
- **Container.** Betreibst du einen Agenten mit diesem Tool als Dienst, härte den Container: ein Nicht-root-Benutzer, ein schreibgeschütztes Root-Dateisystem mit einem beschreibbaren Volume nur unter `root`, kein Service-Account-Token (`automountServiceAccountToken: false`), keine Rechteausweitung, entfernte Capabilities und eine Netzwerkrichtlinie, die nur den Modellendpunkt und die Hosts erlaubt, die der Agent braucht. AgentWeaver setzt diese Werte automatisch für jeden Harness, dessen Spec `run_command` verwendet.
- Bevorzuge die Erlaubnisliste. Das Erlauben von `python3` oder `sh` in der Liste ist dasselbe wie der Shell-Modus.

**Die Identität des Agenten für ein Programm: `workload_api`.** Ein Programm, das sich selbst über SPIFFE anmeldet (etwa eine CLI für einen internen Dienst), braucht den Socket der Workload API, aber die geleerte Umgebung verbirgt ihn. Führe die Programme auf und setze (ADR-0110):

```json
"command": { "allowed": ["internal-cli"], "workload_api": true }
```

`SPIFFE_ENDPOINT_SOCKET` (und `SPIFFE_FETCH_TIMEOUT`, falls gesetzt) wird dann der Umgebung der erlaubten Programme hinzugefügt. Sie handeln **als der Agent**: SPIRE unterscheidet die Prozesse eines Pods nicht. Ohne Socket zur Laufzeit startet der Agent nicht (`builtin_tools.command.workload_api: … SPIFFE_ENDPOINT_SOCKET is not set`). Im Shell-Modus ist die Kombination ein Validierungsfehler (`WorkloadApiWithShell`): Eine Shell, die das Modell steuert, darf nicht mit der Identität des Agenten gegenüber internen Diensten handeln.

Das Tool braucht ein Unix-System (Prozessgruppen, `sh`); anderswo startet der Lauf nicht. Es gehört zum Feature `command` der Fassade (standardmäßig an); ein Build ohne dieses Feature lehnt eine Spec mit `run_command` vor dem Lauf ab.

## Vor Tools nachfragen: `--confirm-tools`

Mit `--confirm-tools` fragt ahornblatt an der Konsole vor jedem Aufruf der genannten Tools (durch Kommas getrennt):

```sh
ahornblatt spec run docs/handbuch/beispiele/03-dateien.json "Was steht in notizen.md?" --confirm-tools read_file
```

Etwa so:

```text
Run tool read_file with {"path":"notizen.md"}? [y/N] y
Deine Notizen enthalten eine Einkaufsliste (Mehl, Eier, Milch), einen Zahnarzttermin am Dienstag um 9 Uhr und eine Idee für einen Rezept-Agenten.
```

`y` oder `yes` erlaubt den Aufruf (`j` und `ja` gehen auch). Alles andere lehnt ihn ab; das Modell erhält dann als Ergebnis `The user refused the call of read_file.` und kann darauf reagieren. Die Option wirkt bei jedem Tool, auch bei deinen eigenen. Wie Freigaben im Dienstbetrieb funktionieren, zeigt [Kapitel 9](09-betrieb.md).

## Selbst gebaute Tools

Ein Agent kann während eines Laufs auch neue Tools für sich selbst schreiben: Mit `self_tools` bekommt er ein Tool `create_tool`, ahornblatt baut den Code in die Sandbox, und standardmäßig bestätigt ein Mensch jedes neue Tool. Wie du das sicher und kontrolliert machst, zeigt [Kapitel 10](10-selbst-gebaute-tools.md).

## Das Wichtigste in Kürze

- Ein Tool hat `name`, `description`, `args` (JSON Schema) und Code; das Modell entscheidet, wann es aufgerufen wird.
- Der Code ist der Rumpf von `fn tool(args: serde_json::Value) -> Result<String, String>` – nur std und `serde_json`, in einer Sandbox ohne Netzwerk und Dateien.
- `spec run` baut Tools automatisch, `spec build` vorab; der Cache liegt in `.ahornblatt/tools`. `spec validate` kompiliert nicht.
- `code_file` lagert den Code aus, `tool_files` ganze Tool-Definitionen; Pfade sind relativ zu der Datei, die sie nennt.
- `tools_dir` lädt Tools vor jedem Lauf aus einem Verzeichnis; unbrauchbare Dateien werden übersprungen und gemeldet.
- `tool_packages` importiert fertig gebaute Tools aus einer OCI-Registry (`oci`, `tools`, `as`); `ahornblatt.lock` hält die Digests fest, `--locked` verbietet das Ändern, `AHORNBLATT_REGISTRY_AUTH` oder die Docker-Konfiguration halten die Zugangsdaten; `tools pack` und `tools push` veröffentlichen deinen eigenen Paketordner. Eine Tool-Richtlinie (`ahornblatt.toml`) kann Registries und Git-Hosts einschränken und Signaturen verlangen (`tools keygen`, `tools push --sign-key`, signierte Git-Commits und Tags).
- `skills` listet Skill-Ordner (`dir`, oder `git` mit `rev`/`tag`/`branch`); der Agent bekommt eine Skill-Liste in seinem System-Prompt und die lesenden Tools `load_skill` und `read_skill_file`; Git-Quellen werden in `ahornblatt.lock` gesperrt (`tools lock`), erzeugte Images enthalten Kopien in `app/`.
- `builtin_tools` stellt Dateitools (nur unter `root`) und die Benutzer-Tools `say_to_user`/`ask_user` bereit.
- `think`, `fetch` (Hosts aus `builtin_tools.fetch`, nur HTTPS, keine privaten Adressen außer wenn aufgeführt), `store_value`/`retrieve_value`/`list_keys` (`kv.json` unter `root`) und die Aufgabentools (Liste je Lauf, Teil der Checkpoints) runden die eingebauten Tools ab.
- Jira-, Confluence- und Git-Tools brauchen ihren Abschnitt in `builtin_tools` und Zugangsdaten aus der Umgebung (`ATLASSIAN_EMAIL`, `ATLASSIAN_API_TOKEN`, `GIT_TOKEN`); fehlt eine, startet der Lauf nicht.
- `--confirm-tools a,b` fragt vor diesen Tools nach; das Modell erhält eine Ablehnung als Ergebnis.

Weiter mit [Kapitel 4: Abläufe](04-ablaeufe.md).
