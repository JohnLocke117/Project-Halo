# Project Halo — Phase 1 implementation context

## Objective

Build the first release of Project Halo, a lightweight Rust-based private cloud control plane for discovering, monitoring and eventually operating personal infrastructure. Halo integrates existing systems; it does not replace Kubernetes, GitOps or a container runtime.

Phase 1 is strictly **read-only with respect to the cluster**. The outcome is a private, authenticated web console and API that expose the current state of the cluster, applications and resource consumption. Do not implement infrastructure mutations, even as optional endpoints.

Use this document as the implementation brief. First inspect the repository, existing conventions and dependencies; propose a concise technical plan and milestone breakdown, then start with the foundation and inventory. Avoid speculative abstractions and unnecessary dependencies. Preserve existing work.

## Existing environment

- One physical Lenovo Ryzen 5 host, 16 GB RAM, 256 GB SSD and 1 TB HDD.
- Ubuntu Server, K3s, containerd, metrics-server, existing private LAN.
- Cluster/node name: project-halo; previously reported internal IP: 192.168.50.102. Treat address and versions as configuration/discovery, not hardcoded application logic.
- Existing deployments include Xenon, Argo CD and Kubernetes system services.
- Existing deployment workflow: GitHub Actions -> GHCR -> Git-based Deployments repository -> Argo CD -> K3s.
- Private DNS and ingress are already used for Xenon; propose halo.home.arpa for Halo. DNS, TLS, ingress controller and auth configuration must be confirmed before deployment.
- Potential future second host and other clusters; Phase 1 targets the existing single cluster, with no assumption of a single node in data models.

## Stack and architecture

- Backend: Rust, Axum, Tokio, Serde, kube-rs, k8s-openapi, tracing, thiserror/anyhow. Use compatible pinned dependency versions and document toolchain requirements. OpenAPI with Utoipa where practical.
- Frontend: React + TypeScript + Vite; React Router, TanStack Query; ECharts for graphs where useful. Follow the existing project styling conventions or a minimal reusable design; allow migration to the future shared UI kit.
- Modular monolith: one backend executable, one frontend application. No database, queue, custom agent, external metrics store or microservice architecture in Phase 1.
- Suggested Rust workspace: halo-core (domain models/services/interfaces), halo-kubernetes (adapter, resource watchers, mapping, metrics/log/event access), halo-telemetry (bounded metrics buffer and aggregation), halo-server (Axum routes/config/wiring). Start smaller if helpful, retaining logical boundaries. Frontend under apps/web. Deployment packaging under deploy/.
- Kubernetes remains the source of truth for actual state, Git for desired state, Argo CD for reconciliation. Do not mirror authoritative Kubernetes objects into persistent Halo storage.
- Provide a provider boundary with real Kubernetes and deterministic mock implementations. Mock mode must not contact Kubernetes or require credentials.
- Prefer Kubernetes list/watch with kube-rs watchers/reflectors for the current resource inventory. Keep bounded in-memory state, handle relist/reconnect and cancellation, and expose initialization/freshness information. A simple direct API prototype is acceptable before the watcher layer.
- Poll Kubernetes Metrics API approximately every 15–30 seconds (configurable), retain a bounded rolling window of samples (e.g. 30 minutes), and distinguish unavailable data from zero. Use supported API versions discovered from the target cluster.
- REST API under /api/v1; SSE for live container logs. Regular query refresh for the frontend. Avoid WebSockets unless a demonstrated requirement arises.
- Run backend locally from an explicitly selected kubeconfig context with restricted credentials, and in-cluster via a dedicated ServiceAccount. Do not silently fall back to admin access or a different cluster.

## Phase 1 feature scope

### Cluster and compute inventory
- Cluster connectivity, version, node counts, readiness, overall workload status, CPU and memory.
- Nodes: names, addresses, roles, capacity/allocatable, labels, taints, conditions, OS/kernel/runtime versions and scheduled workloads.
- Separate capacity, allocatable, resource requests, limits and actual utilization. Use Kubernetes quantity parsing and consistent units (CPU millicores, memory bytes); missing requests/limits are not actual utilization. Avoid double-counting and document scheduling aggregation semantics.
- CPU temperature, battery, fan speed, physical drives and actual host uptime require separate telemetry and are deferred.

### Projects and workload inventory
- Represent a project as a namespace-backed view initially; discover namespaces automatically and distinguish system namespaces.
- Optional display-name and project metadata via existing halo.io labels/annotations; no registration writes.
- Discover deployments, StatefulSets, DaemonSets, ReplicaSets, pods, containers, Jobs and CronJobs. Resolve hierarchy using owner references and native Kubernetes IDs; do not infer ownership from names.
- Show rollout/replica health, images, container status/restarts, resource requests/limits/usage, node placement and events.
- Expose normalized Halo DTOs instead of indiscriminately exposing raw objects. Derive health from observed conditions: Healthy, Progressing, Degraded, Unavailable, Unknown, Suspended as applicable. Treat intentionally scaled-to-zero workloads and completed jobs appropriately.

