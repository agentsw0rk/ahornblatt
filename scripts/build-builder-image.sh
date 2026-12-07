#!/usr/bin/env bash
# Builds the ahornblatt builder image (docker/builder.Dockerfile, ADR-0096) from the PUBLIC tree
# (github.com/agentsw0rk/ahornblatt at the tag v<version>) and pushes it to a registry of your choice.
# It never builds from the private repository: its context holds ahornblatt studio's private code.
#
#   scripts/build-builder-image.sh local   --image <ref> [--version 0.1.0] [--platform linux/amd64]
#                                          [--public-dir ~/ahornblatt-public] [--dry-run]
#   scripts/build-builder-image.sh cluster --image <ref> [--version 0.1.0] [--kubeconfig <file>]
#                                          [--context <ctx>] [--registry-secret <name>]
#                                          [--namespace ahornblatt-builds] [--keep] [--dry-run]
#   scripts/build-builder-image.sh cluster --image <ref> --version <v> --context-dir <dir> [cluster options]
#   scripts/build-builder-image.sh --help
#
# Modes:
#   local    Docker buildx on this machine (e.g. a Mac). Uses a clone of the public repository
#            (--public-dir, env AHORNBLATT_PUBLIC_DIR, default ~/ahornblatt-public; cloned when missing),
#            builds from a clean checkout of the tag in a temporary git worktree (your clone stays
#            untouched) and pushes with --push. Run "docker login <registry host>" first; the script
#            never handles passwords. The platform is --platform, else the architecture of the
#            cluster's nodes (kubectl), else linux/amd64. amd64 on Apple Silicon runs emulated and is
#            very slow.
#   cluster  A Kaniko Job like the ones ahornblatt studio runs for harness builds: namespace
#            ahornblatt-builds, context git://github.com/agentsw0rk/ahornblatt.git#refs/tags/v<version>#<commit>,
#            the registry credentials from a dockerconfigjson Secret mounted at /kaniko/.docker. Only
#            the Job is created (and deleted afterwards unless --keep); nothing else is touched.
#
#   cluster --context-dir <dir>
#            No GitHub at all: the build context is the directory <dir> (the public tree, e.g. from
#            scripts/export-public.sh --to-dir), streamed as tar://stdin into a Kaniko pod (kubectl run
#            --rm -i, namespace and Secret as above, same arguments and resources). --version is required;
#            the tag check against GitHub is skipped. Used by scripts/studio-update.sh --with-builder.
#
# Common options:
#   --image <ref>      Image to push, e.g. registry.example.com/ahornblatt-builder:0.1.0 (required; no URL scheme).
#   --version <v>      ahornblatt version (default: [workspace.package] version of the public tree's Cargo.toml).
#                      The git ref is refs/tags/v<version>; the script stops when that tag does not exist.
#   --dry-run          Print the docker command / the Job manifest and run nothing that changes state
#                      (no clone, no worktree, no build, no kubectl, no network; the tag is not checked).
#
# Cluster options:
#   --kubeconfig <f>   kubeconfig file (default: kubectl's own).
#   --context <ctx>    kubeconfig context.
#   --registry-secret  Secret with the registry credentials (default ahornblatt-studio-registry, the one the
#                      studio keeps). Studio creates it once the registry is set in Settings -> Kubernetes
#                      and a build has run. Otherwise create it (the key must be .dockerconfigjson):
#                        kubectl -n ahornblatt-builds create secret docker-registry ahornblatt-studio-registry \
#                          --docker-server=<registry host> --docker-username=<user> --docker-password=<token>
#   --namespace <ns>   Namespace of the Job (default ahornblatt-builds).
#   --keep             Keep the Job (and its pod) after the build.
#
# Environment: AHORNBLATT_PUBLIC_DIR, KANIKO_IMAGE, BUILDER_MEMORY_REQUEST (4Gi), BUILDER_MEMORY_LIMIT (12Gi),
#              BUILDER_CPU_REQUEST (2), BUILDER_TIMEOUT_SECONDS (7200).
#
# Afterwards: set  [harness] builder_image = "<image>"  in the workspace's ahornblatt.toml and regenerate
# the harness project.
set -euo pipefail

