import { ResourceLine, type Budget } from "./Metrics";
type Container = {
  budget?: Budget;
  name: string;
  image: string | null;
  kind: "app" | "init" | "ephemeral";
  ready: boolean | null;
  state: string | null;
  reason: string | null;
  restarts: number | null;
};
const tones = {
  Healthy: "bg-teal-400/10 text-teal-200",
  Progressing: "bg-sky-400/10 text-sky-200",
  Degraded: "bg-amber-400/10 text-amber-200",
  Unavailable: "bg-rose-400/10 text-rose-200",
  Suspended: "bg-violet-400/10 text-violet-200",
  Unknown: "bg-slate-700 text-slate-200",
};
type Health = keyof typeof tones;
const states = Object.keys(tones) as Health[];

export type Workload = {
  createdAt?: string | null;
  health: Health;
  healthReason: string;
  owner: { uid: string; name: string; kind: string; resolved: boolean } | null;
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
        states.includes(item.health) &&
        typeof item.healthReason === "string" &&
        typeof item.name === "string" &&
        typeof item.uid === "string" &&
        typeof item.namespace === "string" &&
        typeof item.kind === "string" &&
        (item.owner === null ||
          (item.owner &&
            typeof item.owner.resolved === "boolean" &&
            typeof item.owner.uid === "string" &&
            typeof item.owner.kind === "string" &&
            typeof item.owner.name === "string")) &&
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
    roots:
      missing.length || items.some((item) => item.owner && !item.owner.resolved)
        ? null
        : items.filter((item) => !item.owner).length,
  };
}

function Badge({ health, count }: { health: Health; count?: number }) {
  return (
    <span
      className={
        "inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium " +
        tones[health]
      }
    >
      <span className="size-1.5 rounded-full bg-current" aria-hidden="true" />
      {count !== undefined ? count + " " : ""}
      {health}
    </span>
  );
}

function HealthCounts({ items }: { items: Workload[] }) {
  const roots = items.filter((item) => !item.owner);
  return (
    <>
      {states.map((health) => {
        const count = roots.filter((item) => item.health === health).length;
        return count > 0 ? (
          <Badge key={health} health={health} count={count} />
        ) : null;
      })}
    </>
  );
}

export function HealthSummary({ data }: { data: Inventory }) {
  const partial = counts(data).roots === null;
  const issues = data.items.filter(
    (item) =>
      item.owner?.resolved &&
      (item.health === "Unavailable" || item.health === "Degraded"),
  );
  return (
    <section
      aria-label="Workload health"
      className="mt-5 rounded-2xl border border-slate-800 bg-slate-900 px-6 py-4"
    >
      <div className="flex flex-wrap items-center gap-3">
        <h2 className="mr-auto font-semibold">Top-level workload health</h2>
        {partial ? (
          <span className="text-sm text-amber-200">Incomplete inventory</span>
        ) : data.items.length ? (
          <HealthCounts items={data.items} />
        ) : (
          <span>No workloads</span>
        )}
      </div>
      {issues.length > 0 && (
        <p className="mt-2 text-sm text-amber-200">
          Degraded or unavailable child resources in{" "}
          {[...new Set(issues.map((item) => item.namespace))].sort().join(", ")}
          .
        </p>
      )}
    </section>
  );
}

