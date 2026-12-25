use super::*;
use http::Response;
use tower::service_fn;

fn fake(status: u16, body: &'static str) -> kube::Client {
    let transport = service_fn(move |request: Request<Body>| async move {
        assert_eq!(request.method(), Method::GET);
        if request.uri().path() != "/api/v1/nodes" {
            return Response::builder().body(Body::from(br#"{"metadata":{},"items":[]}"#.to_vec()));
        }
        assert_eq!(
            request.uri().query().unwrap().trim_start_matches('&'),
            "limit=500"
        );
        Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(Body::from(body.as_bytes().to_vec()))
    });
    ClientBuilder::new(transport, "default")
        .with_layer(&FilterLayer::new(allow_read))
        .build()
}

#[tokio::test]
async fn empty_inventory_is_valid() {
    let provider = fake(
        200,
        r#"{"kind":"NodeList","apiVersion":"v1","metadata":{},"items":[]}"#,
    );
    assert_eq!(
        Kubernetes::start(provider, "test".into())
            .await
            .unwrap()
            .cluster()
            .unwrap()
            .nodes
            .total,
        0
    );
}

#[tokio::test]
async fn forbidden_and_malformed_responses_fail_closed() {
    let denied = fake(
        403,
        r#"{"kind":"Status","status":"Failure","message":"private","reason":"Forbidden","code":403}"#,
    );
    assert!(Kubernetes::start(denied, "test".into()).await.is_err());
    assert!(
        Kubernetes::start(fake(200, "private"), "test".into())
            .await
            .is_err()
    );
}

#[test]
fn filter_denies_writes_and_unapproved_reads() {
    for method in ["POST", "PUT", "PATCH", "DELETE", "CONNECT", "HEAD"] {
        assert!(
            allow_read(
                Request::builder()
                    .method(method)
                    .uri("/api/v1/nodes?limit=500")
                    .body(Body::empty())
                    .unwrap()
            )
            .is_err()
        );
    }
    for path in [
        "/api/v1/secrets",
        "/api/v1/namespaces/kube-system",
        "/api/v1/namespaces?limit=500&watch=true",
        "/api/v1/namespaces/default/secrets?limit=500",
        "/api/v1/nodes",
        "/api/v1/nodes?limit=500&watch=true",
        "/api/v1/nodes/a/proxy",
        "/api/v1/namespaces/demo/pods/p/exec",
        "/api/v1/namespaces/demo/pods/p/portforward",
        "https://other.invalid/api/v1/nodes?limit=500",
    ] {
        assert!(allow_read(Request::get(path).body(Body::empty()).unwrap()).is_err());
    }
}

fn fixture(auth: &str) -> Kubeconfig {
    Kubeconfig::from_yaml(&format!(
        r#"
current-context: wrong
contexts:
- name: demo
  context: {{cluster: local, user: reader}}
clusters:
- name: local
  cluster: {{server: "https://fixture.invalid"}}
users:
- name: reader
  user: {{{auth}}}
"#
    ))
    .unwrap()
}

#[tokio::test]
async fn explicit_context_and_token_only() {
    let config = local_config(fixture("token: dummy"), "demo").await.unwrap();
    assert_eq!(config.cluster_url.host(), Some("fixture.invalid"));
    for context in ["", "unknown"] {
        assert!(
            local_config(fixture("token: dummy"), context)
                .await
                .is_err()
        );
    }
    for auth in [
        "",
        "token: ''",
        "token: dummy, as: admin",
        "token: dummy, exec: {command: invalid}",
        "client-certificate-data: invalid",
    ] {
        assert!(local_config(fixture(auth), "demo").await.is_err());
    }
}

#[test]
fn only_verified_https_origins_are_allowed() {
    for url in [
        "http://fixture.invalid",
        "https://user@fixture.invalid",
        "https://fixture.invalid/proxy",
        "https://fixture.invalid/?x=y",
    ] {
        assert!(validate_origin(&Config::new(url.parse().unwrap())).is_err());
    }
    let mut config = Config::new("https://fixture.invalid:6443".parse().unwrap());
    validate_origin(&config).unwrap();
    config.accept_invalid_certs = true;
    assert!(validate_origin(&config).is_err());
}

#[tokio::test]
async fn maps_nodes_without_inventing_missing_data() {
    let nodes = fake(
        200,
        r#"{"metadata":{},"items":[
    {"metadata":{"name":"b"}},
    {"metadata":{"name":"a","labels":{"node-role.kubernetes.io/control-plane":"true","private":"omit"}},"status":{
    "conditions":[{"type":"Ready","status":"True"}],
    "addresses":[{"type":"InternalIP","address":"10.1.2.3"},{"type":"ExternalIP","address":"omit"}],
    "capacity":{"cpu":"4","memory":"8192Ki"},"allocatable":{"cpu":"3900m"}}},
    {"metadata":{"name":"c"},"status":{"conditions":[{"type":"Ready","status":"False"}]}}
    ]}"#,
    );
    let snapshot = Kubernetes::start(nodes, "test".into())
        .await
        .unwrap()
        .cluster()
        .unwrap();
    assert_eq!((snapshot.nodes.ready, snapshot.nodes.total), (1, 3));
    let items = snapshot.nodes.items;
    assert_eq!(items[0].roles, ["control-plane"]);
    assert_eq!(items[0].internal_ips, ["10.1.2.3"]);
    assert_eq!(items[0].capacity.cpu.as_deref(), Some("4"));
    assert_eq!(items[0].allocatable.cpu.as_deref(), Some("3900m"));
    assert_eq!(items[1].ready, None);
    assert_eq!(items[2].ready, Some(false));
    assert_eq!(snapshot.namespaces, Some(0));
    assert!(snapshot.observed_at.is_some());
}

