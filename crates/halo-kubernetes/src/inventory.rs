use halo_core::{
    ClusterSummary, Condition, Mode, NodeCounts, NodeInfo, Project, Projects, Resources,
};
use k8s_openapi::{api::core::v1::Node, apimachinery::pkg::api::resource::Quantity};
use std::collections::BTreeMap;

fn resources(values: Option<BTreeMap<String, Quantity>>) -> Resources {
    let mut values = values.unwrap_or_default();
    Resources {
        cpu: values.remove("cpu").map(|q| q.0),
        memory: values.remove("memory").map(|q| q.0),
    }
}

fn normalize(node: Node) -> Result<NodeInfo, &'static str> {
    let status = node.status.unwrap_or_default();
    let conditions: Vec<_> = status
        .conditions
        .unwrap_or_default()
        .into_iter()
        .map(|c| Condition {
            name: c.type_,
            status: c.status,
        })
        .collect();
    let ready =
        conditions
            .iter()
            .find(|c| c.name == "Ready")
            .and_then(|c| match c.status.as_str() {
                "True" => Some(true),
                "False" => Some(false),
                _ => None,
            });
    let info = status.node_info.unwrap_or_default();
    let present = |s: String| (!s.is_empty()).then_some(s);
    Ok(NodeInfo {
        name: node
            .metadata
            .name
            .and_then(present)
            .ok_or("node has no name")?,
        internal_ips: status
            .addresses
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.type_ == "InternalIP")
            .map(|a| a.address)
            .collect(),
        roles: node
            .metadata
            .labels
            .unwrap_or_default()
            .keys()
            .filter_map(|key| {
                key.strip_prefix("node-role.kubernetes.io/")
                    .map(str::to_owned)
            })
            .collect(),
        ready,
        conditions,
        capacity: resources(status.capacity),
        allocatable: resources(status.allocatable),
        os_image: present(info.os_image),
        kernel: present(info.kernel_version),
        runtime: present(info.container_runtime_version),
        kubelet: present(info.kubelet_version),
    })
}

pub(super) fn snapshot(name: &str, nodes: Vec<Node>) -> Result<ClusterSummary, &'static str> {
    let mut items = nodes
        .into_iter()
        .map(normalize)
        .collect::<Result<Vec<_>, _>>()?;
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(ClusterSummary {
        name: name.into(),
        mode: Mode::Kubernetes,
        nodes: NodeCounts {
            total: items.len(),
            ready: items.iter().filter(|node| node.ready == Some(true)).count(),
            items,
        },
        namespaces: None,
        projects: Projects::Unavailable,
        workloads: None,
        observed_at: Some(jiff::Timestamp::now().to_string()),
        stale: false,
    })
}

pub(super) fn projects(namespaces: Vec<k8s_openapi::api::core::v1::Namespace>) -> Projects {
    let mut items = Vec::with_capacity(namespaces.len());
    for ns in namespaces {
        let Some(namespace) = ns.metadata.name.filter(|name| !name.is_empty()) else {
            return Projects::Unavailable;
        };
        let display_name = [ns.metadata.annotations, ns.metadata.labels]
            .into_iter()
            .flatten()
            .find_map(|mut fields| {
                fields
                    .remove("halo.io/display-name")
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| namespace.clone());
        items.push(Project {
            system: namespace.starts_with("kube-"),
            phase: ns.status.and_then(|s| s.phase),
            namespace,
            display_name,
        });
    }
    items.sort_by(|a, b| a.namespace.cmp(&b.namespace));
    Projects::Ready { items }
}