export function ProjectCounts({
  data,
  namespace,
}: {
  data: Inventory;
  namespace: string;
}) {
  const items = data.items.filter((item) => item.namespace === namespace);
  const { pods, roots } = counts(data, items);
  return (
    <span className="flex flex-wrap items-center gap-2 text-sm text-slate-400">
      {roots === null ? (
        <span className="text-amber-200">Partial</span>
      ) : (
        <HealthCounts items={items} />
      )}
      <span>
        {roots ?? "—"} {roots === 1 ? "workload" : "workloads"} · {pods ?? "—"}{" "}
        {pods === 1 ? "pod" : "pods"}
      </span>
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
  if (!items.length)
    return (
      <p className="py-3 text-sm text-slate-400">
        {data.forbidden.length || data.unavailable.length
          ? "No resources visible in available collections."
          : "No workloads or pods in this namespace."}
      </p>
    );
  const children = new Map<string, Workload[]>();
  const roots: Workload[] = [];
  for (const item of items) {
    if (!item.owner?.resolved) {
      roots.push(item);
      continue;
    }
    const siblings = children.get(item.owner.uid) ?? [];
    siblings.push(item);
    children.set(item.owner.uid, siblings);
  }
  return (
    <ul
      aria-label={namespace + " workload hierarchy"}
      className="mb-4 divide-y divide-slate-800 rounded-xl bg-slate-950/60 px-4 text-sm"
    >
      {roots.map((item) => (
        <Branch key={item.uid} item={item} byOwner={children} />
      ))}
    </ul>
  );
}

function Branch({
  item,
  byOwner,
}: {
  item: Workload;
  byOwner: Map<string, Workload[]>;
}) {
  const children = byOwner.get(item.uid) ?? [];
  const inactive = children.filter(
    (child) =>
      child.kind === "ReplicaSet" &&
      child.desired === 0 &&
      !byOwner.has(child.uid),
  );
  const visible = children.filter((child) => !inactive.includes(child));
  const pod = item.kind === "Pod";
  const containers = <Containers item={item} />;
  return (
    <li className="py-3" aria-label={item.kind + " " + item.name}>
      {item.owner && !item.owner.resolved && (
        <p className="mb-2 break-all text-xs text-amber-200">
          Unresolved owner · {item.owner.kind} / {item.owner.name}
        </p>
      )}
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <span className="text-xs font-semibold text-teal-300">{item.kind}</span>
        <h3 className="break-all font-medium">{item.name}</h3>
        {pod && (
          <a
            className="text-xs text-teal-300 hover:underline"
            href={"#/projects/" + item.namespace + "/pods/" + item.name}
          >
            Inspect pod
          </a>
        )}
        <Badge health={item.health} />
        <span className="ml-auto text-slate-300">
          {pod
            ? (item.phase ?? "Unknown")
            : item.desired !== null
              ? (item.ready ?? "—") + " / " + item.desired + " ready"
              : item.schedule}
        </span>
      </div>
      <p className="mt-1 text-xs text-slate-300">
        {item.healthReason}
        {pod && " · Node " + (item.node ?? "Unscheduled")}
      </p>
      <ResourceLine scope="workloads" id={item.uid} />
      {pod ? (
        containers
      ) : (
        <details className="mt-1 text-xs text-slate-400">
          <summary className="cursor-pointer hover:text-teal-200">
            Container template ({item.containers.length})
          </summary>
          {containers}
        </details>
      )}
      {visible.length > 0 && (
        <ul className="ml-1 mt-2 border-l border-teal-800 pl-3 sm:ml-3 sm:pl-5">
          {visible.map((child) => (
            <Branch key={child.uid} item={child} byOwner={byOwner} />
          ))}
        </ul>
      )}
      {inactive.length > 0 && (
        <details className="ml-3 mt-1 border-l border-slate-700 pl-4">
          <summary className="cursor-pointer text-xs text-slate-400 hover:text-teal-200">
            Scaled-down ReplicaSets ({inactive.length})
          </summary>
          <ul>
            {inactive.map((child) => (
              <Branch key={child.uid} item={child} byOwner={byOwner} />
            ))}
          </ul>
        </details>
      )}
    </li>
  );
}

function Containers({ item }: { item: Workload }) {
  const pod = item.kind === "Pod";
  return (
    <>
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
          <ResourceLine
            scope="workloads"
            id={item.uid}
            container={c.name}
            budget={c.budget}
          />
        </div>
      ))}
    </>
  );
}
