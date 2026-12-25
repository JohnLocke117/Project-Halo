import { useEffect, useRef, useState } from "react";
import { ResourceLine } from "./Metrics";
import {
  HealthSummary,
  WorkloadList,
  type Inventory,
  type Workload,
} from "./Workloads";

const card =
  "mt-5 min-w-0 rounded-2xl border border-slate-800 bg-slate-900 p-5";
const field =
  "min-w-0 max-w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm";
const button =
  "cursor-pointer rounded-lg bg-teal-300 px-3 py-2 text-sm font-medium text-slate-950 disabled:opacity-50";
const link = "text-sm text-teal-300 hover:underline";

export function Inspection({
  namespace,
  displayName,
  system,
  phase,
  inventory,
  podName,
}: {
  namespace: string;
  displayName: string;
  system: boolean;
  phase: string | null;
  inventory: Inventory;
  podName?: string;
}) {
  const [key, setKey] = useState("");
  const items = inventory.items.filter((w) => w.namespace === namespace);
  const pods = items.filter((w) => w.kind === "Pod");
  const pod = pods.find((w) => w.name === podName);
  const partial = [...inventory.forbidden, ...inventory.unavailable];
  return (
    <>
      <nav className="flex flex-wrap gap-3">
        <a className={link} href="#">
          All projects
        </a>
        {podName && (
          <a className={link} href={"#/projects/" + namespace}>
            {displayName}
          </a>
        )}
      </nav>
      <section className={card}>
        <p className="text-xs font-medium uppercase tracking-wider text-teal-300">
          {podName ? "Pod" : "Project"} · {namespace}
          {system && " · System"}
          {!podName && phase && " · " + phase}
        </p>
        <h2 className="mt-2 break-all text-2xl font-semibold">
          {podName ?? displayName}
        </h2>
        {partial.length > 0 && (
          <p className="text-amber-200">
            Incomplete inventory · {partial.join(", ")}
          </p>
        )}
        {podName ? (
          pod ? (
            <>
              <p className="mt-2 text-sm">
                {pod.phase} · {pod.health} · {pod.healthReason}
              </p>
              <p className="mt-2 break-all text-sm text-slate-400">
                Node {pod.node ?? "Unscheduled"} ·{" "}
                {pod.owner
                  ? pod.owner.kind + " / " + pod.owner.name
                  : "Standalone"}
                {pod.createdAt &&
                  " · Created " + new Date(pod.createdAt).toLocaleString()}
              </p>
              <ResourceLine scope="workloads" id={pod.uid} />
            </>
          ) : (
            <p>Pod unavailable. Refresh inventory or return to the project.</p>
          )
        ) : (
          <>
            <ResourceLine scope="projects" id={namespace} />
            <HealthSummary data={{ ...inventory, items }} />
            <h3 className="mt-5 font-semibold">Pods · {pods.length}</h3>
            <ul className="divide-y divide-slate-800">
              {pods.map((p) => (
                <li
                  key={p.uid}
                  className="flex flex-wrap justify-between gap-2 py-2 text-sm"
                >
                  <a
                    className={link + " break-all"}
                    href={"#/projects/" + namespace + "/pods/" + p.name}
                  >
                    {p.name}
                  </a>
                  <span>
                    {p.phase} · {p.containers.length}{" "}
                    {p.containers.length === 1 ? "container" : "containers"} ·{" "}
                    {p.node ?? "Unscheduled"}
                  </span>
                </li>
              ))}
            </ul>
          </>
        )}
      </section>
      {(!podName || pod) && (
        <>
          <section className={card}>
            <div className="flex flex-wrap items-center justify-between gap-3">
              <h3 className="font-semibold">Protected inspection</h3>
              {key && (
                <button className={link} onClick={() => setKey("")}>
                  Lock and clear
                </button>
              )}
            </div>
            {!key && (
              <form
                className="mt-3 flex flex-wrap gap-2"
                onSubmit={(e) => {
                  e.preventDefault();
                  const form = e.currentTarget;
                  setKey(String(new FormData(form).get("key")).trim());
                  form.reset();
                }}
              >
                <input
                  type="password"
                  autoComplete="off"
                  aria-label="Local inspection key"
                  name="key"
                  className={field + " flex-1"}
                  placeholder="Local inspection key"
                  required
                  pattern="[a-fA-F0-9]{64}"
                />
                <button className={button}>Enable reads</button>
                <p className="w-full text-xs text-slate-400">
                  Use the local Halo inspection key for events and logs. Never
                  enter a Kubernetes token. Messages may contain sensitive data.
                </p>
              </form>
            )}
          </section>
          {pod && <Containers key={pod.uid} pod={pod} access={key} />}
          {key && (
            <Events
              key={pod?.uid ?? namespace}
              namespace={namespace}
              access={key}
              uid={pod?.uid}
            />
          )}
        </>
      )}
      {!podName && (
        <section className={card}>
          <h3 className="font-semibold">Workload hierarchy</h3>
          <WorkloadList namespace={namespace} data={inventory} />
        </section>
      )}
    </>
  );
}

