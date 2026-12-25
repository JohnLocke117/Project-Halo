# Project Halo — Roadmap

Last updated: 26 December 2026 | Current focus: Phase 1

## Vision

Halo is a Rust-based private cloud management platform for discovering, observing and ultimately operating personal infrastructure and applications through a unified API, web console and future CLI.

**Principle:** integrate existing infrastructure instead of rebuilding Kubernetes, GitOps, registries or observability systems. Kubernetes owns runtime state; Git owns desired configuration; Argo CD reconciles it.

## Phase overview

| Phase | Focus | Status |
|---|---|---|
| 0 | Private cloud foundation | Complete (baseline) |
| 1 | Read-only visibility and inventory | In progress |
| 2 | Operational controls and GitOps integration | Planned |
| 3 | Persistent observability and alerting | Planned |
| 4 | Host telemetry, multiple nodes and infrastructure management | Planned |
| 5 | Self-service developer platform and ML infrastructure | Exploratory |

## Phase 0 — Foundation

- [x] Private LAN and Ubuntu Server with SSH access.
- [x] Single-node K3s cluster and metrics-server.
- [x] Private DNS for Xenon.
- [x] GitHub Actions, GHCR and Argo CD.
- [x] End-to-end Xenon deployment through GitOps.

Existing setup is based on previously reported successful validations; this document does not represent a live cluster audit.

## Phase 1 — Read-only visibility and inventory

**Goal:** Open the Halo console and understand the cluster and its workloads without SSH or routine kubectl inspection. All cluster access is read-only, including RBAC.

| Milestone | Deliverable | Status |
|---|---|---|
| P1.1 | Rust/Axum workspace, configuration, API health, Kubernetes client, console and CI | Complete |
| P1.2 | Cluster/node/namespace/workload inventory and owner relationships | Complete |
| P1.3 | Current CPU/memory metrics, resource aggregation, bounded recent history | Complete |
| P1.4 | Project views, pod/container details, logs and events | Complete |
| P1.5 | Networking and persistent storage inventory | Planned |
| P1.6 | React/TypeScript console, charts, filtering, loading/stale/error states | Planned |
| P1.7 | Tests, authentication, least-privilege RBAC, images, GitOps manifests and private deployment | Planned |

### Foundation progress

- [x] P1.1a — Initialise workspace and web app, verify formatting, lint and builds.
- [x] P1.1b — Validate configuration, process health, readiness and shutdown.
- [x] P1.1c — Establish the inventory contract. Temporary development provider retired in P1.2a.2.
- [x] P1.1d — Verify restricted Kubernetes client configuration with a live Halo startup probe on the development cluster.
- [x] P1.1e — Connect console to the inventory API and add CI.

### Inventory progress

- [x] P1.2a.1 — Live node inventory, readiness, capacity, allocatable resources, system details and conditions in the dashboard.
- [x] P1.2a.2 — Implement namespace discovery, project list and detail APIs, system namespace indicators and dashboard permission states.
- [x] P1.2a.2 live verification — All nine namespace names and phases matched the project API and dashboard.
- [x] P1.2b — Discover Deployments, StatefulSets, DaemonSets, ReplicaSets, Jobs, CronJobs, pods and containers. Verify project-scoped API and console against live resources.
- [x] P1.2c — Resolve controller references by UID and display workload trees with separate top-level and pod counts.
- [x] P1.2d — Derive workload health with reasons and display cluster, project and individual resource indicators.
- [x] P1.2e implementation — Synchronize nine collections via list/watch with reconnects, relists, polling fallback and per-kind dashboard status.
- [x] P1.2e live watch verification — Confirmed nine active watches, automatic reconnection and a natural node update after recovery.

### Metrics progress

- [x] P1.3a — Normalize CPU and memory quantities, calculate active pod requests and limits and aggregate by node, workload, project and cluster.
- [x] P1.3b — Poll node and pod metrics, report freshness and coverage, retain up to 120 checks over 30 minutes and display current values and scoped history.
- [x] P1.3 live usage verification — Matched CPU and memory against timestamp-aligned Metrics API samples and verified populated history and charts.

### Inspection progress

- [x] P1.4a — Project detail pages with workload health, hierarchy, pod navigation and resource totals.
- [x] P1.4b — Inspect pod placement, ownership, creation time and individual container state, restarts, image and resources.
- [x] P1.4c implementation — Protect bounded current and previous logs, cancellable SSE and recent namespace events. Filter loaded messages and correlate pod events by UID.
- [x] P1.4 live content verification — Verified protected snapshots, new streamed lines, cancellation and recent events. Tested project filters with live event metadata. Per-user authentication remains required before deployment.

### Completion checklist

