# 15 Der Tool-Katalog

In [Kapitel 3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages) hast du Tool-Pakete aus
einer Registry benutzt und eigene mit `tools pack` und `tools push` veröffentlicht. Sobald ein Team
mehr als eine Handvoll Pakete veröffentlicht, stellen sich zwei Fragen: *Welche Tools gibt es?* und
*Kann ich ihnen trauen?* Eine Registry allein beantwortet sie nicht – ghcr.io zum Beispiel kann
nicht einmal seine Repositories auflisten. Dieses Kapitel zeigt dir

- was ein Paket über sich selbst sagt: Beschreibung, Lizenz, Build-Datum, Quelle, Sandbox-Grenzen;
- den **Tool-Katalog**: einen Index pro Registry, der jede Paketversion mit diesen Angaben auflistet,
  und wie deine Tool-Richtlinie jeden Eintrag beurteilt;
- wie du mit `ahornblatt-tools new` ein eigenes Tool-Repository beginnst, mit einem CI-Workflow, der
  in den Katalog veröffentlicht.

Alles hier ist ein Befehl des schlanken Programms `ahornblatt-tools` (und von `ahornblatt tools …`, das
dieselben Befehle hat).

## Der Ablauf

```mermaid
flowchart LR
    author([Tool-Autor]) -->|ahornblatt-tools new| repo[Tool-Repository<br/>ahornblatt-tools.json, src/, tests/]
    repo -->|git tag v1.0.0| ci[CI: validate, test, pack]
    ci -->|push --sign-key| registry[(Registry<br/>Paket + Signatur)]
    registry -->|push fügt den Eintrag hinzu| catalog[(ahornblatt-catalog:latest<br/>Index, signiert)]
    user([Agenten-Autor]) -->|catalog list / search / show| catalog
    user -->|Verweis in der Spec| spec[spec.json<br/>tool_packages]
    spec -->|ahornblatt tools lock| lock[ahornblatt.lock<br/>festgenagelter Digest]
```

Der Katalog hilft dir, ein Paket zu *finden*. Deine Spec nennt das Paket weiterhin über seinen
Verweis, und `ahornblatt.lock` hält seinen Digest fest – in einer Spec gibt es kein „neuestes aus dem
Katalog“.

## Was ein Paket über sich sagt

`ahornblatt-tools.json` kann neben Name, Version und Tools noch ein paar weitere Felder tragen. Alle
sind optional:

```json
{
  "name": "text-tools",
  "version": "1.2.0",
  "description": "Counting and cleaning text",
  "license": "Apache-2.0",
  "authors": ["Ada Lovelace <ada@example.com>"],
  "source": "https://github.com/acme/text-tools",
  "tools": [
    {
      "name": "count_words",
      "description": "Counts the words of a text",
      "args": { "type": "object", "properties": { "text": { "type": "string" } } },
      "limits": { "memory_mib": 16, "fuel": 10000000, "time_ms": 500 },
      "capabilities": []
    }
  ]
}
```

- `limits` verlangt **strengere Sandbox-Grenzen** für ein Tool: den größten Speicher in MiB, das
  Rechenbudget (Fuel) und die Echtzeit eines Aufrufs in Millisekunden. Die Laufzeit wendet immer die
  strengere von den Grenzen des Pakets und seinen eigenen an, ein Paket kann sie also nur senken. Ein
  Tool, das seine Zeitgrenze überschreitet, wird mit „ran longer than its time limit“ gestoppt.
- `capabilities` listet auf, was ein Tool vom Host braucht. Tools bekommen heute nichts – kein Netz,
  keine Dateien –, deshalb muss die Liste leer bleiben; `pack` und `validate` lehnen alles andere ab.
- Ohne `source` nimmt `pack` das Remote `origin` des Git-Checkouts, in dem der Ordner liegt, und in
  jedem Fall den ausgecheckten Commit als Revision.

