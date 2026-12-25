mod health;
use super::quantity::{Quantities, Requirements, add, combine, sum};
use halo_core::metrics::Budget;
use halo_core::{ContainerInfo, Controller, Workload};

use k8s_openapi::api::core::v1::ContainerStatus;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference;

use serde::Deserialize;
use std::collections::HashMap;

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
pub(super) struct Item {
    metadata: Identity,
    spec: Spec,
    #[serde(default)]
    status: Status,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    creation_timestamp: Option<String>,
    generation: Option<i64>,
    deletion_timestamp: Option<String>,
    #[serde(rename = "ownerReferences", default)]
    owner_references: Vec<OwnerReference>,
    uid: String,
    name: String,
    namespace: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    paused: Option<bool>,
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
    resources: Option<Requirements>,
    overhead: Option<Quantities>,
    node_name: Option<String>,
    containers: Vec<Container>,
    init_containers: Vec<Container>,
    ephemeral_containers: Vec<Container>,
}
#[derive(Deserialize)]
struct Container {
    resources: Option<Requirements>,
    #[serde(rename = "restartPolicy")]
    restart_policy: Option<String>,
    name: String,
    image: Option<String>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Status {
    observed_generation: Option<i64>,
    conditions: Vec<ObservedCondition>,
    replicas: Option<i32>,
    updated_replicas: Option<i32>,
    available_replicas: Option<i32>,
    updated_number_scheduled: Option<i32>,
    number_available: Option<i32>,
    current_revision: Option<String>,
    update_revision: Option<String>,
    start_time: Option<String>,
    last_schedule_time: Option<jiff::Timestamp>,
    last_successful_time: Option<jiff::Timestamp>,
    phase: Option<String>,
    ready_replicas: Option<i32>,
    number_ready: Option<i32>,
    desired_number_scheduled: Option<i32>,
    container_statuses: Vec<ContainerStatus>,
    init_container_statuses: Vec<ContainerStatus>,
    ephemeral_container_statuses: Vec<ContainerStatus>,
}

#[derive(Deserialize)]
struct ObservedCondition {
    #[serde(rename = "type")]
    kind: String,
    status: String,
    reason: Option<String>,
}

impl Container {
    fn budget(&self) -> Budget {
        self.resources
            .as_ref()
            .map(Requirements::budget)
            .unwrap_or_default()
    }
}
impl PodFields {
    fn effective(&self) -> Budget {
        let mut running = Budget::default();
        let mut peak = Budget::default();
        // Restartable init containers remain active through later init stages and app startup.
        for c in &self.init_containers {
            let stage = add(running, c.budget());
            if c.restart_policy.as_deref() == Some("Always") {
                running = stage;
            }
            peak.requests = combine(peak.requests, stage.requests, f64::max);
            peak.limits = combine(peak.limits, stage.limits, f64::max);
        }
        for c in &self.containers {
            running = add(running, c.budget());
        }
        let overrides = self
            .resources
            .as_ref()
            .map(Requirements::budget)
            .unwrap_or_default();
        let overhead = self
            .overhead
            .as_ref()
            .map(Quantities::amount)
            .unwrap_or_default();
        let effective = |a, b, c| combine(combine(a, b, f64::max), c, |_, v| v);
        let mut limits = effective(peak.limits, running.limits, overrides.limits);
        if let Some(v) = limits.cpu_millis.as_mut().filter(|x| **x > 0.) {
            *v += overhead.cpu_millis.unwrap_or_default();
        }
        if let Some(v) = limits.memory_bytes.as_mut().filter(|x| **x > 0.) {
            *v += overhead.memory_bytes.unwrap_or_default();
        }
        Budget {
            requests: sum(
                effective(peak.requests, running.requests, overrides.requests),
                overhead,
            ),
            limits,
        }
    }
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
                budget: spec.budget(),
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

pub(super) fn normalize(kind: &str, item: Item) -> Option<Workload> {
    let (health, health_reason) = health::derive(kind, &item);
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
    let budget = pod.effective();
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
    let mut controllers = metadata
        .owner_references
        .into_iter()
        .filter(|r| r.controller == Some(true));
    let owner = controllers.next().map(|r| Controller {
        uid: r.uid,
        name: r.name,
        kind: r.kind,
        resolved: false,
    });
    // Malformed metadata must never select an arbitrary controller.
    if controllers.next().is_some() {
        return None;
    }
    Some(Workload {
        budget,
        created_at: metadata.creation_timestamp,
        health,
        health_reason,
        owner,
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

// Resolve once after all concurrent collections finish. Only native controller
// edges supported by this inventory are traversable, keeping the tree acyclic.
pub(super) fn resolve_owners(items: &mut [Workload]) {
    for item in items.iter_mut() {
        if let Some(owner) = &mut item.owner {
            owner.resolved = false;
        }
    }
    let by_uid: HashMap<_, _> = items
        .iter()
        .enumerate()
        .map(|(index, item)| (item.uid.clone(), index))
        .collect();
    for index in 0..items.len() {
        let child = &items[index];
        let Some(owner) = &child.owner else { continue };
        let Some(&parent_index) = by_uid.get(&owner.uid) else {
            continue;
        };
        let parent = &items[parent_index];
        let resolved = parent.namespace == child.namespace
            && parent.kind == owner.kind
            && parent.name == owner.name
            && matches!(
                (parent.kind.as_str(), child.kind.as_str()),
                ("Deployment", "ReplicaSet")
                    | ("CronJob", "Job")
                    | ("ReplicaSet" | "StatefulSet" | "DaemonSet" | "Job", "Pod")
            );
        if let Some(reference) = &mut items[index].owner {
            reference.resolved = resolved;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn reference(kind: &str, id: &str) -> Value {
        json!({"apiVersion":"apps/v1","kind":kind,"uid":id,"name":id,"controller":true})
    }

    fn resource(kind: &str, id: &str, refs: Vec<Value>) -> Workload {
        let pod = json!({"containers":[{"name":"app"}]});
        let template = json!({"template":{"spec":pod}});
        let spec = match kind {
            "Pod" => pod,
            "CronJob" => json!({"jobTemplate":{"spec":template}}),
            _ => template,
        };
        let item = serde_json::from_value(json!({
            "metadata":{"uid":id,"name":id,"namespace":"team","ownerReferences":refs},
            "spec":spec
        }))
        .unwrap();
        normalize(kind, item).unwrap()
    }

    #[test]
    fn resolves_native_chains_in_any_order() {
        for (root, middle) in [("Deployment", "ReplicaSet"), ("CronJob", "Job")] {
            let mut secondary = reference("Job", "other");
            secondary["controller"] = json!(false);
            let mut items = vec![
                resource(
                    "Pod",
                    "unrelated-name",
                    vec![secondary, reference(middle, "b")],
                ),
                resource(middle, "b", vec![reference(root, "a")]),
                resource(root, "a", vec![]),
            ];
            resolve_owners(&mut items);
            assert!(items[0].owner.as_ref().unwrap().resolved);
            assert!(items[1].owner.as_ref().unwrap().resolved);
            assert!(items[2].owner.is_none());
        }
        for kind in ["StatefulSet", "DaemonSet"] {
            let mut items = vec![
                resource(kind, "a", vec![]),
                resource("Pod", "b", vec![reference(kind, "a")]),
            ];
            resolve_owners(&mut items);
            assert!(items[1].owner.as_ref().unwrap().resolved);
        }
    }

    #[test]
    fn missing_recreated_foreign_and_invalid_owners_are_not_linked() {
        let mut foreign = resource("ReplicaSet", "foreign", vec![]);
        foreign.namespace = "other".into();
        let mut old = reference("ReplicaSet", "current");
        old["uid"] = json!("deleted");
        let mut secondary = reference("ReplicaSet", "current");
        secondary["controller"] = json!(false);
        let mut items = vec![
            resource("Pod", "a", vec![old]),
            resource("Pod", "b", vec![reference("ReplicaSet", "foreign")]),
            resource("Pod", "c", vec![reference("Job", "current")]),
            resource("Pod", "d", vec![reference("Pod", "d")]),
            resource("Pod", "current-123", vec![secondary]),
            resource("ReplicaSet", "current", vec![]),
            foreign,
        ];
        resolve_owners(&mut items);
        assert!(
            items[..4]
                .iter()
                .all(|i| !i.owner.as_ref().unwrap().resolved)
        );
        assert!(items[4].owner.is_none());
    }
}

#[test]
fn pod_budget_accounts_for_init_sidecars_overhead_and_pod_overrides() {
    let p:PodFields=serde_json::from_value(serde_json::json!({
        "initContainers":[
            {"name":"side","restartPolicy":"Always","resources":{"requests":{"cpu":"100m"}}},
            {"name":"init","resources":{"requests":{"cpu":"1"}}}
        ],
        "containers":[{"name":"app","resources":{"requests":{"cpu":"500m","memory":"2Mi"},"limits":{"cpu":"1"}}}],
        "resources":{"requests":{"memory":"4Mi"}},
        "overhead":{"cpu":"50m","memory":"1Mi"}
    })).unwrap();
    let b = p.effective();
    assert_eq!(b.requests.cpu_millis, Some(1150.));
    assert_eq!(b.requests.memory_bytes, Some(5242880.));
    assert_eq!(b.limits.cpu_millis, Some(1050.));
    assert_eq!(b.limits.memory_bytes, None);
}
