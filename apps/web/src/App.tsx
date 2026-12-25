import { useState, useEffect } from "react";
import { Inspection } from "./Inspection";
import { MetricsProvider, MetricsPanel, ResourceLine } from "./Metrics";
import {
  counts,
  HealthSummary,
  ProjectCounts,
  WorkloadList,
  validInventory,
  type Inventory,
} from "./Workloads";
import { useQuery, useQueryClient } from "@tanstack/react-query";

type Resources = { cpu: string | null; memory: string | null };
type NodeInfo = {
  name: string;
  ready: boolean | null;
  internalIps: string[];
  roles: string[];
  capacity: Resources;
  allocatable: Resources;
  osImage: string | null;
  kernel: string | null;
  runtime: string | null;
  kubelet: string | null;
  conditions: { name: string; status: string }[];
};

type Project = {
  namespace: string;
  displayName: string;
  phase: string | null;
  system: boolean;
};
type Projects =
  | { status: "ready"; items: Project[] }
  | { status: "forbidden" | "unavailable" };

type SyncState =
  | "connecting"
  | "watching"
  | "polling"
  | "reconnecting"
  | "forbidden"
  | "unavailable";
type Cluster = {
  synchronization?: Record<string, SyncState>;
  projects: Projects;
  name: string;
  mode: "kubernetes";
  nodes: { ready: number; total: number; items: NodeInfo[] };
  namespaces: number | null;
  workloads: Inventory | null;
  observedAt: string | null;
  stale: boolean;
};

async function loadCluster(signal: AbortSignal): Promise<Cluster> {
  const response = await fetch("/api/v1/cluster", {
    signal: AbortSignal.any([signal, AbortSignal.timeout(10000)]),
  });
  if (response.status === 503) throw new Error("Inventory is not ready yet.");
  if (!response.ok) throw new Error("API unavailable");
  const data: Cluster = await response.json();
  if (
    !data?.name ||
    data.mode !== "kubernetes" ||
    !["ready", "forbidden", "unavailable"].includes(data.projects?.status) ||
    (data.projects.status === "ready" &&
      (!Array.isArray(data.projects.items) ||
        data.projects.items.length !== data.namespaces ||
        !data.projects.items.every(
          (item) =>
            item &&
            typeof item.namespace === "string" &&
            typeof item.displayName === "string" &&
            typeof item.system === "boolean" &&
            (item.phase === null || typeof item.phase === "string"),
        ))) ||
    typeof data.stale !== "boolean" ||
    typeof data.name !== "string" ||
    !Array.isArray(data.nodes?.items) ||
    data.nodes.items.length !== data.nodes.total ||
    !data.nodes.items.every(
      (node) =>
        node &&
        typeof node.name === "string" &&
        Array.isArray(node.internalIps) &&
        Array.isArray(node.roles) &&
        node.capacity &&
        node.allocatable &&
        Array.isArray(node.conditions),
    ) ||
    ![
      data.nodes?.ready,
      data.nodes?.total,
      ...(data.namespaces === null ? [] : [data.namespaces]),
    ].every((n) => Number.isSafeInteger(n) && n >= 0) ||
    (data.workloads !== null && !validInventory(data.workloads))
  )
    throw new Error("Invalid inventory");
  return data;
}