PUBLIC_REPO="agentsw0rk/ahornblatt"
PUBLIC_URL="https://github.com/${PUBLIC_REPO}.git"
KANIKO_IMAGE=${KANIKO_IMAGE:-ghcr.io/osscontainertools/kaniko:v1.27.2}   # as in ahornblatt-k8s image_build.rs
DEFAULT_SECRET="ahornblatt-studio-registry"                                 # REGISTRY_SECRET in ahornblatt-studio builds.rs
DEFAULT_NAMESPACE="ahornblatt-builds"                                       # BUILD_NAMESPACE in ahornblatt-k8s
MEM_REQUEST=${BUILDER_MEMORY_REQUEST:-4Gi}
MEM_LIMIT=${BUILDER_MEMORY_LIMIT:-12Gi}
CPU_REQUEST=${BUILDER_CPU_REQUEST:-2}
DEADLINE=${BUILDER_TIMEOUT_SECONDS:-7200}

usage() { sed -n '2,/^set -euo pipefail$/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; }
die() { echo "error: $*" >&2; exit 1; }
note() { echo "==> $*" >&2; }

CONTEXT_DIR="" MODE="" IMAGE="" VERSION="" PLATFORM="" PUBLIC_DIR=${AHORNBLATT_PUBLIC_DIR:-$HOME/ahornblatt-public}
KUBECONFIG_FILE="" KCONTEXT="" SECRET=$DEFAULT_SECRET NAMESPACE=$DEFAULT_NAMESPACE KEEP=0 DRY=0

[ $# -gt 0 ] || { usage; exit 1; }
case "$1" in
  -h|--help) usage; exit 0 ;;
  local|cluster) MODE=$1; shift ;;
  *) die "first argument must be 'local' or 'cluster' (see --help)" ;;
esac
while [ $# -gt 0 ]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --image|--version|--platform|--public-dir|--kubeconfig|--context|--registry-secret|--namespace|--context-dir)
      [ $# -ge 2 ] || die "$1 needs a value"
      case "$1" in
        --image) IMAGE=$2 ;; --version) VERSION=$2 ;; --platform) PLATFORM=$2 ;;
        --public-dir) PUBLIC_DIR=$2 ;; --kubeconfig) KUBECONFIG_FILE=$2 ;; --context) KCONTEXT=$2 ;;
        --registry-secret) SECRET=$2 ;; --namespace) NAMESPACE=$2 ;; --context-dir) CONTEXT_DIR=$2 ;;
      esac
      shift 2 ;;
    --keep) KEEP=1; shift ;;
    --dry-run) DRY=1; shift ;;
    *) die "unknown option '$1' (see --help)" ;;
  esac
done

[ -n "$IMAGE" ] || die "--image is required, e.g. --image registry.example.com/ahornblatt-builder:0.1.0"
case "$IMAGE" in
  *://*) die "--image must be a plain image reference like registry.example.com/name:tag, without a URL scheme" ;;
  *[[:space:]]*) die "--image must not contain whitespace" ;;
esac
if [ -n "$VERSION" ]; then
  case "$VERSION" in *[!0-9A-Za-z.+-]*) die "invalid --version '$VERSION'" ;; esac
fi

# kubectl with the chosen kubeconfig/context; an array keeps bash 3.2 happy under set -u.
KUBECTL=(kubectl)
[ -z "$KUBECONFIG_FILE" ] || KUBECTL+=(--kubeconfig "$KUBECONFIG_FILE")
[ -z "$KCONTEXT" ] || KUBECTL+=(--context "$KCONTEXT")
kc() { "${KUBECTL[@]}" "$@"; }

version_from_cargo() { # stdin: Cargo.toml; prints [workspace.package] version
  awk '/^\[/{in_ws = ($0 == "[workspace.package]")} in_ws && /^version[[:space:]]*=/{gsub(/.*=[[:space:]]*"|".*/, ""); print; exit}'
}

public_remote_ok() { # origin must be exactly agentsw0rk/ahornblatt over https or ssh
  local url; url=$(git -C "$1" remote get-url origin 2>/dev/null) || return 1
  case "$url" in
    https://github.com/${PUBLIC_REPO}|https://github.com/${PUBLIC_REPO}.git) return 0 ;;
    git@github.com:${PUBLIC_REPO}|git@github.com:${PUBLIC_REPO}.git) return 0 ;;
    ssh://git@github.com/${PUBLIC_REPO}|ssh://git@github.com/${PUBLIC_REPO}.git) return 0 ;;
  esac
  echo "error: origin of $1 is '$url', not ${PUBLIC_REPO}; refusing to build from it" >&2
  return 1
}