`pack` schreibt all das sowie das Build-Datum, die ahornblatt-Version und die `rustc`-Version als
**Standard-OCI-Annotationen** in das Paketmanifest (`org.opencontainers.image.created`,
`.description`, `.source`, `.revision`, `.licenses`, `.authors`, `.version`, `.title`, dazu
ahornblatts eigene `vnd.ahornblatt.tools.abi`, `…built-with`, `…rustc`). Andere Registry-Werkzeuge
zeigen sie ebenfalls an. Das Build-Datum ist die Zeit des Packens; setze `SOURCE_DATE_EPOCH`
(Sekunden seit 1970, zum Beispiel die Commit-Zeit), dann ergibt derselbe Ordner wieder denselben
Digest:

```sh
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct) ahornblatt-tools pack .
```

`ahornblatt-tools inspect <ref>` zeigt die Metadaten eines hochgeladenen Pakets:

```text
registry.example.com/team/text-tools:1.2.0
digest:  sha256:5f0c…
signature: signed by SHA256:Jx3k…
package: text-tools 1.2.0
abi:     1
description: Counting and cleaning text
created: 2026-11-16T09:30:00Z
source: https://github.com/acme/text-tools
revision: 4b1e9c…
license: Apache-2.0
authors: Ada Lovelace <ada@example.com>
built with: ahornblatt 0.1.0
rustc: rustc 1.99.1 (58cf8f9c3 2026-10-13)
sources: included
tools:
  count_words: Counts the words of a text
    args:   {"type":"object",…}
    module: count_words.wasm sha256:9a2d…
    limits: memory 16 MiB, fuel 10000000, time 500 ms
```

Pakete, die vor diesen Feldern gepackt wurden, lassen sich weiterhin holen und inspizieren; sie zeigen
nur weniger an.

## Der Katalog

Der Katalog ist ein kleiner JSON-Index, der **in der Registry selbst** liegt, als OCI-Artefakt neben
den Paketen: standardmäßig `<registry>/ahornblatt-catalog:latest`. Er hat einen Eintrag pro Paketversion
mit dem Verweis (festgenagelt auf den Digest), der Beschreibung, den Tools mit ihren Argumenten,
Modulgrößen und Grenzen, Build-Datum, Quelle und Revision, Lizenz, Autoren, den ahornblatt- und
rustc-Versionen sowie den Signaturen des Pakets.

### Welcher Katalog

Jeder Katalog-Befehl nimmt `--catalog` entgegen: entweder eine Registry (`registry.example.com`, das
meint `registry.example.com/ahornblatt-catalog:latest`) oder einen vollständigen Verweis
(`registry.example.com/team/tools-index:latest`). Ohne ihn entscheidet die Umgebungsvariable
`AHORNBLATT_TOOLS_CATALOG`; `catalog add` und `push` greifen auf den Katalog der Registry des Pakets
selbst zurück. Setze die Variable einmal, dann brauchen die folgenden Befehle keine Option:

```sh
export AHORNBLATT_TOOLS_CATALOG=registry.example.com
```

Die Zugangsdaten sind dieselben wie bei allen Registry-Befehlen (`AHORNBLATT_REGISTRY_AUTH` oder die
Docker-Konfiguration). Lesen braucht Leserechte, Schreiben braucht Push-Rechte auf das
Katalog-Repository – die Berechtigungen der Registry selbst entscheiden, wer den Katalog ändern darf.

### Tools finden: `catalog list`, `search`, `show`

```sh
ahornblatt-tools catalog list
```

```text
catalog registry.example.com/ahornblatt-catalog:latest (updated 2026-11-16T10:02:11Z, 3 entries)
index: signed by SHA256:Jx3k…: valid
NAME        VERSION  TOOLS  DESCRIPTION                  POLICY
math        1.0.0    2      Arithmetic for agents        allowed
text-tools  1.1.0    1      Counting and cleaning text   allowed
text-tools  1.2.0    1      Counting and cleaning text   refused: unsigned, and the policy requires signatures
```

`catalog search <text>` listet die Einträge auf, deren Name, Beschreibung oder Tool-Namen und
-Beschreibungen den Text enthalten (ohne Groß-/Kleinschreibung). `catalog show <name>` zeigt die
neueste Version vollständig, `--version 1.1.0` eine andere:

