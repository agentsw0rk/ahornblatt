#!/usr/bin/env bash
# Registers the applications of delegation (ADR-0111) in a REAL Entra ID with the Azure CLI and prints
# what `ahornblatt-k8-ops identity install` and `ahornblatt login` need. The counterpart of entra-local-apps.sh.
# Run it by hand after `az login` as someone who may register applications (and, for the consent, grant
# admin consent). It never asks for or stores a token and prints no secret. Idempotent: an application
# is found by its display name and created only if missing; what is found is checked and completed.
#
#   ./entra-id-apps.sh [--tenant <id>] [--dry-run]
#
#   --tenant ID  the tenant (default: the tenant of the current az account; az must be signed in to it)
#   --dry-run    reads only: says what would be created or changed, writes nothing
#   API_URI      the identifier URI of the ahornblatt identity API (default api://ahornblatt-identity)
#
# What it does:
#   1. "ahornblatt identity API": identifier URI, delegated scope access_as_user (users and admins
#      consent, enabled; an existing scope keeps its id), access token version 2, audience AzureADMyOrg,
#      a service principal.
#   2. "ahornblatt CLI": public client flows allowed, no redirect URI, permission on access_as_user, a
#      service principal, admin consent (without the rights for it the script prints the consent URL
#      and goes on).
#   There is no third application ("ahornblatt identity service", a confidential client) in this stage:
#   it is needed only from the consent flow of ADR-0125 on, and OBO and federated credentials are
#   not checked yet.
#
# Needs bash, az, jq, and uuidgen or /proc/sys/kernel/random/uuid (only for a new scope id).
set -euo pipefail

API_URI=${API_URI:-api://ahornblatt-identity}
SCOPE=access_as_user
API_NAME="ahornblatt identity API"
CLI_NAME="ahornblatt CLI"
GRAPH=https://graph.microsoft.com/v1.0
TENANT=""
DRY=0

die() { echo "error: $*" >&2; exit 1; }
say() { echo "$*" >&2; }

while [ $# -gt 0 ]; do
  case $1 in
    --tenant) [ $# -ge 2 ] || die "--tenant needs a value"; TENANT=$2; shift 2 ;;
    --dry-run) DRY=1; shift ;;
    -h|--help) sed -n '2,/^set -e/p' "$0" | sed '$d'; exit 0 ;;
    *) die "unknown option: $1 (see --help)" ;;
  esac
done

command -v az >/dev/null || die "az is needed (Azure CLI, https://aka.ms/installazurecli)"
command -v jq >/dev/null || die "jq is needed"
account=$(az account show -o json 2>/dev/null) || die "az is not signed in: run az login first"
account_tenant=$(jq -r .tenantId <<<"$account")
[ -n "$TENANT" ] || TENANT=$account_tenant
[ "$TENANT" = "$account_tenant" ] ||
  die "az is signed in to tenant $account_tenant, not $TENANT: run az login --tenant $TENANT first"
[ "$DRY" = 0 ] || say "dry run: nothing is written"

new_uuid() {
  if command -v uuidgen >/dev/null; then uuidgen | tr 'A-Z' 'a-z'
  elif [ -r /proc/sys/kernel/random/uuid ]; then cat /proc/sys/kernel/random/uuid
  else die "uuidgen is needed"; fi
}

# ensure_app NAME: prints the application (Graph JSON), creating it if missing; under --dry-run a
# missing one is printed as {}.
ensure_app() {
  local name=$1 found
  found=$(az ad app list --display-name "$name" -o json |
    jq -c --arg n "$name" '[.[] | select(.displayName == $n)] | first // empty')
  if [ -n "$found" ]; then
    say "application \"$name\": found ($(jq -r .appId <<<"$found"))"
    printf '%s\n' "$found"
  elif [ "$DRY" = 1 ]; then
    say "application \"$name\": would be created"
    echo '{}'
  else
    found=$(az ad app create --display-name "$name" --sign-in-audience AzureADMyOrg -o json) ||
      die "could not create \"$name\" (needs the right to register applications)"
    say "application \"$name\": created ($(jq -r .appId <<<"$found"))"
    printf '%s\n' "$found"
  fi
}

# patch_app APP_JSON BODY WHAT: one PATCH on Microsoft Graph (az ad app update cannot set all of it).
patch_app() {
  local object_id
  object_id=$(jq -r '.id // empty' <<<"$1")
  if [ "$DRY" = 1 ] || [ -z "$object_id" ]; then say "$3: would be set"; return 0; fi
  az rest --method PATCH --url "$GRAPH/applications/$object_id" \
    --headers 'Content-Type=application/json' --body "$2" >/dev/null ||
    die "could not update the application: $3"
  say "$3: set"
}

# ensure_sp APP_ID LABEL: prints the service principal's object id (nothing when it would be created).
ensure_sp() {
  local sp
  sp=$(az ad sp list --filter "appId eq '$1'" -o json | jq -r 'first.id // empty')
  if [ -n "$sp" ]; then
    say "service principal of $2: found"
    printf '%s\n' "$sp"
  elif [ "$DRY" = 1 ] || [ "$1" = null ]; then
    say "service principal of $2: would be created"
  else
    sp=$(az ad sp create --id "$1" -o json | jq -r .id) || die "could not create the service principal of $2"
    say "service principal of $2: created"
    printf '%s\n' "$sp"
  fi
}