# Tag check and commit (peeled for annotated tags). Prints the commit.
resolve_tag() {
  local tag=$1 refs
  refs=$(git ls-remote "$PUBLIC_URL" "refs/tags/$tag" "refs/tags/$tag^{}") \
    || die "cannot reach $PUBLIC_URL to look for the tag $tag"
  [ -n "$refs" ] || die "the tag $tag does not exist in ${PUBLIC_REPO} (check: git ls-remote $PUBLIC_URL 'refs/tags/v*')"
  printf '%s\n' "$refs" | awk '/\^\{\}$/{p=$1} {c=$1} END{print (p != "" ? p : c)}'
}

if [ -n "$CONTEXT_DIR" ]; then
  [ "$MODE" = cluster ] || die "--context-dir works only in cluster mode"
  [ -n "$VERSION" ] || die "--context-dir needs --version (there is no tag to read it from)"
  { [ "$DRY" = 1 ] || [ -d "$CONTEXT_DIR" ]; } || die "--context-dir $CONTEXT_DIR is not a directory"
fi
if [ -z "$VERSION" ]; then
  if [ -f "$PUBLIC_DIR/Cargo.toml" ]; then
    VERSION=$(version_from_cargo < "$PUBLIC_DIR/Cargo.toml")
  elif [ "$DRY" = 0 ]; then
    VERSION=$(curl -fsSL "https://raw.githubusercontent.com/${PUBLIC_REPO}/main/Cargo.toml" | version_from_cargo) \
      || die "cannot read the version; pass --version"
  fi
  [ -n "$VERSION" ] || die "cannot determine the version (no public clone at $PUBLIC_DIR); pass --version"
  note "version $VERSION (from the public tree's Cargo.toml)"
fi
TAG="v$VERSION"

# Cleanup state lives in globals: an EXIT trap runs after the function that set it has
# returned, when its locals are gone (set -u would abort with "unbound variable").
JOB_NAME=""
WORKTREE_DIR=""
cleanup() {
  local rc=$?
  trap - EXIT
  if [ -n "$JOB_NAME" ]; then
    if [ "$KEEP" = 1 ]; then note "keeping Job $JOB_NAME in namespace $NAMESPACE"
    else kc delete job "$JOB_NAME" -n "$NAMESPACE" --ignore-not-found >/dev/null 2>&1 || true; fi
  fi
  if [ -n "$WORKTREE_DIR" ]; then
    git -C "$PUBLIC_DIR" worktree remove --force "$WORKTREE_DIR" >/dev/null 2>&1 || true
    rm -rf "$WORKTREE_DIR"
  fi
  exit "$rc"
}
trap cleanup EXIT

