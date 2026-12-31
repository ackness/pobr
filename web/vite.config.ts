import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { execFileSync } from "node:child_process";
import { hash } from "node:crypto";
import type { IncomingMessage, ServerResponse } from "node:http";
import { handleApiRequest } from "./public/_worker.js";

// Keep fingerprinted files separate from /assets/* URLs previously cached as HTML.
const assetsDir = "assets/v2";

function pagesPlugin(): Plugin {
  const { recent, archives } = JSON.parse(execFileSync("python3", ["-I", "scripts/release.py", "updates"], {
    cwd: new URL("../", import.meta.url),
    encoding: "utf8",
  }));
  const files = Object.entries(archives).map(([series, entries]) => {
    const source = JSON.stringify(entries);
    const digest = hash("sha256", source, "hex").slice(0, 16);
    return { series, source, url: `/${assetsDir}/updates-${series}-${digest}.json` };
  });
  const older = files.map(({ series, url }) => ({ series, url }));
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
    name: "pobr-pages",
    config: () => ({ define: { __POBR_RELEASES__: JSON.stringify({ recent, older }) } }),
    generateBundle() {
      for (const { url, source } of files) {
        this.emitFile({ type: "asset", fileName: url.slice(1), source });
      }
    },
    configureServer(server) {
      for (const { url, source } of files) {
        server.middlewares.use(url, (_req, res) => {
          res.setHeader("Content-Type", "application/json");
          res.end(source);
        });
      }
      server.middlewares.use(middleware);
    },
    configurePreviewServer(server) {
      server.middlewares.use(middleware);
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), pagesPlugin()],
  build: {
    assetsDir,
    rolldownOptions: {
      input: ["index.html", "updates/index.html"],
      output: {
        codeSplitting: {
          groups: [
            { name: "react", test: /node_modules\/(react|react-dom|scheduler)\// },
            // Group common dependencies first so /updates can load without the workbench catalog.
            { name: "shared", test: /\/(?:BrandMark|LocaleSwitcher|ThemeProvider|Button|useAnalysis)\.tsx?$|\/lucide-react\// },
            { name: "messages", test: /\/src\/i18n\/locales\// },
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
