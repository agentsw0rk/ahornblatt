# {{name}}

Tools for ahornblatt agents, built as WASM and published as a tool package. Scaffolded with
`ahornblatt-tools new {{name}}`.

```text
ahornblatt-tools.json                 name, version, description, license, authors; per tool its
                                    description, argument schema, sandbox limits, capabilities
src/{{tool}}.rs                     the code body of the tool {{tool}}
tests/{{tool}}.rs                   tests of the code body (`cargo test`)
Cargo.toml, tests/support/          only for `cargo test`; ahornblatt ignores them
.github/workflows/ahornblatt-tools.yml  CI: validate, test, pack, and on a tag `v*` sign and push
```

A tool is the body of `fn tool(args: serde_json::Value) -> Result<String, String>`. It runs in
ahornblatt's sandbox: no files, no network (tool ABI v1, so `capabilities` stays empty). `limits`
asks for stricter sandbox limits per tool (`memory_mib`, `fuel`, `time_ms`); the runtime applies
the stricter of these and its own. Add a tool by adding an entry to `tools` and a file
`src/<tool>.rs`. `source` may be set in `ahornblatt-tools.json`; without it, packing takes the
`origin` remote of the git checkout, and the commit as the revision.

## Build and check

You need `ahornblatt-tools` (`cargo install --git https://github.com/agentsw0rk/ahornblatt
ahornblatt-tools-app`, or the image `ghcr.io/agentsw0rk/ahornblatt-tools`) and the Rust toolchain
with the target `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`; the image
has both).

```sh
ahornblatt-tools validate .     # checks ahornblatt-tools.json and src/ without building
cargo test                    # runs tests/
ahornblatt-tools pack .         # builds every tool and writes the OCI image layout to dist/
```

## Publish

```sh
ahornblatt-tools keygen signing          # once: signing.key (keep it secret) and signing.pub
ahornblatt-tools push dist registry.example.com/team/{{name}}:0.1.0 --sign-key signing.key
```

`push` uploads the package, signs it, and adds the version to the tool catalog of the registry
(`registry.example.com/ahornblatt-catalog:latest`; `--catalog` names another one, `--no-catalog`
skips it). Credentials come from `AHORNBLATT_REGISTRY_AUTH` or the Docker configuration. Users of
the registry then find the package with

```sh
ahornblatt-tools catalog list --catalog registry.example.com
ahornblatt-tools catalog show {{name}} --catalog registry.example.com
```

and use it in a spec by its reference, pinned with `ahornblatt tools lock`:

```json
"tool_packages": [{ "oci": "registry.example.com/team/{{name}}:0.1.0" }]
```

## CI

`.github/workflows/ahornblatt-tools.yml` runs in the image `ghcr.io/agentsw0rk/ahornblatt-tools`, so
CI needs no Rust setup. Every push and pull request validates, tests and packs; a tag `v<version>`
(the `version` of `ahornblatt-tools.json`) also pushes, signs and adds the catalog entry. Set in the
repository settings:

- secret `AHORNBLATT_REGISTRY_AUTH`: `{"registry.example.com": "user:token"}` with push rights;
- secret `AHORNBLATT_TOOLS_SIGNING_KEY`: the content of `signing.key`;
- variable `TOOLS_REGISTRY` (e.g. `registry.example.com`) and, if needed, `TOOLS_REPOSITORY`
  (default `<owner>/{{name}}`).
