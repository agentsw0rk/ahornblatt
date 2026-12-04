# ADR-0138: Tool packages in ahornblatt studio

- **Status:** Accepted (User, 2026-12-01: decisions Q1-Q6 below)
- **Date:** 2026-12-01
- **Related:** ADR-0107 (tool packages as OCI artifacts, signatures, tool policy), ADR-0115 (lockfile), ADR-0124 (tool catalog), ADR-0126 (studio), ADR-0110 (OpenBao credentials), ADR-0128 and ADR-0131 (harness, deployment setup), ADR-0130 (project repository). Extends the scope of F14.39.

## Context
The core knows tool packages: OCI artifacts with metadata, signatures checked against the workspace's tool policy (`require_signatures`, `oci_keys` in `ahornblatt.toml`), sandbox limits and capabilities, a catalog index in the registry (`<registry>/ahornblatt-catalog:latest`, ADR-0124), a lockfile (ADR-0115) and the commands `ahornblatt-tools new/build/pack/sign/push` and `catalog list/search/show/add/remove/sync`. ahornblatt studio has no view of any of it: tools build when a run starts and the status bar shows the lockfile, nothing more. To use or publish a package, the owner has to leave the studio.

## Decision
A new activity bar view **Tool packages** next to Explorer, Palette and Search, built in three stages. Each stage is usable alone. The view and its API work on a **list of catalogs** but start with exactly one: the catalog of the workspace's registry, i.e. the registry of the deployment setup (ADR-0131), with the catalog reference `<registry>/ahornblatt-catalog:latest` unless the workspace configures another one (ADR-0124).

