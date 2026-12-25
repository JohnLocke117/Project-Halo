import { createContext, useContext, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";

type Amount = { cpuMillis: number | null; memoryBytes: number | null };
export type Budget = { requests: Amount; limits: Amount };
type Point = {
  sampledAt: string;
  usage: Amount;
  expected: number;
  measured: number;
};
type Total = Budget &
  Omit<Point, "sampledAt"> & {
    capacity: Amount;
    allocatable: Amount;
    oldestSample: string | null;
  };
type Metrics = {
  sampledAt: string;
  intervalSeconds: number;
  inventoryStale: boolean;
  nodeStatus: string;
  podStatus: string;
  cluster: Total;
  pods: Total;
  nodes: Record<string, Total>;
  projects: Record<string, Total>;
  workloads: Record<string, Total>;
  containers: Record<string, Record<string, Amount>>;
};
const Context = createContext<Metrics | undefined>(undefined);

async function read<T>(path: string, signal: AbortSignal): Promise<T> {
  const res = await fetch("/api/v1/metrics" + path, {
    signal: AbortSignal.any([signal, AbortSignal.timeout(10000)]),
  });
  if (!res.ok) throw new Error("Metrics unavailable");
  return res.json();
}
export function MetricsProvider({ children }: { children: ReactNode }) {
  const { data, isError } = useQuery({
    queryKey: ["metrics"],
    queryFn: async ({ signal }) => {
      const m = await read<Metrics>("", signal);
      if (
        !m?.cluster?.usage ||
        !m.pods?.usage ||
        !m.projects ||
        !m.nodes ||
        !m.workloads ||
        !m.containers ||
        !Number.isFinite(Date.parse(m.sampledAt))
      )
        throw new Error("Invalid metrics");
      return m;
    },
    retry: false,
    refetchInterval: 15000,
  });
  return (
    <Context.Provider value={data}>
      {isError && (
        <p className="mt-4 text-amber-200">
          {data
            ? "Metrics refresh failed. Showing the last sample."
            : "Metrics unavailable."}
        </p>
      )}
      {children}
    </Context.Provider>
  );
}
function cpu(v: number | null) {
  return v == null
    ? "—"
    : (v > 0 && v < 0.001 ? "<0.001" : Number(v.toFixed(3))) + " m";
}
function memory(v: number | null) {
  return v == null
    ? "—"
    : (v > 0 && v < 10485.76 ? "<0.01" : Number((v / 1048576).toFixed(2))) +
        " MiB";
}
function pair(a?: Amount) {
  return a ? cpu(a.cpuMillis) + " / " + memory(a.memoryBytes) : "— / —";
}

export function ResourceLine({
  scope,
  id,
  budget,
  container,
}: {
  scope: "projects" | "workloads" | "nodes";
  id: string;
  budget?: Budget;
  container?: string;
}) {
  const m = useContext(Context);
  const total = m?.[scope]?.[id];
  const b = budget ?? total;
  if (!b) return null;
  const usage = container ? m?.containers[id]?.[container] : total?.usage;
  return (
    <p className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs tabular-nums text-slate-400">
      <span className="text-teal-200">
        Usage {pair(usage)}
        {!container &&
          total &&
          total.measured < total.expected &&
          ` (${total.measured}/${total.expected})`}
      </span>
      <span>Requests {pair(b.requests)}</span>
      <span>Limits {pair(b.limits)}</span>
    </p>
  );
}

function Trend({ field, points }: { field: keyof Amount; points: Point[] }) {
  const values = points.map((p) =>
    p.measured === p.expected ? p.usage?.[field] : null,
  );
  const peak = Math.max(0, ...values.map((v) => v ?? 0));
  const label = field === "cpuMillis" ? "CPU" : "Memory";
  return (
    <div className="min-w-0 flex-1">
      <p className="text-xs text-slate-400">
        {label} · peak {field === "cpuMillis" ? cpu(peak) : memory(peak)}
      </p>
      <svg
        className="mt-2 h-14 w-full"
        viewBox="0 0 360 56"
        preserveAspectRatio="none"
        role="img"
        aria-label={label + " usage history"}
      >
        {values.map((v, i) =>
          v == null ? null : (
            <rect
              key={i}
              x={(i * 360) / values.length}
              y={54 - (52 * v) / (peak || 1)}
              width={Math.max(1, 360 / values.length - 1)}
              height={1 + (52 * v) / (peak || 1)}
              fill={field === "cpuMillis" ? "#5eead4" : "#7dd3fc"}
            >
              <title>
                {new Date(points[i].sampledAt).toLocaleTimeString()} ·{" "}
                {field === "cpuMillis" ? cpu(v) : memory(v)}
              </title>
            </rect>
          ),
        )}
      </svg>
    </div>
  );
}
export function MetricsPanel() {
  const m = useContext(Context);
  const [scope, setScope] = useState("cluster");
  const history = useQuery({
    queryKey: ["metrics", "history", scope],
    enabled: !!m,
    queryFn: ({ signal }) =>
      read<Point[]>("/history?scope=" + encodeURIComponent(scope), signal),
    refetchInterval: 15000,
    retry: false,
  });
  if (!m) return null;
  const rows: [string, Amount][] = [
    ["Capacity", m.cluster.capacity],
    ["Allocatable", m.cluster.allocatable],
    ["Pod requests", m.pods.requests],
    ["Declared limits", m.pods.limits],
    [
      `Node usage · ${m.cluster.measured}/${m.cluster.expected}`,
      m.cluster.usage,
    ],
    [`Pod usage · ${m.pods.measured}/${m.pods.expected}`, m.pods.usage],
  ];
  const points = Array.isArray(history.data) ? history.data : [];
  return (
    <section className="mt-6 rounded-xl border border-slate-800 bg-slate-900 p-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-xl font-semibold">CPU and memory</h2>
        <span className="text-xs text-slate-400">
          Last check {new Date(m.sampledAt).toLocaleTimeString()} ·{" "}
          {m.intervalSeconds}s interval
        </span>
      </div>
      {(m.inventoryStale || Date.now() - Date.parse(m.sampledAt) > 60000) && (
        <p className="mt-2 text-amber-200">
          Resource totals may be stale or incomplete.
        </p>
      )}
      {(m.nodeStatus !== "ready" || m.podStatus !== "ready") && (
        <p className="mt-2 text-sm text-amber-200">
          Usage coverage · Nodes {m.nodeStatus} · Pods {m.podStatus}
          {[m.nodeStatus, m.podStatus].includes("forbidden") &&
            " · Requires list access in metrics.k8s.io"}
        </p>
      )}
      <table className="mt-4 w-full text-right text-sm tabular-nums">
        <thead className="text-slate-400">
          <tr>
            <th className="text-left">Cluster</th>
            <th>CPU</th>
            <th>Memory</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(([label, a]) => (
            <tr key={label} className="border-t border-slate-800">
              <th className="py-2 text-left font-normal">{label}</th>
              <td>{cpu(a.cpuMillis)}</td>
              <td>{memory(a.memoryBytes)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="mt-2 text-xs text-slate-400">
        CPU in millicores · Memory in MiB · — means unreported. Limits sum
        configured values only. Node usage includes system processes.
      </p>
      <div className="mt-5 flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-medium">Usage history · Last 30 minutes</h3>
        <select
          aria-label="History scope"
          className="max-w-full rounded-md border border-slate-700 bg-slate-950 px-2 py-1 text-sm"
          value={scope}
          onChange={(e) => setScope(e.target.value)}
        >
          <option value="cluster">All nodes</option>
          <option value="pods">All active pods</option>
          {Object.keys(m.nodes).map((n) => (
            <option key={"node/" + n} value={"node/" + n}>
              Node · {n}
            </option>
          ))}
          {Object.keys(m.projects).map((n) => (
            <option key={"project/" + n} value={"project/" + n}>
              Project · {n}
            </option>
          ))}
        </select>
      </div>
      {history.isPending ? (
        <p className="text-sm text-slate-400">Loading history…</p>
      ) : history.isError ? (
        <p className="text-sm text-amber-200">History unavailable.</p>
      ) : points.some((p) => p.measured > 0 && p.measured === p.expected) ? (
        <div className="mt-2 flex gap-5">
          <Trend field="cpuMillis" points={points} />
          <Trend field="memoryBytes" points={points} />
        </div>
      ) : (
        <p className="mt-1 text-sm text-slate-400">No complete samples yet.</p>
      )}
    </section>
  );
}