export function App() {
  const [hash, setHash] = useState(window.location.hash);
  useEffect(() => {
    const update = () => {
      setHash(window.location.hash);
      window.scrollTo(0, 0);
    };
    window.addEventListener("hashchange", update);
    return () => window.removeEventListener("hashchange", update);
  }, []);
  const route = hash.match(
    /^#\/projects\/([a-z0-9-]+)(?:\/pods\/([a-z0-9.-]+))?$/,
  );
  const client = useQueryClient();
  const { data, error, isFetching, refetch } = useQuery({
    queryKey: ["cluster"],
    queryFn: ({ signal }) => loadCluster(signal),
    refetchInterval: 30000,
    retry: false,
  });
  const project =
    data?.projects.status === "ready"
      ? data.projects.items.find((p) => p.namespace === route?.[1])
      : undefined;
  const states = Object.values(data?.synchronization ?? {});
  const label =
    error || data?.stale
      ? "Last snapshot"
      : states.includes("reconnecting")
        ? "Reconnecting"
        : states.includes("unavailable") || states.includes("forbidden")
          ? "Partial"
          : states.includes("connecting")
            ? "Connecting"
            : states.includes("polling")
              ? "Polling"
              : "Live";
  return (
    <main className="min-h-screen bg-slate-950 text-slate-100">
      <header className="border-b border-slate-800">
        <div className="mx-auto flex max-w-5xl items-center gap-3 px-6 py-5">
          <span
            aria-hidden="true"
            className="size-6 rounded-full border-[3px] border-teal-300 shadow-[0_0_16px_#2dd4bf44]"
          />
          <span className="text-xl font-semibold tracking-tight">Halo</span>
          <span className="ml-auto text-sm text-slate-400">
            Cluster overview
          </span>
        </div>
      </header>
      <section className="mx-auto max-w-5xl px-6 py-12">
        <div className="mb-8 flex flex-wrap items-center gap-4">
          <h1 className="text-3xl font-semibold tracking-tight">
            {route
              ? route[2]
                ? "Pod inspection"
                : "Project details"
              : "Cluster inventory"}
          </h1>
          {data && (
            <span className="rounded-full bg-teal-400/10 px-3 py-1 text-sm text-teal-200">
              {label} · {data.name}
            </span>
          )}
          <button
            className="ml-auto cursor-pointer rounded-lg border border-slate-700 px-4 py-2 text-sm hover:bg-slate-800 disabled:opacity-60"
            disabled={isFetching}
            onClick={() => {
              void refetch();
              void client.invalidateQueries({ queryKey: ["metrics"] });
            }}
          >
            {isFetching ? "Refreshing…" : "Refresh"}
          </button>
        </div>
        {!data && !error && <p role="status">Loading inventory…</p>}
        {(error || data?.stale) && (
          <p
            role="alert"
            className="mb-6 rounded-lg bg-amber-300/10 p-4 text-amber-200"
          >
            {data
              ? "Stale inventory. Showing the last available snapshot."
              : error?.message === "Inventory is not ready yet."
                ? error.message
                : "Unable to load inventory. Check the Halo API and refresh."}
          </p>
        )}
        {data?.synchronization && (
          <details className="mb-5 text-sm text-slate-300">
            <summary className="cursor-pointer">
              Inventory sync · {states.filter((s) => s === "watching").length}{" "}
              of {states.length} watches active
            </summary>
            {states.includes("polling") && (
              <p className="mt-2 text-amber-200">
                Watch unavailable. Halo refreshes affected collections every 30
                seconds.
              </p>
            )}
            {states.includes("reconnecting") && (
              <p className="mt-2 text-amber-200">
                Reconnecting. Affected collections may be stale.
              </p>
            )}
            <ul className="mt-2 grid gap-2 sm:grid-cols-3">
              {Object.entries(data.synchronization).map(([kind, state]) => (
                <li key={kind}>
                  {kind} · {state}
                </li>
              ))}
            </ul>
          </details>
        )}
        {data && (
          <MetricsProvider>
            {!route ? (
              <Overview cluster={data} />
            ) : project && data.workloads ? (
              <Inspection
                key={hash}
                namespace={project.namespace}
                displayName={project.displayName}
                system={project.system}
                phase={project.phase}
                inventory={data.workloads}
                podName={route[2]}
              />
            ) : (
              <p>
                Project or inventory unavailable.{" "}
                <a className="text-teal-300" href="#">
                  Back to inventory
                </a>
              </p>
            )}
          </MetricsProvider>
        )}
      </section>
    </main>
  );
}

