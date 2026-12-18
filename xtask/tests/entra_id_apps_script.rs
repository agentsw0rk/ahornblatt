//! examples/delegation/entra-id-apps.sh against a fake az on PATH (a script that keeps the applications in
//! JSON files and records every call): the first run creates and completes both applications and
//! consents, the second creates nothing, a refused consent prints the consent URL and still succeeds,
//! --dry-run writes nothing, and no secret of az's answers reaches the output.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ahornblatt_test::{TestDir, write_script};
use serde_json::Value;

const FAKE_AZ: &str = r##"#!/usr/bin/env bash
# Fake az: state in $FAKE_AZ (apps.json, sps.json, grants.json), every call in $FAKE_AZ/calls.log.
set -eu
d=$FAKE_AZ
echo "$*" >> "$d/calls.log"
for f in apps sps grants; do [ -f "$d/$f.json" ] || echo '[]' > "$d/$f.json"; done
upd() { jq "$2" "$d/$1.json" > "$d/$1.tmp" && mv "$d/$1.tmp" "$d/$1.json"; }
arg() { local k=$1; shift; while [ $# -gt 0 ]; do [ "$1" = "$k" ] && { echo "$2"; return; }; shift; done; }
case "$1 $2 $3" in
  "account show -o") [ -z "${FAKE_AZ_LOGGED_OUT:-}" ] || { echo "Please run 'az login'" >&2; exit 1; }
    echo '{"tenantId":"tenant-1","user":{"name":"owner@example.com"}}' ;;
  "ad app list")
    jq -c --arg n "$(arg --display-name "$@")" '[.[] | select(.displayName | startswith($n))]' "$d/apps.json" ;;
  "ad app create")
    n=$(jq length "$d/apps.json"); name=$(arg --display-name "$@")
    app=$(jq -cn --arg name "$name" --arg n "$n" '{id: ("obj-" + $n), appId: ("00000000-0000-0000-0000-00000000000" + $n),
      displayName: $name, signInAudience: "AzureADMyOrg", identifierUris: [], api: {oauth2PermissionScopes: []},
      isFallbackPublicClient: false, requiredResourceAccess: [],
      passwordCredentials: [{secretText: "S3CRET-CANARY"}], keyCredentials: [{key: "eyJCANARY.jwt.like"}]}')
    upd apps ". + [$app]"; echo "$app" ;;
  "rest --method PATCH")
    url=$(arg --url "$@"); body=$(arg --body "$@")
    upd apps "map(if .id == \"${url##*/}\" then . * $body else . end)" ;;
  "rest --method GET") jq -c '{value: .}' "$d/grants.json" ;;
  "ad sp list")
    id=$(arg --filter "$@" | sed "s/.*'\(.*\)'.*/\1/"); jq -c --arg id "$id" '[.[] | select(.appId == $id)]' "$d/sps.json" ;;
  "ad sp create")
    id=$(arg --id "$@"); sp=$(jq -cn --arg id "$id" '{id: ("sp-" + $id), appId: $id}')
    upd sps ". + [$sp]"; echo "$sp" ;;
  "ad app permission")
    [ -z "${FAKE_AZ_CONSENT_FAIL:-}" ] || { echo "Insufficient privileges to complete the operation." >&2; exit 1; }
    app=$(arg --id "$@")
    jq -r --arg app "$app" '.[] | select(.appId == $app) | .requiredResourceAccess[].resourceAppId' "$d/apps.json" |
      while read -r res; do
        upd grants ". + [{clientId: \"sp-$app\", resourceId: \"sp-$res\", scope: \"access_as_user\", consentType: \"AllPrincipals\"}]"
      done ;;
  *) echo "fake az: unexpected call: $*" >&2; exit 99 ;;
esac
"##;

struct Fixture {
    _scratch: TestDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let scratch = TestDir::new("entra-id-apps-test");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("state")).unwrap();
        write_script(root.join("bin/az"), FAKE_AZ);
        Fixture {
            _scratch: scratch,
            root,
        }
    }

    fn run(&self, args: &[&str], envs: &[(&str, &str)]) -> Output {
        let script =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/delegation/entra-id-apps.sh");
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        Command::new("bash")
            .arg(script)
            .args(args)
            .env("PATH", path)
            .env("FAKE_AZ", self.root.join("state"))
            .envs(envs.iter().copied())
            .output()
            .unwrap()
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.root.join("state/calls.log")).unwrap_or_default()
    }

    fn state(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(format!("state/{name}.json"))).unwrap_or_default()
    }

    fn apps(&self) -> Value {
        serde_json::from_str(&self.state("apps")).unwrap()
    }
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The calls that change something in the fake tenant.
fn writes(calls: &str) -> usize {
    calls
        .lines()
        .filter(|l| {
            l.starts_with("ad app create")
                || l.starts_with("rest --method PATCH")
                || l.starts_with("ad sp create")
                || l.starts_with("ad app permission")
        })
        .count()
}

