# ADR-0141: Built-in tools as tool packages in a separate repository

- **Status:** Accepted (User, 2026-12-07: decisions D1-D6 below; technical decision 8, workload identity in grants, owner 2026-12-07)
- **Date:** 2026-12-07
- **Related:** ADR-0014 (WASM sandbox), ADR-0016 (layers), ADR-0029 (tool ABI v1), ADR-0046/ADR-0098 (built-in tools, `fetch`), ADR-0095 (tool sources in generated crates), ADR-0104 (Jira, Confluence, git), ADR-0107 (tool packages, git sources, lockfile, signatures), ADR-0110 (credentials, `fetch` headers and SPIFFE auth), ADR-0113 (knowledge URLs), ADR-0117 (one tool namespace, built-in groups), ADR-0124 (tool catalog, tool repositories), ADR-0129/ADR-0130 (cluster build, project repository, GitHub credentials), ADR-0135 (network for WASM tools, ABI v2), ADR-0138 (tool packages in the studio).

## Context
Since ADR-0135 a WASM tool can call HTTP APIs through `ahornblatt.http_request`, with hosts granted by the spec and credentials inserted by the host by name. Several built-in tool groups are only such API clients written as Rust code in the agent process: the Jira and Confluence tools (`ahornblatt-atlassian`, about 630 lines) and, in a generic form, `fetch` (`ahornblatt-tools-web`). Each of them is a crate, a Cargo feature, a catalog entry (`BUILTIN_GROUPS`, ADR-0117), a section of `builtin_tools` and part of every image, and a change needs a release of ahornblatt.

Tool packages from git already work (ADR-0107 stage 3): a `tool_packages` entry with `git`, `path` and `tag` is fetched (only `ahornblatt-tools.json` and `src/**`), built from source in the isolated tool build, locked by commit in `ahornblatt.lock`, cached, checked against `allowed_git_hosts` and, with `require_signatures`, against `git_allowed_signers` (SSH-signed tags or commits).

