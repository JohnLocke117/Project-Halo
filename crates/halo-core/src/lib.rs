//! Read-only access to the current inventory snapshot.
use serde::Serialize;

pub trait InventoryProvider: Send + Sync {
    /// None until an initial snapshot is available.
    fn cluster(&self) -> Option<ClusterSummary>;
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterSummary {
    pub name: String,
    pub mode: Mode,
    pub nodes: NodeCounts,
    pub namespaces: usize,
    pub workloads: WorkloadCounts,
    /// RFC 3339 timestamp for live observations. Fixtures have no observation time.
    pub observed_at: Option<String>,
    pub stale: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Mock,
}

#[derive(Debug, Serialize)]
pub struct NodeCounts {
    pub total: usize,
    pub ready: usize,
}

#[derive(Debug, Serialize)]
pub struct WorkloadCounts {
    pub total: usize,
    pub healthy: usize,
    pub degraded: usize,
}