function Containers({ pod, access }: { pod: Workload; access: string }) {
  const [selected, setSelected] = useState("");
  const c =
    pod.containers.find((c) => c.name === selected) ?? pod.containers[0];
  if (!c) return <p>No container inventory.</p>;
  return (
    <section className={card}>
      <h3 className="font-semibold">Containers</h3>
      <select
        className={field + " mt-3"}
        aria-label="Container"
        value={c.name}
        onChange={(e) => setSelected(e.target.value)}
      >
        {pod.containers.map((v) => (
          <option value={v.name} key={v.name}>
            {v.name} · {v.kind}
          </option>
        ))}
      </select>
      <p className="mt-3 break-all font-mono text-sm">
        {c.image ?? "Image unavailable"}
      </p>
      <p className="mt-2 text-sm">
        {c.state ?? "Unknown"} {c.reason} ·{" "}
        {c.ready == null
          ? "Readiness unknown"
          : c.ready
            ? "Ready"
            : "Not ready"}{" "}
        · Restarts {c.restarts ?? "—"}
      </p>
      <ResourceLine
        scope="workloads"
        id={pod.uid}
        budget={c.budget}
        container={c.name}
      />
      {access && (
        <Logs
          key={c.name}
          access={access}
          path={"/api/v1/pods/" + pod.namespace + "/" + pod.name + "/logs"}
          container={c.name}
        />
      )}
    </section>
  );
}

async function read(path: string, access: string, signal: AbortSignal) {
  const response = await fetch(path, {
    headers: { Authorization: "Bearer " + access },
    cache: "no-store",
    redirect: "error",
    signal: AbortSignal.any([signal, AbortSignal.timeout(75000)]),
  });
  if (response.ok) return response;
  const messages: Record<number, string> = {
    401: "Inspection key rejected. Lock and re-enter the key.",
    403: "Kubernetes denied this read. Check halo-reader permissions.",
    404: "This resource is no longer available.",
    429: "All inspection slots are busy. Try again shortly.",
    504: "Read timed out.",
  };
  const code = (await response.json().catch(() => null))?.error;
  throw new Error(
    code === "inspection_disabled"
      ? "Inspection is disabled on this server."
      : code === "previous_log_unavailable"
        ? "No previous container log available."
        : (messages[response.status] ??
          "Read unavailable. Check the selection and cluster connectivity."),
  );
}

function useRead() {
  const current = useRef<AbortController | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  useEffect(() => () => current.current?.abort(), []);
  const stop = () => {
    current.current?.abort();
    setBusy(false);
    setMessage("Stopped.");
  };
  async function run(fn: (signal: AbortSignal) => Promise<string>) {
    current.current?.abort();
    const controller = new AbortController();
    current.current = controller;
    setBusy(true);
    setMessage("");
    try {
      const status = await fn(controller.signal);
      if (!controller.signal.aborted) setMessage(status);
    } catch (err) {
      if (!controller.signal.aborted)
        setMessage(err instanceof Error ? err.message : "Read failed.");
    } finally {
      if (!controller.signal.aborted) setBusy(false);
    }
  }
  return { run, stop, busy, message };
}

async function follow(response: Response, append: (line: string) => void) {
  if (
    !response.body ||
    !response.headers.get("content-type")?.startsWith("text/event-stream")
  )
    throw new Error("Invalid log stream.");
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let pending = "";
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) return "Stream disconnected.";
      pending += value;
      let split;
      while ((split = pending.indexOf("\n\n")) >= 0) {
        const frame = pending.slice(0, split);
        pending = pending.slice(split + 2);
        const event = frame.match(/^event: *(.*)$/m)?.[1];
        const data = frame.match(/^data: *(.*)$/m)?.[1];
        if (event === "line" && data) append(JSON.parse(data));
        if (event === "end") return "Stream ended · " + data;
      }
    }
  } finally {
    await reader.cancel();
  }
}

