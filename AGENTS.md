# Project Halo

Read docs/HALO-ROADMAP.md and docs/HALO-PHASE-1-CONTEXT.md before changing Phase 1 scope.

- Keep halo-core independent of HTTP and Kubernetes types. Keep cluster access in halo-kubernetes and application wiring in halo-server.
- Phase 1 permits only explicitly scoped reads. Never introduce writes, Secret access, exec, port forwarding, generic proxies or ambient administrator credentials. Runtime inventory must come from Kubernetes. Keep synthetic fixtures confined to offline tests.
- Expose normalized fields only. Protect logs and infrastructure data before deployment. Never deploy or contact a real cluster without approval and restricted credentials.
- Follow the README checks for affected code. Include tests for new behavior and failure paths.
- Update the roadmap with dated verification or blockers. Mark milestones complete only after verification.
