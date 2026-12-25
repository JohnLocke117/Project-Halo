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
| `HALO_INSPECTION_KEY_FILE` | unset | Private file containing 64 random hexadecimal characters. Omit to disable log and event access. |
| `HALO_METRICS_INTERVAL_SECONDS` | `20` | Integer between 15 and 30 seconds. |
| `HALO_BIND` | `127.0.0.1:8787` | Loopback IP with a nonzero port. Keep the unauthenticated API local. |

- `kubeconfig` reads the named context from the specified file. Use a dedicated bearer token in the selected user entry and a trusted CA. Client keys, exec plugins, impersonation and alternative auth providers are rejected. There is no ambient kubeconfig or current-context fallback.
- `in-cluster` uses the mounted ServiceAccount and Kubernetes service environment. It never falls back to a local file.

## Inventory and permissions

The proposed [reader role](deploy/read-only-rbac.yaml) grants cluster-wide `list` and `watch` on core nodes, namespaces and pods, apps/v1 deployments, StatefulSets, DaemonSets and ReplicaSets, and batch/v1 Jobs and CronJobs. The separate metrics rule grants only `list` on `nodes` and `pods` in `metrics.k8s.io`. The optional inspection rules below are also included in the example. Halo does not apply permissions. Restrict access to the reader credential because Kubernetes returns full object specs. The Halo API excludes environment variables, raw annotations, command arguments and container messages.

The client permits only verified HTTPS GET requests for the nine inventory collections, two metrics lists and the scoped inspection routes below. Lists have a 500-item limit and ten-second timeout per list. Incomplete pages are rejected. The initial node list must succeed. Each collection starts a watch from its list resource version. Changes update the in-memory inventory and ownership links. Watches resume from the last event or bookmark on stream closure. Repeated interruptions, stream errors and expired resource versions trigger a fresh list. Retry delays grow from one to 30 seconds.

The console reads the cached snapshot every 30 seconds or on manual refresh. Expand **Inventory sync** to see each collection's status from the cluster API's `synchronization` field. If Kubernetes denies a watch or the list lacks a usable resource version, Halo polls that collection every 30 seconds and retries the watch after each successful list. To enable streaming on an existing list-only deployment, add `watch` to the three existing ClusterRole rules. Keep the service account and binding unchanged.

- `GET /api/v1/cluster` includes node capacity and allocatable resources, project status and namespace count. The workloads field contains normalized items and lists of forbidden and unavailable kinds. A failed node refresh marks the previous nodes stale. `/healthz` reports process liveness and `/readyz` returns 503 for stale nodes.
- `GET /api/v1/projects` lists one project per namespace. `GET /api/v1/projects/{namespace}` looks up the same cached data and returns 404 for an absent namespace. Neither requires an individual Kubernetes GET permission.
- Project names prefer the `halo.io/display-name` annotation, then the same label, then the namespace name. Names starting with `kube-` are marked as system namespaces. Raw labels and annotations are excluded.
- Failed namespace reads clear projects and leave the count null. Project endpoints return 403 for permission denial or 503 for other failures. Node inventory remains available. The next successful list restores projects automatically. Restart the backend with renewed restricted credentials after local token expiry.

## CPU and memory

Halo polls the cluster's advertised Metrics API version, `metrics.k8s.io/v1beta1`, through two fixed GET paths. Sampling starts immediately and retries after each configured interval. The console checks the cache every 15 seconds. Denied metrics leave inventory, capacity and configured budgets available. Once a reader has the additional list permission, the next successful sample restores usage automatically.

- `GET /api/v1/metrics` returns the latest check, source status, oldest accepted measurement per total and measured/expected counts. CPU is in millicores and memory in bytes. Missing values are null. Readings older than 60 seconds or more than 10 seconds in the future are excluded. Partial usage sums cover only the measured subset.
- `GET /api/v1/metrics/history` returns ordered usage points. Choose `scope=cluster` (default, all nodes), `pods`, `node/<name>`, `project/<namespace>` or `workload/<uid>` (including pods). History stays in memory for up to 30 minutes and 120 checks. Restarting the server clears it. The chart leaves gaps for incomplete coverage.
- Cluster usage sums node measurements and includes system processes. Pod usage sums reported containers separately. Each nonterminal pod contributes once to its namespace and once to each resolved ancestor. Totals exclude controller templates, completed pods and failed pods. Unscheduled pods count toward project demand. Node budgets include only assigned pods.
- Requests and declared limits use the larger of concurrent app demand and peak init demand per resource, including restartable init sidecars. Pod-level declarations override the corresponding values. Overhead increases requests and positive limits. Missing limits stay unset, so sums of declared limits are not ceilings for the entire cluster. These figures use pod specs and do not model in-place resize transitions.

## Explore workloads

