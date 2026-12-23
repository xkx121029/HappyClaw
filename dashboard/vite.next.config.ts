import { defineConfig, loadEnv, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import path from "path";

/**
 * Emits a small service worker so the console stays installable and can boot
 * offline. The legacy build used vite-plugin-pwa; this keeps the same
 * `sw.js` + `SKIP_WAITING` contract without pulling the plugin in.
 */
function emitServiceWorker(): Plugin {
  return {
    name: "hc-emit-sw",
    apply: "build",
    generateBundle(_options, bundle) {
      const assets = Object.keys(bundle).filter(
        (name) => name.startsWith("assets/") && /\.(js|css|woff2?)$/.test(name),
      );
      const precache = ["/", "/index.html", "/manifest.json", ...assets.map((a) => `/${a}`)];
      const source = `/* HappyClaw service worker (generated) */
const CACHE = "hc-shell-v1";
const PRECACHE = ${JSON.stringify(precache)};

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches.open(CACHE).then((cache) => cache.addAll(PRECACHE)).catch(() => undefined),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys().then((keys) =>
      Promise.all(keys.filter((key) => key !== CACHE).map((key) => caches.delete(key))),
    ),
  );
  self.clients.claim();
});

self.addEventListener("message", (event) => {
  if (event.data && event.data.type === "SKIP_WAITING") self.skipWaiting();
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;
  if (url.pathname.startsWith("/api/")) return;

  if (request.mode === "navigate") {
    event.respondWith(
      fetch(request)
        .then((response) => {
          const copy = response.clone();
          caches.open(CACHE).then((cache) => cache.put("/index.html", copy)).catch(() => undefined);
          return response;
        })
        .catch(() => caches.match("/index.html").then((hit) => hit || Response.error())),
    );
    return;
  }

  if (url.pathname.startsWith("/assets/")) {
    event.respondWith(
      caches.match(request).then(
        (hit) =>
          hit ||
          fetch(request).then((response) => {
            const copy = response.clone();
            caches.open(CACHE).then((cache) => cache.put(request, copy)).catch(() => undefined);
            return response;
          }),
      ),
    );
  }
});
`;
      this.emitFile({ type: "asset", fileName: "sw.js", source });
    },
  };
}

/**
 * Vite config for the rewritten dashboard (`next/`).
 *
 * Kept separate from `vite.config.ts` so the legacy app keeps building while
 * the rewrite lands. `--mode next-prod` writes straight into the artifact
 * directory the FastAPI backend serves (`src/happyclaw/dashboard`); the default
 * mode writes to `next-dist/` for verification without touching production.
 */
export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, process.cwd(), "");
  const apiPort = process.env.VITE_API_PORT ?? env.VITE_API_PORT ?? "8088";
  const devPort = Number(process.env.VITE_NEXT_PORT || 5174);
  const prod = mode === "next-prod";
  const fast = process.env.BUILD_FAST === "1";

  return {
    root: path.resolve(__dirname, "next"),
    // Keep the dep-optimizer cache separate from the legacy console. Both dev
    // servers otherwise share dashboard/node_modules/.vite/deps and re-optimize
    // (and wipe) each other's chunks on every start, leaving pages stuck on the
    // boot splash until one of them stops reloading.
    cacheDir: path.resolve(__dirname, "node_modules/.vite-next"),
    base: "/",
    publicDir: path.resolve(__dirname, "public"),
    resolve: {
      alias: { "@": path.resolve(__dirname, "next/src") },
      dedupe: ["react", "react-dom"],
    },
    build: {
      outDir: prod
        ? path.resolve(__dirname, "../src/happyclaw/dashboard")
        : path.resolve(__dirname, "next-dist"),
      emptyOutDir: true,
      chunkSizeWarningLimit: 1200,
      rollupOptions: {
        maxParallelFileOps: 3,
        output: {
          // Same naming contract as the legacy build: the service worker
          // precaches `assets/entry.*.js` and nothing else from the shell.
          entryFileNames: "assets/entry.[hash].js",
          chunkFileNames: "assets/[name].[hash].js",
          assetFileNames: "assets/[name].[hash].[ext]",
          manualChunks(id) {
            if (!id.includes("node_modules")) return;
            if (id.includes("react-dom") || id.includes("react-router")) {
              return "vendor-react";
            }
            if (/[\\/]node_modules[\\/]react[\\/]/.test(id)) return "vendor-react";
            if (id.includes("lucide-react")) return "vendor-icons";
            if (id.includes("i18next")) return "vendor-i18n";
            if (id.includes("recharts") || /[\\/]d3-[^\\/]+[\\/]/.test(id)) {
              return "vendor-charts";
            }
            if (id.includes("@xterm")) return "vendor-xterm";
            if (
              id.includes("react-markdown") ||
              id.includes("remark-") ||
              id.includes("rehype-") ||
              id.includes("katex")
            ) {
              return "vendor-markdown";
            }
            // monaco / mermaid / syntax highlighting stay in async chunks.
            return undefined;
          },
        },
      },
      esbuild: {
        drop: prod ? ["debugger"] : [],
        pure: prod ? ["console.log", "console.debug", "console.info"] : [],
        minifyIdentifiers: false,
      },
      cssCodeSplit: true,
      sourcemap: false,
      reportCompressedSize: false,
    },
    define: {
      __HC_FAST__: JSON.stringify(fast),
    },
    plugins: [react(), emitServiceWorker()],
    css: {
      modules: {
        localsConvention: "camelCase",
        generateScopedName: "[name]__[local]__[hash:base64:5]",
      },
    },
    server: {
      host: "0.0.0.0",
      port: devPort,
      allowedHosts: true,
      proxy: {
        "/api": {
          target: `http://127.0.0.1:${apiPort}`,
          changeOrigin: true,
          xfwd: true,
          ws: true,
        },
      },
    },
    optimizeDeps: {
      // Dynamic imports discovered only after a lazy chunk loads (xlsx/jszip/
      // docx-preview/mermaid/react-pdf) would otherwise trigger a runtime
      // re-optimization on first visit. Pre-bundle them at startup instead.
      include: [
        "recharts",
        "xlsx",
        "jszip",
        "docx-preview",
        "mermaid",
        "react-pdf",
        "pdfjs-dist",
        "react-syntax-highlighter",
      ],
    },
  };
});
