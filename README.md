# Project Halo


Halo is a read-only cluster inventory console in development. The current build serves a deterministic cluster summary locally. The React preview is static until P1.1e.

## Run locally

Use stable Rust with rustfmt and Clippy, Node.js and npm. Tested with Rust 1.100.1, Node.js 26.15.0 and npm 11.21.3. Keep both lockfiles under version control.

From the repository root, start the API.

```sh
cargo run --locked -p halo-server
```

In another terminal, check the API and start the web preview.

```sh
curl -fsS http://127.0.0.1:8080/healthz
curl -i http://127.0.0.1:8080/readyz
curl -fsS http://127.0.0.1:8080/api/v1/cluster
cd apps/web
npm ci
npm run dev
```

Open the local URL printed by Vite. Stop each process with Ctrl-C.

## Configuration

The server reads environment variables directly. See [.env.example](.env.example) for defaults. No file or credentials are required.

| Variable | Default | Constraint |
|---|---|---|
| `HALO_MODE` | `mock` | Only mock is supported. Other values fail startup. |
| `HALO_BIND` | `127.0.0.1:8080` | Loopback IP with a nonzero port. Keep the unauthenticated API local. |

The server has no Kubernetes client. The mock reports two ready nodes, six namespaces and twelve workloads, including one degraded workload. The fixture has no live observation time, so `observedAt` is null.

`/healthz` reports process liveness. `/readyz` and `/api/v1/cluster` return HTTP 503 until the provider has a snapshot. The mock is ready immediately.

## Verify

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
npm run build
```

See the [roadmap](docs/HALO-ROADMAP.md) and [Phase 1 brief](docs/HALO-PHASE-1-CONTEXT.md) for scope and upcoming work.
