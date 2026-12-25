//! Pull only Metrics API collections. Retain normalized samples, never raw objects.
use super::quantity::{Quantities, add, amount, sum};
use halo_core::{
    ClusterSummary, SyncState,
    metrics::{Amount, Metrics, Point, Totals},
};
use http::Request;
use jiff::Timestamp;
use kube::Client;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    time::Duration,
};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout},
};

const NODES: &str = "/apis/metrics.k8s.io/v1beta1/nodes?limit=500";
const PODS: &str = "/apis/metrics.k8s.io/v1beta1/pods?limit=500";
pub fn allowed(uri: &http::Uri) -> bool {
    uri.scheme().is_none()
        && uri.authority().is_none()
        && matches!(uri.path_and_query().map(|q| q.as_str()), Some(NODES | PODS))
}

#[derive(Deserialize)]
struct List {
    #[serde(default)]
    metadata: Page,
    items: Vec<Reading>,
}
#[derive(Deserialize, Default)]
struct Page {
    r#continue: Option<String>,
}
#[derive(Deserialize)]
struct Reading {
    metadata: Identity,
    timestamp: Timestamp,
    usage: Option<Quantities>,
    #[serde(default)]
    containers: Vec<Container>,
}
#[derive(Deserialize)]
struct Identity {
    name: String,
    namespace: Option<String>,
    uid: Option<String>,
}
#[derive(Deserialize)]
struct Container {
    name: String,
    usage: Quantities,
}

type Readings = Result<Vec<Reading>, &'static str>;
async fn fetch(client: &Client, path: &str) -> Readings {
    let req = Request::get(path).body(Vec::new()).unwrap();
    match timeout(Duration::from_secs(10), client.request::<List>(req)).await {
        Ok(Ok(l))
            if l.items.len() <= 500
                && l.metadata.r#continue.as_ref().is_none_or(|c| c.is_empty()) =>
        {
            Ok(l.items)
        }
        Ok(Err(kube::Error::Api(e))) if e.code == 403 => Err("forbidden"),
        _ => Err("unavailable"),
    }
}