function Overview({ cluster }: { cluster: Cluster }) {
  const { nodes, workloads, namespaces } = cluster;
  const totals = workloads ? counts(workloads) : null;
  return (
    <>
      <dl className="grid gap-4 sm:grid-cols-3">
        {(
          [
            ["Nodes", nodes.total, nodes.ready + " ready"],
            [
              "Namespaces",
              namespaces ?? "—",
              cluster.projects.status === "forbidden"
                ? "Permission denied"
                : namespaces === null
                  ? "Unavailable"
                  : "Discovered",
            ],
            [
              "Top-level workloads",
              totals?.roots ?? "—",
              totals
                ? (totals.pods ?? "—") + (totals.pods === 1 ? " pod" : " pods")
                : "Unavailable",
            ],
          ] as const
        ).map(([label, value, detail]) => (
          <div
            key={label}
            className="rounded-2xl border border-slate-800 bg-slate-900 p-6"
          >
            <dt className="text-sm text-slate-300">{label}</dt>
            <dd className="my-3 text-4xl font-medium tabular-nums">{value}</dd>
            <dd className="text-sm text-slate-400">{detail}</dd>
          </div>
        ))}
      </dl>
      {workloads && <HealthSummary data={workloads} />}
      {workloads && workloads.forbidden.length > 0 && (
        <p className="mt-4 text-amber-200">
          Permission denied for {workloads.forbidden.join(", ")}
        </p>
      )}
      {workloads && workloads.unavailable.length > 0 && (
        <p className="mt-4 text-amber-200">
          Inventory unavailable for {workloads.unavailable.join(", ")}
        </p>
      )}
      <MetricsPanel />
      <ProjectList projects={cluster.projects} workloads={workloads} />
      {nodes.items.length === 0 ? (
        <p className="mt-6">No nodes discovered.</p>
      ) : (
        nodes.items.map((node) => <NodeCard key={node.name} node={node} />)
      )}
      <p className="mt-5 text-sm text-slate-400">
        Console refreshes every 30 seconds
        {cluster.observedAt &&
          " · Nodes observed " + new Date(cluster.observedAt).toLocaleString()}
      </p>
    </>
  );
}

function memory(value: string | null) {
  const match = value?.match(/^(\d+(?:\.\d+)?)(Ki|Mi|Gi|Ti)?$/);
  if (!match) return value ?? "—";
  const exponent = ["", "Ki", "Mi", "Gi", "Ti"].indexOf(match[2] ?? "");
  return (Number(match[1]) * 1024 ** (exponent - 3)).toFixed(2) + " GiB";
}