```sh
ahornblatt-tools catalog search words
ahornblatt-tools catalog show text-tools
```

```text
text-tools 1.2.0
reference: registry.example.com/team/text-tools@sha256:5f0c…
description: Counting and cleaning text
created: 2026-11-16T09:30:00Z
source: https://github.com/acme/text-tools
revision: 4b1e9c…
license: Apache-2.0
authors: Ada Lovelace <ada@example.com>
abi: 1
built with: ahornblatt 0.1.0
rustc: rustc 1.99.1 (58cf8f9c3 2026-10-13)
versions: 1.1.0, 1.2.0
signature: signed by SHA256:Jx3k…
policy: allowed
tools:
  count_words: Counts the words of a text
    args:   {"type":"object",…}
    module: count_words.wasm sha256:9a2d… (48211 bytes)
    limits: memory 16 MiB, fuel 10000000, time 500 ms
    capabilities: none (no network, no files)
```

Alle drei nehmen `--json` für Skripte entgegen: `list` und `search` geben
`{ "catalog", "digest", "updated", "signature": { "status": "valid|invalid|unsigned|unchecked|none", … }, "entries": [ … ] }`
aus, `show` den Eintrag; jeder Eintrag trägt `"policy": { "allowed": true }` oder
`{ "allowed": false, "reason": "…" }`.

