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
  expect(screen.getByText("ReplicaSets (1)")).toBeTruthy();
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
  expect(screen.getByText(/— controllers/)).toBeTruthy();
  expect(screen.getByText("worker")).toBeTruthy();
});
