# Kapitel 4: Tools von innen

In [Kapitel 3](03-rust-api.md) hast du Tools aus Rust genutzt, im [Nutzerhandbuch](../handbuch/03-tools.md) aus einer Spec. Dieses Kapitel öffnet die Motorhaube: Wie sieht der vertrag eines Tools aus, wie wird Tool-Code aus einer Spec in WebAssembly (WASM) übersetzt, wie läuft er isoliert, und wie kommen Tools von außen (MCP, eingebaute Tools, Sub-Agenten) oder sogar während eines Laufs hinzu? Am Ende weißt du, wo du eingreifen musst, wenn ein Tool Probleme macht oder du eine neue Tool-Quelle anbindest.

Die beteiligten Crates:

| Crate | Schicht | Zweck |
|---|---|---|
| `ahornblatt-tools` | Domäne | Vertrag `Tool`/`DynTool`, `ToolRegistry`, `ToolShelf`, Ports `ToolRuntime` und `ToolFactory` |
| `ahornblatt-toolbuild` | Adapter | Tool-Code aus Specs → WASM-Modul (`ToolBuilder`) |
| `ahornblatt-oci` | Adapter | Allgemeiner OCI-Distributionsclient: Registry-Zugriff, Zugangsdaten, Image-Layout (Abschnitt 4.10) |
| `ahornblatt-toolpkg` | Adapter | Tool-Pakete darauf aufbauend: Format, Packen, Cache, Lockfile (Abschnitt 4.10) |
| `ahornblatt-sandbox` | Adapter | `SandboxRuntime`: führt WASM-Module in wasmtime aus |
| `ahornblatt-git` | Adapter | Gemeinsamer libgit2-Adapter: Transport und Token-Authentifizierung |
| `ahornblatt-mcp`, `ahornblatt-builtin-tools`, `ahornblatt-tools-git`, `ahornblatt-tools-web`, `ahornblatt-a2a` | Adapter | Tools von außen |
| `ahornblatt` (Fassade) | Apps | Fügt alles zusammen: `external`, `tools_dir`, `self_tools`, `loader` |

## 4.1 Der Vertrag: `Tool` und `DynTool`

Ein **Tool** ist eine Funktion, die das Modell mit JSON-Argumenten aufrufen kann und die Text zurückgibt.
`ahornblatt-tools` kennt zwei Formen davon:

- **`Tool`** ist typisiert: Argumente (`Args`) und Ergebnis (`Output`) sind Rust-Typen. Das JSON-Schema,
  das das Modell zu sehen bekommt, wird aus `Args` über `schemars` abgeleitet.
- **`DynTool`** ist die objektsichere Form („JSON hinein, Text heraus“). Registry, Sandbox,
  MCP und Sub-Agenten arbeiten ausschließlich mit ihr.

```rust
pub trait Tool: Send + Sync + 'static {
    type Args: DeserializeOwned + JsonSchema + Send;
    type Output: Serialize + Send;
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn call(&self, args: Self::Args) -> BoxFuture<'_, Result<Self::Output, ToolError>>;
}

pub trait DynTool: Send + Sync {
    fn name(&self) -> &str;
    fn descriptor(&self) -> ToolDescriptor;
    fn call_json(&self, args: Value) -> BoxFuture<'_, Result<String, ToolError>>;
}
```

Durch eine Blanket-Implementierung ist jedes `Tool` automatisch ein `DynTool`: `call_json`
deserialisiert die Argumente (Fehler → `ToolError::InvalidArgs`), ruft `call` auf und serialisiert
`Output` als JSON. Deshalb ergibt ein `f64`-Ergebnis den Text `"5.0"` und ein `String`-Ergebnis
`"\"Hello world\""` (mit Anführungszeichen). Der `ToolDescriptor` (aus `ahornblatt-prompt`) enthält
`name`, `description` und `parameters` (das JSON-Schema).

**Tools mit Zustand.** Ein Tool, das sich über Aufrufe und Checkpoints hinweg etwas merken muss (die
`todo`-Tools, ADR-0098), überschreibt zwei Methoden von `DynTool` mit Standardwerten: `state_key()` benennt einen
Schlüssel im Agenten-Speicher, und `call_with_state(args, &mut Value)` arbeitet auf dem gespeicherten Wert
(beim ersten Mal `null`). Der `AgentContext` führt einen solchen Aufruf unter der Speichersperre aus und
behält den geänderten Wert nur, wenn der Aufruf erfolgreich war. Da der Speicher Teil jedes
`ContextSnapshot` ist, überlebt der Zustand ein Resume. Ohne Kontext wird nur `call_json` verwendet.

Ein vollständiges typisiertes Tool, angelehnt an `crates/domain/ahornblatt-tools/tests/registry.rs`:

```rust
struct Add;

#[derive(Deserialize, JsonSchema)]
struct AddArgs { a: f64, b: f64 }

impl Tool for Add {
    type Args = AddArgs;
    type Output = f64;
    fn name(&self) -> &str { "add" }
    fn description(&self) -> &str { "Adds two numbers" }
    fn call(&self, args: AddArgs) -> BoxFuture<'_, Result<f64, ToolError>> {
        Box::pin(async move { Ok(args.a + args.b) })
    }
}
```

Kürzer geht es mit dem `#[tool]`-Makro aus `ahornblatt-macros` (siehe [Kapitel 3](03-rust-api.md));
es erzeugt genau diese Implementierung aus einer Funktion und übernimmt die Beschreibung aus dem
Dokumentationskommentar.

`DynTool` implementierst du direkt, wenn das Schema erst zur Laufzeit bekannt ist – so arbeiten
Sandbox-, MCP- und Agenten-Tools. Beispiel nach `crates/domain/ahornblatt-interpreter/tests/tool_approval.rs`:

```rust
struct Upper;

impl DynTool for Upper {
    fn name(&self) -> &str { "upper" }
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "upper".into(),
            description: "Converts text to upper case".into(),
            parameters: json!({ "type": "object" }),
        }
    }
    fn call_json(&self, args: Value) -> BoxFuture<'_, Result<String, ToolError>> {
        let text = args["text"].as_str().unwrap_or_default().to_uppercase();
        Box::pin(async move { Ok(text) })
    }
}
```

### Fehler sind Ergebnistext

`ToolError` hat drei Varianten: `UnknownTool`, `InvalidArgs` und `Execution`. Ein Tool-Fehler beendet
den Lauf **nicht**. `AgentContext::execute_tool` (in `ahornblatt-agents`, `context.rs`) macht aus jedem
Fehler einen Ergebnistext `Error: …` und gibt ihn an das Modell zurück, damit es sich selbst korrigieren
kann (F03.8, ADR-0027). Dasselbe gilt für ein Tool, das im aktiven Teilgraphen nicht erlaubt ist
(„Error: tool 'x' is not available in this section“), und für einen Aufruf, den ein Interceptor
ablehnt (Abschnitt 4.9).

## 4.2 `ToolRegistry`: die Tools eines Agenten

Die `ToolRegistry` hält alle Tools eines Agenten, sortiert nach Name (`BTreeMap`). Sie wird mit einem
Builder aufgebaut; `tool(..)` nimmt ein Tool per Wert entgegen, `shared(..)` einen bereits geteilten
`Arc<dyn DynTool>`, zum Beispiel aus einer `ToolRuntime`:

```rust
// based on crates/domain/ahornblatt-tools/tests/registry.rs
let registry = ToolRegistry::builder().tool(Add).build();

let result = block_on(registry.call("add", json!({ "a": 2, "b": 3 }))).unwrap();
assert_eq!(result, "5.0");

let descriptors = registry.descriptors();
assert_eq!(descriptors[0].parameters["required"], json!(["a", "b"]));
```

Weitere Methoden:

- `descriptors()` – was dem Modell angeboten wird.
- `contains(name)` – gibt es das Tool (auch auf dem Regal, siehe unten)?
- `extended(tools)` – eine Kopie mit zusätzlichen Tools; Tools mit gleichem Namen werden **ersetzt**. Der
  Interpreter nutzt das für Tools, die nur für einen einzigen Lauf gelten (`RunExtras.tools`, ADR-0059).

Welche dieser Tools ein Knoten tatsächlich sieht, entscheidet nicht die Registry, sondern der
`AgentContext` über **Tool-Gültigkeitsbereiche**: Teilgraphen mit einer eigenen Liste `tools` blenden alle
anderen aus (ADR-0027).

### `ToolShelf`: Tools, die während des Laufs hinzukommen

Normalerweise steht die Registry beim Start fest. Für selbst erzeugte Tools (Abschnitt 4.8) gibt es das
**Tool-Regal** `ToolShelf`: eine geteilte, wachsende Menge (`Arc<RwLock<…>>`). Sobald du es mit
`with_shelf` an eine Registry hängst, sehen `descriptors()` und `call()` auch seine Tools – in allen
Klonen der Registry, zum Beispiel in parallelen Zweigen:

```rust
// crates/domain/ahornblatt-tools/tests/registry.rs
let shelf = ahornblatt_tools::ToolShelf::default();
let registry = ToolRegistry::builder().build().with_shelf(shelf.clone());
let fork = registry.clone();

shelf.put(std::sync::Arc::new(Add)).unwrap();

assert_eq!(fork.descriptors()[0].name, "add");
// A name is assigned only once:
assert!(shelf.put(std::sync::Arc::new(Add)).is_err());
```

`is_on_shelf(name)` sagt, ob ein Tool erst während des Laufs hinzugekommen ist; der Kontext braucht das
für die Sichtbarkeitsregeln selbst erzeugter Tools.

