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
