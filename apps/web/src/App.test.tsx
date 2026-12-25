import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, fireEvent } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { App } from "./App";

const node = {
  name: "demo-node",
  internalIps: ["10.0.0.2"],
  roles: ["control-plane"],
  ready: true,
  conditions: [{ name: "MemoryPressure", status: "False" }],
  capacity: { cpu: "4", memory: "8192Mi" },
  allocatable: { cpu: "3500m", memory: "7Gi" },
  osImage: "Ubuntu",
  kernel: "6.8",
  runtime: "containerd",
  kubelet: "v1.35",
};
const fixture = {
  name: "test-cluster",
  mode: "kubernetes",
  nodes: { ready: 1, total: 1, items: [node] },
  namespaces: null,
  projects: { status: "unavailable" },
  workloads: null,
  stale: false,
  observedAt: null,
};

function mount(response: Response) {
  const fetcher = vi.fn().mockResolvedValueOnce(response);
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <App />
    </QueryClientProvider>,
  );
  return fetcher;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("displays API counts and keeps the snapshot when refresh fails", async () => {
  const fetcher = mount(Response.json(fixture));
  expect(screen.getByRole("status")).toBeTruthy();
  expect(await screen.findByText("demo-node")).toBeTruthy();
  expect(fetcher).toHaveBeenCalledWith("/api/v1/cluster", expect.anything());
  fetcher.mockRejectedValueOnce(new Error("offline"));
  fireEvent.click(screen.getByRole("button"));
  expect((await screen.findByRole("alert")).textContent).toContain(
    "Stale inventory",
  );
  expect(screen.getByText("demo-node")).toBeTruthy();
});

it("recovers from unavailable inventory without inventing counts", async () => {
  const fetcher = mount(new Response(null, { status: 503 }));
  expect((await screen.findByRole("alert")).textContent).toContain("not ready");
  fetcher.mockResolvedValueOnce(
    Response.json({
      ...fixture,
      mode: "kubernetes",
      stale: true,
      workloads: null,
      namespaces: null,
    }),
  );
  fireEvent.click(screen.getByRole("button"));
  expect(await screen.findByText("demo-node")).toBeTruthy();
  expect(screen.getAllByText("Unavailable")).toHaveLength(2);
  expect(screen.getByText("8.00 GiB")).toBeTruthy();
  expect(screen.getByText("3.5 cores allocatable")).toBeTruthy();
  expect(screen.queryByText("Workload health")).toBeNull();
  expect(screen.getByRole("alert").textContent).toContain("Stale");
});

it("handles malformed responses", async () => {
  mount(Response.json({}));
  expect((await screen.findByRole("alert")).textContent).toContain(
    "Unable to load",
  );
});