#[tokio::test]
async fn partial_pages_are_never_published_as_totals() {
    let nodes = fake(200, r#"{"metadata":{"continue":"next"},"items":[]}"#);
    assert!(Kubernetes::start(nodes, "test".into()).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn failed_refresh_keeps_last_snapshot_until_recovery() {
    let mut replies = [200, 403, 200].into_iter();
    let transport = service_fn(move |request: Request<Body>| {
        let status = if request.uri().path() == "/api/v1/nodes" {
            replies.next().unwrap()
        } else {
            200
        };
        async move {
            Response::builder().status(status).body(Body::from(
                br#"{"metadata":{},"items":[{"metadata":{"name":"demo"}}]}"#.to_vec(),
            ))
        }
    });
    let client = ClientBuilder::new(transport, "default")
        .with_layer(&FilterLayer::new(allow_read))
        .build();
    let mut live = Kubernetes::start(client, "fixture".into()).await.unwrap();
    let first = live.cluster().unwrap();
    live.current.wait_for(|s| s.stale).await.unwrap();
    let stale = live.cluster().unwrap();
    assert!(stale.stale);
    assert_eq!(stale.observed_at, first.observed_at);
    assert_eq!(stale.nodes.items[0].name, "demo");
    live.current.wait_for(|s| !s.stale).await.unwrap();
    assert!(!live.cluster().unwrap().stale);
}

#[tokio::test(start_paused = true)]
async fn namespace_access_recovers_and_revocation_clears_projects() {
    let mut replies = [403, 200, 403].into_iter();
    let transport = service_fn(move |request: Request<Body>| {
        let (status, body) = match request.uri().path() {
            "/api/v1/nodes" => (200, r#"{"metadata":{},"items":[]}"#),
            "/api/v1/namespaces" => match replies.next().unwrap() {
                403 => (
                    403,
                    r#"{"status":"Failure","code":403,"message":"no","reason":"Forbidden"}"#,
                ),
                _ => (
                    200,
                    r#"{"metadata":{},"items":[
                {"metadata":{"name":"team","annotations":{"halo.io/display-name":"Team A","private":"omit"}},"status":{"phase":"Active"}},
                {"metadata":{"name":"kube-system"}},
                {"metadata":{"name":"default","labels":{"halo.io/display-name":"Default project"}}}
                ]}"#,
                ),
            },
            _ => (200, r#"{"metadata":{},"items":[]}"#),
        };
        async move {
            Response::builder()
                .status(status)
                .body(Body::from(body.as_bytes().to_vec()))
        }
    });
    let client = ClientBuilder::new(transport, "default")
        .with_layer(&FilterLayer::new(allow_read))
        .build();
    let mut live = Kubernetes::start(client, "test".into()).await.unwrap();
    assert!(matches!(
        live.cluster().unwrap().projects,
        Projects::Forbidden
    ));
    live.current
        .wait_for(|s| s.namespaces == Some(3))
        .await
        .unwrap();
    let result = live.cluster().unwrap();
    assert_eq!(result.namespaces, Some(3));
    let Projects::Ready { items } = result.projects else {
        panic!("expected projects")
    };
    assert_eq!(items[0].display_name, "Default project");
    assert!(items[1].system);
    assert_eq!(items[1].display_name, "kube-system");
    assert_eq!(items[2].display_name, "Team A");
    assert_eq!(items[2].phase.as_deref(), Some("Active"));
    assert!(!items[2].system);
    live.current
        .wait_for(|s| matches!(s.projects, Projects::Forbidden))
        .await
        .unwrap();
    let result = live.cluster().unwrap();
    assert!(matches!(result.projects, Projects::Forbidden));
    assert!(result.namespaces.is_none() && !result.stale);
}

#[tokio::test]
async fn workload_lists_are_isolated_and_sanitized() {
    let transport = service_fn(|request: Request<Body>| async move {
        assert_eq!(request.method(), Method::GET);
        assert_eq!(request.uri().query(), Some("limit=500"));
        let (status, body) = match request.uri().path() {
            "/api/v1/pods" => (
                200,
                r#"{"metadata":{},"items":[{"metadata":{"uid":"1","name":"pod","namespace":"team","annotations":{"private":"sensitive"}},"spec":{"nodeName":"worker","containers":[{"name":"app","image":"app:v1","env":[{"name":"private","value":"sensitive"}]}],"initContainers":[{"name":"prepare"}],"ephemeralContainers":[{"name":"debug"}]},"status":{"phase":"Running","containerStatuses":[{"name":"app","ready":true,"restartCount":2,"state":{"waiting":{"reason":"ContainerCreating","message":"sensitive"}}}]}}]}"#,
            ),
            "/apis/apps/v1/deployments" => (
                403,
                r#"{"code":403,"reason":"Forbidden","message":"denied","status":"Failure"}"#,
            ),
            "/apis/apps/v1/replicasets" => (200, r#"{"metadata":{"continue":"next"},"items":[]}"#),
            "/apis/batch/v1/cronjobs" => (
                200,
                r#"{"metadata":{},"items":[{"metadata":{"name":"nightly","uid":"2","namespace":"team"},"spec":{"schedule":"0 0 * * *","suspend":true,"jobTemplate":{"spec":{"template":{"spec":{"containers":[{"name":"run","image":"job:v2"}]}}}}}}]}"#,
            ),
            _ => (200, r#"{"metadata":{},"items":[]}"#),
        };
        Response::builder()
            .status(status)
            .body(Body::from(body.as_bytes().to_vec()))
    });
    let client = ClientBuilder::new(transport, "default")
        .with_layer(&FilterLayer::new(allow_read))
        .build();
    let result = Kubernetes::start(client, "test".into())
        .await
        .unwrap()
        .cluster()
        .unwrap()
        .workloads
        .unwrap();
    assert_eq!(result.forbidden, ["Deployment"]);
    assert_eq!(result.unavailable, ["ReplicaSet"]);
    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].suspended, Some(true));
    let pod = &result.items[1];
    assert_eq!(pod.node.as_deref(), Some("worker"));
    assert_eq!(pod.containers.len(), 3);
    assert_eq!(pod.containers[0].ready, None);
    assert_eq!(pod.containers[1].state.as_deref(), Some("Waiting"));
    assert_eq!(
        pod.containers[1].reason.as_deref(),
        Some("ContainerCreating")
    );
    assert_eq!(pod.containers[1].restarts, Some(2));
    assert!(
        !serde_json::to_string(&result)
            .unwrap()
            .contains("sensitive")
    );
}

#[test]
fn workload_allowlist_accepts_only_bounded_collection_reads() {
    for (_, path) in workloads::COLLECTIONS {
        assert!(allow_read(Request::get(path).body(Body::empty()).unwrap()).is_ok());
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            assert!(
                allow_read(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .body(Body::empty())
                        .unwrap()
                )
                .is_err()
            );
        }
        assert!(
            allow_read(
                Request::get(format!("{path}&watch=true"))
                    .body(Body::empty())
                    .unwrap()
            )
            .is_err()
        );
    }
    for path in [
        "/api/v1/secrets?limit=500",
        "/api/v1/pods/log?limit=500",
        "/api/v1/namespaces/team/pods/p/exec?limit=500",
    ] {
        assert!(allow_read(Request::get(path).body(Body::empty()).unwrap()).is_err());
    }
}