function NodeCard({ node }: { node: NodeInfo }) {
  return (
    <article className="mt-5 rounded-2xl border border-slate-800 bg-slate-900 p-6">
      <div className="flex flex-wrap items-center gap-3">
        <div>
          <h2 className="break-all text-xl font-semibold">{node.name}</h2>
          <ResourceLine scope="nodes" id={node.name} />
        </div>
        <span className={node.ready ? "text-teal-300" : "text-amber-300"}>
          {node.ready === null ? "Unknown" : node.ready ? "Ready" : "Not ready"}
        </span>
        <span className="text-sm text-slate-400 sm:ml-auto">
          {node.roles.join(", ")}
        </span>
      </div>
      <div className="my-6 grid gap-5 rounded-xl bg-slate-950/60 p-5 sm:grid-cols-2">
        {(
          [
            ["CPU", "cpu"],
            ["Memory", "memory"],
          ] as const
        ).map(([label, key]) => {
          const format = (r: Resources) =>
            key === "memory"
              ? memory(r.memory)
              : r.cpu === null
                ? "—"
                : r.cpu.endsWith("m")
                  ? Number(r.cpu.slice(0, -1)) / 1000 + " cores"
                  : r.cpu + " cores";
          return (
            <div key={key}>
              <p className="text-sm text-slate-400">{label} capacity</p>
              <p
                title={node.capacity[key] ?? undefined}
                className="my-1 text-2xl font-medium"
              >
                {format(node.capacity)}
              </p>
              <p
                title={node.allocatable[key] ?? undefined}
                className="text-sm text-slate-300"
              >
                {format(node.allocatable)} allocatable
              </p>
            </div>
          );
        })}
      </div>
      <dl className="grid gap-5 sm:grid-cols-2 lg:grid-cols-3">
        {(
          [
            ["Internal IP", node.internalIps.join(", ")],
            ["Operating system", node.osImage],
            ["Kernel", node.kernel],
            ["Runtime", node.runtime],
            ["Kubelet", node.kubelet],
          ] as const
        ).map(([key, value]) => (
          <div key={key}>
            <dt className="text-sm text-slate-400">{key}</dt>
            <dd className="mt-1 break-words">{value || "—"}</dd>
          </div>
        ))}
      </dl>
      <div className="mt-6 flex flex-wrap gap-2 border-t border-slate-800 pt-5">
        {node.conditions
          .filter((c) => c.name !== "Ready")
          .map((c) => (
            <span
              key={c.name}
              className="rounded-md bg-slate-800 px-3 py-1 text-sm text-slate-300"
            >
              {c.name.replace(/Pressure$/, " pressure")} ·{" "}
              {c.status === "False"
                ? "No"
                : c.status === "True"
                  ? "Yes"
                  : c.status}
            </span>
          ))}
      </div>
    </article>
  );
}

function ProjectList({
  projects,
  workloads,
}: {
  projects: Projects;
  workloads: Inventory | null;
}) {
  return (
    <section className="mt-5 rounded-2xl border border-slate-800 bg-slate-900 p-6">
      <h2 className="text-xl font-semibold">Projects</h2>
      {projects.status !== "ready" ? (
        <p className="mt-3 text-sm text-amber-200">
          {projects.status === "forbidden"
            ? "Halo needs permission to list namespaces. Node inventory remains available."
            : "Namespace inventory is unavailable. Halo will retry automatically."}
        </p>
      ) : projects.items.length === 0 ? (
        <p className="mt-3 text-slate-400">No namespaces discovered.</p>
      ) : (
        <ul className="mt-3 divide-y divide-slate-800">
          {projects.items.map((item) => (
            <li key={item.namespace}>
              <details className="group">
                <summary className="flex cursor-pointer flex-wrap items-center gap-3 py-3 hover:text-teal-200">
                  <span
                    aria-hidden="true"
                    className="text-slate-400 group-open:rotate-90"
                  >
                    ›
                  </span>
                  <div className="min-w-0 flex-1 break-words">
                    <div className="font-medium">{item.displayName}</div>
                    {item.displayName !== item.namespace && (
                      <code className="text-xs text-slate-400">
                        {item.namespace}
                      </code>
                    )}
                  </div>
                  {workloads && (
                    <ProjectCounts
                      data={workloads}
                      namespace={item.namespace}
                    />
                  )}
                  {item.system && (
                    <span className="rounded-md bg-slate-800 px-2 py-1 text-xs text-slate-300">
                      System
                    </span>
                  )}
                  <span
                    className={
                      item.phase === "Active"
                        ? "text-teal-300"
                        : "text-slate-300"
                    }
                  >
                    {item.phase ?? "Unknown"}
                  </span>
                </summary>
                <a
                  className="inline-block py-2 text-sm text-teal-300 hover:underline"
                  href={"#/projects/" + item.namespace}
                >
                  Open project
                </a>
                <ResourceLine scope="projects" id={item.namespace} />
                {workloads ? (
                  <WorkloadList data={workloads} namespace={item.namespace} />
                ) : (
                  <p>Workload inventory unavailable.</p>
                )}
              </details>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