Um ein Paket zu nutzen, kopiere seinen Verweis in die Spec und nagele es fest wie in
[Kapitel 3](03-tools.md#tool-pakete-aus-einer-registry-tool_packages):

```json
"tool_packages": [{ "oci": "registry.example.com/team/text-tools:1.2.0" }]
```

### Deine Richtlinie entscheidet, bei jedem Lesen

Die Spalte **POLICY** wird nicht im Katalog gespeichert. Bei jedem Lesen wendet ahornblatt *deine*
Tool-Richtlinie an (`[tool_packages]` einer `ahornblatt.toml` im Arbeitsverzeichnis oder die Datei, die
`AHORNBLATT_TOOL_POLICY` nennt; siehe [Kapitel 3](03-tools.md#vertrauen-die-tool-richtlinie-und-signaturen))
auf jeden Eintrag an: `allowed_registries` und, mit `require_signatures`, eine Signatur eines deiner
`oci_keys`. Der Eintrag speichert die Signaturen des Pakets selbst, also prüfen *deine* Schlüssel sie –
nicht die Schlüssel dessen, der den Eintrag geschrieben hat. Dasselbe Paket kann für ein Team
„allowed“ und für ein anderes „refused“ sein. Das Urteil ist eine Vorschau: Wenn eine Spec das Paket
verwendet, wird die Richtlinie am echten Paket erneut geprüft.

Der **Index** selbst kann signiert sein (siehe unten). Die zweite Zeile von `catalog list` sagt
`index: signed by <fingerprint>: valid`, `signed: invalid (…)`, `unsigned` oder „not checked“, wenn
du keinen Schlüssel hast. Die Schlüssel sind die `oci_keys` deiner Richtlinie plus alle
`--key <datei.pub>`. Wenn deine Richtlinie `require_signatures = true` setzt, wird ein Katalog, dessen
Index nicht gültig von einem deiner Schlüssel signiert ist, als Ganzes abgelehnt.

### Schreiben: `push`, `catalog add`, `remove`, `sync`

`push` fügt die hochgeladene Version standardmäßig dem Katalog hinzu:

```sh
ahornblatt-tools push dist registry.example.com/team/text-tools:1.2.0 --sign-key signing.key
```

```text
registry.example.com/team/text-tools:1.2.0@sha256:5f0c…
signed
catalog registry.example.com/ahornblatt-catalog:latest: added text-tools@1.2.0
```

Mit `--sign-key` signiert der Schlüssel das Paket **und** den aktualisierten Index. `--catalog` nennt
einen anderen Katalog, `--no-catalog` überspringt ihn. Wenn das Paket hochgeladen wurde, der Katalog
aber nicht aktualisiert werden konnte (zum Beispiel ohne Push-Rechte auf `ahornblatt-catalog`), sagt der
Befehl das und endet mit 1; füge den Eintrag später mit `catalog add` hinzu.

```sh
ahornblatt-tools catalog add registry.example.com/team/math:1.0.0      # einen Eintrag hinzufügen oder auffrischen
ahornblatt-tools catalog remove text-tools@1.1.0                        # eine Version entfernen
ahornblatt-tools catalog sync                                           # aus der Registry neu aufbauen
ahornblatt-tools catalog sync --repository team/math --repository team/text-tools
```

`catalog add` liest Manifest, Metadaten und Signaturen des Pakets aus der Registry; wenn du dieselbe
Version erneut hinzufügst, wird ihr Eintrag aufgefrischt. `catalog remove` entfernt einen Eintrag; das
Paket bleibt in der Registry. `catalog sync` **baut den Index neu auf**: Jeder Tag jedes Repositorys,
das ein Tool-Paket enthält, wird ein Eintrag; andere Artefakte (gewöhnliche Container-Images,
Multi-Arch-Indizes, Docker-Manifest-Listen) werden übersprungen und nur in der Zusammenfassungszeile
gezählt (`3 not tool packages`). Mit `--verbose` nennt jedes einzelne mit seinem Medientyp
(`skipped …: not a tool package (<media type>)`). Ein Tag, der aus einem anderen Grund fehlschlägt,
etwa ein echter Digest-Mismatch eines Tool-Pakets, wird immer genannt. Registries, die ihre
Repositories auflisten (`/v2/_catalog`, zum Beispiel `registry:2` oder Harbor), brauchen nichts
weiter; bei denen, die das nicht tun (ghcr.io), nenne die Repositories mit `--repository`. Weil die
Metadaten mit jedem Paket reisen, wird ein verlorener oder beschädigter Index immer auf diesem Weg
neu aufgebaut.

`add`, `remove` und `sync` nehmen `--sign-key`, um den geschriebenen Index zu signieren. Ein Schreiben
ohne ihn hinterlässt einen unsignierten Index – wenn du also signierst, signiere jedes Schreiben.

**Mehrere Schreiber gleichzeitig.** Zwei Pipelines, die im selben Moment hochladen, aktualisieren beide
den Index. ahornblatt liest den Index mit seinem Digest, nimmt seine Änderung vor und schreibt ihn nur
zurück, wenn der Digest noch derselbe ist. War ein anderer Schreiber schneller, liest es erneut und
wendet seine Änderung noch einmal an – bis zu fünfmal, dann gibt es mit „the catalog … kept changing“
auf; führe den Befehl dann einfach erneut aus. Viele Registries (darunter die CNCF-Distribution
`registry:2`) ignorieren die Bedingung. ahornblatt merkt das beim ersten Schreiben und gibt aus:
`note: <registry> ignores conditional writes; concurrent catalog writers are checked after the fact`.
Dann wartet es eine kurze Zufallszeit (0,3 bis 1 s; mit `AHORNBLATT_TOOLS_CATALOG_SETTLE_MS` setzt du eine
feste Zahl von Millisekunden), liest den Index erneut und prüft, dass *seine eigene Änderung* darin
steht: der Eintrag mit seinem Digest nach `add` und `sync`, kein Eintrag nach `remove`. Hat ein anderer
Schreiber den Index inzwischen überschrieben, wiederholt es die Runde. Die Prüfung ist nicht
lückenlos: Ein Schreiber, der den Index erst nach der Prüfung und nur dann überschreibt, verliert
deinen Eintrag unbemerkt. Lass bei solchen Registries nur einen Schreiber gleichzeitig arbeiten (zum
Beispiel einen CI-Job für alle Pushes) und repariere einen verlorenen Eintrag mit `catalog sync`.

## Ein Repository für deine Tools: `ahornblatt-tools new`

`new` legt einen Paketordner an, der sofort validiert, packt und testet:

```sh
ahornblatt-tools new text-tools --tool count_words
```

```text
text-tools/
  ahornblatt-tools.json                  name, version, description, license, authors; the tool
                                       count_words with arguments, limits and capabilities
  src/count_words.rs                   the code body of the example tool
  tests/count_words.rs                 tests of the code body (`cargo test`)
  Cargo.toml, tests/support/           only for `cargo test`; ahornblatt ignores them
  README.md                            build, validate, test, pack, push and catalog steps
  .github/workflows/ahornblatt-tools.yml CI: validate, test, pack; on a tag v* sign and push
  .gitignore
```

Das Beispiel-Tool ist nur ein Platzhalter: Seine Beschreibung lautet „What `<tool>` does, in one
sentence“, und sein Code schreibt ein Argument `input` in Großbuchstaben; ersetze beides durch dein
eigenes Tool. Ohne `--tool` heißt es `hello`; `--dir` schreibt woanders hin als nach
`./<name>`. Der Ordner darf noch nicht existieren oder muss leer sein.

Der Test führt den Code-Körper als gewöhnliche Rust-Funktion aus, so wie ahornblatt ihn einbettet. Du
kannst deine Tools also mit `cargo test` prüfen, ohne WASM zu bauen:

```rust
fn count_words(args: Value) -> Result<String, String> {
    include!(concat!(env!("OUT_DIR"), "/count_words.rs"))
}
```

### Der CI-Workflow

`.github/workflows/ahornblatt-tools.yml` läuft im Image `ghcr.io/agentsw0rk/ahornblatt-tools`, das die
Rust-Toolchain mit dem WASM-Target enthält – CI braucht keine Rust-Einrichtung. Bei jedem Push und jeder
Pull Request validiert, testet und packt er (mit `SOURCE_DATE_EPOCH` auf die Commit-Zeit gesetzt). Bei
einem Tag `v<version>` – die Version muss zu `ahornblatt-tools.json` passen – veröffentlicht er außerdem
das Paket, signiert es und fügt es so dem Katalog hinzu. Konfiguriere in den Repository-Einstellungen:

| Einstellung | Art | Inhalt |
|---|---|---|
| `AHORNBLATT_REGISTRY_AUTH` | Secret | `{"registry.example.com": "user:token"}`, ein Token mit Push-Rechten auf das Paket-Repository und auf `ahornblatt-catalog` |
| `AHORNBLATT_TOOLS_SIGNING_KEY` | Secret | der Inhalt des privaten Schlüssels aus `ahornblatt-tools keygen signing` |
| `TOOLS_REGISTRY` | Variable | die Registry, zum Beispiel `registry.example.com` |
| `TOOLS_REPOSITORY` | Variable | optional; Standard `<owner>/<name>` |

Gib den öffentlichen Schlüssel (`signing.pub`) den Leuten, die deine Tools benutzen: Sie tragen ihn unter
`oci_keys` in ihre Tool-Richtlinie ein, und der Katalog zeigt deine Pakete dann als signiert und
erlaubt.

## Das Wichtigste

- `ahornblatt-tools.json` kann ein Paket beschreiben (`description`, `license`, `authors`, `source`) und
  pro Tool strengere Sandbox-`limits` verlangen; `pack` schreibt das als OCI-Annotationen zusammen mit
  dem Build-Datum (`SOURCE_DATE_EPOCH`) und der Git-Revision.
- Der Katalog ist ein Index in der Registry, standardmäßig `<registry>/ahornblatt-catalog:latest`
  (`--catalog`, `AHORNBLATT_TOOLS_CATALOG`). `push` hält ihn aktuell; `catalog sync` baut ihn neu auf.
- `catalog list|search|show` beurteilen jeden Eintrag mit *deiner* Tool-Richtlinie in dem Moment, in dem
  du liest; ein signierter Index wird gegen deine Schlüssel geprüft.
- Specs nennen Pakete weiterhin über ihren Verweis, und `ahornblatt.lock` hält ihre Digests fest.
- `ahornblatt-tools new` liefert ein Tool-Repository mit Tests und einem CI-Workflow, der in den Katalog
  veröffentlicht.
