# ADR-0129: Building harness images in the cluster – kubeconfig, Kaniko from git, push to a registry

- **Status:** Accepted (2026-11-23; User, 2026-11-19: "in the system overview: the Kubernetes config, building the
  image and pushing it into a registry – I must enter a kubeconfig, build with Kaniko and push into
  a registry I define"; decisions B1–B4 of the same day)
- **Date:** 2026-11-19
- **Related:** ADR-0128 (harnesses; decision 3: the project in `build/<name>/` of the workspace,
  versioned with it; H7: the default image `<registry>/<name>:<version>`), ADR-0126 (studio;
  decision 5.2: deployment through `ahornblatt-k8-ops`; keys stored by the studio), ADR-0096 (the
  builder image the generated `Dockerfile` builds `FROM`), ADR-0120/0121 (`ahornblatt-k8-ops`,
  `ahornblatt-k8s`).

## Context
A harness project (ADR-0128) is a folder with a `Dockerfile`; turning it into an image needs a
container builder, and the studio has none. AgentWeaver built in the cluster with Kaniko: a build
pod whose init container waited until the backend had copied the context in through `exec`, then
Kaniko built and pushed. `ahornblatt-k8s` has no `exec`.

Google archived Kaniko in June 2025; maintained forks continue it – Chainguard's (source only) and
`osscontainertools/kaniko` (images on `ghcr.io/osscontainertools/kaniko`).

## Decision
1. **Kubeconfig pasted into the studio (B1).** The System tab has a *Kubernetes* setting where the
   user pastes a kubeconfig; the studio stores it like the API keys (ADR-0126 R3): in its config
   directory, mode 0600, written through a temporary file, never shown again, only "set" and its
   contexts and server. The user picks a context; a *Check* calls the cluster's version and the
   rights the build needs (`can-i`). The studio does not read `~/.kube/config`.
2. **The build context comes from git (B2).** Kaniko clones the workspace's repository at a commit
   and builds `build/<name>/` of it (`--context git://<repo>#<ref>#<commit>`,
   `--context-sub-path build/<name>`). Nothing is copied into the cluster, so no `exec`. This needs
   the project committed and pushed; the studio shows the repository, branch and commit it will
   use and refuses while `build/<name>/` has changes that are not committed or the commit is not on
   the remote. A private repository needs a git token (a Secret, Kaniko's `GIT_USERNAME` /
   `GIT_PASSWORD`). Committing and pushing from the studio come with ADR-0126 part 2b; until then the
   user does it.
3. **Kaniko image (B3):** `ghcr.io/osscontainertools/kaniko` at a pinned version by default,
   configurable. Kaniko builds `FROM` the ahornblatt builder image (ADR-0096), which the cluster must
   be able to pull.
4. **Push to a registry the user defines.** The destination is the harness's image, else its
   default image (ADR-0128 H7). Registry credentials (server, user, token) are stored by the studio
   like the kubeconfig and handed to the build as a Secret of type `kubernetes.io/dockerconfigjson`
   in the build namespace, mounted at `/kaniko/.docker/config.json`.
5. **Layers (B4).** Rendering the build pod (Kaniko arguments, git and registry Secrets, labels,
   deadline), starting it, following its log and reporting the outcome live in a shared adapter
   (`ahornblatt-k8s`), used by a new `ahornblatt-k8-ops agent build --harness <file>` and by the
   studio, so a build works without the studio as well.
6. **Where the build runs:** a namespace of its own (default `ahornblatt-builds`), one pod per build
   (`<name>-build-<short commit>`), deleted after it ended; its log streams into the System tab.

## Implementation notes
- **Shared adapter (B4).** `ahornblatt-k8s` holds the build: `kaniko_job`, `registry_secret`,
  `kaniko_repository`, `run_build_with` (Job, wait, log lines handed to a callback, Job deleted), and the
  two constants `KANIKO_IMAGE` and `BUILD_NAMESPACE` that both programs use. `ahornblatt-git::build_source`
  decides what may be built (committed and pushed, remote `origin`).
- **Studio** (`ahornblatt-studio`, `builds.rs`, `build_api.rs`, `kubernetes.rs`, `cluster_api.rs`): the kubeconfig and the registry
  and git credentials are stored like the API keys and never shown again; a build is started with
  `POST …/harnesses/{path}:build`, kept in memory while it runs and written to the history (below) at every state change (state `running`, `succeeded`, `failed`, `timed_out`,
  `error`, `interrupted`), its log is read and streamed as server-sent events; a second build of a harness is refused while one
  runs. The namespace carries `app.kubernetes.io/managed-by: ahornblatt-studio`; its Secrets are
  `ahornblatt-studio-registry` and `ahornblatt-studio-git`.
- **Without the studio** (`ahornblatt-k8-ops`, `src/build.rs`): `agent build --harness <file>` does the same
  flow with the kubeconfig of the operator: source from `build_source` of `build/<name>` (or `--project`),
  destination the harness's `image` else its default image, the namespace ensured (label
  `app.kubernetes.io/managed-by: ahornblatt-k8-ops`, no Pod Security level because Kaniko runs as root), the
  log printed line by line, exit code 0 or 1. `--registry-secret` and `--git-secret` name Secrets that must
  exist; `build secret registry|git <name>` makes them from a token read from stdin or a hidden prompt.
  Everything that can be checked (harness, source, image) is checked before the cluster is touched.

