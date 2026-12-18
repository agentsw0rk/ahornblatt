# ahornblatt-config

**Layer:** `adapters` · **Status:** split out of the host's `config` module for ADR-0118 so that the lean `ahornblatt-tools` program reads its configuration without the host. Holds the `Env` port (every `Fn(&str) -> Option<String> + Send + Sync` is an `Env`) with its adapters `ProcessEnv` (the process environment) and `MapEnv` (a fixed map, for tests), the `Lookup` type and the helpers `non_empty` / `non_blank`, the section `RegistryConfig` (`AHORNBLATT_REGISTRY_AUTH`, `DOCKER_CONFIG`, `HOME`, `PATH`, `GIT_TOKEN`, `AHORNBLATT_TOOL_POLICY`; ADR-0107) and `VARIABLES` (since ADR-0110 also `AHORNBLATT_CREDENTIALS` and `SPIFFE_ENDPOINT_SOCKET`, read by `ahornblatt-credentials` and `ahornblatt-spiffe` through the `Env` port), the one table of every environment variable ahornblatt reads (also those of sections that live in the host). `ahornblatt-host::config` re-exports all of it, so the public paths are unchanged.

`RegistryConfig::git_token_host` binds `git_token` to one host (the studio's GitHub token), `inherited_oci_keys` / `inherited_git_signers` carry the studio-wide trusted keys (ADR-0141 stage 3; set by the studio, never read from the environment). `RegistryConfig::tools_catalog` = `AHORNBLATT_TOOLS_CATALOG` (ADR-0124, the catalog of `ahornblatt-tools catalog`); `SOURCE_DATE_EPOCH` (build date of packed tool packages, read by `ahornblatt-toolpkg::setup::pack_folder`) is listed in `VARIABLES` as well.

## Purpose
The configuration pieces that both the agent runtime and the tool commands need, below the host: the environment port, the registry/git/policy section and the table of variables (ADR-0108 stage 4b, ADR-0118).

## Features / ADRs
ADR-0107, ADR-0108, ADR-0118

## Allowed dependencies
- ahornblatt crates: none
- External: none (std only)

## Invariants
- Single source: a variable is added to `VARIABLES` here, whichever crate reads it; the host test `config_reads_only_variables_of_the_table` and `every_variable_appears_in_the_cli_reference` keep the table equal to what `Config` reads and to `docs/user-guide/reference-cli.md`.
- The process environment is read only through `ProcessEnv`; sections take an `Env` or a lookup function, so tests use `MapEnv`.
- No dependency on any other ahornblatt crate: this crate must stay a leaf.

`NOT_THROUGH_ENV`, `is_read_directly(name)`, `is_variable_name(name)` and `is_ahornblatt_variable(name)`: the one place that decides which variables a credential source may supply (ADR-0110 addendum; used by `ahornblatt-credentials`, `ahornblatt-cluster-setup` and the studio).

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p ahornblatt-config`; before the commit `cargo fmt --all` and `cargo xtask check --affected`; before a push `cargo xtask check --full`.
- Update this file when purpose, API, dependencies, or invariants change.

ADR-0111: `AHORNBLATT_IDENTITY_URL` and `AHORNBLATT_IDENTITY_SPIFFE_ID` (section `service`, agents) and the `AHORNBLATT_IDENTITY_*` variables of `ahornblatt identity serve` (section `identity`). `AHORNBLATT_LOGIN_TENANT|AUTHORITY|CLIENT_ID|SCOPE` and `AHORNBLATT_CONFIG_DIR` (section `login`) are read by `ahornblatt login` in the CLI, listed here so the table stays complete.