What is missing for moving built-in groups into packages: configuration per package entry (Jira's `base_url`), code shared by the tools of a package, a package whose hosts come from the grant (`fetch`), and in the studio: the GitHub token for git packages, a view of the packages of a git repository, their sources in the workspace and an update hint.

Checked in the code for this ADR:
- **Cluster build:** the studio and `ahornblatt harness generate` resolve the agent tree before they write the project (`generate_harness_with` with `tool_sources: None`): git packages are fetched and built **at generate time** on the machine that generates, and the modules are embedded into the generated crate (`package_tools`); sub-agents' modules go into `app/.ahornblatt/tools` (ADR-0115). The builder image (ADR-0096, ADR-0129) needs **neither network nor git** for packages. Only `spec generate --tool-sources` (ADR-0095, F14.5) refuses git packages ("not yet written as sources"); that mode stays as it is.
- **Per-call limits** (`ahornblatt-sandbox`): 32 requests per tool call, request JSON up to 2 MiB, response body 1 MiB and 30 s per request by default (the grant may change both within the policy), 120 s per call for a v2 tool without its own time limit.
- **Users of `ahornblatt-tools-web`:** besides the `fetch` tool the host's knowledge URLs (ADR-0113, `urls.rs`) use its `fetch_page`; `fetch` also supports `builtin_tools.fetch.auth` with SPIFFE (ADR-0110), which `http_request` cannot do today (technical decision 8 adds it).
- **Built-in git** uses libgit2 with its own smart-HTTP transport and a local checkout under `builtin_tools.root` (not the `git` program).

## Decision
Built-in tool groups that are only API clients become **tool packages** in one public git repository, consumed through the existing git sources of `tool_packages`. The built-in group is removed as soon as its package works.

### D1 - Scope
| Group | Decision | Reason |
|---|---|---|
| `jira`, `confluence` | package **`atlassian`** (both groups, same tool names `jira_*`, `confluence_*`) | only HTTPS to `<site>.atlassian.net` with Basic auth; `${basic:ATLASSIAN_EMAIL:ATLASSIAN_API_TOKEN}` in the grant covers it, the module never sees the token |
| `fetch` | package **`fetch`** with *hosts given by the grant* (below) | generic HTTP for the model; nothing in it needs the host process |
| - | new package **`github`**: read files, create a branch, commit files (Git Data API), open pull requests, read and create issues | REST only; complements, does not replace, the built-in git |
| `git` | **stays built-in** | local checkout and working directory, libgit2 transport, token in memory, the branches an agent created are remembered in the process |
| `command` | stays built-in | starts processes, environment allowlist, approvals |
| `file` | stays built-in | file system under `root`; files for WASM would be a capability of its own (ADR-0135 point 9) |
| `kv`, `todo` | stay built-in | run state and `kv.json` under `root`; a key-value capability would be its own ADR |
| `user` | stays built-in | user input and output, interrupts the run |
| `think` | stays built-in | no work at all; a package would add build and lock cost and no gain |

**Rejected:** moving the memory, SQL and pgvector stores into packages. They are not tools but host services (chat histories, checkpoints, knowledge, long-term memory), and a WASM module has no TCP and no PostgreSQL client - only `http_request`. They stay in the host.

**Package `fetch` - hosts given by the grant.** A tool's network declaration (`ahornblatt-tools.json`) gets the form `"network": { "hosts_from_grant": true, … }` instead of a host list: the tool declares that it may call whatever hosts the spec grants. Security rules:
- The spec still lists **explicit hosts** in `allowed_hosts` (exact or `*.domain`, as today). A wildcard `*` or an empty list is a validation error; there is no "any host".
- The grant is not narrowed to a declaration (there is none), so the workspace policy `allowed_network_hosts` is the upper bound; `spec validate` and loading refuse a grant beyond it, as for every grant.
- All other guard rules of ADR-0135 apply unchanged (https only unless `insecure_http` per host, redirects checked again, no private/loopback addresses unless listed exactly, credentials only to their host, masking). Per-host headers move from `builtin_tools.fetch.headers` to the grant's `headers`.
- The catalog, `tools inspect`, the studio's package detail and the *Add to spec* confirmation show "hosts from the grant" prominently; *Add to spec* inserts no hosts and asks for them.
- `hosts_from_grant` is part of the signed declaration (ADR-0135 decision 7) and shows in `tools lock` as a change.
- **Security review:** the risk is a package that silently gains reach. It cannot: the reach is the spec's `allowed_hosts`, which a reviewer sees, bounded by the policy; the module cannot add hosts at run time. What changes is that a reviewer can no longer compare the grant with a fixed declaration - for this package the grant *is* the review. Self-made tools (`self_tools.network`) cannot declare `hosts_from_grant`.

### D2 - Repository
`github.com/agentsw0rk/ahornblatt-tool-packages`, **public** (core function; the public ahornblatt distribution would otherwise lose Jira). One directory per package as `ahornblatt-tools new` lays it out: `<package>/ahornblatt-tools.json`, `<package>/src/`, `<package>/tests/`, `<package>/README.md`. No index file: the studio and the tools find packages by `*/ahornblatt-tools.json`.

### D3 - Signatures
SSH-signed annotated tags, checked against `git_allowed_signers` (exists, ADR-0107). Publishing the same packages as signed OCI artifacts through the CI template of ADR-0124 is optional and later.

### D4 - Versions
Tags per package: `<package>-vX.Y.Z` (e.g. `atlassian-v1.0.0`). A spec references `git` + `path` + `tag`; the lockfile pins the commit.

### D5 - No migration, no deprecation period
Nobody uses the built-in groups in production yet. When a package works, the same stage removes the built-in group: its catalog entry in `BUILTIN_GROUPS`, the `builtin_tools` section, the Cargo feature, the crate (`ahornblatt-atlassian`; for `fetch` see below), the studio forms and the docs. `examples/` and the user guide examples switch to the `tool_packages` entry. There is no `spec migrate` and no alias; an old spec fails validation with the usual unknown-field error naming `builtin_tools.jira` etc.
- **AgentWeaver import:** dropped (owner, 2026-12-07): ahornblatt studio replaced AgentWeaver, so graphs exported from AgentWeaver with built-in Jira, Confluence or fetch nodes are no longer supported; ADR-0104's compatibility promise ends with the removal of those groups.
- **`ahornblatt-tools-web` is not deleted** but reduced to `fetch_page` for the knowledge URLs (ADR-0113); the `fetch` tool, its group and feature go. `builtin_tools.fetch.auth` (SPIFFE, ADR-0110) goes with the group; the same table moves into the grant's `auth` (technical decision 8).

### D6 - Sources in the workspace
The studio keeps a **read-only clone** of the package repository per workspace (`.ahornblatt-studio/tool-packages/<repo>/`), made and updated with the clone code that exists for the project repository (`ahornblatt-git`). Editor, search and the assistant see the code there; *Build & Test* (ADR-0138 stage 3) runs on it. Changes go by pull request to the package repository, never as a copy into the project repository's `tools/<name>/`. Specs keep referencing git + tag.

### Technical decisions
1. **Package configuration.** A `tool_packages` entry gets `config`, a JSON object. The manifest declares its schema (`"config": { JSON schema }`, part of the signed metadata). The host validates `config` against the schema at load time and in `spec validate` (errors with the pointer `/tool_packages/<i>/config/…`) and passes it to every tool call as a second field next to the arguments (`{"args": …, "config": …}` in the ABI input; the guest glue exposes it as `config: &Value`). The model never sees it. Values that are URLs must have a host the entry's grant allows (checked at load time: a `base_url` outside the grant is an error, not a silent failure at the first call). `config` holds no secrets: secrets stay in grant headers.
2. **Shared code per package.** An optional `src/shared.rs` is put in front of every tool's body by the tool build, with the same source checks as tool code (no `mod`, `include!`, `extern`, …). This changes the guest template: `GUEST_TEMPLATE_VERSION` is raised (today `abi-v2.0`), so every tool is built once again. `shared.rs` is part of the sources the signature and the lockfile's module hashes cover.
3. **`url_encode` helper.** The guest glue gets `url_encode(&str) -> String` (percent-encoding of a query component) for JQL, CQL and search queries; tools keep `serde_json` as their only dependency.
4. **Credential variables checked before the run.** Variables in grant headers (`${NAME}`, `${basic:A:B}`) count as variables the spec uses (ADR-0135 point 4) and are resolved when the agent is provisioned; a missing one fails before the run with the header's pointer, as the built-in Atlassian tools do today. A test makes sure this holds for package grants too.
5. **Studio: GitHub token for git packages.** `studio_registry` (`registry_auth`) passes the workspace's stored GitHub token (ADR-0130) as the git token for git packages on `github.com`; today only `GIT_TOKEN` from the environment is used. The public package repository needs no token; private package repositories do.
6. **Studio: git catalog source.** The *Tool packages* view (ADR-0138), whose API already works on a list of catalogs, gets a catalog source of kind git: the studio lists the repository's tags and reads `*/ahornblatt-tools.json` at a tag. The default workspace configuration contains the public package repository as a catalog.
7. **Studio: update hint.** The view compares the tags `<package>-v*` with the commit locked in `ahornblatt.lock` and offers *Update to version* with the existing lockfile diff.
8. **Workload identity in network grants** (owner, 2026-12-07). A network grant (`tools[].network`, `tool_packages[].network.<tool>`; not `self_tools.network`) may carry `auth`, the table of `builtin_tools.fetch.auth` with the same names and semantics: the key is an entry of the grant's `allowed_hosts` (exact match, `AuthHostNotAllowed` otherwise), the value an `auth.spiffe` block as in ADR-0109 (`mode` `mtls` (default) or `jwt`, the server as exactly one of `id`/`ids`/`trust_domain`/`id_path`, `audience` required with `jwt` and refused with `mtls`; the shared `check_spiffe` rules). Example: `"network": { "allowed_hosts": ["wiki.internal"], "auth": { "wiki.internal": { "spiffe": { "mode": "jwt", "id": "spiffe://agentswork.de/ns/wiki/sa/wiki", "audience": "wiki" } } } }`.
   - **The host acts, with the agent's own identity.** `http_request` to a host with an `auth` entry uses, on every hop for that hop's host, mTLS with the agent's X.509-SVID (the server's SPIFFE ID checked) and/or a fresh JWT-SVID for the audience as `Authorization: Bearer`, from the agent's Workload API (`SPIFFE_ENDPOINT_SOCKET`, `spiffe::client_auth` as for `fetch.auth`); only `https://` (an `insecure_http` entry for such a host is a validation error), never a fall back to plain HTTP; the run's `Txn-Token` (ADR-0111) goes only to such a host, as with `fetch`. A redirect to a host without an entry carries nothing. The `Identity` hop hook of `ahornblatt-tools-web` is reused by the host's `GuardedToolHttp`, so `fetch` and `http_request` share one implementation.
   - **The module and the model never see it.** No certificate, key or token reaches the module, its result, events, logs or traces (ADR-0110 section 2, binding rule for an ABI with HTTP); an `Authorization` header the module sets for such a host is replaced, as with grant headers.
   - **Refused:** an `auth` key outside the grant's hosts or, after narrowing to the declaration, outside the tool's declared hosts (load time), and a host beyond the policy bound `allowed_network_hosts` (as every grant, `spec validate` and load time); an `Authorization` header in the same grant's `headers` for an overlapping host pattern (`AuthorizationHeaderWithAuth`); a workspace or cluster without SPIRE: provisioning fails **before the run** with `tools.<name>.network.auth.<host>: auth.spiffe needs a workload identity, but SPIFFE_ENDPOINT_SOCKET is not set`, like a missing header variable. `self_tools.network` cannot carry `auth` (an agent-written tool must not act as the agent towards internal services).
   - **Visible:** `spec egress`, `tools inspect` and the studio's grant view show "workload identity" per host. The manifest declares nothing new: whether a tool acts with the agent's identity is the spec's decision, not the package's.
   - It works for **every package**, so the package `fetch` keeps what `builtin_tools.fetch.auth` does today (only the place moves from `builtin_tools.fetch.auth` to the grant's `auth`), and other packages (an internal wiki, git server or API client) get workload identity without code of their own.

9. **Studio-wide trusted keys** (owner, 2026-12-07; stage 3). The studio settings hold a **studio-wide list of trusted signing keys**: SSH public keys for `git_allowed_signers` (for example the owner's key that signs the tags of the package repository) and cosign public keys for `oci_keys` (for example the registry's tool signing key at `kv/ahornblatt/tool-signing/<registry host>`). The tool policy of every workspace **inherits** them; a workspace may **add** keys but cannot silently drop an inherited one (the policy view shows each key with its origin, *studio* or *workspace*, and removing an inherited key is only possible in the studio settings). **Private keys never go into the studio**: tags are signed where they are made (`git tag -s`); a private SSH key in the studio would let anyone with studio access sign as the owner. A new workspace therefore works with the default package catalog (`agentsw0rk/ahornblatt-tool-packages`) out of the box: the catalog source and the signer that verifies its tags are both inherited.

### Limits for the `github` package
A commit of n files through the Git Data API is: get the branch ref, get the commit (for its tree), create the tree, create the commit, update the ref - **5 requests**, when text files are sent inline as `content` in the tree entries. Only binary files need one blob request each (n_binary + 5). The limit of 32 requests per call therefore allows any number of text files and up to 27 binary files; the request size limit (2 MiB JSON per request) bounds the payload of one commit. Creating a branch is 2 requests, a pull request 1. **No limit and no new configuration is needed**; the package refuses a commit beyond the limits with a message naming them. Reading a file over 1 MiB needs `max_response_bytes` in the grant (bounded by the policy, default upper bound 16 MiB). `fetch` keeps a 1 MiB default (the built-in tool read up to 5 MiB); a grant may raise it.

### Stages
| Stage | Content | Commits (rough) |
|---|---|---|
| 1 | ABI and manifest extensions: `config` (spec model, validation, resolution, interpreter, codegen, studio form), `src/shared.rs`, `url_encode`, credential check test, `auth` in network grants (technical decision 8: spec model, validation, provisioning, the shared hop hook in `GuardedToolHttp`) | 12-15 |
| 4 (addition) | `hosts_from_grant` (declaration, grant rules, catalog, inspect, lock) moved here from stage 1: it is needed only by the package `fetch` | |
| 2 | Package repository with `atlassian` (tests against a test HTTP server, taken over from `ahornblatt-atlassian`), signed tag; in ahornblatt: examples, user guide, removal of the built-in `jira`/`confluence` groups and `ahornblatt-atlassian` | 6-9 (part in the package repository) |
| 3 | Studio: GitHub token for git packages, git catalog source, read-only clone, update hint, studio-wide trusted keys (technical decision 9: studio settings, inheritance into the workspace policy, policy view with origin; 4-6 commits of its own) (plus smoke and light e2e) | 12-18 |
| 4 | Package `fetch` (HTML to text written in `shared.rs`, no regex crate), removal of the built-in `fetch` group, `ahornblatt-tools-web` reduced to `fetch_page` | 5-7 |
| 5 | Package `github` | 4-6 (mostly in the package repository) |

`auth` in grants lands in **stage 1**, not with `fetch` in stage 4: it is small (the `AuthSpec` table, its validation rules, `spiffe::client_auth` and the `Identity` hop hook all exist for `fetch.auth` and are reused, about 3 commits), it is independent of `fetch`, other packages can use it at once, and stage 4 then removes the built-in group without a gap in what `fetch` can do.

### Implementation notes, stage 1 (2026-12-07)
- `config`: schema in the manifest, checked when resolving (`config` of the entry against it; URLs must match a grant host), handed to tools as `{"args", "config"}` in the interpreter (`ConfiguredTool::wrap`) and in generated crates (`generate_lib_configured`, guest `config()`); template version `abi-v2.3`. Limit: the guest glue unwraps the envelope only for an object with exactly the keys `args` and `config`, so a tool whose own arguments are exactly those two names is ambiguous.
- `src/shared.rs` has the same source checks as tool sources; `url_encode` is in the guest glue; the credential-variable check of grant headers already worked and got a test.
- `auth.spiffe` per host in `tools[].network` and `tool_packages[].network`: model, validation, narrowing to the declaration; the host attaches the SVID through the `Identity` hop hook, which moved from `ahornblatt-tools-web` to `ahornblatt-http-guard` (`GuardedToolHttp`); `tool_network::grants`/`runtime_for` are async because the identity is resolved before the run (no SPIFFE socket: error before the run). The studio edits it per host as JSON.
- Follow-ups done (2026-12-07): the studio offers no `auth` field for `self_tools.network`; a slow equivalence test shows that the interpreter and a generated crate hand a package tool the same `{args, config}`; a slow host test shows that a package tool's request to an `auth.spiffe` host carries the agent's SVID and that the `Authorization` header the module set is replaced.
- Not done in stage 1: `hosts_from_grant` (moved to stage 4, where `fetch` needs it), a studio editor for `config`, display of `auth` in `spec egress`.

### Implementation notes, stage 2 (2026-12-07)
- The package `atlassian` lives in `agentsw0rk/ahornblatt-tool-packages` (folder `atlassian`, tag `atlassian-v0.1.0`, nine tools with the names, arguments and results of the built-ins, `config.base_url`, a grant per tool with `${basic:ATLASSIAN_EMAIL:ATLASSIAN_API_TOKEN}`). The tag is annotated but still unsigned locally; the owner signs and pushes it.
- Removed: `builtin_tools.jira`/`confluence`, `AtlassianSpec`, the two tool-name lists, the group rows and the crate and feature `atlassian` (host, facade, CLI, studio, generator, egress). `builtin_tools.jira`/`confluence` fail with a message naming the package (`MOVED_TO_PACKAGE`); `jira_*`/`confluence_*` in `builtin_tools.tools` are `RemovedBuiltinTool`.
- Deviations: the package tests use a scripted stand-in for the host HTTP instead of wiremock; `ATLASSIAN_EMAIL` and `ATLASSIAN_API_TOKEN` stay in `VARIABLES` (described as grant header variables of the package), because secrets, cluster setup and the studio use them as known names; the host test `atlassian_git` became `git_tools`. A slow host test builds a copy of the package (`tests/fixtures/atlassian-package`) from a local git server offline.
- The AgentWeaver import is not adapted (dropped, owner 2026-12-07: the studio replaced AgentWeaver). The legacy graph types of the studio frontend (`jira`/`confluence` built-in node types) only mirror AgentWeaver's generator and can go with it.

## Consequences
- Jira, Confluence and `fetch` change without an ahornblatt release; images lose two adapter crates' worth of code and features.
- A spec that used them now carries a `tool_packages` entry with an explicit grant: the network reach of these tools becomes visible in the spec, in `spec egress` and in the egress NetworkPolicy, like every other grant.
- Running these tools needs a git fetch and a tool build once per version (cached, pinned in the lockfile); `--locked` and generated images work offline as before. A workspace with `require_signatures` needs the package repository's signer in `git_allowed_signers`.
- Three groups fewer in `BUILTIN_GROUPS`, `builtin_tools`, the studio forms and the host's feature matrix.

## Compatibility
- Specs with `builtin_tools.jira`, `builtin_tools.confluence` or `builtin_tools.fetch` are refused after the respective stage (unknown field); there is no transition (D5).
- `auth` in network grants is a new spec field; older runtimes reject it (`unknown field`). A spec moving from `builtin_tools.fetch.auth` to the package `fetch` writes the same table as the grant's `auth`; the behaviour (mTLS/JWT-SVID per host, https only, `Txn-Token` only to such hosts) is unchanged.
- New spec fields (`tool_packages[].config`) and manifest fields (`config` schema, `hosts_from_grant`) are unknown to older tools: they reject such specs and packages (`unknown field`), the same pattern as `egress_strict` (ADR-0128 H16). Packages that use `config` or `shared.rs` need an ahornblatt of stage 1 or later.
- The raised `GUEST_TEMPLATE_VERSION` rebuilds every tool once; lock entries of git packages keep their commit, the module hashes change and show in `tools lock`.

Release-note lines:
- *Removed:* the built-in Jira and Confluence tools; use the package `atlassian` from `ahornblatt-tool-packages` (same tool names).
- *Removed:* the built-in `fetch` tool and `builtin_tools.fetch`; use the package `fetch` with a grant (`headers` and `auth` move into the grant).
- *Added:* `tool_packages[].config`, `src/shared.rs` in packages, `url_encode` in the guest glue, network declarations with hosts from the grant, workload identity (`auth.spiffe`) per host in network grants; the package `github`.
- *Changed behaviour:* specs and packages with the new fields are rejected by older tools; every tool is rebuilt once.

## Risks
- **`hosts_from_grant`** moves the whole review of `fetch` to the grant; a careless grant (`*.com`) opens much. Mitigation: no `*`, the policy bound, prominent display; operators should set `allowed_network_hosts`.
- **Behaviour drift** while porting Jira and Confluence (ADF conversion, error texts): the wiremock cases of `ahornblatt-atlassian` move into the package tests before the crate is deleted.
- **HTML to text without regex** in `fetch` may differ from today's output.
- **GitHub availability** at generate time for unlocked entries; locked entries come from the cache.

## Open points
- ~~`builtin_tools.fetch.auth` is dropped with the group~~ - resolved (owner, 2026-12-07): workload identity becomes a general option of network grants (technical decision 8), not a capability of its own: it changes how the host makes a request it already makes, not what the module can reach.
- Whether `spec generate --tool-sources` should write git packages as sources (F14.5) stays open; the studio and harness path do not need it.
- OCI publishing of the packages (D3) and a signing workflow in the package repository's CI.