fn complete(a: Amount) -> bool {
    a.cpu_millis.is_some() && a.memory_bytes.is_some()
}
fn include(t: &mut Totals, reading: Option<(Timestamp, Amount)>) {
    t.expected += 1;
    if let Some((ts, usage)) = reading {
        t.measured += 1;
        t.usage = sum(t.usage, usage);
        if t.oldest_sample
            .as_ref()
            .and_then(|s| s.parse::<Timestamp>().ok())
            .is_none_or(|old| ts < old)
        {
            t.oldest_sample = Some(ts.to_string());
        }
    }
}
fn status(source: &Readings, t: &Totals, stale: bool) -> &'static str {
    if let Err(e) = source {
        return e;
    }
    if stale {
        return "stale";
    }
    if t.measured < t.expected {
        return "partial";
    }
    "ready"
}
fn aggregate(
    inv: &ClusterSummary,
    nodes: Readings,
    pods: Readings,
    now: Timestamp,
    interval: u64,
) -> Metrics {
    let mut cluster = Totals::default();
    let mut node_map = BTreeMap::new();
    let mut projects = BTreeMap::<String, Totals>::new();
    let mut workloads = BTreeMap::<String, Totals>::new();
    let mut containers = BTreeMap::new();
    let mut pod_total = Totals::default();
    let fresh = |r: &Reading| (-10..=60).contains(&(now.as_second() - r.timestamp.as_second()));
    let mut stale_nodes = false;
    let mut stale_pods = false;
    for node in &inv.nodes.items {
        let mut t = Totals {
            capacity: amount(
                node.capacity.cpu.as_deref(),
                node.capacity.memory.as_deref(),
            ),
            allocatable: amount(
                node.allocatable.cpu.as_deref(),
                node.allocatable.memory.as_deref(),
            ),
            ..Default::default()
        };
        let sample = nodes
            .iter()
            .flatten()
            .find(|r| r.metadata.name == node.name)
            .and_then(|r| {
                if !fresh(r) {
                    stale_nodes = true;
                    return None;
                }
                let usage = r.usage.as_ref()?.amount();
                complete(usage).then_some((r.timestamp, usage))
            });
        include(&mut t, sample);
        include(&mut cluster, sample);
        cluster.capacity = sum(cluster.capacity, t.capacity);
        cluster.allocatable = sum(cluster.allocatable, t.allocatable);
        node_map.insert(node.name.clone(), t);
    }
    let items: HashMap<_, _> = inv
        .workloads
        .iter()
        .flat_map(|w| &w.items)
        .map(|w| (w.uid.as_str(), w))
        .collect();
    for pod in items
        .values()
        .filter(|p| p.kind == "Pod" && !matches!(p.phase.as_deref(), Some("Succeeded" | "Failed")))
    {
        let sample = pods
            .iter()
            .flatten()
            .find(|r| {
                r.metadata.name == pod.name && r.metadata.namespace.as_ref() == Some(&pod.namespace)
            })
            .and_then(|r| {
                if r.metadata
                    .uid
                    .as_ref()
                    .is_some_and(|uid| !uid.is_empty() && uid != &pod.uid)
                    || pod
                        .created_at
                        .as_ref()
                        .and_then(|t| t.parse::<Timestamp>().ok())
                        .is_some_and(|t| t > r.timestamp)
                {
                    return None;
                }
                if !fresh(r) {
                    stale_pods = true;
                    return None;
                }
                let mut values = BTreeMap::new();
                for c in &r.containers {
                    let value = c.usage.amount();
                    if !complete(value)
                        || !pod.containers.iter().any(|spec| spec.name == c.name)
                        || values.insert(c.name.clone(), value).is_some()
                    {
                        return None;
                    }
                }
                if values.is_empty()
                    || pod.containers.iter().any(|c| {
                        c.state.as_deref() == Some("Running") && !values.contains_key(&c.name)
                    })
                {
                    return None;
                }
                let total = values.values().copied().fold(Amount::default(), sum);
                containers.insert(pod.uid.clone(), values);
                Some((r.timestamp, total))
            });
        let accumulate = |t: &mut Totals| {
            include(t, sample);
            t.budget = add(t.budget, pod.budget);
        };
        accumulate(&mut pod_total);
        accumulate(projects.entry(pod.namespace.clone()).or_default());
        if let Some(t) = pod.node.as_ref().and_then(|n| node_map.get_mut(n)) {
            t.budget = add(t.budget, pod.budget);
        }
        // Each active pod contributes once to each resolved ancestor, never via template replicas.
        let mut current = Some(*pod);
        while let Some(item) = current {
            accumulate(workloads.entry(item.uid.clone()).or_default());
            current = item
                .owner
                .as_ref()
                .filter(|o| o.resolved)
                .and_then(|o| items.get(o.uid.as_str()).copied());
        }
    }
    cluster.budget = pod_total.budget;
    Metrics {
        sampled_at: now.to_string(),
        interval_seconds: interval,
        inventory_stale: inv.stale
            || inv
                .workloads
                .as_ref()
                .is_none_or(|w| !w.forbidden.is_empty() || !w.unavailable.is_empty())
            || inv.synchronization.values().any(|s| {
                matches!(
                    s,
                    SyncState::Reconnecting | SyncState::Unavailable | SyncState::Forbidden
                )
            }),
        node_status: status(&nodes, &cluster, stale_nodes),
        pod_status: status(&pods, &pod_total, stale_pods),
        cluster,
        pods: pod_total,
        nodes: node_map,
        projects,
        workloads,
        containers,
    }
}

#[derive(Default)]
pub(super) struct Store {
    pub current: Option<Metrics>,
    history: VecDeque<(Instant, BTreeMap<String, Point>)>,
}
impl Store {
    fn push(&mut self, m: Metrics) {
        let mut frame = BTreeMap::new();
        let mut insert = |key: String, t: &Totals| {
            frame.insert(
                key,
                Point {
                    sampled_at: m.sampled_at.clone(),
                    usage: t.usage,
                    expected: t.expected,
                    measured: t.measured,
                },
            );
        };
        insert("cluster".into(), &m.cluster);
        insert("pods".into(), &m.pods);
        for (scope, map) in [
            ("node", &m.nodes),
            ("project", &m.projects),
            ("workload", &m.workloads),
        ] {
            for (id, t) in map {
                insert(format!("{scope}/{id}"), t);
            }
        }
        self.current = Some(m);
        while self.history.len() >= 120
            || self
                .history
                .front()
                .is_some_and(|(time, _)| time.elapsed() >= Duration::from_secs(1800))
        {
            self.history.pop_front();
        }
        self.history.push_back((Instant::now(), frame));
    }
    pub fn history(&self, scope: &str) -> Vec<Point> {
        self.history
            .iter()
            .filter(|(time, _)| time.elapsed() < Duration::from_secs(1800))
            .filter_map(|(_, map)| map.get(scope).cloned())
            .collect()
    }
}