## 4.3 Ports für Tool-Code: `ToolRuntime` und `ToolFactory`

Ein **Port** ist ein Trait in der Domäne, den ein Adapter implementiert (siehe
[Kapitel 1](01-architektur.md)). Für Tool-Code aus Specs gibt es zwei davon:

```rust
pub struct ToolArtifact { pub name: String, pub bytes: Vec<u8>, pub hash: String }

pub trait ToolRuntime: Send + Sync {
    fn instantiate(&self, artifact: &ToolArtifact, descriptor: ToolDescriptor)
        -> Result<Arc<dyn DynTool>, ToolError>;
}

pub struct NewTool { pub name: String, pub description: String, pub args: Value, pub code: String }

pub trait ToolFactory: Send + Sync {
    fn create(&self, tool: NewTool) -> BoxFuture<'_, Result<Arc<dyn DynTool>, String>>;
}
```

- `ToolRuntime` akzeptiert **nur fertige Artefakte**, nie Quellcode (ADR-0014). Das Bauen ist ein
  eigener Schritt (ADR-0024).
- `ToolFactory` macht während eines Laufs aus Quellcode ein Tool (ADR-0075). Fehler sind Text für
  das Modell.

Der Interpreter bekommt die Runtime über `Interpreter::with_tool_runtime` und die Factory über
`with_tool_factory`. Fehlt die Runtime, obwohl die Spec Tools hat, meldet `load_with_artifacts`
`InterpreterError::MissingToolRuntime`; fehlt das Artefakt eines Tools, `MissingArtifact`.

## 4.4 Vom Spec-Code zum WASM-Modul: `ToolBuilder`

Im Nutzerhandbuch ist Tool-Code ein Funktionsrumpf in der Spec. `ahornblatt-toolbuild` macht daraus ein
WASM-Modul. So läuft `ToolBuilder::build(&ToolSpec)` ab:

```mermaid
flowchart TD
  A[ToolSpec: name, description, args, code] --> B{check_source:<br/>forbidden constructs?}
  B -- yes --> E1[BuildError::ForbiddenCode / InvalidCode]
  B -- no --> C{Artifact in cache?}
  C -- yes --> R[ToolArtifact]
  C -- no --> D{prepare has run?<br/>Cargo.lock present}
  D -- no --> E2[BuildError::NotPrepared]
  D -- yes --> F[Guest crate in its own working directory]
  F --> G[cargo build --offline --target wasm32-unknown-unknown<br/>empty environment, time limit, optional wrapper]
  G -- error --> E3[BuildError::Compile with line/column]
  G -- time exceeded --> E4[BuildError::Timeout]
  G -- ok --> H[Artifact atomically into the cache, delete working directory]
  H --> R
```

### Das Guest-Crate

Für jedes Tool entsteht ein kleines `cdylib`-Crate. Dessen `src/lib.rs` bettet den Code aus der Spec in
eine feste Funktion ein und ergänzt die ABI-Exporte (gekürzt aus `guest_source` in
`crates/adapters/ahornblatt-toolbuild/src/lib.rs`):

```rust
use serde_json::Value;

fn tool(args: Value) -> Result<String, String> {
    /* `code` from the spec goes here */
}

#[unsafe(no_mangle)]
pub extern "C" fn gw_alloc(len: i32) -> i32 { /* reserve a buffer */ }

#[unsafe(no_mangle)]
pub extern "C" fn gw_call(pointer: i32, len: i32) -> i64 { /* read JSON, call tool(), write {"ok"|"err"} */ }
```

Die einzige Abhängigkeit ist `serde_json`; das Release-Profil nutzt `opt-level = "s"` und `panic = "abort"`.
Weil der Spec-Code in Zeile 6 beginnt (`CODE_FIRST_LINE`), ordnet der Builder Compiler-Meldungen
Zeilen **im Tool-Code** zu (`CodeDiagnostic { level, message, line, column }`, F13.9). Die Fassade macht
daraus `<datei>:/tools/<i>/code:<zeile>:<spalte>: error: …` (`build_error` in
`crates/apps/ahornblatt-host/src/loader.rs`).

### Code von Graphen: `build_code` (ADR-0102)

Der Code eines `code`-Knotens, einer `on_code`-Bedingung und einer Kanten-`transform` wird über dieselbe
Pipeline gebaut: `AgentSpecExt::code_pieces()` listet die Teile einer Spec auf (`CodePiece`: stabiler `name`,
`kind`, der JSON-`pointer` des Codes, die Typnamen `input`/`output`, der Code und die benannten Typen, die er
verwendet). `ToolBuilder::build_code(&piece)` (`cached_code`, `code_guest_crate` für `--tool-sources`) führt
dieselbe Prüfung, denselben Cache, den isolierten Build und die Tool-ABI v1 aus. Nur der Guest-Quelltext
unterscheidet sich (`code::piece_source`): Die Funktion des Nutzers steht zuerst, damit die Compiler-Meldungen
wie bei Tools auf Zeilen des Codes zeigen; dahinter folgen Rust-Structs für die Spec-Typen mit handgeschriebenen
`FromJson`/`ToJson`-Umwandlungen (der Guest behält als einzige Abhängigkeit `serde_json`, ohne Derive-Makros),
`type In`/`type Out` und `fn tool(args)`, die das JSON umwandelt, `run`/`check`/`transform` aufruft und das
Ergebnis als JSON-Text zurückgibt. Eine Panik ist ein Trap (`panic = "abort"`), den die Sandbox wie ein
erschöpftes Brennstofflimit meldet: als Fehler des Aufrufs, nie als `false`.

Zur Laufzeit kapselt `ahornblatt_agents::code::CodeModule` ein über `ToolRuntime` geladenes Modul;
`code_node`, `code_condition` und `code_transform` machen daraus die Engine-Funktionen (`NodeFn`,
`ConditionFn`, `TransformFn`). Der Interpreter findet das Modul eines Teils über den Zeiger auf seinen Code
(`AgentSpec::graph_pointer`); erzeugter Code ruft dieselben Funktionen mit Modulen auf, die über
`include_bytes!` eingebettet sind.

### Verwendung

Nach dem Test `crates/adapters/ahornblatt-toolbuild/tests/build.rs` (gekürzt) – bauen und direkt in der
Sandbox ausführen:

```rust
let builder = ToolBuilder::new(cache_dir);
builder.prepare().unwrap();                     // once, with network access

let tool = ToolSpec {
    name: "add".into(),
    description: "Adds two numbers".into(),
    args: json!({ "type": "object", "properties": {
        "a": { "type": "number" }, "b": { "type": "number" } } }),
    code: r#"
        let a = args["a"].as_f64().ok_or("a is missing")?;
        let b = args["b"].as_f64().ok_or("b is missing")?;
        Ok((a + b).to_string())
    "#.into(),
};
let artifact = builder.build(&tool).unwrap();

let descriptor = ToolDescriptor {
    name: tool.name.clone(),
    description: tool.description.clone(),
    parameters: tool.args.clone(),
};
let sandboxed = SandboxRuntime::new().unwrap().instantiate(&artifact, descriptor).unwrap();
assert_eq!(block_on(sandboxed.call_json(json!({ "a": 2, "b": 3 }))).unwrap(), "5");
```

### Cache, `prepare` und offline

- **Cache:** Artefakte liegen unter `<cache>/artifacts/<hash>.wasm`. Der Schlüssel ist ein Hash aus der
  Vorlagenversion (`GUEST_TEMPLATE_VERSION = "abi-v1.0"`), dem Tool-Namen, dem Code, dem Argument-Schema und
  der Ausgabe von `rustc --version`. Ändert sich nichts davon, wird nichts neu gebaut. `cached(tool)` fragt den
  Cache ab, ohne zu bauen. Die CLI nutzt standardmäßig `.ahornblatt/tools` (`--cache`).
- **Ohne Toolchain:** Der Schlüssel enthält `rustc --version`. Wo es kein `rustc` gibt (das Image eines
  erzeugten Dienstes), tritt die Datei `<cache>/toolchain` an seine Stelle; `export_toolchain(dir)`
  schreibt sie (ADR-0115, Abschnitt 4.12).
- **`prepare()`** löst die Abhängigkeiten auf und lädt sie herunter (mit Netzwerkzugang), bevor fremder Code
  im Spiel ist, und schreibt eine gemeinsame `<cache>/Cargo.lock`. Der Aufruf ist idempotent. Jeder spätere
  Build läuft mit `--offline` und genau dieser Lockdatei. Ohne `prepare()` liefert `build` `NotPrepared`.
- **Ein eigenes Arbeitsverzeichnis pro Build**, danach gelöscht; das Artefakt wird über eine Zwischendatei
  und `rename` abgelegt. So stören sich auch gleichzeitige Builds desselben Tools nicht (Test
  `builds_tools_concurrently_into_a_fresh_cache`).

### Schutzschichten beim Build (ADR-0030)

Der Build führt Code aus, der von einem Modell stammen kann. Deshalb gibt es vier unabhängige
Schichten:

1. **Codeprüfung** (`check_code`, F13.15): Der Code wird mit `proc_macro2` in Token zerlegt; abgelehnt
   werden `include!`, `include_str!`, `include_bytes!`, `env!`, `option_env!`, die Schlüsselwörter
   `mod`, `extern`, `unsafe` und jedes Attribut (`#[…]`) – auch verschachtelte.