function Logs({
  access,
  path,
  container,
}: {
  access: string;
  path: string;
  container: string;
}) {
  const [text, setText] = useState("");
  const [filter, setFilter] = useState("");
  const [tail, setTail] = useState("100");
  const [previous, setPrevious] = useState(false);
  const { run, stop, busy, message } = useRead();
  function start(stream: boolean) {
    setText("");
    void run(async (signal) => {
      const params = new URLSearchParams({
        container,
        tail,
        previous: String(previous),
      });
      const r = await read(
        path + (stream ? "/stream" : "") + "?" + params,
        access,
        signal,
      );
      if (stream)
        return follow(r, (line) => {
          if (!signal.aborted) setText((t) => (t + line).slice(-65536));
        });
      const result = await r.json();
      if (!signal.aborted) setText(result.text);
      return result.truncated
        ? "Reached the 64 KiB limit."
        : result.text
          ? "Snapshot loaded."
          : "No logs returned.";
    });
  }
  const shown = text
    .split("\n")
    .filter((line) => line.toLowerCase().includes(filter.toLowerCase()))
    .join("\n");
  return (
    <div className="mt-5 border-t border-slate-800 pt-4">
      <h4 className="font-semibold">Container logs</h4>
      <div className="my-3 flex flex-wrap items-center gap-3 text-sm">
        <select
          aria-label="Tail lines"
          className={field}
          disabled={busy}
          value={tail}
          onChange={(e) => setTail(e.target.value)}
        >
          {[25, 100, 250, 500].map((n) => (
            <option key={n} value={n}>
              Last {n} lines
            </option>
          ))}
        </select>
        <label>
          <input
            type="checkbox"
            disabled={busy}
            checked={previous}
            onChange={(e) => {
              setPrevious(e.target.checked);
              setText("");
            }}
          />{" "}
          Previous instance
        </label>
        {busy ? (
          <button className={button} onClick={stop}>
            Stop
          </button>
        ) : (
          <>
            <button className={button} onClick={() => start(false)}>
              Load logs
            </button>
            <button
              className={link}
              disabled={previous}
              onClick={() => start(true)}
            >
              Follow for 60s
            </button>
          </>
        )}
      </div>
      <p role="status" className="text-sm text-slate-300">
        {busy ? "Reading logs…" : message}
      </p>
      {text && (
        <>
          <input
            className={field + " my-2 w-full"}
            aria-label="Filter loaded lines"
            placeholder="Filter loaded lines"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
          <pre className="max-h-96 overflow-auto rounded-lg bg-slate-950 p-3 text-xs whitespace-pre-wrap break-all">
            {shown || "No matching lines."}
          </pre>
        </>
      )}
    </div>
  );
}
type Entry = {
  uid: string;
  objectUid: string;
  level: string;
  reason: string;
  name: string;
  kind: string;
  message: string;
  count: number;
  lastSeen: string | null;
};
function Events({
  namespace,
  uid,
  access,
}: {
  namespace: string;
  uid?: string;
  access: string;
}) {
  const { run, busy, stop, message } = useRead();
  const [items, setItems] = useState<Entry[]>([]);
  const [filter, setFilter] = useState("");
  const [warnings, setWarnings] = useState(false);
  function load() {
    setItems([]);
    void run(async (signal) => {
      const r = await read(
        "/api/v1/projects/" + namespace + "/events",
        access,
        signal,
      );
      const page = await r.json();
      const events: Entry[] = page.items.filter(
        (e: Entry) => !uid || e.objectUid === uid,
      );
      if (!signal.aborted) setItems(events);
      return (
        (events.length
          ? events.length + " events loaded."
          : "No recent events in this sample.") +
        (page.truncated ? " Limited namespace sample." : "")
      );
    });
  }
  const visible = items.filter(
    (e) =>
      (!warnings || e.level === "Warning") &&
      [e.name, e.kind, e.reason, e.message]
        .join(" ")
        .toLowerCase()
        .includes(filter.toLowerCase()),
  );
  return (
    <section className={card}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h3 className="font-semibold">
          Recent {uid ? "pod" : "project"} events
        </h3>
        <button className={button} onClick={busy ? stop : load}>
          {busy ? "Cancel" : "Load events"}
        </button>
      </div>
      <p className="mt-2 text-sm text-slate-300" role="status">
        {busy ? "Reading events…" : message}
      </p>
      {items.length > 0 && (
        <>
          <div className="my-3 flex flex-wrap items-center gap-3 text-sm">
            <input
              className={field}
              placeholder="Search loaded events"
              aria-label="Search loaded events"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
            <label>
              <input
                type="checkbox"
                checked={warnings}
                onChange={(e) => setWarnings(e.target.checked)}
              />{" "}
              Warnings only
            </label>
          </div>
          {!visible.length && <p>No matching events.</p>}
          <ul>
            {visible.map((e) => (
              <li
                key={e.uid}
                className="border-t border-slate-800 py-3 text-sm break-words"
              >
                <span
                  className={
                    e.level === "Warning" ? "text-amber-200" : "text-teal-300"
                  }
                >
                  {e.level} · {e.reason}
                </span>{" "}
                · {e.kind}/{e.name} · ×{e.count}
                <p className="text-xs text-slate-400">
                  {e.lastSeen
                    ? new Date(e.lastSeen).toLocaleString()
                    : "Time unavailable"}
                </p>
                <p>{e.message}</p>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