### Metrics, logs and events
- Current CPU/memory for nodes and pods, aggregate by workload, namespace/project and cluster without double counting.
- Bounded short-term in-memory history, reset on restart; timestamps and staleness. Do not claim long-term telemetry or metrics-server coverage beyond CPU/memory.
- On-demand authorized pod/container logs with tail/previous options, bounded SSE streaming, cancellation and concurrency/time limits.
- Recent Kubernetes events (not a permanent audit log). Support search/filtering in UI. Log filters only cover available data.

### Networking and storage
- Read-only services, ports, ClusterIPs, EndpointSlices, ingress and host/path rules, TLS configuration metadata.
- PVs, PVCs, StorageClasses, provisioned sizes, bindings, access modes, reclaim policies and workload relationships.
- Do not equate configured ingress/TLS with actual reachability or allocated volumes with actual disk usage. External DNS/router and physical disk monitoring are deferred.

### Web console
- Overview, Compute, Projects, Workloads, Networking, Storage, Events.
- Project/workload drilldowns, metrics cards, charts, status indicators, tables, filters, logs.
- Show loading, empty, stale, permission-denied, partial-data and cluster-unavailable states. Identify mock mode clearly.

## API contract guidance

Design versioned, typed APIs; suggested starting routes:
- GET /api/v1/cluster; /nodes; /nodes/{name}
- GET /api/v1/projects; /projects/{namespace}; /projects/{namespace}/workloads
- GET /api/v1/workloads/{namespace}/{kind}/{name}; /pods/{namespace}/{name}
- GET /api/v1/pods/{namespace}/{name}/logs and /logs/stream
- GET /api/v1/metrics; /metrics/history; /events; /networking; /storage
- GET /healthz and /readyz (separate process liveness from inventory readiness).

Exact DTOs and paths can evolve. Use structured errors, timestamps and data freshness. Pagination/filtering and bounds should be appropriate to the expected resource sizes.

## Security and operational constraints

- Dedicated read-only Kubernetes ServiceAccount/RBAC: get/list/watch only on explicitly required resource types; pod logs get separately. No wildcard permissions, secrets reads, exec, port-forward, cluster mutation or access to administrator kubeconfig.
- Backend must enforce read-only behavior; no mutation routes or hidden write paths. Resource discovery through the Kubernetes API only.
- Authenticate console and API before deployment using the existing identity ecosystem if practical (Keycloak/OIDC or authenticated gateway), with authorization on logs and infrastructure data. Private network access is not authentication.
- Don't expose raw environment values, sensitive annotations, Secret data, or credentials. Avoid raw manifests by default; logs may contain sensitive data and must be access-controlled, not assumed sanitized. Protect SSE as well.
- Apply request timeouts, stream limits, bounded buffers, graceful shutdown, backoff and error handling. Avoid busy polling.
- GitOps deployment manifests may create Halo's own workload and read-only permissions; Halo itself must never mutate the running cluster. Propose changes for the Deployments repo; do not deploy or modify the live cluster without approval.

## Implementation order

1. Inspect repo and existing conventions. Create plan and foundation: Rust workspace, configuration, API skeleton, mock provider, client/auth setup strategy, basic tests and frontend shell.
2. Implement cluster/node/namespace/workload inventory, owner relationships and normalized response models; then watcher/cache layer and health derivation.
3. Implement metrics sampling, aggregation and bounded history with unit tests.
4. Implement logs/events, networking and storage inventory.
5. Implement console against API contract, mock data, query refreshing and stale/error states. Keep UI modular for the future UI kit.
6. Add integration tests, mock end-to-end tests, read-only RBAC verification, container images/CI and proposed GitOps manifests. Verify actual cluster behavior only with approved restricted credentials.

## Definition of done

- API and console run locally in mock mode and support configured read-only Kubernetes access.
- Discovery and resource changes are reflected; workload and node health are intelligible.
- Metrics roughly agree with contemporaneous kubectl top samples; aggregation avoids double counting.
- Authorized logs/events, network and storage inventory are visible.
- Restarts recover inventory; missing/stale data and failures are surfaced.
- Security tests demonstrate that cluster writes, secrets access and exec are denied by design and RBAC.
- Build/test commands, configuration and deployment instructions are documented. Existing GitOps flow is preserved; deployed console is privately accessible and authenticated after approved rollout.

## Out of scope

No workload restart, scale, delete, apply or provisioning; no node drain/shutdown; no CLI, Argo CD integration/control, GitHub Actions dashboard, host agent, persistent telemetry, custom scheduler, container runtime, database, multi-cluster management or infrastructure automation. Leave these for future phases.

## Start here

Begin by inspecting the repository and preparing the concrete technical plan for the first milestone. Establish a working Rust API with configuration, health endpoints, mock inventory and a clear Kubernetes adapter boundary. Implement and test incrementally; keep the roadmap updated with actual progress rather than marking unverified features complete.