2. **Abgeschotteter cargo-Aufruf:** `env_clear()`, nur `PATH`, `HOME`, `CARGO_HOME`, `RUSTUP_HOME`,
   `RUSTUP_TOOLCHAIN` werden durchgereicht; `--offline`.
3. **Zeitlimit:** `with_timeout(Duration)`, Standard `DEFAULT_BUILD_TIMEOUT` = 300 s. cargo läuft in
   einer eigenen Prozessgruppe, die bei Überschreitung vollständig beendet wird (`BuildError::Timeout`).
4. **Optionaler Wrapper:** `with_wrapper(vec!["bwrap".into(), …])` stellt einen Befehl vor cargo
   (z. B. `bwrap …` oder `docker run --network none …`). In der CLI: `--build-wrapper`, je Teil einmal
   angegeben. Für Dienste mit von einem LLM erzeugten Specs empfohlen.

Fehlt die Toolchain, erhältst du `BuildError::ToolchainMissing` mit einem Hinweis. Für die Tests muss das
Target installiert sein: `rustup target add wasm32-unknown-unknown` (siehe
[Kapitel 2](02-entwicklungsumgebung.md)).

## 4.5 Tool-ABI v1 (ADR-0029)

Die **ABI** (Application Binary Interface) legt fest, wie Host und WASM-Modul Daten austauschen.
Version 1 ist bewusst minimal: ein **Core-WASM-Modul** für `wasm32-unknown-unknown` **ohne Importe**.

| Export | Signatur | Bedeutung |
|---|---|---|
| `memory` | – | der lineare Speicher des Moduls |
| `gw_alloc` | `(len: i32) -> i32` | reserviert `len` Bytes für die Eingabe, gibt den Zeiger zurück |
| `gw_call` | `(ptr: i32, len: i32) -> i64` | führt das Tool aus; Ergebnis `(ptr << 32) \| len` |

Ablauf eines Aufrufs: Der Host serialisiert die Argumente als UTF-8-JSON → `gw_alloc(len)` → schreibt die
Bytes in den Speicher → `gw_call(ptr, len)` → liest an der zurückgegebenen Stelle ein JSON
`{"ok": "<Text für das LLM>"}` oder `{"err": "<Fehler>"}`.

Weil es keine Importe gibt, hat Tool-Code **kein Dateisystem, kein Netzwerk, keine Uhr und keinen
Zufall** – by construction. Tools mit Fähigkeiten (z. B. HTTP) bräuchten eine ABI v2 mit
WASI-Komponenten; der Port `ToolRuntime` bliebe derselbe.

Ein minimales Modul nach ABI v1, direkt als WAT (WASM-Textformat) geschrieben, aus
`crates/adapters/ahornblatt-sandbox/tests/abi.rs`:

```wat
(module
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"ok\":\"pong\"}")
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 2048))
  (func (export "gw_call") (param i32 i32) (result i64)
    (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const 13))))
```

## 4.6 Die Sandbox: `SandboxRuntime`

`ahornblatt-sandbox` implementiert `ToolRuntime` mit wasmtime:

- `instantiate` kompiliert das Modul und **weist jedes Modul mit Importen ab**
  (`tool '…' imports … – tool ABI v1 allows no imports (ADR-0029)`).
- Jeder Aufruf läuft in einer **frischen Instanz**; zwischen Aufrufen bleibt nichts erhalten.
- **Limits** (`Limits { fuel, max_memory_bytes }`): Standard 100.000.000 Fuel (Rechenbudget) und
  64 MiB Speicher. Ist das Fuel aufgebraucht, meldet das Tool `the tool's compute budget is
  exhausted (fuel limit) – probably an endless loop` – als normalen Tool-Fehler, also als Text für das
  Modell.

```rust
// crates/adapters/ahornblatt-sandbox/tests/abi.rs
let runtime = SandboxRuntime::with_limits(Limits { fuel: 100_000, ..Limits::default() }).unwrap();
let tool = runtime.instantiate(&artifact("loop", ENDLESS), descriptor("loop")).unwrap();

let error = block_on(tool.call_json(json!({}))).unwrap_err();
assert!(error.to_string().contains("compute budget"));
```

**Limits eines Pakets (ADR-0124).** `ToolRuntime::instantiate_limited(artifact, descriptor,
&ToolLimits)` lädt ein Tool, dessen Paket Limits verlangt (`memory_mib`, `fuel`, `time_ms` in
`ahornblatt-tools.json`); die Standardimplementierung ignoriert sie, `SandboxRuntime` wendet
`Limits::stricter` an – pro Limit gilt das kleinere von Host und Paket, ein Paket kann sie also nur senken.
`Limits.time` (Standard `None`) ist ein Wanduhr-Limit pro Aufruf, aufgebaut auf der Epoch-Unterbrechung
von wasmtime: Die Engine wird mit `epoch_interruption(true)` erzeugt, jeder Store bekommt eine Frist
(ohne Zeitlimit weit entfernt), und das erste zeitbegrenzte Tool startet pro Engine einen Ticker-Thread, der
die Epoch alle 5 ms weiterschaltet und mit der Engine endet (`EngineWeak`). Eine abgelaufene Frist
bricht mit `Trap::Interrupt` ab (`ran longer than its time limit (N ms)`). Der Interpreter lädt Paket-Tools
mit `instantiate_limited` und `ResolvedTool.limits`; der Generator erzeugt für Paket-Tools mit Limits
`runtime.instantiate_limited(…, &ahornblatt_tools::ToolLimits { … })` (`generate_lib_limited`) und lässt den
übrigen erzeugten Code unverändert.

Hinweis: Die Sandbox führt den Aufruf synchron aus; das Future ist bei der Rückgabe bereits fertig.
`ahornblatt-sandbox` hat eine eigene `rust-version` 1.97, weil wasmtime sie verlangt (der Rest des
Workspace bleibt bei 1.85).

## 4.7 Tools von außen

Alles, was nicht aus Spec-Code gebaut wird, kommt von außen als fertiges `DynTool` und wird mit
`Interpreter::with_tools(Vec<Arc<dyn DynTool>>)` übergeben. Davon wird nur angeboten, was die Spec
deklariert – `AgentSpec::external_tools()` listet sie auf (MCP-Tools einschließlich Ressourcen-Tools, das
Suchtool aus `knowledge`, Speicher-Tools, `agent_tools`, `builtin_tools`). Fehlt eines, scheitert das Laden mit
`InterpreterError::MissingExternalTool`.

### Ein Namensraum, eine Tabelle der eingebauten Gruppen (ADR-0117)

Alle Tools eines Agenten teilen sich einen Namensraum (ADR-0025). `ahornblatt-spec-model` listet ihn auf:
`AgentSpec::tool_namespace()` liefert einen `ToolNamespace` mit je einem `ToolEntry { name, origin,
pointer }` pro Tool – `ToolOrigin` ist `Own`, `Mcp`, `McpResource`, `Knowledge`, `Memory`,
`Builtin`, `Skill`, `SubAgent`, `Package`, `SelfBuild` oder `CodePiece`, `pointer` ist der JSON-Zeiger auf
die deklarierende Stelle – in Deklarationsreihenfolge. Abfragen: `entries()`, `names()`, `is_taken`,
`names_except_origin`, `names_except_pointer` und `duplicates()` (jeder Name, den ein früherer Eintrag
schon hat, als `ToolCollision { later, earlier }`). Code-Teile brauchen die Graph-Kataloge, deshalb fügt der
Aufrufer sie mit `push` hinzu (die Spec-Prüfungen tun das); Pakete ohne `tools` haben ihre Namen erst nach dem
Auflösen und bleiben eine Prüfung zur Auflösungszeit. `external_tools()` ist der Namensraum, gefiltert auf die
externen Ursprünge.

Alles, was fragt „ist dieser Name belegt“, nutzt ihn: Die Spec-Prüfungen rufen eine Regel
(`Rules::check_tool_collisions`) auf, die `DuplicateToolName { name, other_origin, other_pointer }` bei der
späteren Deklaration meldet; `tools_of` in `ahornblatt-toolpkg` nimmt die Namen aller Nicht-Paket-Tools daraus,
ebenso das Tool-Verzeichnis von `provisioning` (`tools_dir::taken_names`). Eine neue Tool-Quelle ist ein neuer
`ToolOrigin` und ein Block in `ToolNamespace::of`.

Die eingebauten Tool-Gruppen stehen in einer Tabelle, `BUILTIN_GROUPS`: je `BuiltinGroup` eine
`BuiltinGroupInfo { group, tools, section, needs_root }`. Die Spec-Prüfungen (bekannte Tools, benötigter
Abschnitt, `root`), der Host (`builtin::build` läuft über `BuiltinToolsSpec::groups()` und behandelt jede Gruppe)
und der Generator lesen sie. Cargo-Features gehören nicht zur Tabelle (ADR-0016): Der Generator hält seine
eigene Zuordnung `group_feature`, der Host seine `cfg`-gesteuerten Builder; beide sind vollständig über
`BuiltinGroup` definiert. Eine neue Gruppe ist eine Zeile, eine Variante von `BuiltinGroup`, ein Zweig in
`build` des Hosts und ein Zweig in `group_feature` des Generators; der Compiler findet die Stellen.