Expand a project to follow each workload down to its pods and containers. Deployments own ReplicaSets, CronJobs own Jobs, and ReplicaSets, Jobs, DaemonSets and StatefulSets can own pods. Scaled-down ReplicaSets without children are folded under their deployment. Expand a controller's template to see its configured images separately from pod container states.

The API keeps a flat list. Each item's `owner` is either null (no controlling reference) or contains the controller's `uid`, `name`, `kind` and `resolved` flag. Halo links the controller reference by UID within a namespace and checks the kind and name. It never guesses from a name prefix. Missing or unsupported controllers leave their children visible with an unresolved-owner label.

Top-level workload counts include standalone pods and resources with no controlling reference. Descendants do not increase this count. The separate pod count includes every observed pod once. Missing collections and unresolved references suppress affected totals.

The following GET routes use the same in-memory snapshot. No browser input is forwarded to Kubernetes.

- `/api/v1/projects/{namespace}/workloads` returns controllers and pods for one namespace with any collection errors.
- `/api/v1/workloads/{namespace}/{kind}/{name}` selects a single resource by its singular Kubernetes kind, such as Deployment.
- `/api/v1/pods/{namespace}/{name}` selects a pod. Detail requests return 403 for denied kinds, 503 for unavailable kinds and 404 for absent objects.

## Workload health

Each resource includes `health` and a short `healthReason`. Halo derives both from the latest Kubernetes inventory. These describe Kubernetes readiness and controller status. External reachability and application-level probes are outside this check.

| State | Examples |
|---|---|
| Healthy | Target replicas ready, ready pod, succeeded pod or completed Job |
| Progressing | Pending pod, active Job or rollout still converging |
| Degraded | Partial replica availability, running pod failing readiness or a container crash loop |
| Unavailable | Failed Job, image pull failure, unschedulable pod or no available replicas outside a rollout |
| Suspended | Paused rollout, suspended batch resource or a controller explicitly scaled to zero |
| Unknown | Missing status, no eligible DaemonSet nodes or unconfirmed CronJob outcome |

The dashboard groups health counts by top-level workload. Child resources are assessed independently. Degraded or unavailable children trigger a separate warning even when the parent meets its target. If a collection is missing or an owner cannot be resolved, the affected summary shows incomplete coverage. A stale snapshot retains its last observed health.

## Project and pod inspection

Expand a project, choose **Open project** and select a pod to inspect placement, owner, health and container details. Use the container selector for status, image, restarts, configured resources and measured usage. These views use cached inventory and metrics.

**Local development only.** Logs and event messages can contain sensitive text. The inspection endpoints require a separate shared bearer key. Anyone with the key can read all logs and events allowed to the reader. Keep the console and API on loopback. Deployment still requires authenticated per-user authorization for the whole application.

To enable inspection, generate a key outside the repository and export its file path before starting the backend in the same terminal.

```sh
export HALO_INSPECTION_KEY_FILE="$(mktemp)"
openssl rand -hex 32 > "$HALO_INSPECTION_KEY_FILE"
```

Keep the file private (0600). Enter its contents in **Protected inspection** and choose **Enable reads**. On macOS, `pbcopy < "$HALO_INSPECTION_KEY_FILE"` copies it without printing it. Never paste a cluster token. The browser keeps the key in component memory and sends it in the Authorization header on explicit reads. **Lock and clear** or leave the view to discard the session and cancel pending reads. Change the file and restart to rotate the key.

The [example role](deploy/read-only-rbac.yaml) includes core `get` on `pods/log` and core `list` on `events` for all projects. For narrower access, omit these two ClusterRole rules and grant them with a Role and RoleBinding in each approved namespace. Neither permission allows writes. Existing inventory and metrics permissions remain unchanged.

| Protected GET route | Behavior |
|---|---|
| `/api/v1/projects/{namespace}/events` | Sort the first page of up to 500 core Events by latest observation. Return up to 100 with a truncation indicator and up to 2,048 characters per message. Pod views match object UID within that sample. |
| `/api/v1/pods/{namespace}/{name}/logs?container=app&tail=100&previous=false` | Timestamped snapshot for one inventoried container. Tail defaults to 100 and accepts 1–500. Set previous to true for a previous instance. |
| `/api/v1/pods/{namespace}/{name}/logs/stream?container=app&tail=100` | Current instance only. SSE sends JSON strings in line events and a final end event. Stop or disconnect to cancel. |

The backend allows four concurrent inspection reads, up to 64 KiB per log response and 60 seconds of follow time. Opening a read and collecting a snapshot each have a ten-second timeout. Responses specify `no-store`. Filters search only the loaded sample. Halo does not persist logs or events. Missing key configuration disables inspection, an invalid key returns 401 and Kubernetes permission denial returns 403.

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
