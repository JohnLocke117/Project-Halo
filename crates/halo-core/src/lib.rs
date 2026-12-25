//! Read-only access to the current inventory snapshot.
pub mod metrics;
use serde::Serialize;

pub trait InventoryProvider: Send + Sync {
    fn metrics(&self) -> Option<metrics::Metrics> {
        None
    }
    fn history(&self, _scope: &str) -> Vec<metrics::Point> {
        vec![]
    }
    /// None until an initial snapshot is available.
    fn cluster(&self) -> Option<ClusterSummary>;
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterSummary {
    pub name: String,
    pub mode: Mode,
    pub nodes: NodeCounts,
    pub projects: Projects,
    pub namespaces: Option<usize>,
    pub workloads: Option<Workloads>,
    /// RFC 3339 timestamp for live observations.
    pub observed_at: Option<String>,
    pub stale: bool,
    pub synchronization: std::collections::BTreeMap<String, SyncState>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Kubernetes,
}

#[derive(Clone, Debug, Serialize)]
pub struct NodeCounts {
    pub total: usize,
    pub ready: usize,
    pub items: Vec<NodeInfo>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Workloads {
    pub items: Vec<Workload>,
    pub forbidden: Vec<String>,
    pub unavailable: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workload {
    pub budget: metrics::Budget,
    pub created_at: Option<String>,
    pub namespace: String,
    pub name: String,
    pub uid: String,
    pub kind: String,
    pub owner: Option<Controller>,
    pub health: Health,
    pub health_reason: &'static str,
    pub desired: Option<i32>,
    pub ready: Option<i32>,
    pub schedule: Option<String>,
    pub suspended: Option<bool>,
    pub phase: Option<String>,
    pub node: Option<String>,
    pub containers: Vec<ContainerInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Health {
    Healthy,
    Progressing,
    Degraded,
    Unavailable,
    Suspended,
    Unknown,
}

/// Only the controlling reference defines a workload's place in the tree.
#[derive(Clone, Debug, Serialize)]
pub struct Controller {
    pub uid: String,
    pub name: String,
    pub kind: String,
    pub resolved: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContainerInfo {
    pub budget: metrics::Budget,
    pub name: String,
    pub image: Option<String>,
    pub kind: String,
    pub ready: Option<bool>,
    pub restarts: Option<i32>,
    pub state: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeInfo {
    pub name: String,
    pub internal_ips: Vec<String>,
    pub roles: Vec<String>,
    pub ready: Option<bool>,
    pub conditions: Vec<Condition>,
    pub capacity: Resources,
    pub allocatable: Resources,
    pub os_image: Option<String>,
    pub kernel: Option<String>,
    pub runtime: Option<String>,
    pub kubelet: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Condition {
    pub name: String,
    pub status: String,
}

/// Kubernetes quantities, preserved exactly as reported by the node.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Resources {
    pub cpu: Option<String>,
    pub memory: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Projects {
    Ready { items: Vec<Project> },
    Forbidden,
    Unavailable,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub namespace: String,
    pub display_name: String,
    pub system: bool,
    pub phase: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SyncState {
    Connecting,
    Watching,
    Polling,
    Reconnecting,
    Forbidden,
    Unavailable,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentEvents {
    pub items: Vec<ClusterEvent>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterEvent {
    pub uid: String,
    pub object_uid: Option<String>,
    pub kind: String,
    pub name: String,
    pub level: String,
    pub reason: String,
    pub message: String,
    pub count: i32,
    pub last_seen: Option<String>,
}
