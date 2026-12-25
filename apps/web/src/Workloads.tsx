type Container = {
  name: string;
  image: string | null;
  kind: "app" | "init" | "ephemeral";
  ready: boolean | null;
  state: string | null;
  reason: string | null;
  restarts: number | null;
};
type Workload = {
  uid: string;
  namespace: string;
  name: string;
  kind: string;
  node: string | null;
  phase: string | null;
  ready: number | null;
  desired: number | null;
  schedule: string | null;
  suspended: boolean | null;
  containers: Container[];
};
export type Inventory = {
  items: Workload[];
  forbidden: string[];
  unavailable: string[];
};

export function validInventory(data: Inventory) {
  return (
    Array.isArray(data?.forbidden) &&
    Array.isArray(data.unavailable) &&
    Array.isArray(data.items) &&
    data.items.every(
      (item) =>
        item &&
        typeof item.name === "string" &&
        typeof item.uid === "string" &&
        typeof item.namespace === "string" &&
        typeof item.kind === "string" &&
        Array.isArray(item.containers) &&
        item.containers.every((c) => c && typeof c.name === "string"),
    )
  );
}

export function counts(data: Inventory, items = data.items) {
  const pods = items.filter((item) => item.kind === "Pod").length;
  const missing = [...data.forbidden, ...data.unavailable];
  return {
    pods: missing.includes("Pod") ? null : pods,
    controllers: missing.some((k) => k !== "Pod") ? null : items.length - pods,
  };
}

export function ProjectCounts({
  data,
  namespace,
}: {
  data: Inventory;
  namespace: string;
}) {
  const items = data.items.filter((item) => item.namespace === namespace);
  const { pods, controllers } = counts(data, items);
  return (
    <span className="text-sm text-slate-400">
      {controllers ?? "—"} {controllers === 1 ? "controller" : "controllers"} ·{" "}
      {pods ?? "—"} {pods === 1 ? "pod" : "pods"}
    </span>
  );
}

export function WorkloadList({
  data,
  namespace,
}: {
  data: Inventory;
  namespace: string;
}) {
  const items = data.items.filter((item) => item.namespace === namespace);
  const replicas = items.filter((item) => item.kind === "ReplicaSet");
  const pods = items.filter((item) => item.kind === "Pod");
  const controllers = items.filter(
    (item) => item.kind !== "ReplicaSet" && item.kind !== "Pod",
  );
  if (!items.length)
    return (
      <p className="py-3 text-sm text-slate-400">
        {data.forbidden.length || data.unavailable.length
          ? "No resources visible in available collections."
          : "No workloads or pods in this namespace."}
      </p>
    );
  return (
    <div className="mb-4 rounded-xl bg-slate-950/60 px-4 text-sm">
      {controllers.map((item) => (
        <Resource key={item.uid} item={item} />
      ))}
      {pods.map((item) => (
        <Resource key={item.uid} item={item} />
      ))}
      {replicas.length > 0 && (
        <details className="border-t border-slate-800 py-3">
          <summary className="cursor-pointer text-slate-300">
            ReplicaSets ({replicas.length})
          </summary>
          {replicas.map((item) => (
            <Resource key={item.uid} item={item} />
          ))}
        </details>
      )}
    </div>
  );
}

function Resource({ item }: { item: Workload }) {
  const pod = item.kind === "Pod";
  return (
    <section className="border-b border-slate-800 py-4 last:border-0">
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <span className="text-xs font-semibold text-teal-300">{item.kind}</span>
        <h3 className="break-all font-medium">{item.name}</h3>
        <span className="ml-auto text-slate-300">
          {pod
            ? (item.phase ?? "Unknown")
            : item.desired !== null
              ? (item.ready ?? "—") + " / " + item.desired + " ready"
              : item.schedule}
          {item.suspended ? " · Suspended" : ""}
        </span>
      </div>
      {pod && (
        <p className="mt-1 text-xs text-slate-400">
          Node · {item.node ?? "Unscheduled"}
        </p>
      )}
      {item.containers.map((c) => (
        <div
          key={c.kind + c.name}
          className="mt-3 border-l-2 border-slate-700 pl-3"
        >
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <span className="break-all">
              {c.kind !== "app" && c.kind + " · "}
              {c.name}
            </span>
            {pod && (
              <span className="text-xs text-slate-300">
                {c.state ?? "Unknown"}
                {c.reason && " (" + c.reason + ")"} ·{" "}
                {c.ready === null
                  ? "Readiness unknown"
                  : c.ready
                    ? "Ready"
                    : "Not ready"}{" "}
                · Restarts {c.restarts ?? "—"}
              </span>
            )}
          </div>
          <code className="break-all text-xs text-slate-400">
            {c.image ?? "Image unavailable"}
          </code>
        </div>
      ))}
    </section>
  );
}
