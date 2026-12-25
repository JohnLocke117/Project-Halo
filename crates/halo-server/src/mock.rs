use halo_core::{ClusterSummary, InventoryProvider, Mode, NodeCounts, WorkloadCounts};

pub struct MockInventory;

impl InventoryProvider for MockInventory {
    fn cluster(&self) -> Option<ClusterSummary> {
        Some(ClusterSummary {
            name: "halo-demo".into(),
            mode: Mode::Mock,
            nodes: NodeCounts { total: 2, ready: 2 },
            namespaces: 6,
            workloads: WorkloadCounts {
                total: 12,
                healthy: 11,
                degraded: 1,
            },
            observed_at: None,
            stale: false,
        })
    }
}
