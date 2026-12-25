import { createRoot } from "react-dom/client";
import "./style.css";

function App() {
  return (
    <main className="grid min-h-screen place-items-center bg-slate-950 px-6 text-slate-100">
      <section className="w-full max-w-md">
        <div
          className="mb-8 size-12 rounded-full border-4 border-teal-300 shadow-[0_0_32px_#2dd4bf44]"
          aria-hidden="true"
        />
        <p className="font-mono text-xs uppercase tracking-widest text-teal-300">
          Local preview
        </p>
        <h1 className="mt-3 text-5xl font-semibold tracking-tight">
          Project Halo
        </h1>
        <p className="mt-5 text-slate-300">
          The console is running. Inventory is available through the local mock
          API.
        </p>
        <code className="mt-6 block rounded-lg border border-slate-800 bg-slate-900 p-4 text-sm">
          GET /api/v1/cluster
        </code>
      </section>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
