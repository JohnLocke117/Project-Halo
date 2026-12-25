use halo_core::{ContainerInfo, Workload, Workloads};
use http::Request;
use k8s_openapi::api::core::v1::ContainerStatus;
use kube::Client;
use serde::Deserialize;
use std::time::Duration;
use tokio::task::JoinSet;

// The same fixed collection paths drive discovery and the transport allowlist.
pub(super) const COLLECTIONS: [(&str, &str); 7] = [
    ("Deployment", "/apis/apps/v1/deployments?limit=500"),
    ("StatefulSet", "/apis/apps/v1/statefulsets?limit=500"),
    ("DaemonSet", "/apis/apps/v1/daemonsets?limit=500"),
    ("ReplicaSet", "/apis/apps/v1/replicasets?limit=500"),
    ("Job", "/apis/batch/v1/jobs?limit=500"),
    ("CronJob", "/apis/batch/v1/cronjobs?limit=500"),
    ("Pod", "/api/v1/pods?limit=500"),
];

// Deserialize only the fields needed for inventory. Never forward raw specs.
#[derive(Deserialize)]
struct Page {
    metadata: PageMeta,
    items: Vec<Item>,
}
#[derive(Deserialize)]
struct PageMeta {
    r#continue: Option<String>,
}
#[derive(Deserialize)]
struct Item {
    metadata: Identity,
    spec: Spec,
    #[serde(default)]
    status: Status,
}
#[derive(Deserialize)]
struct Identity {
    uid: String,
    name: String,
    namespace: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    replicas: Option<i32>,
    schedule: Option<String>,
    suspend: Option<bool>,
    template: Option<Template>,
    job_template: Option<JobTemplate>,
    #[serde(flatten)]
    pod: PodFields,
}
#[derive(Deserialize)]
struct JobTemplate {
    spec: JobSpec,
}
#[derive(Deserialize)]
struct JobSpec {
    template: Template,
}
#[derive(Deserialize)]
struct Template {
    spec: PodFields,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PodFields {
    node_name: Option<String>,
    containers: Vec<Container>,
    init_containers: Vec<Container>,
    ephemeral_containers: Vec<Container>,
}
#[derive(Deserialize)]
struct Container {
    name: String,
    image: Option<String>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Status {
    phase: Option<String>,
    ready_replicas: Option<i32>,
    number_ready: Option<i32>,
    desired_number_scheduled: Option<i32>,
    container_statuses: Vec<ContainerStatus>,
    init_container_statuses: Vec<ContainerStatus>,
    ephemeral_container_statuses: Vec<ContainerStatus>,
}

fn containers(
    kind: &str,
    specs: Vec<Container>,
    statuses: &[ContainerStatus],
) -> Vec<ContainerInfo> {
    specs
        .into_iter()
        .map(|spec| {
            let status = statuses.iter().find(|s| s.name == spec.name);
            let (state, reason) = match status.and_then(|s| s.state.as_ref()) {
                Some(s) if s.running.is_some() => (Some("Running"), None),
                Some(s) if s.waiting.is_some() => (
                    Some("Waiting"),
                    s.waiting.as_ref().and_then(|w| w.reason.clone()),
                ),
                Some(s) if s.terminated.is_some() => (
                    Some("Terminated"),
                    s.terminated.as_ref().and_then(|t| t.reason.clone()),
                ),
                _ => (None, None),
            };
            ContainerInfo {
                name: spec.name,
                image: spec.image,
                kind: kind.into(),
                state: state.map(String::from),
                reason,
                ready: status.map(|s| s.ready),
                restarts: status.map(|s| s.restart_count),
            }
        })
        .collect()
}

fn normalize(kind: &str, item: Item) -> Option<Workload> {
    let Item {
        metadata,
        spec,
        status,
    } = item;
    let pod = match kind {
        "Pod" => spec.pod,
        "CronJob" => spec.job_template?.spec.template.spec,
        _ => spec.template?.spec,
    };
    if pod.containers.is_empty()
        || metadata.name.is_empty()
        || metadata.namespace.is_empty()
        || metadata.uid.is_empty()
    {
        return None;
    }
    let mut items = containers("init", pod.init_containers, &status.init_container_statuses);
    items.extend(containers(
        "app",
        pod.containers,
        &status.container_statuses,
    ));
    items.extend(containers(
        "ephemeral",
        pod.ephemeral_containers,
        &status.ephemeral_container_statuses,
    ));
    Some(Workload {
        name: metadata.name,
        namespace: metadata.namespace,
        uid: metadata.uid,
        kind: kind.into(),
        desired: spec.replicas.or(status.desired_number_scheduled),
        ready: status.ready_replicas.or(status.number_ready),
        phase: status.phase,
        node: pod.node_name,
        containers: items,
        schedule: spec.schedule,
        suspended: spec.suspend,
    })
}

pub(super) async fn discover(client: &Client) -> Workloads {
    let mut tasks = JoinSet::new();
    for (kind, path) in COLLECTIONS {
        let client = client.clone();
        tasks.spawn(async move {
            let request = Request::get(path)
                .body(Vec::new())
                .expect("fixed collection path");
            (
                kind,
                tokio::time::timeout(Duration::from_secs(10), client.request::<Page>(request))
                    .await,
            )
        });
    }
    let mut result = Workloads {
        items: vec![],
        forbidden: vec![],
        unavailable: vec![],
    };
    while let Some(task) = tasks.join_next().await {
        let Ok((kind, response)) = task else {
            result.unavailable.push("Unknown".into());
            continue;
        };
        match response {
            Ok(Ok(page))
                if page
                    .metadata
                    .r#continue
                    .as_deref()
                    .is_none_or(str::is_empty) =>
            {
                match page
                    .items
                    .into_iter()
                    .map(|item| normalize(kind, item))
                    .collect::<Option<Vec<_>>>()
                {
                    Some(items) => result.items.extend(items),
                    None => result.unavailable.push(kind.into()),
                }
            }
            Ok(Err(kube::Error::Api(error))) if error.code == 403 => {
                result.forbidden.push(kind.into())
            }
            _ => result.unavailable.push(kind.into()),
        }
    }
    result
        .items
        .sort_by(|a, b| (&a.namespace, &a.kind, &a.name).cmp(&(&b.namespace, &b.kind, &b.name)));
    result.forbidden.sort();
    result.unavailable.sort();
    result
}