# ---------------------------------------------------------------- local
run_local() {
  local cluster_arch=""
  if [ -z "$PLATFORM" ]; then
    if [ "$DRY" = 0 ] && command -v kubectl >/dev/null 2>&1; then
      cluster_arch=$(kc get nodes -o jsonpath='{.items[*].status.nodeInfo.architecture}' 2>/dev/null || true)
      if [ -n "$cluster_arch" ] && [ "$(printf '%s\n' $cluster_arch | sort -u | wc -l | tr -d ' ')" = 1 ]; then
        PLATFORM="linux/$(printf '%s\n' $cluster_arch | sed -n '1p')"
        note "platform $PLATFORM (architecture of the cluster's nodes)"
      elif [ -n "$cluster_arch" ]; then
        note "the cluster's nodes have mixed architectures ($cluster_arch); defaulting to linux/amd64 (use --platform to choose)"
      fi
    fi
    if [ -z "$PLATFORM" ]; then
      PLATFORM="linux/amd64"
      note "platform $PLATFORM (default; pass --platform for another one)"
    fi
  fi
  if [ "$PLATFORM" = "linux/amd64" ] && [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ]; then
    note "warning: linux/amd64 on Apple Silicon runs emulated and is very slow (hours for this image)"
  fi

  local ctx="<worktree of $TAG>"
  if [ "$DRY" = 1 ]; then
    note "dry run: would use the public clone $PUBLIC_DIR (cloned from $PUBLIC_URL when missing) and a temporary worktree of $TAG"
  else
    command -v docker >/dev/null 2>&1 || die "docker not found"
    docker buildx version >/dev/null 2>&1 || die "docker buildx is not available"
    command -v git >/dev/null 2>&1 || die "git not found"
    resolve_tag "$TAG" >/dev/null
    if [ ! -d "$PUBLIC_DIR/.git" ]; then
      note "cloning $PUBLIC_URL to $PUBLIC_DIR"
      git clone "$PUBLIC_URL" "$PUBLIC_DIR"
    fi
    public_remote_ok "$PUBLIC_DIR" || exit 1
    git -C "$PUBLIC_DIR" fetch --tags --quiet origin
    git -C "$PUBLIC_DIR" rev-parse -q --verify "refs/tags/$TAG^{commit}" >/dev/null \
      || die "the tag $TAG is not in $PUBLIC_DIR after fetching"
    ctx=$(mktemp -d "${TMPDIR:-/tmp}/ahornblatt-builder.XXXXXX")
    WORKTREE_DIR=$ctx
    git -C "$PUBLIC_DIR" worktree add --detach "$ctx" "$TAG" >/dev/null
  fi

  local cmd=(docker buildx build --platform "$PLATFORM" -f "$ctx/docker/builder.Dockerfile"
    --build-arg "AHORNBLATT_VERSION=$VERSION" -t "$IMAGE" --push "$ctx")
  if [ "$DRY" = 1 ]; then
    printf '%q ' "${cmd[@]}"; echo
    return 0
  fi
  note "building and pushing $IMAGE from $TAG (platform $PLATFORM); this takes a long time"
  if ! "${cmd[@]}"; then
    echo "error: the build or push failed. If it was an authentication error, run: docker login ${IMAGE%%/*}" >&2
    exit 1
  fi
  note "pushed $IMAGE"
}

# ---------------------------------------------------------------- cluster
manifest() { # $1 job name, $2 commit
  cat <<EOF
apiVersion: batch/v1
kind: Job
metadata:
  name: $1
  namespace: $NAMESPACE
spec:
  backoffLimit: 0
  activeDeadlineSeconds: $DEADLINE
  template:
    spec:
      restartPolicy: Never
      containers:
        - name: kaniko
          image: $KANIKO_IMAGE
          args:
            - --context=git://github.com/${PUBLIC_REPO}.git#refs/tags/$TAG#$2
            - --dockerfile=docker/builder.Dockerfile
            - --build-arg=AHORNBLATT_VERSION=$VERSION
            - --destination=$IMAGE
            - --image-download-retry=3
            - --image-fs-extract-retry=3
            - --push-retry=3
          resources:
            requests:
              cpu: "$CPU_REQUEST"
              memory: $MEM_REQUEST
            limits:
              memory: $MEM_LIMIT
          volumeMounts:
            - name: registry
              mountPath: /kaniko/.docker
      volumes:
        - name: registry
          secret:
            secretName: $SECRET
            items:
              - key: .dockerconfigjson
                path: config.json
EOF
}

# kubectl run arguments for --context-dir: the pod's single container reads the tar from stdin.
context_run_args() { # $1 pod name
  local overrides
  overrides=$(cat <<EOF
{"spec":{"restartPolicy":"Never","activeDeadlineSeconds":$DEADLINE,"containers":[{"name":"$1","image":"$KANIKO_IMAGE","stdin":true,"stdinOnce":true,"args":["--context=tar://stdin","--dockerfile=docker/builder.Dockerfile","--build-arg=AHORNBLATT_VERSION=$VERSION","--destination=$IMAGE","--image-download-retry=3","--image-fs-extract-retry=3","--push-retry=3"],"resources":{"requests":{"cpu":"$CPU_REQUEST","memory":"$MEM_REQUEST"},"limits":{"memory":"$MEM_LIMIT"}},"volumeMounts":[{"name":"registry","mountPath":"/kaniko/.docker"}]}],"volumes":[{"name":"registry","secret":{"secretName":"$SECRET","items":[{"key":".dockerconfigjson","path":"config.json"}]}}]}}
EOF
)
  CONTEXT_RUN=("${KUBECTL[@]}" run "$1" -n "$NAMESPACE" --rm -i --quiet --restart=Never "--image=$KANIKO_IMAGE" "--overrides=$overrides")
}

