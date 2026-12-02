# ADR-0139: Rename the project to ahornblatt

- **Status:** Accepted (User, 2026-12-01)
- **Date:** 2026-12-01
- **Related:** ADR-0012 (project name), ADR-0016 (layers), ADR-0118, ADR-0120, ADR-0126 (programs), ADR-0131 (deployment setup), ADR-0137 (studio in Kubernetes), ADR-0138 (tool packages).

## Context
The name grauwolf is associated with the Turkish far-right "Grey Wolves" (Graue Woelfe). This was pointed out publicly. The owner decided to rename the project.

Candidates, considered briefly: awolf, ahorn, vulpes, packwise, rudel (rejected: the Nazi pilot Hans-Ulrich Rudel), fennek (rejected: a military vehicle). Chosen: **ahornblatt** (German "maple leaf"). It has no political meaning, the name is free on crates.io, and no GitHub repository of that name exists.

## Decision
The project is renamed to **ahornblatt**. There is **no transition**: the old names are removed and are not read anymore (there are no users yet).

### Names
- Project name always lowercase: `ahornblatt` (also at the start of a sentence).
- Programs: `ahornblatt`, `ahornblatt-tools`, `ahornblatt-k8-ops`, `ahornblatt-studio`. The main CLI gets the short alias `ab` as a second binary name.
- Crates `ahornblatt-*` (Rust identifiers `ahornblatt_*`).
- Environment variables `AHORNBLATT_*`.
- Config file `ahornblatt.toml`, lockfile `ahornblatt.lock`, workspace folder `.ahornblatt`.
- Kubernetes annotations and labels `ahornblatt.io/...`; object and namespace names `grauwolf-*` become `ahornblatt-*` (e.g. `ahornblatt-studio`, `ahornblatt-builds`, ConfigMaps `ahornblatt-callers` and `ahornblatt-users`, NetworkPolicies `ahornblatt-egress` ...).
- Images `ghcr.io/agentsw0rk/ahornblatt`, `ahornblatt-tools`, `ahornblatt-builder`.
- Repositories renamed on GitHub: `agentsw0rk/grauwolf` to `agentsw0rk/ahornblatt`, `agentsw0rk/grauwolf-studio` to `agentsw0rk/ahornblatt-studio`. GitHub redirects the old URLs.
- Website `ahornblatt.agentswork.de`.
- New maple-leaf logo; slogan e.g. "Every leaf verified." (final wording open).

### History
Older ADRs and release notes are rewritten to the new name. The only places that keep the old name are a short "formerly grauwolf" note in the README and this ADR.

### Order of work
1. Code and crates.
2. Config files, environment variables and annotations.
3. Images, CI, scripts.
4. Docs, website, logo.
5. Repository rename, domain, release **0.2.0**, the first ahornblatt release (breaking).

### Migration of the owner's cluster
Objects under the old names are not adopted. They are removed and deployed again:
1. Undeploy the agents and the studio with the old tool (or `kubectl delete`), including the `grauwolf-*` namespaces, ConfigMaps, NetworkPolicies and other objects.
2. Deploy with the new tool under the new names.
3. Re-create in OpenBao everything the setup created under `grauwolf` names: the KV paths (e.g. `kv/grauwolf/...`, including `kv/grauwolf/tool-signing/<registry-host>` of ADR-0138, which becomes `kv/ahornblatt/tool-signing/<registry-host>`, so the signing key has to be copied or generated again), the policies, and the Kubernetes auth roles named `grauwolf-*`. The exact list is taken from the deployment setup (ADR-0131) when the step is done and recorded in the release notes of 0.2.0.
4. Registry: push images and the tool catalog under the new names (`ahornblatt-catalog:latest`); tool packages are signed again if the key path changed.

## Consequences
- Breaking change in every external name; 0.2.0 is not compatible with 0.1.x deployments, workspaces or lockfiles.
- One large mechanical change across all crates, docs, CI and scripts, done in the order above; each step must leave the build green.
- Old links keep working through the GitHub redirects; image and OpenBao names do not redirect.
- The German handbooks and all history are rewritten to the new name as well.
