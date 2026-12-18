//! The NetworkPolicy of `egress::plan` for the hosts of tool grants that name a Service of the
//! cluster without a port (they were `fetch` hosts, ADR-0141 stage 4 moved them into grants), against
//! a fake Kubernetes API server.

use std::collections::BTreeMap;
use std::net::IpAddr;

use ahornblatt_agent_deploy::egress::{EgressOptions, Plan, Resolver, plan};
use ahornblatt_egress::{Destination, Phase};
use ahornblatt_k8s::testing::FakeCluster;
use serde_json::{Value, json};

fn host(name: &str, port: Option<u16>) -> Destination {
    Destination {
        scheme: Some("https".into()),
        host: Some(name.into()),
        port,
        any_port: port.is_none(),
        purpose: "package tool fetch (network)".into(),
        pointer: "/tool_packages/0/network/fetch/allowed_hosts/0".into(),
        phase: Phase::Run,
        from_env: None,
    }
}

fn service(namespace: &str, name: &str, ports: Value) -> (String, Value) {
    (
        format!("/api/v1/namespaces/{namespace}/services/{name}"),
        json!({"apiVersion": "v1", "kind": "Service",
            "metadata": {"name": name, "namespace": namespace}, "spec": {"ports": ports}}),
    )
}

async fn planned(
    fake: &FakeCluster,
    dns: BTreeMap<String, Vec<IpAddr>>,
    hosts: &[Destination],
) -> Plan {
    plan(
        &fake.cluster(),
        &Resolver::Fixed(dns),
        "reviewer",
        "reviewer",
        hosts,
        &EgressOptions::default(),
    )
    .await
}

fn rules(policy: &Value) -> Vec<Value> {
    policy["spec"]["egress"].as_array().unwrap().clone()
}

fn ports_of(rule: &Value) -> Vec<u64> {
    rule["ports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|port| port["port"].as_u64().unwrap())
        .collect()
}

fn namespace_rule(policy: &Value, namespace: &str) -> Option<Value> {
    rules(policy).into_iter().find(|rule| {
        rule["to"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"]
            == namespace
            && rule["to"][0].get("podSelector").is_none()
    })
}

#[tokio::test]
async fn a_granted_host_in_the_cluster_is_allowed_on_every_pod_port_of_its_service() {
    let fake = FakeCluster::new();
    let (path, object) = service(
        "target",
        "target",
        json!([{"port": 8080, "targetPort": 8080}, {"port": 8443, "targetPort": 8443},
            {"port": 9000, "targetPort": 9001}]),
    );
    fake.insert(&path, object);

    let plan = planned(
        &fake,
        BTreeMap::new(),
        &[
            host("target.target.svc", None),
            host("example.com", Some(443)),
        ],
    )
    .await;

    assert_eq!(
        ports_of(&namespace_rule(&plan.policy, "target").unwrap()),
        [8080, 8443, 9001]
    );
    assert!(
        plan.warnings.iter().all(|w| !w.contains("has no port")),
        "{:?}",
        plan.warnings
    );
    assert!(
        plan.notes.iter().any(|n| n.contains("any port")),
        "{:?}",
        plan.notes
    );
}

#[tokio::test]
async fn a_wildcard_granted_host_allows_the_namespace_without_a_port_restriction() {
    let fake = FakeCluster::new();

    let plan = planned(&fake, BTreeMap::new(), &[host("*.target.svc", None)]).await;

    let rule = namespace_rule(&plan.policy, "target").unwrap();
    assert!(rule.get("ports").is_none(), "{rule}");
}

#[tokio::test]
async fn a_granted_service_that_is_not_there_allows_the_namespace_with_a_warning() {
    let fake = FakeCluster::new();

    let plan = planned(&fake, BTreeMap::new(), &[host("target.target.svc", None)]).await;

    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("Service target/target not found")),
        "{:?}",
        plan.warnings
    );
    let rule = namespace_rule(&plan.policy, "target").unwrap();
    assert!(rule.get("ports").is_none(), "{rule}");
}

