import { defineConfig, loadEnv } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig(({ mode }) => {
  const port = loadEnv(mode, ".", "HALO_API_PORT").HALO_API_PORT ?? "8787";
  if (!/^\d{1,5}$/.test(port) || Number(port) < 1 || Number(port) > 65535)
    throw new Error("Invalid HALO_API_PORT");
  return {
    plugins: [react(), tailwindcss()],
    server: {
      host: "127.0.0.1",
      proxy: {
        "^/api/v1/(cluster|metrics(/history([?]scope=[a-zA-Z0-9./%_-]+)?)?|projects(/[a-z0-9-]+(/(workloads|events))?)?|pods/[a-z0-9-]+/[a-z0-9.-]+(/logs(/stream)?[?][a-zA-Z0-9=&-]+)?|workloads/[a-z0-9-]+/[a-zA-Z]+/[a-z0-9.-]+)$":
          "http://127.0.0.1:" + port,
      },
    },
  };
});
