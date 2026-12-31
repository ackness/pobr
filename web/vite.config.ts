import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { readFileSync } from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import { handleApiRequest } from "./public/_worker.js";
import { readReleases } from "./src/features/updates/releases";

function apiProxyPlugin(): Plugin {
  const middleware = (
    req: IncomingMessage,
    res: ServerResponse,
    next: () => void,
  ) => {
    const rawUrl = req.url ?? "";
    // Match static hosts that serve directory indexes without a trailing slash.
    if (rawUrl.split("?", 1)[0] === "/updates") {
      req.url = rawUrl.replace("/updates", "/updates/index.html");
      return next();
    }
    if (!rawUrl.startsWith("/api/import/") && !rawUrl.startsWith("/api/trade/")) {
      next();
      return;
    }
    void (async () => {
      try {
        const chunks: Buffer[] = [];
        let total = 0;
        for await (const chunk of req) {
          const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
          total += buf.byteLength;
          if (total > 16 * 1024) {
            res.statusCode = 413;
            res.setHeader("content-type", "application/json");
            res.end(JSON.stringify({ error: "Request body too large." }));
            return;
          }
          chunks.push(buf);
        }
        const host = req.headers.host ?? "127.0.0.1:4173";
        const proto =
          req.headers["x-forwarded-proto"] === "https" ? "https" : "http";
        const headers = new Headers();
        for (const [k, v] of Object.entries(req.headers)) {
          if (typeof v === "string") headers.set(k, v);
          else if (Array.isArray(v)) headers.set(k, v.join(", "));
        }
        const webReq = new Request(`${proto}://${host}${rawUrl}`, {
          method: req.method ?? "GET",
          headers,
          body:
            req.method && !["GET", "HEAD"].includes(req.method)
              ? Buffer.concat(chunks)
              : undefined,
        });
        const webRes = await handleApiRequest(webReq);
        if (!webRes) {
          next();
          return;
        }
        res.statusCode = webRes.status;
        webRes.headers.forEach((v, k) => res.setHeader(k, v));
        const body = Buffer.from(await webRes.arrayBuffer());
        res.end(body);
      } catch {
        res.statusCode = 500;
        res.setHeader("content-type", "application/json");
        res.end(JSON.stringify({ error: "API proxy error." }));
      }
    })();
  };

  return {
    name: "pobr-api-proxy",
    configureServer(server) {
      server.middlewares.use(middleware);
    },
    configurePreviewServer(server) {
      server.middlewares.use(middleware);
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), apiProxyPlugin()],
  define: {
    __POBR_RELEASES__: JSON.stringify(readReleases(readFileSync(new URL("../CHANGELOG.md", import.meta.url), "utf8"))),
  },
  build: {
    // Separate from pre-404.html /assets/* URLs that edge or browser caches could hold as immutable text/html.
    assetsDir: "assets/v2",
    rolldownOptions: {
      input: ["index.html", "updates/index.html"],
      output: {
        codeSplitting: {
          groups: [
            { name: "react", test: /node_modules\/(react|react-dom|scheduler)\// },
            { name: "messages", test: /\/src\/i18n\/locales\// },
            { name: "shared", test: /\/(?:BrandMark|LocaleSwitcher|ThemeProvider)\.tsx$|\/lucide-react\// },
            { name: "workbench", test: /\/src\/App\.tsx$/ },
          ],
        },
      },
    },
  },
  server: {
    port: 5173,
    proxy: {
      "/api/v1": "http://127.0.0.1:8787",
      "/health": "http://127.0.0.1:8787",
    },
  },
});
