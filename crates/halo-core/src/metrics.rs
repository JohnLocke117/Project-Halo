use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Amount {
    pub cpu_millis: Option<f64>,
    pub memory_bytes: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Budget {
    pub requests: Amount,
    pub limits: Amount,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub capacity: Amount,
    pub allocatable: Amount,
    #[serde(flatten)]
    pub budget: Budget,
    pub usage: Amount,
    pub expected: usize,
    pub measured: usize,
    pub oldest_sample: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub sampled_at: String,
    pub interval_seconds: u64,
    pub inventory_stale: bool,
    pub node_status: &'static str,
    pub pod_status: &'static str,
    pub cluster: Totals,
    pub pods: Totals,
    pub nodes: BTreeMap<String, Totals>,
    pub projects: BTreeMap<String, Totals>,
    pub workloads: BTreeMap<String, Totals>,
    pub containers: BTreeMap<String, BTreeMap<String, Amount>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub sampled_at: String,
    pub usage: Amount,
    pub measured: usize,
    pub expected: usize,
}