/// A Service names its target ports (`http` and `mtls`), so a granted host that is another agent
/// of the cluster used to open the whole namespace. The names are resolved through the container
/// ports of the Deployment the Service selects.
#[tokio::test]
async fn named_target_ports_are_resolved_through_the_deployment_the_service_selects() {
    let fake = FakeCluster::new();
    let (path, mut object) = service(
        "target",
        "target",
        json!([{"name": "http", "port": 8080, "targetPort": "http"},
            {"name": "mtls", "port": 8443, "targetPort": "mtls"}]),
    );
    object["spec"]["selector"] = json!({"ahornblatt.io/agent": "target"});
    fake.insert(&path, object);
    fake.insert(
        "/apis/apps/v1/namespaces/target/deployments/target",
        json!({"apiVersion": "apps/v1", "kind": "Deployment",
            "metadata": {"name": "target", "namespace": "target"},
            "spec": {"template": {
                "metadata": {"labels": {"ahornblatt.io/agent": "target", "app.kubernetes.io/name": "ahornblatt"}},
                "spec": {"containers": [{"name": "ahornblatt", "ports": [
                    {"name": "http", "containerPort": 8080}, {"name": "mtls", "containerPort": 8443}]}]}}}}),
    );

    let plan = planned(&fake, BTreeMap::new(), &[host("target.target.svc", None)]).await;

    let rule = namespace_rule(&plan.policy, "target").unwrap();
    assert_eq!(ports_of(&rule), [8080, 8443], "{rule}");
    assert!(
        plan.warnings
            .iter()
            .all(|w| !w.contains("names its target port"))
    );
}

#[tokio::test]
async fn a_granted_host_behind_an_external_ip_of_a_service_is_allowed_to_its_pods_too() {
    let fake = FakeCluster::new();
    let (path, mut object) = service(
        "edge",
        "gateway",
        json!([{"port": 443, "targetPort": 8443}]),
    );
    object["spec"]["selector"] = json!({"app": "gateway"});
    object["spec"]["externalIPs"] = json!(["10.0.0.7"]);
    fake.insert(&path, object);
    let dns = BTreeMap::from([("example.com".to_owned(), vec!["10.0.0.7".parse().unwrap()])]);

    let plan = planned(&fake, dns, &[host("example.com", Some(443))]).await;

    assert!(
        plan.notes.iter().any(|n| n.contains(
            "egress: example.com resolves to the LoadBalancer of edge/gateway; allowing its pods (port 8443)"
        )),
        "{:?}",
        plan.notes
    );
    let pods = rules(&plan.policy)
        .into_iter()
        .find(|rule| rule["to"][0]["podSelector"]["matchLabels"]["app"] == "gateway")
        .expect("a rule for the gateway pods");
    assert_eq!(ports_of(&pods), [8443]);
    assert!(
        rules(&plan.policy)
            .iter()
            .any(|rule| rule["to"][0]["ipBlock"]["cidr"] == "0.0.0.0/0"),
        "{}",
        plan.policy
    );
}

#[tokio::test]
async fn a_host_that_the_clusters_dns_serves_from_a_loadbalancer_gets_the_pods_rule_although_the_local_resolver_differs()
 {
    let fake = FakeCluster::new();
    let (path, mut object) = service(
        "kube-system",
        "traefik",
        json!([{"port": 443, "targetPort": 8443}]),
    );
    object["spec"]["selector"] = json!({"app": "traefik"});
    object["status"] = json!({"loadBalancer": {"ingress": [{"ip": "192.168.178.189"}]}});
    fake.insert(&path, object);
    // Split DNS of the cluster (k3s: coredns-custom); the machine of the operator sees the public address.
    fake.insert(
        "/api/v1/namespaces/kube-system/configmaps/coredns-custom",
        json!({"apiVersion": "v1", "kind": "ConfigMap",
            "metadata": {"name": "coredns-custom", "namespace": "kube-system"},
            "data": {"entra.server": "entra.example.com:53 {\n  hosts {\n    192.168.178.189 entra.example.com # lan\n    fallthrough\n  }\n}\n"}}),
    );
    let dns = BTreeMap::from([(
        "entra.example.com".to_owned(),
        vec!["203.0.113.5".parse().unwrap()],
    )]);

    let plan = planned(&fake, dns, &[host("entra.example.com", Some(443))]).await;

    assert!(
        plan.notes.iter().any(|n| n.contains(
            "egress: entra.example.com resolves to the LoadBalancer of kube-system/traefik (by the cluster's DNS); allowing its pods (port 8443)"
        )),
        "{:?}",
        plan.notes
    );
    let pods = rules(&plan.policy)
        .into_iter()
        .find(|rule| rule["to"][0]["podSelector"]["matchLabels"]["app"] == "traefik")
        .expect("a rule for the traefik pods");
    assert_eq!(ports_of(&pods), [8443]);
}