run_cluster() {
  local job commit
  job="ahornblatt-builder-$(printf '%s' "$VERSION" | tr '.+' '--' | tr 'A-Z' 'a-z')-$(date +%Y%m%d%H%M%S)"
  if [ -n "$CONTEXT_DIR" ]; then
    context_run_args "$job"
    if [ "$DRY" = 1 ]; then
      note "dry run: nothing is applied; context $CONTEXT_DIR is streamed as tar://stdin"
      printf 'tar -C %q -czf - . | ' "$CONTEXT_DIR"; printf '%q ' "${CONTEXT_RUN[@]}"; echo
      return 0
    fi
  elif [ "$DRY" = 1 ]; then
    commit="<commit of $TAG, resolved with git ls-remote>"
    note "dry run: nothing is applied; the tag $TAG is not checked"
    manifest "$job" "$commit"
    return 0
  fi
  command -v kubectl >/dev/null 2>&1 || die "kubectl not found"
  if [ -z "$CONTEXT_DIR" ]; then
    commit=$(resolve_tag "$TAG")
    note "tag $TAG is commit $commit"
  fi
  kc get secret "$SECRET" -n "$NAMESPACE" >/dev/null 2>&1 || {
    cat >&2 <<EOF
error: Secret '$SECRET' not found in namespace '$NAMESPACE' (or the cluster is unreachable).
It holds the registry credentials Kaniko pushes with. ahornblatt studio creates it once the registry is set in
Settings -> Kubernetes and a build has run. Otherwise create it (the key must be .dockerconfigjson):
  kubectl -n $NAMESPACE create secret docker-registry $SECRET \\
    --docker-server=${IMAGE%%/*} --docker-username=<user> --docker-password=<token>
(the namespace must exist: kubectl create namespace $NAMESPACE). Or pass another Secret with --registry-secret.
EOF
    exit 1
  }
  note "resources: memory request $MEM_REQUEST, limit $MEM_LIMIT, cpu request $CPU_REQUEST, deadline ${DEADLINE}s (the studio's Job sets none; a Rust build of this image needs them)"
  if [ -n "$CONTEXT_DIR" ]; then
    note "streaming $CONTEXT_DIR into a Kaniko pod; this takes a long time"
    tar -C "$CONTEXT_DIR" -czf - . | "${CONTEXT_RUN[@]}" || die "the build pod failed (see the log above)"
    note "build succeeded: $IMAGE"
    return 0
  fi
  JOB_NAME=$job   # global: the EXIT trap runs after this function has returned
  manifest "$job" "$commit" | kc apply -f - >&2

  note "waiting for the pod of Job $job"
  local phase=""
  while :; do
    phase=$(kc get pods -n "$NAMESPACE" -l "job-name=$job" -o jsonpath='{.items[0].status.phase}' 2>/dev/null || true)
    case "$phase" in Running|Succeeded|Failed) break ;; esac
    sleep 3
  done
  kc logs -f -n "$NAMESPACE" "job/$job" || note "log stream ended early; checking the Job status"
  local ok fail
  while :; do
    ok=$(kc get job "$job" -n "$NAMESPACE" -o jsonpath='{.status.succeeded}' 2>/dev/null || true)
    fail=$(kc get job "$job" -n "$NAMESPACE" -o jsonpath='{.status.failed}' 2>/dev/null || true)
    [ -z "$ok" ] || [ "$ok" = 0 ] || { note "build succeeded: $IMAGE"; return 0; }
    [ -z "$fail" ] || [ "$fail" = 0 ] || die "the build Job failed (see the log above; Job $job)"
    sleep 5
  done
}

if [ "$MODE" = local ]; then run_local; else run_cluster; fi
[ "$DRY" = 1 ] || note "built and pushed $IMAGE"
echo "Image: $IMAGE" >&2
echo "Next: set  [harness] builder_image = \"$IMAGE\"  in the workspace's ahornblatt.toml and regenerate the harness project." >&2
