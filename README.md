# Project Halo

Halo displays live Kubernetes nodes, namespace-backed projects, workloads, pods and containers. It requires an explicit read-only connection. Automated tests run offline.

## Run locally

Use stable Rust with rustfmt and Clippy, Node.js and npm. Tested with Rust 1.100.1, Node.js 26.15.0 and npm 11.21.3. Keep both lockfiles under version control.

Use only approved restricted credentials. Keep the kubeconfig outside the repository. Replace the example path with your local file and select its exact context.

```sh
HALO_MODE=kubeconfig HALO_KUBECONFIG="$HOME/.kube/halo-reader.kubeconfig" \
  HALO_KUBE_CONTEXT=halo-reader cargo run --locked -p halo-server
```

In a second terminal, start the web console and open the loopback URL printed by Vite.

```sh
cd apps/web
npm ci
npm run dev
```

To use alternate ports, set `HALO_BIND=127.0.0.1:8788` on the backend and run `HALO_API_PORT=8788 npm run dev -- --port 5174 --strictPort` in the web directory.

## Configuration

The server reads environment variables directly. See [.env.example](.env.example) for defaults.

| Variable | Default | Constraint |
|---|---|---|
| `HALO_MODE` | unset | Choose `kubeconfig` or `in-cluster`. Missing or unknown modes fail startup. |
| `HALO_KUBECONFIG` | unset | Explicit file path required in kubeconfig mode. |
| `HALO_KUBE_CONTEXT` | unset | Exact context name required in kubeconfig mode. |
| `HALO_BIND` | `127.0.0.1:8787` | Loopback IP with a nonzero port. Keep the unauthenticated API local. |

- `kubeconfig` reads the named context from the specified file. Use a dedicated bearer token in the selected user entry and a trusted CA. Client keys, exec plugins, impersonation and alternative auth providers are rejected. There is no ambient kubeconfig or current-context fallback.
- `in-cluster` uses the mounted ServiceAccount and Kubernetes service environment. It never falls back to a local file.

## Inventory and permissions

The [reader role](deploy/read-only-rbac.yaml) grants only cluster-wide `list` on core nodes, namespaces and pods, apps/v1 deployments, StatefulSets, DaemonSets and ReplicaSets, and batch/v1 Jobs and CronJobs. Halo does not apply permissions. Restrict access to the reader credential because Kubernetes returns full object specs. The Halo API excludes environment variables, raw annotations, command arguments and container messages.

The client permits only verified HTTPS GET requests for these nine collections, with a 500-item limit and ten-second timeout per list. Incomplete pages are rejected. The initial node list must succeed. The lists refresh every 30 seconds. The console independently refreshes the cached snapshot every 30 seconds or on manual refresh.

- `GET /api/v1/cluster` includes node capacity and allocatable resources, project status and namespace count. The workloads field contains normalized items and lists of forbidden and unavailable kinds. A failed node refresh marks the previous nodes stale. `/healthz` reports process liveness and `/readyz` returns 503 for stale nodes.
- `GET /api/v1/projects` lists one project per namespace. `GET /api/v1/projects/{namespace}` looks up the same cached data and returns 404 for an absent namespace. Neither requires an individual Kubernetes GET permission.
- Project names prefer the `halo.io/display-name` annotation, then the same label, then the namespace name. Names starting with `kube-` are marked as system namespaces. Raw labels and annotations are excluded.
- Failed namespace reads clear projects and leave the count null. Project endpoints return 403 for permission denial or 503 for other failures. Node inventory remains available. The next successful poll restores projects automatically. Restart the backend with renewed restricted credentials after local token expiry.

## Explore workloads

Expand a project to inspect controllers, pod placement and container images, readiness, state, reason and restarts. Expand ReplicaSets separately to see revisions. Controller totals count individual objects, including historical ReplicaSets. They do not measure distinct applications. A missing collection suppresses the affected total. Available kinds remain visible.

The following GET routes use the same in-memory snapshot. No browser input is forwarded to Kubernetes.

- `/api/v1/projects/{namespace}/workloads` returns controllers and pods for one namespace with any collection errors.
- `/api/v1/workloads/{namespace}/{kind}/{name}` selects a single resource by its singular Kubernetes kind, such as Deployment.
- `/api/v1/pods/{namespace}/{name}` selects a pod. Detail requests return 403 for denied kinds, 503 for unavailable kinds and 404 for absent objects.

## Verify

[GitHub Actions](.github/workflows/ci.yml) runs the Rust and web checks on pushes and pull requests without cluster credentials.

Run from the repository root.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --workspace
cd apps/web
npm ci
npm run format:check
npm run lint
npm test
npm run build
```

See the [roadmap](docs/HALO-ROADMAP.md) and [Phase 1 brief](docs/HALO-PHASE-1-CONTEXT.md) for scope and upcoming work.