pub(super) fn start(
    client: Client,
    inventory: watch::Receiver<ClusterSummary>,
    interval: u64,
) -> watch::Receiver<Store> {
    let (tx, rx) = watch::channel(Store::default());
    tokio::spawn(async move {
        tokio::select! {
            _=tx.closed()=>{},
            _=async {
                loop{
                    let (nodes,pods)=tokio::join!(fetch(&client,NODES),fetch(&client,PODS));
                    let m=aggregate(&inventory.borrow().clone(),nodes,pods,Timestamp::now(),interval);
                    tx.send_modify(|s|s.push(m));
                    sleep(Duration::from_secs(interval)).await;
                }
            }=>{}
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{inventory, workloads};
    use halo_core::{NodeInfo, Workloads};
    use serde_json::json;
    const TIME: &str = "2026-01-01T12:00:00Z";

    fn fixture() -> ClusterSummary {
        let mut inv = inventory::snapshot("test", vec![]).unwrap();
        inv.nodes.items.push(NodeInfo {
            name: "node".into(),
            ..Default::default()
        });
        let mut items = vec![];
        for (kind, id, owner, phase) in [
            ("Deployment", "deployment", None, ""),
            ("ReplicaSet", "rs", Some(("Deployment", "deployment")), ""),
            ("Pod", "one", Some(("ReplicaSet", "rs")), "Running"),
            ("Pod", "two", Some(("ReplicaSet", "rs")), "Running"),
            ("Pod", "done", None, "Succeeded"),
        ] {
            let refs=owner.map(|(k,name)|json!({"apiVersion":"apps/v1","kind":k,"name":name,"uid":name,"controller":true})).into_iter().collect::<Vec<_>>();
            let pod = json!({"nodeName":"node","containers":[{"name":"app","resources":{"requests":{"cpu":"20m"}}},{"name":"other"}]});
            let spec = if kind == "Pod" {
                pod
            } else {
                json!({"template":{"spec":pod},"replicas":10})
            };
            let v = json!({"metadata":{"name":id,"namespace":"team","uid":id,"ownerReferences":refs},"spec":spec,"status":{"phase":phase}});
            items.push(workloads::normalize(kind, serde_json::from_value(v).unwrap()).unwrap());
        }
        workloads::resolve_owners(&mut items);
        inv.workloads = Some(Workloads {
            items,
            forbidden: vec![],
            unavailable: vec![],
        });
        inv
    }
    fn pod(name: &str) -> Reading {
        serde_json::from_value(
            json!({"metadata":{"namespace":"team","name":name},"timestamp":TIME,"containers":[
                {"name":"app","usage":{"cpu":"25000000n","memory":"2Mi"}},
                {"name":"other","usage":{"cpu":"0","memory":"1Mi"}}
            ]}),
        )
        .unwrap()
    }
    #[test]
    fn separates_host_usage_and_rolls_up_each_active_pod_once() {
        let node=serde_json::from_value(json!({"metadata":{"name":"node"},"timestamp":TIME,"usage":{"cpu":"310m","memory":"1Gi"}})).unwrap();
        let m = aggregate(
            &fixture(),
            Ok(vec![node]),
            Ok(vec![pod("one"), pod("two"), pod("done")]),
            TIME.parse().unwrap(),
            20,
        );
        assert_eq!(m.node_status, "ready");
        assert_eq!(m.cluster.usage.cpu_millis, Some(310.));
        assert_eq!(m.nodes["node"].budget.requests.cpu_millis, Some(40.));
        assert_eq!(m.workloads["one"].usage.cpu_millis, Some(25.));
        assert_eq!(m.containers["one"]["other"].cpu_millis, Some(0.));
        assert!(!m.workloads.contains_key("done"));
        for t in [
            &m.pods,
            &m.projects["team"],
            &m.workloads["rs"],
            &m.workloads["deployment"],
        ] {
            assert_eq!((t.expected, t.measured), (2, 2));
            assert_eq!(t.usage.cpu_millis, Some(50.));
            assert_eq!(t.usage.memory_bytes, Some(6291456.));
            assert_eq!(t.budget.requests.cpu_millis, Some(40.));
            assert_eq!(t.budget.limits.cpu_millis, None);
        }
    }
    #[test]
    fn absent_stale_replaced_and_wrong_namespace_are_not_zero() {
        let mut other = pod("two");
        other.metadata.namespace = Some("wrong".into());
        let mut replaced = pod("two");
        replaced.metadata.uid = Some("old".into());
        let m = aggregate(
            &fixture(),
            Err("forbidden"),
            Ok(vec![pod("one"), other, replaced]),
            TIME.parse().unwrap(),
            20,
        );
        assert_eq!((m.node_status, m.pod_status), ("forbidden", "partial"));
        assert_eq!(m.cluster.usage, Amount::default());
        assert_eq!((m.pods.measured, m.pods.expected), (1, 2));
        let m = aggregate(
            &fixture(),
            Err("unavailable"),
            Ok(vec![pod("one")]),
            "2026-01-01T12:01:01Z".parse().unwrap(),
            20,
        );
        assert_eq!(m.pod_status, "stale");
        assert_eq!(m.pods.usage, Amount::default());
        assert_eq!(m.pods.budget.requests.cpu_millis, Some(40.));
    }
    #[tokio::test(start_paused = true)]
    async fn scoped_history_is_bounded_by_count_and_age() {
        let mut store = Store::default();
        let mut m = aggregate(
            &fixture(),
            Err("forbidden"),
            Ok(vec![pod("one")]),
            TIME.parse().unwrap(),
            20,
        );
        for i in 0..125 {
            m.sampled_at = i.to_string();
            store.push(m.clone());
        }
        let points = store.history("project/team");
        assert_eq!(points.len(), 120);
        assert_eq!(points[0].sampled_at, "5");
        assert_eq!(points[0].usage.cpu_millis, Some(25.));
        assert_eq!(store.history("cluster")[0].usage, Amount::default());
        assert!(store.history("project/unknown").is_empty());
        tokio::time::advance(Duration::from_secs(1800)).await;
        assert!(store.history("workload/one").is_empty());
        store.push(m);
        assert_eq!(store.history.len(), 1);
    }

    #[tokio::test]
    async fn transport_allows_only_two_bounded_metrics_lists() {
        use kube::client::{Body, ClientBuilder};
        use tower::{filter::FilterLayer, service_fn};
        let transport = service_fn(|req: Request<Body>| async move {
            let (status, body) = if req.uri().path().ends_with("nodes") {
                (
                    403,
                    json!({"kind":"Status","status":"Failure","reason":"Forbidden","message":"private","code":403}),
                )
            } else {
                (
                    200,
                    json!({"items":[{"metadata":{"name":"one","namespace":"team"},"timestamp":TIME,"containers":[{"name":"app","usage":{"cpu":"12m","memory":"2Mi"}}]}]}),
                )
            };
            http::Response::builder()
                .status(status)
                .body(Body::from(body.to_string().into_bytes()))
        });
        let client = ClientBuilder::new(transport, "default")
            .with_layer(&FilterLayer::new(crate::allow_read))
            .build();
        assert_eq!(fetch(&client, NODES).await.err(), Some("forbidden"));
        assert_eq!(fetch(&client, PODS).await.unwrap().len(), 1);
        for uri in [
            format!("{PODS}&watch=true"),
            format!("https://other.invalid{NODES}"),
            PODS.replace("pods", "secrets"),
        ] {
            assert!(!allowed(&uri.parse().unwrap()));
        }
        assert!(crate::allow_read(Request::post(PODS).body(Body::empty()).unwrap()).is_err());
    }
    #[tokio::test(start_paused = true)]
    async fn sampler_retries_after_denial_and_stops_with_consumer() {
        use kube::client::{Body, ClientBuilder};
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        use tower::{filter::FilterLayer, service_fn};
        let denied = Arc::new(AtomicBool::new(true));
        let flag = denied.clone();
        let transport = service_fn(move |req: Request<Body>| {
            let forbidden = flag.load(Ordering::Relaxed);
            async move {
                let (code, body) = if forbidden {
                    (
                        403,
                        json!({"kind":"Status","status":"Failure","reason":"Forbidden","message":"private","code":403}),
                    )
                } else if req.uri().path().ends_with("nodes") {
                    (
                        200,
                        json!({"items":[{"metadata":{"name":"node"},"timestamp":Timestamp::now().to_string(),"usage":{"cpu":"3m","memory":"1Mi"}}]}),
                    )
                } else {
                    (200, json!({"items":[]}))
                };
                http::Response::builder()
                    .status(code)
                    .body(Body::from(body.to_string().into_bytes()))
            }
        });
        let client = ClientBuilder::new(transport, "default")
            .with_layer(&FilterLayer::new(crate::allow_read))
            .build();
        let (tx, inv) = watch::channel(fixture());
        let mut rx = start(client, inv, 20);
        rx.changed().await.unwrap();
        assert_eq!(
            rx.borrow().current.as_ref().unwrap().node_status,
            "forbidden"
        );
        denied.store(false, Ordering::Relaxed);
        tokio::time::advance(Duration::from_secs(19)).await;
        assert!(!rx.has_changed().unwrap());
        tokio::time::advance(Duration::from_secs(1)).await;
        rx.changed().await.unwrap();
        let points = rx.borrow().history("cluster");
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].usage.cpu_millis, None);
        assert_eq!(points[1].usage.cpu_millis, Some(3.));
        drop(rx);
        timeout(Duration::from_secs(1), tx.closed()).await.unwrap();
    }
}