it("shows a fresh live observation and keeps unknown readiness distinct", async () => {
  mount(
    Response.json({
      ...fixture,
      mode: "kubernetes",
      nodes: { ready: 0, total: 1, items: [{ ...node, ready: null }] },
      observedAt: "2026-12-25T20:00:00Z",
      namespaces: null,
      workloads: null,
    }),
  );
  expect(await screen.findByText("Unknown")).toBeTruthy();
  expect(screen.getByText(/Live · test-cluster/)).toBeTruthy();
  expect(screen.getByText("10.0.0.2")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("keeps nodes visible on denial and discovers projects after access changes", async () => {
  const fetcher = mount(
    Response.json({ ...fixture, projects: { status: "forbidden" } }),
  );
  expect(
    await screen.findByText(/needs permission to list namespaces/),
  ).toBeTruthy();
  expect(screen.getByText("demo-node")).toBeTruthy();
  fetcher.mockResolvedValueOnce(
    Response.json({
      ...fixture,
      namespaces: 2,
      projects: {
        status: "ready",
        items: [
          {
            namespace: "team",
            displayName: "Team A",
            system: false,
            phase: "Active",
          },
          {
            namespace: "kube-system",
            displayName: "kube-system",
            system: true,
            phase: "Terminating",
          },
        ],
      },
    }),
  );
  fireEvent.click(screen.getByRole("button"));
  expect(await screen.findByText("Team A")).toBeTruthy();
  for (const text of ["team", "System", "Terminating", "Active"])
    expect(screen.getByText(text)).toBeTruthy();
  expect(screen.queryByText("Permission denied")).toBeNull();
});

it("renders a successful empty list separately from missing access", async () => {
  mount(
    Response.json({
      ...fixture,
      projects: { status: "ready", items: [] },
      namespaces: 0,
    }),
  );
  expect(await screen.findByText("No namespaces discovered.")).toBeTruthy();
});

const projectSnapshot = {
  ...fixture,
  namespaces: 1,
  projects: {
    status: "ready",
    items: [
      {
        namespace: "team",
        displayName: "Team A",
        phase: "Active",
        system: false,
      },
    ],
  },
};
const pod = {
  health: "Progressing",
  healthReason: "Pod starting",
  owner: null,
  namespace: "team",
  kind: "Pod",
  uid: "uid",
  name: "worker",
  phase: "Running",
  node: "node-1",
  containers: [
    {
      name: "server",
      kind: "app",
      image: "server:v2",
      ready: true,
      state: "Waiting",
      reason: "ContainerCreating",
      restarts: 3,
    },
  ],
};
it("expands a project with separate controller and pod counts and scoped containers", async () => {
  mount(
    Response.json({
      ...projectSnapshot,
      workloads: {
        forbidden: [],
        unavailable: [],
        items: [
          pod,
          { ...pod, uid: "other", namespace: "other", name: "unrelated" },
          {
            ...pod,
            uid: "rs",
            kind: "ReplicaSet",
            name: "revision",
            desired: 0,
            ready: 0,
          },
        ],
      },
    }),
  );
  fireEvent.click(await screen.findByText("Team A"));
  expect(screen.getByText("Team A").closest("details")?.open).toBe(true);
  expect(screen.getByText("worker")).toBeTruthy();
  expect(screen.queryByText("unrelated")).toBeNull();
  expect(screen.getByText(/ContainerCreating/)).toBeTruthy();
  expect(screen.getByText(/Restarts 3/)).toBeTruthy();
  expect(screen.getByText("revision")).toBeTruthy();
  expect(screen.getByText("0 / 0 ready")).toBeTruthy();
  expect(screen.getAllByText("server:v2")).toHaveLength(2);
});
it("retains visible pods and suppresses incomplete totals", async () => {
  mount(
    Response.json({
      ...projectSnapshot,
      workloads: {
        forbidden: ["Deployment"],
        unavailable: ["Job"],
        items: [pod],
      },
    }),
  );
  expect(
    await screen.findByText(/Permission denied for Deployment/),
  ).toBeTruthy();
  expect(screen.getByText(/Inventory unavailable for Job/)).toBeTruthy();
  expect(screen.getByText(/— workloads/)).toBeTruthy();
  expect(screen.getByText("worker")).toBeTruthy();
});

it("nests active revisions and pods by UID while folding only empty scaled-down branches", async () => {
  const deployment = {
    ...pod,
    kind: "Deployment",
    uid: "d",
    name: "web",
    desired: 1,
    ready: 1,
  };
  const revision = {
    ...deployment,
    kind: "ReplicaSet",
    uid: "r",
    name: "revision",
    owner: { kind: "Deployment", name: "web", uid: "d", resolved: true },
  };
  const child = {
    ...pod,
    owner: { kind: "ReplicaSet", name: "revision", uid: "r", resolved: true },
  };
  const inactive = {
    ...revision,
    name: "previous",
    uid: "old",
    desired: 0,
    ready: 0,
  };
  mount(
    Response.json({
      ...projectSnapshot,
      workloads: {
        items: [child, inactive, deployment, revision],
        forbidden: [],
        unavailable: [],
      },
    }),
  );
  fireEvent.click(await screen.findByText("Team A"));
  expect(screen.getByText(/1 workload · 1 pod/)).toBeTruthy();
  const root = screen.getByRole("listitem", { name: "Deployment web" });
  const parent = screen.getByRole("listitem", { name: "ReplicaSet revision" });
  expect(root.contains(parent)).toBe(true);
  expect(parent.contains(screen.getByText("worker"))).toBe(true);
  expect(screen.getAllByText("worker")).toHaveLength(1);
  const folded = screen.getByText("Scaled-down ReplicaSets (1)");
  expect(folded.closest("details")?.open).toBe(false);
  fireEvent.click(folded);
  expect(
    screen.getByRole("listitem", { name: "ReplicaSet previous" }),
  ).toBeTruthy();
});

it("keeps an unresolved pod visible without attaching it to a replacement", async () => {
  const orphan = {
    ...pod,
    owner: { kind: "ReplicaSet", uid: "old", name: "same", resolved: false },
  };
  mount(
    Response.json({
      ...projectSnapshot,
      workloads: {
        items: [
          orphan,
          { ...pod, uid: "new", kind: "ReplicaSet", name: "same" },
        ],
        forbidden: [],
        unavailable: [],
      },
    }),
  );
  fireEvent.click(await screen.findByText("Team A"));
  expect(
    screen.getByText(/Unresolved owner · ReplicaSet \/ same/),
  ).toBeTruthy();
  expect(
    screen
      .getByRole("listitem", { name: "ReplicaSet same" })
      .contains(screen.getByText("worker")),
  ).toBe(false);
  expect(screen.getByText(/— workloads/)).toBeTruthy();
});

it("summarizes only roots, shows child failures and explains suspended revisions", async () => {
  const root = {
    ...pod,
    kind: "Deployment",
    uid: "root",
    name: "web",
    health: "Healthy",
    healthReason: "Target replicas ready",
    desired: 1,
    ready: 1,
  };
  const rev = {
    ...root,
    kind: "ReplicaSet",
    uid: "rev",
    name: "revision",
    owner: { uid: "root", kind: "Deployment", name: "web", resolved: true },
  };
  const old = {
    ...rev,
    uid: "old",
    name: "old",
    desired: 0,
    ready: 0,
    health: "Suspended",
    healthReason: "Scaled to zero",
  };
  const failed = {
    ...pod,
    owner: { uid: "rev", kind: "ReplicaSet", name: "revision", resolved: true },
    health: "Degraded",
    healthReason: "Container repeatedly crashing",
  };
  mount(
    Response.json({
      ...projectSnapshot,
      workloads: {
        items: [root, rev, old, failed],
        forbidden: [],
        unavailable: [],
      },
    }),
  );
  const panel = await screen.findByRole("region", { name: "Workload health" });
  expect(panel.textContent).toContain("1 Healthy");
  expect(panel.textContent).not.toContain("Suspended");
  expect(panel.textContent).toContain("child resources in team");
  fireEvent.click(screen.getByText("Team A"));
  expect(screen.getByText("Degraded")).toBeTruthy();
  expect(screen.getByText(/Container repeatedly crashing/)).toBeTruthy();
  fireEvent.click(screen.getByText("Scaled-down ReplicaSets (1)"));
  expect(screen.getByText("Scaled to zero")).toBeTruthy();
});
it("does not report a healthy total when a collection is missing", async () => {
  mount(
    Response.json({
      ...projectSnapshot,
      workloads: {
        items: [{ ...pod, health: "Healthy" }],
        forbidden: [],
        unavailable: ["Job"],
      },
    }),
  );
  const panel = await screen.findByRole("region", { name: "Workload health" });
  expect(panel.textContent).toContain("Incomplete inventory");
  expect(panel.textContent).not.toContain("Healthy");
});

it("distinguishes watch fallback from live synchronization", async () => {
  const fetcher = mount(
    Response.json({
      ...fixture,
      synchronization: { Node: "watching", Pod: "polling" },
    }),
  );
  expect(await screen.findByText(/Polling · test-cluster/)).toBeTruthy();
  fireEvent.click(screen.getByText(/1 of 2 watches active/));
  expect(screen.getByText("Pod · polling")).toBeTruthy();
  fetcher.mockResolvedValueOnce(
    Response.json({
      ...fixture,
      synchronization: { Node: "watching", Pod: "watching" },
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
  expect(await screen.findByText(/2 of 2 watches active/)).toBeTruthy();
  expect(screen.getByText(/Live · test-cluster/)).toBeTruthy();
});

function mountMetrics(denied: boolean) {
  const sampledAt = new Date().toISOString();
  const usage = denied
    ? { cpuMillis: null, memoryBytes: null }
    : { cpuMillis: 0, memoryBytes: 1048576 };
  const total = {
    usage,
    expected: 1,
    measured: denied ? 0 : 1,
    capacity: usage,
    allocatable: usage,
    requests: { cpuMillis: 250, memoryBytes: 104857600 },
    limits: usage,
  };
  const status = denied ? "forbidden" : "ready";
  const metrics = {
    sampledAt,
    intervalSeconds: 20,
    nodeStatus: status,
    podStatus: status,
    cluster: total,
    pods: total,
    projects: { team: total },
    nodes: {},
    workloads: {},
    containers: {},
  };
  const fetcher = vi.fn(async (path: string) =>
    Response.json(
      path === "/api/v1/cluster"
        ? fixture
        : path === "/api/v1/metrics"
          ? metrics
          : [{ sampledAt, ...total }],
    ),
  );
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <App />
    </QueryClientProvider>,
  );
  return fetcher;
}
it("shows declared budgets and a gap when usage is denied", async () => {
  mountMetrics(true);
  expect(
    await screen.findByText(/Requires list access in metrics.k8s.io/),
  ).toBeTruthy();
  expect(screen.getByText("250 m")).toBeTruthy();
  expect(await screen.findByText("No complete samples yet.")).toBeTruthy();
  expect(screen.queryByText("0 m")).toBeNull();
});
it("plots a measured zero and selects project history", async () => {
  const fetcher = mountMetrics(false);
  expect(
    await screen.findByRole("img", { name: "CPU usage history" }),
  ).toBeTruthy();
  expect(screen.getByText("CPU · peak 0 m")).toBeTruthy();
  expect(screen.getByText("Memory · peak 1 MiB")).toBeTruthy();
  fireEvent.change(screen.getByRole("combobox"), {
    target: { value: "project/team" },
  });
  expect(
    await screen.findByRole("img", { name: "Memory usage history" }),
  ).toBeTruthy();
  expect(fetcher).toHaveBeenCalledWith(
    "/api/v1/metrics/history?scope=project%2Fteam",
    expect.anything(),
  );
});

const inspectionKey = "a".repeat(64);
async function inspectPod() {
  window.history.replaceState(null, "", "#/projects/team/pods/worker");
  const fetcher = mount(
    Response.json({
      ...projectSnapshot,
      workloads: { items: [pod], forbidden: [], unavailable: [] },
    }),
  );
  expect(await screen.findByText("Pod inspection")).toBeTruthy();
  expect(await screen.findByLabelText("Container")).toBeTruthy();
  expect(screen.queryByText("Load logs")).toBeNull();
  fireEvent.change(screen.getByLabelText("Local inspection key"), {
    target: { value: inspectionKey },
  });
  fireEvent.click(screen.getByText("Enable reads"));
  expect(screen.getByText("Load logs")).toBeTruthy();
  window.history.replaceState(null, "", "/");
  return fetcher;
}

it("loads only selected logs, filters them locally and clears sensitive text", async () => {
  const fetcher = await inspectPod();
  fetcher.mockResolvedValueOnce(
    Response.json({ text: "first line\nsecond line", truncated: false }),
  );
  fireEvent.click(screen.getByLabelText("Previous instance"));
  fireEvent.click(screen.getByText("Load logs"));
  expect(await screen.findByText(/first line/)).toBeTruthy();
  expect(fetcher).toHaveBeenCalledWith(
    "/api/v1/pods/team/worker/logs?container=server&tail=100&previous=true",
    expect.objectContaining({
      cache: "no-store",
      headers: { Authorization: "Bearer " + inspectionKey },
    }),
  );
  fireEvent.change(screen.getByLabelText("Filter loaded lines"), {
    target: { value: "SECOND" },
  });
  expect(screen.queryByText(/first line/)).toBeNull();
  expect(screen.getByText("second line")).toBeTruthy();
  fireEvent.click(screen.getByText("Lock and clear"));
  expect(screen.queryByText(/second line/)).toBeNull();
});
it("isolates events by pod UID and filters loaded events", async () => {
  const fetcher = await inspectPod();
  const event = {
    uid: "1",
    objectUid: "uid",
    reason: "BackOff",
    name: "worker",
    kind: "Pod",
    count: 2,
    level: "Warning",
    message: "Retrying",
  };
  fetcher.mockResolvedValueOnce(
    Response.json({
      items: [
        event,
        { ...event, uid: "2", objectUid: "old", message: "Old pod" },
        { ...event, uid: "3", level: "Normal", message: "Started" },
      ],
      truncated: true,
    }),
  );
  fireEvent.click(screen.getByText("Load events"));
  expect(await screen.findByText("Retrying")).toBeTruthy();
  expect(screen.queryByText("Old pod")).toBeNull();
  fireEvent.click(screen.getByLabelText("Warnings only"));
  expect(screen.queryByText("Started")).toBeNull();
  fireEvent.change(screen.getByLabelText("Search loaded events"), {
    target: { value: "unknown" },
  });
  expect(screen.getByText("No matching events.")).toBeTruthy();
});
it("displays Kubernetes denial and processes bounded SSE frames", async () => {
  const fetcher = await inspectPod();
  fetcher.mockResolvedValueOnce(
    Response.json({ error: "kubernetes_forbidden" }, { status: 403 }),
  );
  fireEvent.click(screen.getByText("Load logs"));
  expect(await screen.findByText(/Kubernetes denied/)).toBeTruthy();
  fetcher.mockResolvedValueOnce(
    new Response(
      'event: line\ndata: "sample\\n"\n\nevent: end\ndata: complete\n\n',
      { headers: { "content-type": "text/event-stream" } },
    ),
  );
  fireEvent.click(screen.getByText("Follow for 60s"));
  expect(await screen.findByText("Stream ended · complete")).toBeTruthy();
  expect(screen.getByText("sample")).toBeTruthy();
});