# 1. The API people's tokens are for.
api=$(ensure_app "$API_NAME")
api_id=$(jq -r '.appId // "null"' <<<"$api")
scope_id=$(jq -r --arg s "$SCOPE" '[.api.oauth2PermissionScopes[]? | select(.value == $s)] | first.id // empty' <<<"$api")
[ -n "$scope_id" ] || scope_id=$(new_uuid)
if jq -e --arg u "$API_URI" --arg s "$SCOPE" '
    (.identifierUris // [] | index($u)) != null
    and .signInAudience == "AzureADMyOrg"
    and .api.requestedAccessTokenVersion == 2
    and any(.api.oauth2PermissionScopes[]?; .value == $s and .isEnabled == true and .type == "User")' \
  <<<"$api" >/dev/null; then
  say "$API_NAME: identifier URI, scope $SCOPE, token version 2: unchanged"
else
  body=$(jq -cn --argjson app "$api" --arg u "$API_URI" --arg s "$SCOPE" --arg id "$scope_id" '
    {identifierUris: ((($app.identifierUris // []) + [$u]) | unique),
     signInAudience: "AzureADMyOrg",
     api: {requestedAccessTokenVersion: 2,
           oauth2PermissionScopes:
             ([($app.api.oauth2PermissionScopes // [])[] | select(.value != $s)] + [{
               id: $id, value: $s, type: "User", isEnabled: true,
               adminConsentDisplayName: "Act on behalf of the signed-in person",
               adminConsentDescription: "Lets ahornblatt act on behalf of the signed-in person.",
               userConsentDisplayName: "Act on your behalf",
               userConsentDescription: "Lets ahornblatt act on your behalf."}])}}')
  patch_app "$api" "$body" "$API_NAME: identifier URI $API_URI, scope $SCOPE, token version 2"
fi
api_sp=$(ensure_sp "$api_id" "$API_NAME")

# 2. The CLI: a public client (device code flow), no redirect URI.
cli=$(ensure_app "$CLI_NAME")
cli_id=$(jq -r '.appId // "null"' <<<"$cli")
if jq -e --arg a "$api_id" --arg s "$scope_id" '
    .isFallbackPublicClient == true
    and .signInAudience == "AzureADMyOrg"
    and any(.requiredResourceAccess[]?; .resourceAppId == $a and any(.resourceAccess[]?; .id == $s and .type == "Scope"))' \
  <<<"$cli" >/dev/null; then
  say "$CLI_NAME: public client flows, permission on $SCOPE: unchanged"
else
  body=$(jq -cn --argjson app "$cli" --arg a "$api_id" --arg s "$scope_id" '
    {isFallbackPublicClient: true, signInAudience: "AzureADMyOrg",
     requiredResourceAccess:
       ([($app.requiredResourceAccess // [])[] | select(.resourceAppId != $a)]
        + [{resourceAppId: $a, resourceAccess: [{id: $s, type: "Scope"}]}])}')
  patch_app "$cli" "$body" "$CLI_NAME: public client flows, permission on $SCOPE"
fi
cli_sp=$(ensure_sp "$cli_id" "$CLI_NAME")

# Admin consent for the CLI's permission; without the rights it is the admin's to give.
consent_url="https://login.microsoftonline.com/$TENANT/adminconsent?client_id=$cli_id"
granted=0
if [ -n "$cli_sp" ] && [ -n "$api_sp" ]; then
  granted=$(az rest --method GET --url "$GRAPH/oauth2PermissionGrants?\$filter=clientId eq '$cli_sp'" -o json |
    jq -r --arg r "$api_sp" --arg s "$SCOPE" '
      [.value[]? | select(.resourceId == $r and .consentType == "AllPrincipals"
                          and (.scope | split(" ") | index($s)))] | length')
fi
if [ "$granted" != 0 ]; then
  say "admin consent: unchanged (already granted)"
elif [ "$DRY" = 1 ]; then
  say "admin consent: would be granted"
elif consent_err=$(az ad app permission admin-consent --id "$cli_id" 2>&1 >/dev/null); then
  say "admin consent: granted"
else
  say "admin consent: not granted ($(head -n1 <<<"$consent_err" | cut -c1-200))"
  say "  ask an admin of the tenant to open: $consent_url"
fi

[ "$DRY" = 0 ] || { say "dry run: nothing was written"; exit 0; }

cat <<OUT

tenant                       $TENANT
ahornblatt identity API      $api_id  ($API_URI, scope $SCOPE)
ahornblatt CLI               $cli_id

ahornblatt-k8-ops identity install --image <ahornblatt CLI image> \\
  --pull-secret <namespace>/<name of the image pull secret; leave out for a public image> \\
  --tenant $TENANT \\
  --issuer https://login.microsoftonline.com/$TENANT/v2.0 \\
  --audience $api_id \\
  --audience $API_URI

ahornblatt login --tenant $TENANT \\
  --client-id $cli_id --scope $API_URI/$SCOPE

ahornblatt studio, Settings > Entra sign-in:
  authority  https://login.microsoftonline.com
  tenant     $TENANT
  client ID  $cli_id
  scope      $API_URI/$SCOPE

Check that a pod reaches the keys (200 is good):
kubectl run jwks-probe --rm -i --restart=Never --image=curlimages/curl:8.11.1 -- \\
  curl -sS -o /dev/null -w '%{http_code}\\n' --max-time 10 https://login.microsoftonline.com/$TENANT/discovery/v2.0/keys
OUT