### Stage 1 - Browse and use
- **List** of the packages in the catalog, with search and filters (signed, allowed by the workspace's tool policy).
- **Only packages that are in the catalog are shown.** Other images of the registry (agents, harnesses, the builder image) are never listed (owner, Q4).
- **Detail:** tools with their argument schema, versions, signature with the verdict of the workspace's tool policy (evaluated when read, never stored, ADR-0124), limits, capabilities, source, licence, build date, size.
- **Used in:** the specs of the workspace that reference the package, with the locked version.
- **Actions:** *Add to spec* (adds the `tool_package` to the open spec and updates the lockfile), *Update to version* (shows the lockfile diff first), and dragging a tool onto the canvas.
- **Unsigned packages** (Q5): visible by default, marked with a warning. The workspace tool policy decides whether they can be used: with `require_signatures` the actions are refused with the policy's reason.

### Stage 2 - Manage
- *Sync catalog* (`catalog sync`).
- *Take out of the catalog* a version (`catalog remove`). The studio **never deletes images from the registry** (Q4); a removed version is only no longer listed.
- View and edit the **workspace tool policy** (trusted keys, `require_signatures`, allowed registries) in `ahornblatt.toml` (`harness_settings`).
- Show the **signature status of the index** and **re-sign** it.

### Stage 3 - Create
- *New tool package* scaffolds like `ahornblatt-tools new`, but into the **project repository** at `tools/<name>/` (Q3), so the tools are visible on GitHub and are published with the project repository's publish flow (ADR-0130). Splitting a package into an own repository (with the CI template of ADR-0124) is a later action.
- Edit the code in the studio editor, with the assistant (ADR-0132).
- *Build & Test* with errors per tool.
- *Pack, Sign, Push* to the workspace registry, then the catalog entry. Push needs registry write access.
- *Make a package from these tools* turns the `tool_files` of a spec (built at run time) into a package. The view itself shows packages only (Q6); `tool_files` do not appear in it.

### Signing
The signing key lives in **OpenBao** (Q2), KV v2, and is never shown. Proposed path:

    kv/ahornblatt/tool-signing/<registry-host>

with the fields `private_key` (cosign-compatible key as written by `ahornblatt-tools keygen`), `public_key` and `fingerprint`. One key per workspace registry (`<registry-host>` is the registry server of the deployment setup, with `/` replaced by `-`). The studio reads the key with its OpenBao token (ADR-0131), keeps it **in memory only** for the duration of one `sign`, never writes it to disk, to history or to a log, and never returns it through the API.

**KV or Transit?** OpenBao Transit would keep the private key inside OpenBao and sign there, which is better. But the packages and the catalog index are signed in cosign format, and Transit signs with its own key types and formats; making that verifiable by the existing readers needs a new signer in the core and a decision on key types. **Decision: KV now**, with the format that exists today, so signing works with no core change and the same key also fits the CI template (secret). **Transit later**, as a second signer behind the same port, once the core can verify its signatures.

**Setup check (new).** Today the deployment setup does not check a tool signing key (`doctor` checks only the SPIRE and OIDC signing keys). The setup gets a check and step **Tool signing key**:
1. Is a key present in OpenBao at the path above?
2. Is its fingerprint among the trusted keys (`oci_keys`) of the workspace tool policy?

The step offers the action **Create signing key**: run keygen, store the private key in OpenBao, add the public key and fingerprint to the policy. A missing key is a warning, not an error: **without a key, Push still works for unsigned packages, but only if the policy allows unsigned ones** (`require_signatures = false`); otherwise Push is refused and the dialog points to the step.

### Credentials
Registry credentials come from the studio secrets (registry server, username, token; ADR-0131) for reading and writing. A user with read-only rights still sees the catalog; Sync, Take out, Push and re-sign are shown disabled with the reason when the registry refuses a write.

### Multiple registries (Q1)
Later (owner: "in the defined workspace first, later several registries that can be included"). The API returns catalogs as a list (id, reference, state), the list view groups by catalog, and the policy (`allowed_registries`) applies per catalog; for now the list has exactly one entry.

## Consequences
- Finding, trusting, adding, updating, creating and publishing a tool package happen in the studio; the lockfile diff is visible before anything changes.
- The catalog stays the only source of the view, so other images in the registry stay invisible, and nothing is deleted from the registry by the studio.
- Tools of the project are in the project repository and so on GitHub, versioned with the specs.
- The studio holds, briefly and in memory, a signing key it reads from OpenBao; whoever controls the studio's OpenBao token can sign packages. The OpenBao policy for the studio's token must allow `kv/data/ahornblatt/tool-signing/*` (read; create for the setup action).
- The setup grows a step; workspaces without a key keep working with unsigned packages if the policy allows them.
- New code: catalog and package endpoints in the studio backend, the view, the policy editor, scaffold into `tools/<name>/`, a signing service with OpenBao KV, the setup check.

## Relation to F14.39
F14.39 (a Catalog side bar view with search, details, lockfile creation, build and pull) is **extended** by this ADR: its scope becomes stages 1-3 above.

## Implementation note: stage 1 (2026-12-01)
- **API:** `GET /workspaces/{id}/tool-packages[?refresh=true]` answers `catalogs: [ … ]` (one entry) with packages grouped by name, per version the tools, metadata, signature facts and the verdict of the workspace's `ahornblatt.toml` (`catalog::entry_verdict`, evaluated at each request), the index signature and `used_in` per package (specs with the locked version); the catalog is read with `CatalogStore` and cached for 60 s. No registry is `400 no_registry`; an unreachable or refusing registry is the `status` of the catalog. `POST /workspaces/{id}/specs/{path}:lock-tool-packages` locks a given spec.
- **Spec edits are client-side**, so the route is not `:add-tool-package`: the frontend builds the new `tool_packages` and lets the backend check them against the policy and compute the lockfile diff (`dry_run`), then writes the lockfile and the spec edit (one undo step). The entries of the other specs of a tree stay in the lockfile.
- **UI:** the detail is an editor tab (room for the argument tables); because it replaces the canvas, a dragged tool is dropped on the tab of a spec. The spec format selects tools per package (`tools`), so a dragged tool imports only that tool.
- Not yet: the Workspace canvas takes no drop; the lockfile is written before the spec is saved.

## Implementation note: stage 2 (2026-12-02)
- **Library:** `CatalogStore::sync`, `remove` and `resign` (`ahornblatt-toolpkg`) are the code of `ahornblatt-tools catalog sync|remove` moved down, so the studio and the command line share it (no shelling out); `setup::generate_key_pair` is the keygen of `ahornblatt-tools keygen` in memory; `Bao::kv_put` writes several fields of a KV v2 secret.
- **API (studio):** `POST /workspaces/{id}/tool-packages:sync` (answers added/updated/removed counts, lines, `signed_by`, a note when the index is unsigned), `POST …/tool-packages/{name}/versions/{version}:remove` (never deletes an image; `404 not_in_catalog`), `POST …/tool-packages:resign`, `GET|PUT …/tool-policy` (trusted keys as files `keys/<fingerprint>.pub` named in `oci_keys`, `require_signatures`; the result must be a valid policy), `GET …/tool-signing-key` and `POST …/tool-signing-key:create|trust`. Without stored registry credentials the writes are `409 no_registry_credentials` (`CatalogView.write_blocked` tells the view in advance), a registry that refuses is `403 registry_read_only`. The catalog cache is dropped after a write.
- **Signing key:** KV v2 `<kv mount>/ahornblatt/tool-signing/<registry host>` as proposed, fields `private_key`, `public_key`, `fingerprint`; read with the stored OpenBao token through the service proxy into memory for one signing call, never returned, logged or written to disk; `create` never replaces a key. The restricted token of `ahornblatt-k8-ops openbao token` has the rules `<kv>/data/ahornblatt/tool-signing/*` (create, read, update) and `<kv>/metadata/ahornblatt/tool-signing/*` (read) – `openbao setup` must run again after the update. The setup step *Tool signing key* sits after the OpenBao token step; a missing key is a warning and does not block the completion of the setup.
- **Fix on the way:** `ToolPolicy::parse` ignores a `[harness]` table (the deployment setup writes one into `ahornblatt.toml`); before, such a workspace had an unreadable tool policy.
- Not yet: the writes are not covered by a per-user permission; Sync cannot name repositories in the UI for registries that do not list theirs (the API takes `repositories`).

## Implementation note: stage 3 (2026-12-02)
- **Where packages live:** in the workspace at `tools/<name>/`, so the editor, search and the assistant see them like any file. They reach GitHub through the **project repository's clone**: the publisher mirrors `tools/<name>/` into `build/tools/<name>/` (without `target/`, `dist/`, `Cargo.lock`, key files), commits it with the message `tools: <name> added|updated|removed` and pushes – one commit per change, after the quiet time of the harness publications, nothing without a project repository that is set up. The workspace's own git (if the folder is a checkout) is not touched.
- **Library:** the scaffold, the folder check, the per-tool diagnosed build (`ModuleBuilder::build_diagnosed`), packing with a given checkout (`pack_folder_with`) and the catalog entry write (`CatalogStore::add_package`) moved from `ahornblatt-tools-app` into `ahornblatt-toolpkg`, so the studio and `ahornblatt-tools` share them (no shelling out).
- **API:** `GET …/tool-packages/local`, `POST …/tool-packages:new`, `…/tool-packages/local/{name}:build`, `…:publish`, `…/tool-packages:from-tools` (see the studio's AGENTS.md).
- **Build & Test:** validate, build every tool with the isolated tool build of the runs, then `cargo test --offline` of the package's test crate (own target folder, 300 s); skipped with the reason when it cannot run (switched off, no cargo, dependencies not available offline). The answer carries the lines; they are not streamed while the build runs.
- **Publish rules:** the version of the tag is the version in the manifest (another one given in the dialog is written into the manifest first); a version that exists with other content is refused (bump it), identical content is not pushed twice; signing uses the key of OpenBao, and without one the package is pushed unsigned only when the workspace policy does not require signatures; the catalog entry is added and the index signed again.
- **Make a package from these tools:** copies the `tool_files` and `tools_dir` tools of a spec into `tools/<name>/`; the originals are never touched. After the package is published the dialog offers the second step: replace those entries of the spec by a `tool_packages` entry (the lockfile is updated through the stage 1 route, one undo step).
- Not yet: live streaming of the build output, running a package's tests in a sandbox (they run natively in the studio's container with its rights – `StudioConfig::with_package_tests(false)` switches them off), deleting a package's versions from the registry, one repository per package.

## Implementation note: the assistant works on packages (2026-12-03)
- **Owner's wish:** the studio assistant makes tool packages end to end except publishing. New assistant and MCP tools `list_tool_packages`, `new_tool_package`, `build_tool_package` run the code of the stage 3 routes (`:new`, `:build`, the list); builds are serialized (one at a time, the route too) and the tool gives up after 10 minutes.
- **Publishing needs the user:** there is no tool that publishes. The assistant has `propose_publish_tool_package {name, version}`, which runs the checks of `:publish` first (no card for something that would be refused), shows an approval card (package, version, registry reference, signed or not) bound to the manifest the user saw, and only on approval runs the `:publish` code (signing rules included). A refusal is the tool's result with "Do not retry". MCP clients do not get the tool: no one could approve there; they publish in the studio.
- The system prompt has a *Tool packages* section (layout, manifest, code contract, tests, workflow, semver); `write_file` may write `tools/<name>/` files, replacing an existing one is approved like any file.
- Not done: the catalog's packages are not part of `list_tool_packages` (they need the registry).

## Open points
- Several registries or catalogs (list already in the API).
- Signing through OpenBao Transit.
- One Git repository per package, with the CI template of ADR-0124, as a move action.
- An SBOM per package (ADR-0124: later, as an OCI referrer) shown in the detail.
- Concurrent catalog writers on registries that ignore `If-Match` (ADR-0124): the studio shows the note and offers Sync to repair.

## Decisions of the owner (2026-12-01)
1. **Registry (Q1):** the registry of the workspace from the setup first; several registries that can be included later.
2. **Signing key (Q2):** OpenBao is enough; asked whether the setup already checks a signing key - it does not (only SPIRE/OIDC keys), so a check is added.
3. **Where tools are made (Q3):** in the project repository (`tools/<name>/`), so that the tools are visible on GitHub.
4. **Deleting (Q4):** only take out of the catalog and show those; the other images must not be visible.
5. **Unsigned packages (Q5):** visible by default, with a warning.
6. **Tools in the spec (Q6):** the view shows packages only, with the action *Make a package from these tools*.