- [x] Inventory automatically reflects resource changes.
- [x] Cluster, nodes, projects (namespace-backed) and workload health are visible.
- [x] CPU/memory metrics distinguish capacity, allocatable, requests, limits and actual usage.
- [x] Authorized container logs and recent events are accessible.
- [ ] Services, ingress, endpoints, PVs and PVCs are discoverable.
- [x] Runtime inventory uses Kubernetes exclusively. Automated tests work offline.
- [ ] Stale, unavailable and partial data are represented honestly.
- [ ] No cluster mutation, secrets access or pod exec permissions.
- [ ] Halo is authenticated and privately accessible; rollout verified through existing GitOps pipeline.

**Out of scope:** cluster/workload mutation, Argo CD control, CLI, custom host agent, physical hardware telemetry, persistent metrics/logging, multi-cluster management, databases, application provisioning.

## Future phases (provisional)

### Phase 2 — Operational control
- [ ] Argo CD status and release visibility.
- [ ] Audited operational actions, restart and GitOps-based scaling.
- [ ] Basic Rust CLI and operation authorization.

### Phase 3 — Observability
- [ ] Persistent metrics and logs with configurable retention.
- [ ] Health checks, alerts and external uptime monitoring.
- [ ] Historical capacity and resource trends.

### Phase 4 — Infrastructure expansion
- [ ] Multi-node inventory and spare i3 integration.
- [ ] Lightweight host agent or existing exporters: hardware, disks, battery, temperature.
- [ ] Networking/DNS, storage pools, backup and recovery, maintenance workflows.

### Phase 5 — Developer platform
- [ ] Application templates and self-service GitOps provisioning.
- [ ] Resource quotas, scheduled jobs and ephemeral environments.
- [ ] ML/inference workload monitoring and benchmarking integration.

## Progress log