- **History (2026-11-22, owner's request).** `history.rs`: per harness the last generation, build (with its log, last 5000 lines), last successful build with a digest and last deploy are written atomically to `<config dir>/history/<workspace id>/<harness path encoded>.json` (outside the workspace; log writes of a running build at most every 2 s plus once at the end) and served by `GET …/harnesses/{path}/history`. After a restart a record that says `running` becomes `interrupted` ("the studio restarted while this ran"; the Job or rollout may go on in the cluster). `:deploy` falls back to the last successful build of the history; `GET /builds/{id}` and its events replay a recorded build.

- Cache diagnosis (2026-12-05): the generated Dockerfile declares `ARG CARGO_LOG` before its cargo step (`env ${CARGO_LOG:+CARGO_LOG=$CARGO_LOG} cargo build …`, so an unset or empty argument changes nothing); a build request with `diagnose` adds `--build-arg=CARGO_LOG=cargo::compiler::fingerprint=info` to the Kaniko arguments, to find out why cargo rebuilds crates the builder image pre-built.

- Base image cache (2026-12-05, opt-in `[harness] kaniko_cache`, size `kaniko_cache_size`, default 20Gi): the build Job mounts a PersistentVolumeClaim `ahornblatt-kaniko-cache` (ReadWriteOnce, created by the studio with the namespace and the Secrets) at `/cache`; an init container, the Kaniko warmer of the same version (`<kaniko image>-warmer`), fetches the Dockerfile's `FROM` images into it, Kaniko runs with `--cache-dir=/cache`. The layer cache (`--cache=true`) is not used: it pushes cache layers to the registry and the RUN steps change with every crate anyway. `--snapshot-mode=redo` and `--use-new-run` stay off until measured.

- Retries (2026-12-06): the Kaniko container always gets `--image-download-retry=3 --image-fs-extract-retry=3 --push-retry=3` (exponential backoff from 1 s; `--image-fs-extract-retry` downloads and verifies the base images in the local store before extracting and retries the download), because pulls of the builder image (> 1 GB) over a weak link broke with `stream error … PROTOCOL_ERROR` or a DNS miss. The warmer init container has no retry flag in Kaniko's documentation and is left alone.

## Open points
- Builds persisted (2026-11-22). Reattaching to a Kaniko Job that was running when the studio stopped (and to a rollout) is a later step: such a run is only marked `interrupted`.
- Deploying the built image from the studio (`agent deploy --harness`) – the next step after this.
- The git token and registry credentials per workspace or per studio.
- Whether the studio checks that the builder image is pullable before a build.

## Consequences
- The studio writes to a cluster for the first time; the kubeconfig it holds can do what its user
  can. It is stored like the API keys and never sent anywhere but to its cluster.
- A build always matches a commit: reproducible and visible in the repository's history, but
  nothing can be built that is not pushed.
- The `build/` folder of a workspace must be committed (ADR-0128 decision 3 allowed it; now it is
  needed for a build).
