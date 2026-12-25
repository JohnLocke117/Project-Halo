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
| P1.1 | Rust/Axum workspace, configuration, API health, mock provider, Kubernetes client | In progress |
| P1.2 | Cluster/node/namespace/workload inventory and owner relationships | Planned |
| P1.3 | Current CPU/memory metrics, resource aggregation, bounded recent history | Planned |
| P1.4 | Project views, pod/container details, logs and events | Planned |
| P1.5 | Networking and persistent storage inventory | Planned |
| P1.6 | React/TypeScript console, charts, filtering, loading/stale/error states | Planned |
| P1.7 | Tests, authentication, least-privilege RBAC, images, GitOps manifests and private deployment | Planned |

### Foundation progress

- [x] P1.1a — Initialise workspace and web app, verify formatting, lint and builds.
- [x] P1.1b — Validate configuration, process health, readiness and shutdown.
- [x] P1.1c — Serve deterministic mock inventory without cluster access.
- [ ] P1.1d — Add restricted Kubernetes client configuration.
- [ ] P1.1e — Connect console to mock API and add CI.

### Completion checklist

- [ ] Inventory automatically reflects resource changes.
- [ ] Cluster, nodes, projects (namespace-backed) and workload health are visible.
- [ ] CPU/memory metrics distinguish capacity, allocatable, requests, limits and actual usage.
- [ ] Authorized container logs and recent events are accessible.
- [ ] Services, ingress, endpoints, PVs and PVCs are discoverable.
- [x] Mock data mode works without cluster access.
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

Update milestone status to Planned, In progress, Blocked or Complete as work advances. Mark completed only after verification; record important decisions and blockers alongside dated progress entries.