`ahornblatt::provisioning` stellt sie bereit (ADR-0050, ADR-0114) – für den Loader, die CLI, den Server und
erzeugte Crates gleichermaßen: `ProvisionedAgent::new(&spec, base_dir, options)` startet die MCP-Server,
indiziert das Wissen, öffnet den Speicher, baut die eingebauten Gruppen und die Skills und fragt den
Lieferanten nach den Sub-Agenten; `agent.tools_for(user)` liefert die daraus entstehenden Tools (siehe
[Provisioning](03-rust-api.md#provisioning-alles-was-ein-lauf-braucht)). Die Konstruktoren je Art, die
dahinterstehen, sind private Bausteine des Hosts.

**MCP** (`ahornblatt-mcp`, ADR-0036/0051): `McpClient::spawn(command, args)` startet einen Server als
Prozess (stdio), `McpClient::connect_http(url, headers)` verbindet sich über Streamable HTTP und
`McpClient::connect_sse(url, headers)` über den älteren HTTP+SSE-Transport (ADR-0112).
`Arc<McpClient>::tools()` liefert alle Server-Tools als `DynTool`, `resource_tools(prefix)` die beiden Tools
`<prefix>_list_resources` und `<prefix>_read_resource`. Das Provisioning nimmt nur die Tools, die in der Spec
deklariert sind; der Server lebt so lange wie seine Tools.

```rust
// based on crates/adapters/ahornblatt-mcp/tests/stdio.rs
let client = McpClient::spawn("python3", &[script.to_str().unwrap().to_owned()]).await.unwrap();
assert_eq!(client.call_tool("upper", json!({ "text": "hello" })).await.unwrap(), "HELLO");
```

**Eingebaute Tools** (`ahornblatt-builtin-tools`, ADR-0046): `FileTools::new(root)?.tools(names)`
liefert `read_file`, `list_directory`, `write_file`, `edit_file`, `search_files`, die nur unterhalb der Wurzel
arbeiten. `UserTools::new(io).tools(names)` liefert `say_to_user` und `ask_user` über den Port `UserIo`
(`say`, `ask`); `ConsoleUserIo` nutzt stderr und stdin. Eigene Oberflächen (Web, Chat) implementieren
`UserIo` und reichen es über `AgentLoader::with_user_io` durch.

**Sub-Agenten** (`agent_tools`, ADR-0040/0055): Ein lokaler Sub-Agent wird mit
`Arc<InterpretedAgent>::into_tool(name, description)` zu einem Tool, ein entfernter über A2A mit
`Arc<A2aClient>::tool(name, description)`. Welche Sub-Agenten es gibt, entscheidet der vorbereitete Agentenbaum
([Abschnitt 4.12](#412-der-vorbereitete-agentenbaum-adr-0115)); `AgentLoader` in
`crates/apps/ahornblatt-host/src/loader.rs` lädt jeden seiner Knoten einmal; Details zu A2A in
[Kapitel 8](08-server-und-protokolle.md).

## 4.8 Tools zur Laufzeit: Tool-Verzeichnis und selbst erzeugte Tools

### `ToolsDir` (ADR-0074)

Ein **Tool-Verzeichnis** (`tools_dir` in der Spec) wird vor jedem Lauf neu eingelesen. `ToolsDir::load`
liest alle `*.json`-Dateien (nicht rekursiv, sortiert), löst `code_file` auf, prüft den Namen in snake_case,
baut mit dem `ToolBuilder` (Cache!) und instanziiert in der Sandbox. Unbrauchbare Dateien beenden nichts;
sie landen mit einem Grund in `skipped`:

```rust
// based on crates/apps/ahornblatt-host/tests/tools_dir.rs (abridged)
let tools = ToolsDir::new(&dir, ToolBuilder::new(cache), vec!["add".to_owned()]).unwrap();

let loaded = tools.load().await;   // LoadedTools { tools, skipped }

let names: Vec<&str> = loaded.tools.iter().map(|tool| tool.name()).collect();
assert_eq!(names, ["upper"]);      // broken.json, taken.json and a file with invalid JSON → skipped
```

Der dritte Parameter (`taken`) enthält Namen, die das Verzeichnis nicht überschreiben darf – die CLI übergibt
die Spec-Tools und `external_tools()`. Die geladenen Tools gelten nur für diesen einen Lauf, über
`RunExtras.tools`. Wichtig: `ToolsDir` lädt die **CLI** (und über `ServiceOptions.run_tools` der Server),
nicht `AgentLoader::load`. Nutzt du die Bibliothek direkt, rufst du `ToolsDir::load` selbst auf und übergibst
das Ergebnis in `RunExtras`.

### Selbst erzeugte Tools (ADR-0075)

Mit `self_tools` in der Spec bekommt der Agent das Tool `create_tool { name, description, args,
code }`. So greifen die Teile ineinander:

```mermaid
sequenceDiagram
  participant LLM
  participant Ctx as AgentContext
  participant CT as CreateTool (Interpreter)
  participant F as ToolFactory
  participant S as ToolShelf
  LLM->>Ctx: create_tool{name, code, ...}
  Ctx->>Ctx: Interceptors + ApprovalGate (confirm)
  Ctx->>CT: call_json
  CT->>CT: snake_case? name free? max_tools? max_code_bytes?
  CT->>F: create(NewTool)
  F-->>CT: Arc#lt;dyn DynTool#gt; or error text
  CT->>S: put_made(tool, NewTool)
  CT-->>LLM: "Tool 'x' is available from now on."
  LLM->>Ctx: x{...}  (offered from the next request on)
```

- `CreateTool` (`crates/domain/ahornblatt-interpreter/src/self_tools.rs`) prüft die Argumente und legt das
  Ergebnis der Factory auf das `ToolShelf` des Laufs. Jeder Lauf bekommt ein frisches Regal
  (`Interpreter::equip`). Schreibt das Modell statt nur des Rumpfs die ganze Funktion `fn tool(...)`, hängt
  `as_body` den Aufruf `tool(args)` an.
- `BuildingToolFactory` (`crates/apps/ahornblatt-host/src/self_tools.rs`) ist die echte Factory: bauen mit
  `ToolBuilder` in `tokio::task::spawn_blocking`, Instanz in der Sandbox; mit `with_save_dir(dir)`
  schreibt sie `<name>.json` und `<name>.rs` in das Tool-Verzeichnis. Dafür braucht sie also eine
  tokio-Laufzeit.
- Ohne Factory weist der Interpreter eine Spec mit `self_tools` ab (`MissingToolFactory`).

Für Tests ohne Compiler genügt eine Fake-Factory
(`crates/domain/ahornblatt-interpreter/tests/self_tools.rs`):

```rust
struct FakeFactory;

impl ToolFactory for FakeFactory {
    fn create(&self, tool: NewTool) -> BoxFuture<'_, Result<Arc<dyn DynTool>, String>> {
        Box::pin(async move { Ok(Arc::new(Echo(tool)) as Arc<dyn DynTool>) })
    }
}

let agent = Interpreter::new(executor)
    .with_tool_factory(Arc::new(FakeFactory))
    .load(&spec)?;
```

Die echte Factory meldet Compiler-Fehler als Text mit Position, z. B.
`tool '…' does not compile:` gefolgt von `line 1, column 14: error: …` (Test `builds_working_code_and_reports_compile_errors_as_text` in
`crates/apps/ahornblatt-host/tests/self_tools.rs`). Wo Bauen erlaubt ist (`enabled`, `self_tools` je Teilgraph),
beschreibt das [Nutzerhandbuch, Kapitel 10](../handbuch/10-selbst-gebaute-tools.md).

## 4.9 Freigaben: `ApprovalGate`

Manche Tools sollen nur nach Zustimmung laufen (ADR-0061). Der Mechanismus besteht aus drei Teilen:

1. `Interpreter::with_tool_approval(["upper"])` (oder `AgentLoader::with_tool_approval`) lässt Tools eine
   Freigabe verlangen. Bei `self_tools.confirm` (Standard) wird `create_tool` automatisch ergänzt.
2. Der Interpreter installiert dann in jedem Lauf ein internes `ApprovalGate` – einen
   `Interceptor`, dessen `approve_tool_call` den **Freigeber** des Laufs fragt. Ohne Freigeber lehnt es ab:
   `tool 'upper' needs an approval that nobody can give here`.
3. Den Freigeber (`ToolApprover`) übergibst du je Lauf in `RunExtras.approver`:

```rust
// based on crates/domain/ahornblatt-interpreter/tests/tool_approval.rs (abridged)
let approver: ToolApprover = Arc::new(move |call| {
    let decision = if call.args["text"] == "hello" {
        ToolDecision::Proceed
    } else {
        ToolDecision::Deny("approval denied".into())
    };
    Box::pin(async move { decision })
});

let output = agent
    .run_with(json!("Say it out loud"), RunExtras { approver: Some(approver), ..RunExtras::default() })
    .await?;
```

`ToolApprover` ist `Arc<dyn Fn(&ToolCall) -> BoxFuture<'static, ToolDecision> + Send + Sync>` – der
Freigeber darf also warten, zum Beispiel auf einen Menschen. Eine Ablehnung (`Deny(text)`) geht als
Tool-Ergebnis an das Modell. Reihenfolge in `execute_tool`: zuerst alle `before_tool_call`, dann alle
`approve_tool_call`; das erste `Deny` gewinnt. Die CLI fragt auf der Konsole (`console_approver`), der
Server über SSE ([Kapitel 8](08-server-und-protokolle.md)). Sub-Agenten, die `AgentLoader` lädt, haben keinen
Freigeber und lehnen daher Tools ab, die eine Freigabe verlangen.

## 4.10 Tool-Pakete aus Registries (ADR-0107)

Ein Tool-Paket ist eine Menge fertig gebauter Tools, die über eine OCI-Registry verteilt werden. Drei Crates
teilen sich die Arbeit entlang der Schichtregeln:

- `ahornblatt-tools` (Domäne) hat das **Format**: `PackageManifest` ist `ahornblatt-tools.json` (Formatversion,
  Name, Version, `abi: 1`, je Tool-Name Beschreibung, `args` und der Dateiname seines Moduls). `from_json`
  prüft (`PackageError`: unbekannte Formatversion oder ABI, keine Tools, Namen, Modulnamen, die keine einfachen
  Dateinamen sind). `ResolvedTool` ist das, was der Rest des Systems bekommt: Definition plus geprüftes
  `ToolArtifact`.
- `ahornblatt-spec` (Domäne) hat `tool_packages` (`ToolPackageSpec`) und die Referenzsyntax
  (`OciReference::parse`). Die Prüfung braucht nie das Netzwerk.
- `ahornblatt-oci` (Adapter) ist der allgemeine OCI-Client (Registry-Zugriff, Zugangsdaten, Image-Layout);
  `ahornblatt-toolpkg` (Adapter) ergänzt darauf Paketformat, Cache, Lockfile und Auflösung. `ahornblatt-git`
  (Adapter) ist der gemeinsame libgit2-Adapter (eigener Smart-HTTP-Transport mit Token-Authentifizierung,
  `fetch_files`: ein Commit in ein temporäres Bare-Repository, Dateien aus dessen Baum gelesen);
  `ahornblatt-toolpkg` und `ahornblatt-tools-git` bauen darauf auf.

```mermaid
flowchart LR
  registry["registry<br/>manifest + blobs"]
  cache["cache<br/>packages/sha256-&lt;hex&gt;/<br/>manifest.json, blobs/&lt;hex&gt;"]
  resolver["spec run / generate:<br/>PackageResolver::resolve<br/>lockfile ahornblatt.lock"]
  resolved["Vec&lt;ResolvedTool&gt;"]
  interp["Interpreter::with_package_tools"]
  gen["GenerateOptions::package_tools"]
  registry -->|verify| cache --> resolver --> resolved
  resolved --> interp
  resolved --> gen
```

**Paket als OCI-Artefakt:** Manifest mit `artifactType` `application/vnd.ahornblatt.tools.v1`, Config-Blob = das
Paket-JSON (`…tools.config.v1+json`), je Modul eine Schicht (`…tools.module.v1+wasm`, Annotation
`org.opencontainers.image.title` = Dateiname), optional eine Quellschicht (`…tools.source.v1.tar+gzip`). OCI-Image-
Manifeste und (veraltete) Artefakt-Manifeste werden akzeptiert.

**Client:** `RegistryClient` ist ein eigener kleiner Client auf reqwest (etwa 350 Zeilen) statt des Crates
`oci-client`. Die Entscheidung (Stufe 1, ADR-0107): `oci-client` 0.18 lässt sich zwar gegen reqwest 0.13
bauen, bringt aber eine zweite Hauptversion von `sha2`, `oci-spec`, `chrono`, `olpc-cjson` und mehr mit, und wir
brauchen genaue Kontrolle darüber, was eine vertrauenswürdige Antwort ist (Digest-Prüfung, Medientypen,
Token-Ablauf, Klartext-HTTP nur für lokale Registries). Der Client macht `GET /v2/<repo>/manifests/<ref>` und
`GET /v2/<repo>/blobs/<digest>`; bei `401` folgt er `WWW-Authenticate: Bearer realm=…,service=…,
scope=…` zum Token-Endpunkt (anonym oder mit den Basis-Zugangsdaten aus `AHORNBLATT_REGISTRY_AUTH` oder der
Docker-Konfiguration), behält das Token und wiederholt die Anfrage einmal; ein bloßes Bearer-Token in den
Zugangsdaten wird direkt gesendet. Jedes Manifest und jedes Blob wird vor der Verwendung gegen seinen Digest
(und den Header `Docker-Content-Digest`) geprüft.

**Cache und Lock:** `PackageCache` legt Manifest und Blobs unter
`<Tool-Cache>/packages/sha256-<hex>/` ab, atomar geschrieben (temporärer Ordner, `rename`), und prüft beim
Laden alles erneut; ein beschädigter Eintrag ist ein Fehler. `PackageResolver::resolve` sucht jede
`oci`-Referenz *so wie geschrieben* in `ahornblatt.lock` nach: Ein gesperrter Eintrag wird über seinen Digest
geholt (aus dem Cache ohne jede Anfrage), ein fehlender wird über die Registry aufgelöst und eingetragen,
Einträge, die nicht mehr in der Spec stehen, fallen weg. `with_locked(true)` macht jede Änderung zu einem
Fehler, bevor eine Anfrage gestellt wird. Die Modul-Hashes im Lock werden bei jeder Auflösung mit dem Paket
verglichen.

**Verdrahtung:** `ahornblatt::packages::resolve_tools` ist der eine Einstiegspunkt (die Fassade hat das
Cargo-Feature `packages`). `AgentLoader` ruft ihn einmal je Laden auf, `spec build` und `spec generate` rufen ihn in
der CLI auf. Der Interpreter instanziiert die Tools über die Tool-Runtime wie Spec-Tools, bietet aber *alle*
davon an (sie gehören nicht zu `external_tools()`, weil die Namen eines Pakets ohne `tools` erst nach der
Auflösung bekannt sind). Der Generator bekommt die Tools in `GenerateOptions::package_tools` und arbeitet mit
einer Kopie der Spec, in der sie Tools ohne Code sind; so bettet das Crate sie ein (`include_bytes!`) und kennt
keine Registry; der Image-Build bleibt offline.

**Zugangsdaten:** `RegistryAuth::credential(registry)` ist asynchron und kann fehlschlagen und wird nur aufgerufen,
wenn eine `401`-Herausforderung kommt (oder bei einem statischen Bearer-Token). Quellen in dieser Reihenfolge:
`AHORNBLATT_REGISTRY_AUTH`, dann `DockerConfig` (`docker.rs`; `RegistryAuth::from_env` lädt
`default_config_path()`, also `$DOCKER_CONFIG/config.json` oder `~/.docker/config.json`):
`credHelpers.<registry>`, `credsStore`, dann `auths` (`auth` als Base64, `identitytoken`).
Registry-Namen werden wie bei Docker normalisiert (`docker.io` ↔ `https://index.docker.io/v1/`). Ein Helfer ist
`docker-credential-<name> get` mit der Registry auf stdin, gesucht im `PATH` (ein Parameter von
`RegistryAuth::with_docker_config(path, helper_dirs)`, damit Tests die Prozessumgebung nie anfassen), mit einem
Timeout von 20 s und auf einem blockierenden Thread; seine Ausgabe wird geparst und nie in einen Fehler
geschrieben. Tests nutzen eine temporäre Konfiguration und ein gefälschtes Helferskript in einem temporären
Ordner.

**Packen und Hochladen:** `ahornblatt_toolpkg::setup::pack_folder` (als `ahornblatt::packages::pack_folder` wieder
exportiert) liest `ahornblatt-tools.json` (`PackageManifest::from_source_json`) und `src/<tool>.rs`, baut jedes
Tool mit `ToolBuilder` und übergibt Manifest, Module und die optionale Quellschicht an `PackedPackage::new` in
`ahornblatt-toolpkg`. `PackedPackage` hält die Manifest-Bytes, deren Digest und die Blobs nach Digest;
`write_layout` und `read_layout` (Digests geprüft) bilden es auf ein OCI-Image-Layout-Verzeichnis ab. Die
Quellschicht kommt von `source_archive`: ein ustar-Archiv mit festem mtime, uid und gid in einem gzip-Strom aus gespeicherten

Deflate-Blöcken, von Hand geschrieben (ohne `tar`/`flate2`), damit derselbe Ordner dieselben Digests ergibt.
`RegistryClient::push` (in `ahornblatt-oci`, nimmt das `OciImage`, auf das `PackedPackage` zeigt) sendet `HEAD` je Blob, `POST` mit Single-Request-Upload und `PUT ?digest=` sowie den Manifest-`PUT` (Scope `repository:<repo>:push,pull`) und lehnt einen Upload-`Location` auf einem anderen Host ab. `TestRegistry` implementiert diese Endpunkte mit optionaler Token-Herausforderung; das Beispiel `serve_empty_registry` (ein Beispiel von `ahornblatt-oci`) bietet für Live-Prüfungen eine leere an.

**Testen:** `ahornblatt_toolpkg::testing::TestRegistry` (Feature `test-registry`, das an `ahornblatt-oci` weiterreicht; es umhüllt `ahornblatt_oci::testing::TestRegistry`) ist eine Registry im Speicher auf 127.0.0.1 mit der oben genannten Teilmenge der API, optionaler Token-Herausforderung und `TestPackage` zum Ablegen von Paketen; `PONG_MODULE` ist ein winziges WAT-Modul nach ABI v1, das die Sandbox als Modul akzeptiert. Die CLI-Tests (`crates/apps/ahornblatt-cli/tests/tool_packages.rs`) durchlaufen den ganzen Weg von außen gegen sie.

### Git-Quellen (ADR-0107, Stufe 3)

Ein Eintrag `{ "git", "path"?, "rev" | "tag" | "branch" }` ist eine `GitSource` (`ahornblatt-spec-model`, `GitSource::from_entry`; `lock_key()` ist der Schlüssel `git+<url>[//<path>]@<rev | tag:<t> | branch:<b>>`). `PackageResolver::with_git(token, builder)` schaltet sie ein. Auflösung eines Eintrags:

1. Der Commit ist aus dem Lock bekannt oder aus einem vollständigen 40-stelligen `rev`: Nachschlagen von `<cache>/packages/git-<commit>[-<16 Hex von sha256(path)>]/` (dasselbe geprüfte Format wie ein OCI-Eintrag, `PackageCache::load_git`); ein Treffer braucht weder Netzwerk noch Toolchain.
2. Sonst holt `ahornblatt_git::fetch_files` den Commit (zuerst flach, dann die Spitzen von Branch und Tag) in ein temporäres Bare-Repository und liefert die Commit-ID und die Dateien `ahornblatt-tools.json` und `src/**` des Ordners.
3. `pack_sources` (gemeinsam mit `tools pack`) baut jedes Modul aus den Quellen über den Trait `ModuleBuilder`, den der Host mit `ToolBuilder` implementiert (Adapter hängen nicht voneinander ab); das Ergebnis wird im Cache abgelegt und in `Lockfile.git` eingetragen (`LockedGit { commit, modules }`). Modul-Hashes werden bei jeder Auflösung mit dem Lock verglichen.

Vorgefertigte `.wasm`-Dateien im Ordner werden ignoriert: Neubauten sind über Toolchains hinweg nicht bitgleich, deshalb werden nur die Quellen vertraut. Tests nutzen `ahornblatt_git::testing::TestGitServer` (Smart-HTTP-upload-pack über ein mit libgit2 gebautes Bare-Repository, Feature `test-git-server`) und eine gefälschte `ModuleBuilder` (`crates/adapters/ahornblatt-toolpkg/tests/git.rs`); den echten Build deckt der langsame Test `crates/apps/ahornblatt-host/tests/git_packages.rs` ab. `tools pull|inspect` akzeptieren eine Git-Referenz (der Lock-Schlüssel, `GitSource::parse_reference`): `PackageResolver::pull_git` ist `git_package` ohne Lockfile, `inspect_git` holt nur den Commit und das Manifest, baut nie und prüft die Signatur (`GitSignatureStatus`) gegen die Signierer der Richtlinie oder `--allowed-signers` (`crates/adapters/ahornblatt-toolpkg/tests/git_inspect.rs`, `crates/apps/ahornblatt-cli/tests/tool_packages_git.rs`). Signierte Commits und Tags: siehe den nächsten Abschnitt.

### Richtlinie und Signaturen (ADR-0107, Stufe 4)

`Policy` (`ahornblatt-toolpkg`) umhüllt die Regeln `ToolPolicy` (`ahornblatt-tools`, reine Auswertung der Tabelle `[tool_packages]`) mit dem geladenen Material: `Policy::load(path)` liest die Richtliniendatei und die Dateien, die sie relativ zu sich nennt (`oci_keys`: PEM-Schlüssel; `git_allowed_signers`: ein `AllowedSigners` aus `ahornblatt-git`); `Policy::new(..)` / `with_git_signers` bauen eine im Code. `PackageResolver::with_policy(policy)` lässt `pull` und `git_package` sie zuerst anwenden, vor Cache, Lockfile oder Netzwerk; der Host lädt sie (`AHORNBLATT_TOOL_POLICY`, sonst `ahornblatt.toml` neben der Spec). Verstöße sind `PackageFetchError::Policy`.

- **OCI:** `ahornblatt-oci::cosign` hat `SigningKey`/`PublicKey` (ECDSA P-256, PEM) und die Cosign-Simple-Signing-Nutzlast (Medientyp der Schicht `application/vnd.dev.cosign.simplesigning.v1+json`, Annotation `dev.cosignproject.cosign/signature`); der Registry-Client liest und schreibt das Signatur-Image unter dem Tag `sha256-<hex>.sig`. `pull` mit `require_signatures` prüft die Signatur für die Identität `registry/repository` und den Manifest-Digest; die Signaturen liegen beim Cache-Eintrag (`signatures.json`), werden zuerst probiert und nachgeholt, wenn sie die Richtlinie nicht erfüllen (nicht unter `--locked` bei einem früher gecachten Eintrag). `PackageResolver::inspect` liefert für `tools inspect` einen `SignatureStatus`.
- **Git:** `ahornblatt-git::sshsig` liest die SSH-Signatur aus dem rohen Commit (Header `gpgsig`) oder Tag-Objekt und prüft sie gegen `AllowedSigners` (`verify_objects`; Namespace `git`, Principals gegen die E-Mail von Committer und Tagger). `fetch_files` liefert die rohen Objekte in `Fetched::objects`. `git_package` prüft sie **vor dem Bauen**, legt sie neben dem Cache-Eintrag ab (`commit.object`, `tag.object`), probiert frische Objekte, dann gespeicherte, und holt sie (nicht unter `--locked`) erneut mit `Wanted::Tag`/`Wanted::Commit`, wobei derselbe Commit verlangt wird.
  Tests: `tests/policy.rs`, `tests/signatures.rs` (OCI, Test-Registry) und `tests/git_signatures.rs` (`ahornblatt_git::testing::TestSigner`, `commit_files_signed`, `tag_signed`) in `crates/adapters/ahornblatt-toolpkg`.

### Das schlanke Programm `ahornblatt-tools` (ADR-0118)

Die Tool-Befehle (`build`, `pack`, `push`, `pull`, `inspect`, `lock`, `keygen`, `validate`, `new`,
`catalog`) liegen im App-Crate `ahornblatt-tools-app` (Bibliothek `ahornblatt_tools_app`, Binärdatei `ahornblatt-tools`);
`ahornblatt tools …` delegiert an dasselbe `ToolsCommand` und `run_tools`, es gibt also nur eine Implementierung.
Damit das Programm frei vom Agenten-Laufzeitsystem bleibt, liegt alles, was die Befehle brauchen, unterhalb des Hosts:

- `ahornblatt-config` enthält den Port `Env`, `RegistryConfig` und die Tabelle `VARIABLES` (die `config` des Hosts
  reicht sie weiter; der Tabellentest im Host prüft sie weiterhin gegen `Config` und die CLI-Referenz);
- `ahornblatt_toolpkg::setup` enthält die Konstruktoren der Resolver, `load_policy`, `lock_path`, die Schlüsselhilfen,
  `pack_folder`, `load_packed` und `push_package*` (`ahornblatt::packages` reicht sie weiter);
- `ahornblatt_toolpkg::tree_lock::lock_tree` sperrt die Tool-Pakete und Git-Skills jedes Knotens eines Agentenbaums
  in einer `ahornblatt.lock`. `AgentTree::resolve` (`ahornblatt-agent-tree`) ruft sie nach seiner Lesephase auf und
  wendet das Ergebnis an (lokalisierte Skill-Ordner); `ahornblatt-tools lock` liest den Baum mit demselben
  `AgentTree::read` und ruft dieselbe Funktion auf. Die eine Prüfung, die es überspringt, ist die Anbieterprüfung
  (`ReadOptions::providers`, `None`: das Programm führt keine Agenten aus); `ahornblatt tools lock` gibt dem Sperrer
  den Baum des Hosts mit den Anbietern, sodass Ausgabe und Lockdatei in beiden Programmen gleich sind (Test
  `ahornblatt-cli/tests/lock_equality.rs`).

`validate <ordner>` (`validate::check_folder`) liest das Manifest wie `pack` und führt `ahornblatt_toolbuild::guest_crate`
auf jedem `src/<tool>.rs` aus (verbotene Konstrukte, F13.15), ohne Toolchain. `xtask check-arch` verbietet
Abhängigkeiten des Programms auf Host, Server, CLI und Fassade; `tests/workspace_architecture.rs` hält seine
Hülle der normalen Abhängigkeiten bei höchstens 75 % der CLI (`arch::normal_dependency_count`; gemessen 61 %,
eine Host-Abhängigkeit läge bei etwa 98 %). Tests: `crates/apps/ahornblatt-tools-app/tests/commands.rs` startet die
Binärdatei für jeden Befehl (die cargo-Builds sind `#[ignore = "slow: …"]`). Images: `docker/tools.Dockerfile`
(Rust slim mit dem WASM-Target, das Programm als Einstiegspunkt), CI-Job in `.github/workflows/images.yml` (nur bei
Tags gepusht, je Architektur auf nativen Runnern; lokal nicht ausgeführt); das Builder-Image enthält das Programm
neben der CLI, und `scripts/build-macos.sh --tools` baut es auf einem Mac.

### Paket-Metadaten und der Tool-Katalog (ADR-0124)

**Metadaten.** `PackageManifest` (ahornblatt-tools) hat optional `description`, `license`, `authors`, `source` und je Tool
`limits` (`ToolLimits`, 0 wird abgelehnt) und `capabilities` (muss unter ABI v1 leer sein:
`PackageError::UnsupportedCapabilities`). Alle werden übersprungen, wenn sie nicht gesetzt sind, sodass ein Manifest
ohne sie wie vorher serialisiert – und gehasht – wird. `ahornblatt_toolpkg::package_annotations(&manifest, &BuildInfo)`
macht daraus OCI-Annotationen (`org.opencontainers.image.title|version|description|licenses|authors|created|source|revision`,
`vnd.ahornblatt.tools.abi|built-with|rustc`); `setup::pack_folder` füllt `BuildInfo` aus `SOURCE_DATE_EPOCH` (sonst der Uhr),
`ToolBuilder::rustc_version()` und `ahornblatt_git::checkout_of(dir)` (Remote `origin` ohne Zugangsdaten, Commit `HEAD`)
und ruft `PackedPackage::with_annotations` auf. `Layout::parse` behält die Annotationen, `Package.annotations`
trägt sie; Pakete ohne Annotationen werden wie bisher geholt.

**Crates des Katalogs.**

| Crate | Schicht | Inhalt |
|---|---|---|
| `ahornblatt-tools::catalog` | Domäne | `CatalogIndex`, `CatalogEntry`, `CatalogTool`, `CatalogSignature`; `upsert`, `remove`, `list`, `search`, `find`, `compare_versions`; keine Ein-/Ausgabe, keine Kryptografie |
| `ahornblatt-oci` | Adapter | `RegistryClient::tags`, `repositories` (`/v2/_catalog`, `None`, wenn nicht angeboten), `push_if` (`If-Match` / `If-None-Match`, `OciError::Conflict` bei `412`); `TestRegistry::honour_conditional_writes`, `offer_catalog`, `interfere_with_next_put` |
| `ahornblatt-toolpkg::catalog` | Adapter | `CatalogStore` (`read`, `update`, `signature`), `catalog_entry`, `is_tool_package`, `entry_verdict`, `catalog_reference` |
| `ahornblatt-tools-app::catalog`, `::new` | App | die Befehle `catalog …`, die Integration von `push`, `new` mit seinen `templates/` |

**Indexformat.** Ein OCI-Image-Manifest mit `artifactType` `application/vnd.ahornblatt.catalog.v1+json`, die leere Config
(`application/vnd.oci.empty.v1+json`, `{}`) und eine Schicht des Artefakttyps mit dem Index-JSON, standardmäßig unter
`<registry>/ahornblatt-catalog:latest`:

```json
{
  "format": 1,
  "updated": "2026-11-16T10:02:11Z",
  "entries": {
    "text-tools@1.2.0": {
      "reference": "registry.example.com/team/text-tools@sha256:5f0c…",
      "name": "text-tools", "version": "1.2.0",
      "description": "Counting and cleaning text",
      "tools": [{ "name": "count_words", "description": "Counts the words of a text",
                  "args": { "type": "object" }, "module": "count_words.wasm",
                  "digest": "sha256:9a2d…", "size": 48211,
                  "limits": { "memory_mib": 16, "time_ms": 500 }, "capabilities": [] }],
      "created": "2026-11-16T09:30:00Z", "source": "https://github.com/acme/text-tools",
      "revision": "4b1e9c…", "license": "Apache-2.0", "authors": ["Ada Lovelace <ada@example.com>"],
      "abi": 1, "built_with": "0.1.0", "rustc": "rustc 1.99.1 (58cf8f9c3 2026-10-13)",
      "signature": { "signed": true, "fingerprints": ["SHA256:Jx3k…"],
                     "signatures": [{ "payload": "{\"critical\":…}", "signature": "MEUCIQ…" }] }
    }
  }
}
```

Einträge sind mit `<name>@<version>` geschlüsselt; die Referenz heftet den Digest fest (Tags werden nicht gespeichert, daher ergeben `sync` über `1.0` und `latest` desselben Manifests einen Eintrag). `catalog_entry` liest Manifest, Config-Blob und Annotationen (Annotationen gewinnen, die Felder des Manifests sind der Ersatz); Modulgrößen kommen aus den Schicht-Deskriptoren, Module werden also nicht heruntergeladen. Der Eintrag speichert die Cosign-Signaturen des Pakets selbst (Nutzlast und Signatur); `fingerprints` sind die Schlüssel des Schreibers, die eine davon prüfen. Ein Leser vertraut dieser Liste nie: `entry_verdict(policy, entry)` wendet die Allowlist des Lesers an und prüft bei `require_signatures` die gespeicherten Signaturen gegen die `oci_keys` des Lesers (Identität `registry/repository`, der Digest des Eintrags). Das Urteil wird bei jedem Lesen berechnet und nie geschrieben.

**Nebenläufigkeit.** `CatalogStore::update(change, present, updated, key)`:

1. Index und den Digest seines Manifests lesen (fehlt: leerer Index, kein Digest);
2. `change` anwenden; meldet es keine Änderung (der Eintrag ist schon da), ohne Schreiben aufhören;
3. beim ersten Schreiben eine Probe: `push_if` mit einem `If-Match`, das kein Manifest hat. `412` = die Registry beachtet Bedingungen. Erfolg = sie ignoriert sie (`Updated::ignores_conditions`; der Befehl gibt `ignores_conditions_note` einmal aus), und die Probe war das Schreiben;
4. sonst `push_if` mit `If-Match: "<digest>"` (oder `If-None-Match: *` für einen neuen Index); ein `412` → von vorn beginnen;
5. das Schreiben prüfen. Beachtende Registry: das Manifest zurücklesen und den Digest vergleichen. Ignorierende Registry: `settle` abwarten (zufällig 300–1000 ms, `with_settle`, Umgebungsvariable `AHORNBLATT_TOOLS_CATALOG_SETTLE_MS` in der App), den Index erneut lesen und `present(&index)` fragen – *unsere Änderung* ist drin (Eintrag mit unserem Digest oder Eintrag verschwunden), nie ein Digest des ganzen Index, da andere etwas hinzufügen können – sonst von vorn beginnen;
6. höchstens `MAX_ATTEMPTS` (5) Runden, dann ein Fehler, der sagt, dass sich der Katalog ständig ändert.

Weil `change` in jeder Runde auf einen frisch gelesenen Index angewandt wird (hinzufügen = Upsert, entfernen = Entfernen, `sync` = die Einträge ersetzen), verliert ein Wiederholungsversuch nie einen Eintrag eines anderen Schreibers, den er gesehen hat. Was auf Registries ohne bedingte Schreibvorgänge bleibt, ist ein Schreiber, der nach unserer Prüfung überschreibt; `catalog sync` repariert das, und Kapitel 15 rät dort zu einem Schreiber zur Zeit. Tests: `ahornblatt-toolpkg/tests/catalog.rs` lässt die Test-Registry den anderen Schreiber kurz vor einer bedingten und kurz nach einer unbedingten `PUT` spielen und prüft die Grenze.

**Signieren.** Mit einem Schlüssel (`--sign-key` oder dem Schlüssel von `push --sign-key`) signiert `update` jeden geschriebenen Index mit `RegistryClient::push_signature` – dieselbe Cosign-Simple-Signing-Signatur wie bei Paketen, unter `sha256-<hex>.sig` im Katalog-Repository. `CatalogStore::signature(digest, keys)` liefert `Valid { fingerprint }`, `Invalid`, `Unsigned` oder `Unchecked`; die lesenden Befehle prüfen sie gegen die `oci_keys` der Richtlinie plus `--key` und verweigern den ganzen Katalog bei `require_signatures`, sofern er nicht gültig ist.

**Wo der Katalog liegt.** `--catalog` (Registry-Host oder vollständige Referenz, `catalog_reference`), sonst `AHORNBLATT_TOOLS_CATALOG` (`RegistryConfig::tools_catalog`), sonst – für `catalog add` und `push` – der Standardkatalog der Registry des Pakets. `push` ergänzt standardmäßig (`--no-catalog`).

**`new`.** `ahornblatt-tools-app/templates/` enthält die Dateien des Gerüsts (`{{name}}`, `{{tool}}`, `{{crate}}` werden ersetzt): das Manifest, das Beispiel-Tool, ein Testcrate (`Cargo.toml.template`, `tests/support/build.rs` verpackt jeden Codekörper in einen Block in `OUT_DIR`, `tests/<tool>.rs` bindet ihn per `include!` als Funktionsrumpf ein), README, `.gitignore` und den Workflow für das Image von `ahornblatt-tools` (das seit ADR-0124 `git` enthält, für `checkout_of` und `SOURCE_DATE_EPOCH` in der CI). Tests: `ahornblatt-tools-app/tests/new.rs` (der langsame packt das Gerüst und führt dessen `cargo test --offline` aus).

## 4.11 Skills (ADR-0103)

`ahornblatt_builtin_tools::SkillLibrary::load(&[SkillRoot { dir, names }])` liest und prüft Skill-Ordner (`SKILL.md` mit Front Matter, eindeutige Namen, 1 MiB je Datei, kein Symlink aus dem Ordner heraus) und bietet `tools()` (`load_skill`, `read_skill_file`, nur lesend) und `prompt_block()`. Der Host (`ahornblatt_host::skills`) macht aus dem Abschnitt `skills` Wurzeln – Git-Quellen über `PackageResolver::resolve_skills` (Lockfile-Abschnitt `skills`, Cache-Eintrag `packages/skills-<commit>…`, Richtlinie und Signaturen wie bei Git-Paketen), erledigt von der Auflösungsphase des Agentenbaums, die sie gegen die Cache-Verzeichnisse tauscht ([Abschnitt 4.12](#412-der-vorbereitete-agentenbaum-adr-0115)) – und das Provisioning ergänzt die Tools. Tools können den Systemprompt über `DynTool::prompt_addition` erweitern; `ToolRegistry::prompt_addition` sammelt die Texte, und der Interpreter sowie der erzeugte Code hängen sie mit `Prompt::extend_system` an. Das Ereignis `skill_loaded` gibt die Tool-Ausführung nach einem erfolgreichen Aufruf von `load_skill` aus.

## 4.12 Der vorbereitete Agentenbaum (ADR-0115)

Eine Spec und die Specs ihrer lokalen Sub-Agenten bilden einen Baum. `ahornblatt-agent-tree` (als `ahornblatt_host::agent_tree` wieder exportiert, das `read` mit den Prüfungen des Hosts ergänzt) ist der einzige Ort, der ihn durchläuft; `spec validate`, `spec build`, `tools lock`, der `AgentLoader` und `spec generate --dockerfile` nutzen ihn alle, sodass sie sich darüber einig sind, was ein Baum ist.

**Lesephase** – `AgentTree::read(file, &ReadOptions)` (`read_spec(spec, base_dir, &options)` für eine Wurzel im Speicher; der Host ruft `agent_tree::read(file)` mit seinem `read_options()` auf): lokal, ohne Netzwerk. Jede Spec wird einmal gelesen (`read_spec`, sodass `code_file` und `tool_files` eingebettet werden) und geprüft; das Ergebnis ist `AgentTree { nodes }`, Knoten 0 die Wurzel. Ein `AgentNode` hat seine `spec`, `file`, den relativen Pfad `relative` (zum Ordner der Wurzel), `children` (`Child::Local { name, node }` oder `Child::Remote { name, url }`) und `companions` (`ahornblatt_generator::companion_paths`, nur Pfade unterhalb des Ordners der Spec). Die Regeln: Ein Knoten wird über seinen kanonischen Pfad identifiziert, eine Unter-Spec unter zwei Eltern ist also ein Knoten (Raute); ein Zyklus ist ein Fehler, der die Kette nennt; eine Unter-Spec, die absolut ist oder außerhalb des Ordners der Wurzel liegt, ist ein Fehler; `Child::Remote` (A2A) ist ein Blatt; die Typen von `agent`-Knoten werden gegen die Signaturen der Kinder geprüft; unbekannte Anbieter und kaputte lokale Skill-Ordner sind Fehler – die Anbieterprüfung ist eine Option (`ReadOptions::providers`: der Host übergibt seine eingebauten Anbieter, `ahornblatt-tools` keine), die Prüfung der Skill-Ordner ist in beiden an. Alle Fehler kommen gemeinsam als `<file>:<pointer>: <message>` (`ReadErrors`). Die Prüfung braucht nie das Netzwerk.

**Auflösungsphase** – `tree.resolve(&ResolveOptions { builder, locked, config, build_code, resolve_root })` (Netzwerk und Lockfile) füllt je Knoten `resolution()`: die Spec mit lokalisierten Git-Skills, die `package_tools`, die gebauten `artifacts` (in den gemeinsamen Cache des Builders) und die aufgelösten `skills`. Es gibt **eine Lockdatei** neben der Wurzel (`tree.lock_path()`) und **eine Richtlinie** (die der Wurzel): Jeder Knoten löst gegen seine Sicht auf die Lockdatei auf (`PackageResolver::resolve_in` / `resolve_skills_in` nehmen den Inhalt der Lockdatei, der Baum führt zusammen und schreibt). Das Schlüsselformat: Die Einträge der Wurzel behalten ihre Schlüssel (eine Lockdatei einer Spec ohne Sub-Agenten bleibt unverändert); die Einträge jedes anderen Knotens sind `<relativer Spec-Pfad>#<key>`, z. B. `agents/writer.json#git+https://host/repo.git//tools@v1`. Einträge, die kein Knoten beansprucht, fallen in die Sicht der Wurzel und gelten unter `--locked` als veraltet. Eine `ahornblatt.lock` neben einer Unter-Spec wird nicht benutzt und erzeugt eine Warnung. Ein Baum ohne Pakete und Git-Skills berührt die Lockdatei nie.

**Aufrufer.** Der Loader (`prepare_tree`) liest und löst auf und baut danach den Agenten von Knoten 0 mit dem Provisioning; der `SubAgentSupplier` jedes Knotens (`TreeSupplier`) liefert dessen `children` aus einer `OnceCell` je Knoten, sodass eine Raute einmal geladen und provisioniert und geteilt wird (ein MCP-Server-Satz, ein Wissensindex). `AgentLoader::supply(spec, base_dir)` (vom erzeugten Code über `for_provisioning` genutzt, das `locked` ist) liest einen Baum aus einer Wurzel im Speicher und löst die Wurzel nicht auf (`resolve_root: false`).

**Kopie in ein Image** – `tree.copy_into(app, builder)`: je Knoten die Begleitdateien und die aufgelösten Git-Skills (`skills-git/<index>`), je Knoten außer der Wurzel sein Spec-Dokument (Code- und Tool-Dateien eingebettet, Git-Skills ersetzt), und in `app/.ahornblatt/tools` die Cache-Einträge der Sub-Agenten: `artifacts/<hash>.wasm`, die gemeinsame `Cargo.lock` (damit `prepare()` nichts zu tun hat), die Datei `toolchain` (steht für `rustc --version` im Cache-Schlüssel, Abschnitt 4.4) und die Paket-Einträge (`packages/…), die ihre Lock-Einträge nennen, zusammen mit `ahornblatt.lock`. Der erzeugte Dienst lädt Sub-Agenten von dort, `--locked`, ohne Netzwerk, Toolchain oder Git. Die Tool-Richtlinie greift zur Zeit des Image-Builds.

Tests: `ahornblatt-agent-tree/tests/` (`read.rs`, `resolve.rs` für Lockdatei, Richtlinie und Rauten, `copy.rs`, `git_skills.rs`), `tests/agent_tree.rs` des Hosts (seine Anbieter- und Skill-Prüfungen, die offline geladene Kopie), `tests/loader.rs` (Raute einmal provisioniert).

## Kernpunkte

- `Tool` ist die typisierte Form, `DynTool` die objektsichere; jedes `Tool` ist automatisch ein `DynTool`. Tool-Fehler werden zu Ergebnistext für das Modell, nicht zu abgebrochenen Läufen.
- `ToolRegistry` hält die Tools, `ToolShelf` die, die erst während des Laufs entstehen; die Sichtbarkeit regeln die Tool-Gültigkeitsbereiche im `AgentContext`.
- Spec-Code wird mit `ToolBuilder` in ein Core-WASM-Modul nach ABI v1 gebaut: Codeprüfung, `prepare()` + offline, Zeitlimit, optionaler Wrapper, inhaltsadressierter Cache.
- `SandboxRuntime` führt Module ohne Importe in frischen Instanzen mit Fuel- und Speicherlimits aus.
- Tool-Pakete aus Registries und Git-Repositories (`tool_packages`) holt oder baut `ahornblatt-toolpkg`, prüft sie per Digest oder Commit (und unter der Tool-Richtlinie per Signatur), legt sie im Cache ab, fixiert sie in `ahornblatt.lock` und übergibt sie dem Interpreter als `ResolvedTool`s.
- Externe Tools (MCP, eingebaut, Sub-Agenten) kommen über `with_tools` herein; angeboten wird nur, was deklariert ist. `ToolsDir` und `BuildingToolFactory` stellen Tools zur Laufzeit bereit.
- Eingebaute Tools sind Adapter hinter dem Provisioning (`ahornblatt::provisioning`): die leichten Tools (Dateien, Schlüssel-Wert, To-do, Denken, Benutzer-E/A) in `ahornblatt-builtin-tools` (Feature `builtin`), das Tool `fetch` in `ahornblatt-tools-web` (Feature `fetch`), das Tool `run_command` in `ahornblatt-tools-command` (Feature `command`, ADR-0099: aus dem leichten Crate herausgehalten, weil es das einzige ist, das Prozesse startet; `tokio::process` mit `process_group(0)`, Ausgabeleser je Strom mit Bytegrenze, `SIGKILL` an die negative pid bei Zeitüberschreitung und nach dem Ende, damit kein Rest die Pipes offen hält; die Umgebung wird `env_clear`t und aus `CommandConfig::env` gefüllt, das der Host aus der Prozessumgebung auflöst; die Freigabe ist nicht Sache des Tools: der Interpreter nimmt `run_command` in die freigabepflichtigen Tools auf, wenn der Shell-Modus der Spec es verlangt (`CommandSpec::needs_approval`), sodass das `ApprovalGate` aus ADR-0061 ohne Freigeber ablehnt, der `console_approver` der CLI auf der Konsole fragt und `/approvals` des Dienstes aus der Ferne fragt), die Git-Tools in `ahornblatt-tools-git` (Feature `git`; auf libgit2 (`git2`, kein `git`-Programm): blockierende Aufrufe in `spawn_blocking` unter einer Sperre je Ordner; `http`/`https`-Remotes laufen über einen eigenen Smart-HTTP-Transport auf reqwest (`git_transport.rs`, einmal je Prozess registriert, Einstellungen je Aufruf in einem Thread-Local), der keiner Weiterleitung folgt – der eigene HTTP-Code von libgit2 stürzt bei manchen Weiterleitungen ab – und das Token nur an den Host der Repository-URL sendet; git2 wird ohne `https` gebaut, also ohne OpenSSL), Jira und Confluence in `ahornblatt-atlassian` (Feature `atlassian`; REST, Ergebnisse `HTTP <status>
<body>`). Eine Spec, die Tools einer Gruppe nutzt, deren Feature nicht einkompiliert ist, wird beim Bauen der Tools abgelehnt (`this build has no git tools (feature `git`)`), und der Generator schaltet die Features ein, die eine Spec für die Fassade eines erzeugten Crates braucht. Zugangsdaten werden beim Bauen der Tools gelesen, sodass eine fehlende schon vor dem Lauf scheitert (ADR-0104).
- Freigaben sind ein Interceptor (`ApprovalGate`) plus ein `ToolApprover` je Lauf.

Weiter mit [Kapitel 5: Erweitern](05-erweitern.md).
