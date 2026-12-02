# Settings of the whole setup, in one place. Source it before running render.sh and
# setup-openbao.sh:   . ./env.sh
#
# TRUST_DOMAIN must be the `trust_domain` of the SPIRE server and agent configuration. It shows
# up in every SPIFFE ID (spiffe://<trust domain>/ns/<namespace>/sa/<service account>), in the
# `bound_subject` of the OpenBao role and in the configuration of the OIDC discovery provider.
# Works sourced from bash and zsh. A TRUST_DOMAIN that is set (or in .env) is never
# overwritten; the default applies only when it is not found. On an error (message on stderr) the
# script stops with return and leaves all variables of the caller untouched.
_gw_here=
if [ -n "${BASH_VERSION:-}" ]; then
  eval '_gw_here=${BASH_SOURCE[0]}'
elif [ -n "${ZSH_VERSION:-}" ]; then
  eval '_gw_here=${(%):-%x}'
else
  _gw_here=$0
fi
# shellcheck source=../lib/env-value.sh
. "$(dirname -- "$_gw_here")/../lib/env-value.sh" || { unset _gw_here; return 2; }
unset _gw_here
_gw_trust=$(setting TRUST_DOMAIN); _gw_rc=$?
case $_gw_rc in
  0) ;;
  1) _gw_trust=agentswork.de ;;
  *) unset _gw_trust _gw_rc; return 2 ;;
esac
# The ahornblatt image comes from a private registry: from the environment, else from .env at the
# repository root (see .env.example); there is no default, render.sh refuses to fill the Job
# manifest without it.
_gw_image=$(setting AHORNBLATT_IMAGE); _gw_rc=$?
case $_gw_rc in
  0|1) ;;
  *) unset _gw_trust _gw_image _gw_rc; return 2 ;;
esac
export TRUST_DOMAIN="$_gw_trust"
if [ "$_gw_rc" -eq 0 ]; then export AHORNBLATT_IMAGE="$_gw_image"; else unset AHORNBLATT_IMAGE; fi
unset _gw_trust _gw_image _gw_rc

# Where ahornblatt runs.
export NAMESPACE="${NAMESPACE:-agents}"
export SERVICE_ACCOUNT="${SERVICE_ACCOUNT:-ahornblatt}"

# The ahornblatt image comes from a private registry: set it, and create the pull secret
# `registry-credentials` in $NAMESPACE (see README.md).
# From the environment, else from .env at the repository root (see .env.example); there is no default,
# render.sh refuses to fill the Job manifest without it.
if AHORNBLATT_IMAGE="$(setting AHORNBLATT_IMAGE)"; then export AHORNBLATT_IMAGE; else unset AHORNBLATT_IMAGE; fi

# The OIDC discovery provider. It needs a SPIFFE ID of its own, so its namespace must not be in
# `ignoreNamespaces` of spire-controller-manager – that list usually contains spire-system, hence
# a namespace of its own.
export OIDC_NAMESPACE="${OIDC_NAMESPACE:-spire-oidc}"
export OIDC_SERVICE="${OIDC_SERVICE:-spire-oidc-discovery-provider.${OIDC_NAMESPACE}.svc}"

# OpenBao.
export BAO_ADDR="${BAO_ADDR:-http://openbao.openbao.svc:8200}"
export JWT_MOUNT="${JWT_MOUNT:-jwt}"
export AUDIENCE="${AUDIENCE:-openbao}"
export ROLE="${ROLE:-ahornblatt-agents}"
export POLICY="${POLICY:-ahornblatt-agents}"
export KV_MOUNT="${KV_MOUNT:-kv}"
export SECRET_PATH="${SECRET_PATH:-agents/reviewer}"
export SECRET_FIELD="${SECRET_FIELD:-jira}"
# Where OpenBao fetches the signing keys of the JWT-SVIDs (the discovery provider's /keys).
export JWKS_URL="${JWKS_URL:-http://${OIDC_SERVICE}/keys}"
