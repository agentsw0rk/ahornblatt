# ADR-0137: ahornblatt studio in Kubernetes

- **Status:** Accepted (User, 2026-11-26: decisions 1-4 below; User, 2026-11-26: run ahornblatt studio in the cluster with **n active instances** for availability, not for load; one team, no tenants; access protected by Cloudflare login; no S3; "A + X": a shared volume and an owner per workspace, because the cluster has a single node)
- **Date:** 2026-11-26

## Context
ahornblatt studio (ADR-0126) runs today as a local program: the backend serves the static frontend, keeps the workspaces in a folder (workspace root), its configuration, keys and history in `<config dir>` (`history/`, registry/GitHub/OpenBao tokens, the assistant's chat history), and talks to the cluster with the owner's kubeconfig. Much state lives only in the process: the working copies of open documents with their undo stacks and the live document events (SSE), the publisher queues (ADR-0130), running builds (Kaniko Jobs, ADR-0129), deploys, prepare runs, runs and assistant turns (ADR-0132).

The owner wants several instances, **all active**, so that a crashed pod or a rollout does not take the studio away. The cluster (2026-11-26) has **one node** and only the `local-path` storage class; there is no database, no object store. With one node, several instances protect against the loss of a pod, not of the node.

Two questions have to be answered: where the data lives so that every instance sees it (storage), and who holds the in-process state of a workspace (ownership).

## Decision (proposed)
### 1. Storage: one shared volume (A)
All instances mount **one volume** with the workspace root and the studio's data directory (history, chat history, layout, settings without secrets). On the single node this is a `local-path` PersistentVolumeClaim; several pods on the same node may mount it. With a second node it is replaced by a ReadWriteMany volume (Longhorn RWX, NFS, CephFS) - the studio does not change for that.

The studio accesses storage through **one interface** (`WorkspaceStore`: read, write with an expected version, list, watch for changes) whose first implementation is the file system as today. Git (`.ahornblatt-workspace/` in the project repository) or Postgres can be added behind the same interface later without changing the rest.

### 2. Ownership: one owner instance per workspace (X)
- Every workspace has at most one **owner instance** at a time, recorded in a Kubernetes `Lease` named after the workspace (`ahornblatt-studio-ws-<id>` in the studio's namespace; holder = pod name, renewed every few seconds, expires after ~15 s).
- **Every instance is active and accepts every request.** If it owns the workspace it serves it. If another live instance owns it, it **forwards** the request to that pod (headless Service, pod IP; HTTP and SSE streams are proxied). If nobody owns it (no Lease or an expired one), it takes the Lease and becomes the owner. The ingress may add stickiness by workspace id so that most requests reach the owner directly, but correctness does not depend on it.
- Only the owner writes the workspace's files, holds its working copies, undo stacks and live events, runs its builds, deploys, prepare runs, runs and assistant turns. Two people in the same workspace end up on the same owner - it behaves as today.
- **Failover:** when an instance dies, its Leases expire; the next request for one of its workspaces takes the Lease on another instance, which loads the workspace from the volume. Saved data is on the volume; unsaved edits of open working copies are lost (the UI shows "unsaved" as today). A graceful shutdown (rollout) saves nothing implicitly but releases its Leases after draining (ADR-0133 drain), so the takeover is immediate.
- **Global state** (studio settings, the list of workspaces, the deployment setup per workspace) is written rarely: writes take an exclusive file lock on the shared volume (`flock` works for pods on one node and on NFS/CephFS), or a short global Lease - implementation choice.
- **Jobs survive the owner:** Kaniko builds are Jobs in the cluster; a new owner **reattaches** to running build Jobs of its workspaces by label (the open point of ADR-0129 becomes required). Deploys and prepare runs are short and idempotent; an interrupted one is shown as interrupted. Runs and assistant turns of a dead owner are marked interrupted (the assistant's reattach, ADR-0132, covers its own restarts).

### 3. Secrets and cluster access
- The tokens of `<config dir>` (GitHub, registry, OpenBao) are not written to the volume in cluster mode: they come from a Kubernetes Secret mounted read-only (decision 1). Settings that store a token write to that source or are read-only in cluster mode.
- Cluster access by a ServiceAccount with an explicit RBAC role (namespaces with the agent labels, deployments, services, configmaps, network policies, ClusterSPIFFEIDs, jobs in `ahornblatt-builds`, pods/log, pods/portforward, leases in the studio's namespace), not an admin kubeconfig. The doctor checks the role.

### 4. Access
Authentication happens in front of the studio (Cloudflare login, the cluster already runs `cloudflared`). A NetworkPolicy lets only the tunnel reach the studio Service; the instances may reach each other (forwarding). Everyone in the team has the same rights.

### 5. Image, deployment
One image: studio backend with the static frontend, the ahornblatt CLI tools, Rust with `wasm32-unknown-unknown` (code nodes, self-made tools); non-root, read-only root file system except the volume, a cache and `/tmp`. Deployment with n replicas (default 2), a headless Service for forwarding and a normal Service for the tunnel, readiness = "can reach the volume and the Kubernetes API", RollingUpdate. Installed with `ahornblatt-k8-ops studio deploy` (decision 3).

## Stages
1. **Studio in the cluster, one replica:** image, manifests, ServiceAccount/RBAC, secrets from a Secret/OpenBao, the volume, access through the tunnel. Usable on its own.
2. **Ownership and forwarding:** the `WorkspaceStore` seam, Leases per workspace, forwarding of HTTP and SSE to the owner, global writes under a lock, n replicas.
3. **Takeover of running work:** reattach to build Jobs, interrupted runs/turns marked, tests that kill an owner while a build runs.

## Consequences
- Several active instances on one node keep the studio up when a pod crashes or during a rollout; a node failure still stops it until a second node exists (then: an RWX volume, nothing else).
- Little change to the studio's core: the in-process model stays, per workspace, on its owner.
- New code: Lease handling, a forwarding proxy for HTTP/SSE, a lock for global writes, Job reattach, cluster mode for secrets, image and manifests.

## Alternatives (kept for later)
- **Git as the store** (`.ahornblatt-workspace/` in the project repository) behind `WorkspaceStore`: versioning outside the cluster, slower, push conflicts.
- **Postgres** for files and events (`LISTEN/NOTIFY`): needed only when several instances must serve the *same* workspace at the same time.
- **S3:** rejected by the owner (2026-11-26).
- **Active/standby:** rejected - the owner wants n active instances.

## Decisions of the owner (2026-11-26)
1. **Secrets in cluster mode:** a Kubernetes Secret mounted read-only (not OpenBao for the studio's own tokens).
2. **Access:** the owner sets up the Cloudflare tunnel and login himself; the studio does not verify the Access JWT. The manifests add only the NetworkPolicy that lets the tunnel namespace (`cloudflared`) reach the studio Service.
3. **Install:** a `ahornblatt-k8-ops studio deploy` command (renders and applies the manifests like `agent deploy`; `studio undeploy` and `--render` as for agents). ahornblatt-k8-ops is in the public tree: the command contains only manifests and names an image; the studio's code stays private (ADR-0126 Enterprise rule).
4. **Local runs** (spec run, tool builds of the assistant) run inside the studio pods, limited by the pod's resources.

5. **The studio image** (owner, 2026-11-26): `docker/studio.Dockerfile` in the private repository (excluded from the public export) and `scripts/build-studio-image.sh`, analogous to the builder image (ADR-0096, `scripts/build-builder-image.sh`): local buildx or an in-cluster Kaniko Job, pushed to the owner's registry; the public workflow builds no studio image.

## Stage 1 implemented (2026-11-26)
Stage 1 is in the code (F14.46): the image, `serve --cluster`, and `ahornblatt-k8-ops studio deploy|undeploy|secret set`; it has not been tried in a real cluster yet (no image was built, no deploy applied).

- **Image:** `docker/studio.Dockerfile` (multi-stage: the frontend with `npm ci` and `npm run build`, the backend with `cargo build --release`, a runtime on `rust:1.99-slim` with `wasm32-unknown-unknown`; user 10001) and `scripts/build-studio-image.sh local` (buildx from a clean copy of the committed HEAD). Both are private (`.public-exclude`). The studio executes no other ahornblatt program, so the image holds only `ahornblatt-studio`; its child processes are cargo and rustc. **No in-cluster build:** a Kaniko Job cannot fetch a private repository (git:// needs credentials, a ConfigMap is too small), so the script has only `local`.
- **Cluster mode** (`serve --cluster` or `AHORNBLATT_STUDIO_CLUSTER=true`): workspaces in `/data/workspaces`, configuration in `/data/config`, binds `0.0.0.0:8090`. The tokens are the files `github-login`, `github-token`, `registry-server`, `registry-username`, `registry-token` and `openbao-token` of the Secret `ahornblatt-studio-secrets` mounted at `/etc/ahornblatt-studio/secrets` (read at every use, so an update needs no restart; never written to the volume); settings that would store one or a kubeconfig answer `409 cluster_secret`. The cluster is the service account (`Cluster::connect_in_cluster`), the one context is `in-cluster`. `GET /health` is the probe; in cluster mode it also checks that the configuration folder can be written.
- **Objects:** Namespace (restricted Pod Security, label `ahornblatt.io/component=studio`, annotation `ahornblatt.io/owner: ahornblatt-k8-ops#studio`; a namespace without the label or with another owner is refused), ServiceAccount, ClusterRole and ClusterRoleBinding `ahornblatt-studio`, Role and RoleBinding `ahornblatt-studio-leases` (stage 2), PVC `ahornblatt-studio-data` (ReadWriteOnce, default class `local-path`), Secret (created empty, never overwritten), Deployment (**Recreate**: the volume is ReadWriteOnce; stage 2 needs a ReadWriteMany volume or pods on the same node; HOME, CARGO_HOME and CARGO_TARGET_DIR below `/data`, `/tmp` an emptyDir, read-only root file system; more than one replica is refused until stage 2), Service (port 80) and NetworkPolicy `ahornblatt-studio-ingress` (from the namespace `cloudflared` and from the studio pods).
- **Addendum 2026-11-28 (tunnel source):** the tunnel may run in another namespace or under other labels (the owner's cloudflared runs as pods `app=cloudflared` in `default`, and a redeploy reverted a hand-made policy). `studio deploy --tunnel-namespace <ns> [--tunnel-selector k=v,…]` sets the source (`StudioSettings::tunnel`); namespace and pod selector are one `from` entry, so both must match. One source via two flags; default unchanged (`cloudflared`, every pod). The deploy warns, read-only, when no pod matches.
- **Addendum 2026-11-30 (the tunnel is kept):** a deploy without `scripts/release.env` ran `studio deploy` without tunnel options and reset the policy to `cloudflared` (HTTP 502; the second time). Now `studio deploy` without `--tunnel-namespace`/`--tunnel-selector` reads the existing NetworkPolicy `ahornblatt-studio-ingress` and keeps every tunnel entry (every `from` entry with a `kubernetes.io/metadata.name` namespace selector, with its pod labels; not the studio pods' own entry) and says so (`tunnel: keeping …`); only the first deploy gets the default, options replace it, `--render` reads no cluster. `scripts/studio-update.sh` and step 9 of `scripts/release.sh` also refuse to run without `scripts/release.env` (`--no-config` for studio-update relies on the kept tunnel).
- **Rights of the ClusterRole** (`agent_deploy::studio::cluster_rules`, derived from the one table `agent_deploy::rights` – the rights the doctor checks (`REQUIRED_RIGHTS`, the OpenBao proxy) and reads (`DOCTOR_READS`) – plus the studio-only extras; a test checks every row of the table against the rendered role, so the studio's own cluster check cannot report a missing right; a right added to the doctor is granted by the next deploy): namespaces get/list/create/patch/delete (delete for `agent remove`); serviceaccounts, configmaps, services get/list/create/patch/delete; persistentvolumeclaims and secrets get/list/create/patch (secrets cluster-wide, because `--pull-secret` copies a Secret from another namespace and the registry Secret is made in `ahornblatt-builds`); pods and events get/list; pods/log get; pods/portforward get/create (test call); services/proxy get/create/update/delete (OpenBao); deployments get/list/create/patch/delete; statefulsets and daemonsets get/list; jobs get/list/create/patch/delete (builds; every apply is a server-side apply = PATCH, a test checks that whatever the studio may create it may also patch); networkpolicies and ingresses get/list/create/patch/delete; clusterspiffeids get/list/create/patch/delete; nodes get/list; csidrivers and customresourcedefinitions get. The namespaced Role: leases get/list/watch/create/update/patch/delete (unused until stage 2). One studio per cluster: the cluster-wide objects have fixed names.