| Date | Update |
|---|---|
| Dec 2026 | Phase 0 baseline validated through Xenon CI/CD and cluster deployment. |
| 2026-12-26 | Phase 1 scope defined; implementation pending. |
| 2026-12-26 | P1.1a verified with Cargo build, rustfmt, Clippy, frontend formatting, ESLint and TypeScript/Vite production build. |
| 2026-12-26 | P1.1b verified with config and router tests, loopback health 200, readiness 503 before inventory and clean SIGTERM exit. |
| 2026-12-26 | P1.1c verified with five passing server tests and a loopback smoke test using a nonexistent kubeconfig. Mock readiness returned 200 and the cluster endpoint served the demo summary. |
| 2026-12-26 | P1.1d verified offline. Explicit kubeconfig and in-cluster modes, node-list-only filter, proposed RBAC and mock isolation. All 11 Rust tests, formatting, Clippy, build and local RBAC checks passed. Live connectivity and effective permissions remain unverified. Inventory readiness awaits P1.2. |
| 2026-12-26 | P1.1e complete locally. Vite proxy returned the Axum mock summary. All 11 Rust and 3 web tests, formatting, lint and builds passed. GitHub Actions workflow added, hosted run pending. Local API default moved to port 8787 to avoid a conflict. |
| 2026-12-26 | Verified the internal API endpoint’s TLS certificate with the cluster CA. Only an admin identity was available, so authenticated inventory and effective RBAC verification remain blocked pending restricted credentials. No Kubernetes API calls or changes. |
| 2026-12-26 | Provisioned `halo:halo-reader` on the development cluster with `list` on nodes. Confirmed the ServiceAccount identity and a successful node-list probe using a short-lived token. All 145 denial checks passed at cluster scope and across nine namespaces, covering Secret reads, workload mutations, logs, exec, port forwarding, and additional inventory access. The probe used `kubectl`. |
| 2026-12-26 | Halo passed its live application smoke test against the development K3s cluster using the `halo-reader` kubeconfig context. The authenticated startup probe succeeded. `/healthz` returned 200, `/readyz` and `/api/v1/cluster` returned the expected 503 before P1.2 inventory, and the server exited cleanly after SIGTERM. |
| 2026-12-26 | P1.2a.1 verified with halo-reader. One Ready node matched the live GET and dashboard. Readiness returned 200 and observation time advanced. Only node listings were requested. No cluster changes. |
| 2026-12-26 | Mock smoke test, 14 Rust tests, 4 frontend tests, lint, formatting and builds passed. Refresh uses 30-second polling until watchers arrive. Failed reads retain a stale snapshot. Namespace and workload counts remain unavailable. |
| 2026-12-26 | P1.2a.2 implementation verified offline with 15 Rust and 6 UI tests. Removed runtime mock provider and data. Kubernetes configuration is mandatory. |
| 2026-12-26 | Live halo-reader namespace list denied (403). Project list and detail returned 403, node inventory remained fresh and readiness returned 200. Proposed adding only list on core namespaces. No cluster changes. Successful live discovery awaits RBAC. |
| 2026-12-26 | Added list on core namespaces to the dedicated halo-reader ClusterRole. The existing binding and node permission were unchanged. The next refresh discovered nine Active namespaces. Verified the restricted GET, cluster summary, all nine project details and three system labels in the console. |
| 2026-12-26 | P1.2b complete. Approved list-only RBAC extension verified for seven additional collections. Matched 47 controllers and 20 pods by UID, namespace, name and image across nine projects. Verified Xenon details and dashboard. CronJobs were empty on the cluster and covered by a synthetic test. |
| 2026-12-26 | 17 Rust and 8 web tests passed, along with formatting, lint and builds. Controller counts include ReplicaSets. Ownership and derived health remain pending. |
| 2026-12-26 | P1.2c complete. Compared 68 resources across nine projects with restricted GETs. All 49 controller links matched and 19 roots remained. Verified both Xenon trees in the browser. No RBAC or cluster changes. |
| 2026-12-26 | 19 Rust and 10 web tests passed, including offline CronJob ownership, unresolved references, namespace isolation, replaced UIDs and scaled-down revisions. |
| 2026-12-26 | P1.2d verified with read-only comparisons across 68 resources and nine projects. All 19 top-level workloads were Healthy, including three completed Jobs. Seventeen scaled-down ReplicaSets were Suspended. Verified dashboard and Xenon health reasons. No cluster or RBAC changes. |
| 2026-12-26 | 24 Rust and 12 web tests passed, including synthetic rollouts, failures, missing signals, suspended jobs, CronJobs, ownership-aware totals and partial coverage. Formatting, lint and builds passed. |
| 2026-12-26 | P1.2e implementation verified locally. 28 Rust and 13 web tests passed, covering event updates, bookmarks, disconnects, expired versions, denied watches and recovery. |
| 2026-12-26 | Live node watch returned 403. All nine collections fell back to polling. Confirmed refresh, one node, nine projects, 68 resources and 49 controller links with restricted reads. Proposed adding only `watch` to the existing three rules in deploy/read-only-rbac.yaml. No cluster or RBAC changes. |
| 2026-12-26 | P1.2e and P1.2 complete. With approval, added only `watch` to the three existing halo-reader rules and renewed the short-lived token. Dashboard showed 9/9 watches, one ready node, nine projects and 68 inventory items. All 28 Rust tests passed. |
| 2026-12-26 | Closed all nine Kubernetes connections in an isolated local Halo process. All nine entered reconnecting, marked the snapshot stale and recovered automatically in about 1.3 seconds. An independent watch saw a natural node MODIFIED event. Both the dashboard backend and recovered reader advanced at 02:57:21 IST. Readiness returned 200. No workloads changed for testing. |
| 2026-12-26 | P1.3 live inventory checks matched node capacity, allocatable resources, 16 active pod budgets and project totals. Requests were 750 millicores and 1,420 MiB. All nine watches remained active. Verified dashboard totals and permission warnings. |
| 2026-12-26 | The cluster advertises metrics.k8s.io/v1beta1. Both reader lists returned 403. Verified gaps in cluster, pod and project history. Proposed the list-only grant in deploy/read-only-rbac.yaml. No cluster changes. |
| 2026-12-26 | 35 Rust and 15 web tests passed, including offline usage rollups, stale and missing readings, measured zero, retry after denial, sampler shutdown and history eviction. Formatting, lint and builds passed. |
| 2026-12-26 | P1.3 complete. Added only the approved metrics.k8s.io list permission for nodes and pods to halo-reader. Renewed the short-lived token and restarted the local backend. All nine watches remained active and readiness returned 200. |
| 2026-12-26 | At 03:17:27 IST, Halo matched the Metrics API for one node (284.068 millicores, 3,348.20 MiB) and 16 active pods (58.317 millicores, 1,633.66 MiB). Verified container readings, five project totals and 45 pod and controller totals. All 53 history series had three consecutive complete samples. Confirmed cluster and Xenon charts in the browser. |
| 2026-12-26 | P1.4 live inventory matched nine projects, 19 pods and 23 containers using restricted reads. Verified Xenon project and pod views in the browser, all nine watches active and metrics ready. |
| 2026-12-26 | Logs, follow and events returned 401 without the local key and Kubernetes 403 with it. Checked invalid selections and no-store responses. The local example proposes the two scoped RBAC rules. No cluster changes. |
| 2026-12-26 | Offline tests cover normalized event ordering, object UID filtering, bounded previous logs, stream framing, lock and clear, timeouts, cancellation and concurrency. |
| 2026-12-26 | P1.4 complete. Added only the approved core get on pods/log and list on events to halo-reader and renewed the short-lived token. All nine inventory watches were active, pod metrics ready and readiness HTTP 200. |
| 2026-12-26 | Matched a three-line Xenon snapshot byte for byte. Argo CD follow delivered a new timestamped line after 21.7 seconds. Four concurrent streams blocked a fifth read with 429. Closing one released its slot in under a second. All three endpoints rejected missing keys with 401. |
| 2026-12-26 | Retrieved events for all nine namespaces. Six Argo CD Application events matched core event records in newest-first order. Eight namespaces were empty. Checked project search and warning filters with live metadata and messages removed. No pod events were present, so pod UID filtering remains covered by offline tests. |

Update milestone status to Planned, In progress, Blocked or Complete as work advances. Mark completed only after verification; record important decisions and blockers alongside dated progress entries.
