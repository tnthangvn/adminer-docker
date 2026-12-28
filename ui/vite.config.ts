import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

const token = process.env.ADMINER_INSTRUMENT_TOKEN;
const uiPort = Number(process.env.UI_PORT ?? 7433);
const uiOrigins = [`http://127.0.0.1:${uiPort}`, `http://localhost:${uiPort}`];
const apiOrigin = `http://127.0.0.1:${process.env.API_PORT ?? 7432}`;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { tsconfigPaths: true },
  build: { assetsInlineLimit: 0 },
  server: {
    host: "127.0.0.1",
    port: uiPort,
    strictPort: true,
    proxy: {
      "/api": {
        target: apiOrigin,
        changeOrigin: true,
        headers: token ? { authorization: `Bearer ${token}` } : {},
        configure: (proxy) => {
          proxy.on("proxyReq", (proxyRequest, request) => {
            if (request.headers.origin && uiOrigins.includes(request.headers.origin)) {
              proxyRequest.setHeader("origin", apiOrigin);
            }
          });
        },
      },
    },
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["src/test-setup.ts"],
    testTimeout: 20_000,
  },
});