#[test]
fn first_run_creates_and_completes_both_applications_and_consents() {
    let f = Fixture::new();
    let out = f.run(&[], &[]);
    assert!(out.status.success(), "{}", text(&out));
    let apps = f.apps();
    let (api, cli) = (&apps[0], &apps[1]);
    assert_eq!(api["displayName"], "ahornblatt identity API");
    assert_eq!(api["identifierUris"][0], "api://ahornblatt-identity");
    assert_eq!(api["signInAudience"], "AzureADMyOrg");
    assert_eq!(api["api"]["requestedAccessTokenVersion"], 2);
    let scope = &api["api"]["oauth2PermissionScopes"][0];
    assert_eq!(scope["value"], "access_as_user");
    assert_eq!(scope["type"], "User");
    assert_eq!(scope["isEnabled"], true);
    assert_eq!(cli["isFallbackPublicClient"], true);
    let access = &cli["requiredResourceAccess"][0];
    assert_eq!(access["resourceAppId"], api["appId"]);
    assert_eq!(access["resourceAccess"][0]["id"], scope["id"]);
    assert_eq!(access["resourceAccess"][0]["type"], "Scope");
    assert_eq!(f.state("sps").matches("\"appId\"").count(), 2);
    assert_eq!(f.state("grants").matches("access_as_user").count(), 1);

    let stdout = String::from_utf8_lossy(&out.stdout);
    let api_id = api["appId"].as_str().unwrap();
    let cli_id = cli["appId"].as_str().unwrap();
    for want in [
        "tenant                       tenant-1".to_string(),
        format!("--audience {api_id}"),
        "--audience api://ahornblatt-identity".to_string(),
        "--issuer https://login.microsoftonline.com/tenant-1/v2.0".to_string(),
        format!(
            "ahornblatt login --tenant tenant-1 \\\n  --client-id {cli_id} --scope api://ahornblatt-identity/access_as_user"
        ),
        "authority  https://login.microsoftonline.com".to_string(),
        "https://login.microsoftonline.com/tenant-1/discovery/v2.0/keys".to_string(),
    ] {
        assert!(stdout.contains(&want), "missing {want:?} in:\n{stdout}");
    }
    assert!(!stdout.contains("--jwks-url"));
}

#[test]
fn second_run_changes_nothing() {
    let f = Fixture::new();
    assert!(f.run(&[], &[]).status.success());
    let before = (f.state("apps"), f.state("sps"), f.state("grants"));
    let writes_before = writes(&f.calls());
    let out = f.run(&[], &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(writes(&f.calls()), writes_before, "{}", f.calls());
    assert_eq!(before, (f.state("apps"), f.state("sps"), f.state("grants")));
}

#[test]
fn refused_consent_prints_the_consent_url_and_succeeds() {
    let f = Fixture::new();
    let out = f.run(&[], &[("FAKE_AZ_CONSENT_FAIL", "1")]);
    assert!(out.status.success(), "{}", text(&out));
    let cli_id = f.apps()[1]["appId"].as_str().unwrap().to_string();
    let all = text(&out);
    assert!(
        all.contains(&format!(
            "https://login.microsoftonline.com/tenant-1/adminconsent?client_id={cli_id}"
        )),
        "{all}"
    );
    assert!(all.contains("ahornblatt login --tenant tenant-1"), "{all}");
}

#[test]
fn dry_run_writes_nothing() {
    let f = Fixture::new();
    let out = f.run(&["--dry-run"], &[]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(writes(&f.calls()), 0, "{}", f.calls());
    assert!(text(&out).contains("would be created"), "{}", text(&out));
}

#[test]
fn output_never_contains_secrets_of_az_answers() {
    let f = Fixture::new();
    let all = text(&f.run(&[], &[]));
    assert!(
        !all.contains("S3CRET-CANARY") && !all.contains("eyJ"),
        "{all}"
    );
}

#[test]
fn stops_with_a_message_when_az_is_not_signed_in() {
    let f = Fixture::new();
    let out = f.run(&[], &[("FAKE_AZ_LOGGED_OUT", "1")]);
    assert!(!out.status.success());
    assert!(text(&out).contains("run az login first"), "{}", text(&out));
}

#[test]
fn stops_when_az_is_signed_in_to_another_tenant() {
    let f = Fixture::new();
    let out = f.run(&["--tenant", "tenant-2"], &[]);
    assert!(!out.status.success());
    assert!(
        text(&out).contains("az login --tenant tenant-2"),
        "{}",
        text(&out)
    );
    assert_eq!(writes(&f.calls()), 0);
}
