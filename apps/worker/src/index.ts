/**
 * Minimal Cloudflare Workers HTTP API shell over `@pobr/sdk` (`pobr-wasm`).
 * Pure API only (frontend lives in standalone `web/` so it can be extracted anytime).
 * Zero business logic; deterministic session cleanup via `try/finally`.
 */

import {
  CATALOG_KINDS,
  createWasmClient,
  type MetricId,
  type PobrWasmBindings,
  LOCALE_CODES,
  SLOT_KINDS,
  type TreeRequest,
} from "../../../packages/sdk/src/index.ts";

const MAX_BODY_BYTES = 1024 * 1024;
const MAX_TOP_K = 0xffff_ffff;

const POST_ROUTES = new Set([
  "/api/import-code",
  "/api/decode-item",
  "/api/catalog",
  "/api/eval",
  "/api/eval-batch",
  "/api/what-if",
  "/api/plan",
]);

const CORS_HEADERS = {
  "access-control-allow-origin": "*",
  "access-control-allow-methods": "GET, POST, OPTIONS",
  "access-control-allow-headers": "content-type",
};

const JSON_HEADERS = {
  "content-type": "application/json; charset=utf-8",
  ...CORS_HEADERS,
};

function jsonResponse(body: unknown, status = 200, extraHeaders?: Record<string, string>): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: extraHeaders ? { ...JSON_HEADERS, ...extraHeaders } : JSON_HEADERS,
  });
}

function errorResponse(
  status: number,
  kind: string,
  message: string,
  extraHeaders?: Record<string, string>,
): Response {
  return jsonResponse({ error: { status, kind, message } }, status, extraHeaders);
}

async function readJsonBody(request: Request): Promise<Record<string, unknown> | Response> {
  const lenHeader = request.headers.get("content-length");
  if (lenHeader !== null) {
    const declared = Number(lenHeader);
    if (Number.isFinite(declared) && declared > MAX_BODY_BYTES) {
      return errorResponse(413, "payload_too_large", `body exceeds ${MAX_BODY_BYTES} bytes`);
    }
  }
  const buf = new Uint8Array(await request.arrayBuffer());
  if (buf.byteLength > MAX_BODY_BYTES) {
    return errorResponse(413, "payload_too_large", `body exceeds ${MAX_BODY_BYTES} bytes`);
  }
  try {
    const parsed = JSON.parse(new TextDecoder().decode(buf));
    if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) {
      return errorResponse(400, "bad_request", "JSON body must be an object");
    }
    return parsed as Record<string, unknown>;
  } catch (err) {
    return errorResponse(400, "bad_request", `invalid JSON: ${String(err)}`);
  }
}

function parseMetricsField(raw: unknown): MetricId[] | Response {
  if (raw === undefined) {
    return ["combined_dps"];
  }
  if (!Array.isArray(raw) || raw.length === 0 || !raw.every((m) => typeof m === "string")) {
    return errorResponse(400, "bad_request", "`metrics` must be a non-empty string array");
  }
  return raw as MetricId[];
}

function parseTopKField(raw: unknown): number | Response {
  if (raw === undefined) {
    return 10;
  }
  if (typeof raw !== "number" || !Number.isInteger(raw) || raw < 1 || raw > MAX_TOP_K) {
    return errorResponse(400, "bad_request", "`top_k` must be a positive 32-bit integer");
  }
  return raw;
}

export function createWorkerHandler(
  bindings: PobrWasmBindings,
): (request: Request) => Promise<Response> {
  const client = createWasmClient(bindings);

  return async (request: Request): Promise<Response> => {
    const { pathname } = new URL(request.url);

    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS_HEADERS });
    }

    if (pathname === "/health") {
      if (request.method !== "GET") {
        return errorResponse(405, "method_not_allowed", "GET required", { allow: "GET, OPTIONS" });
      }
      return jsonResponse({ status: "ok", runtime: "pobr-edge-worker", core_version: bindings.coreVersion?.() });
    }

    if (!POST_ROUTES.has(pathname)) {
      return errorResponse(404, "not_found", `unknown route ${pathname}`);
    }
    if (request.method !== "POST") {
      return errorResponse(405, "method_not_allowed", "POST required", { allow: "POST, OPTIONS" });
    }
    const body = await readJsonBody(request);
    if (body instanceof Response) return body;

    let session;
    let operation = "openSession";
    try {
      if (pathname === "/api/import-code") {
        if (typeof body.code !== "string" || !body.code.trim()) {
          return errorResponse(400, "bad_request", "missing `code` string");
        }
        operation = "importBuildCode";
        return jsonResponse(client.importBuildCode(body.code));
      }
      if (pathname === "/api/catalog") {
        const kind = CATALOG_KINDS.find((k) => k === body.kind);
        const locale = LOCALE_CODES.find((code) => code === (body.locale ?? "en"));
        const query = body.query === undefined ? {} : body.query;
        if (!kind || !locale || !query || typeof query !== "object" || Array.isArray(query)) {
          return errorResponse(400, "bad_request", "expected catalog kind, locale and query object");
        }
        operation = "searchCatalog";
        return jsonResponse(client.searchCatalog(kind, query, locale));
      }
      if (pathname === "/api/decode-item") {
        const locale = LOCALE_CODES.find((code) => code === body.locale);
        const slot = SLOT_KINDS.find((kind) => kind === body.slot);
        if (typeof body.text !== "string" || !body.text.trim() || !locale || !slot) {
          return errorResponse(400, "bad_request", "expected non-empty `text`, valid `locale` and `slot`");
        }
        operation = "decodeItemText";
        return jsonResponse(client.decodeItemText(body.text, locale, slot));
      }
      if (!body.build || typeof body.build !== "object" || Array.isArray(body.build)) {
        return errorResponse(400, "bad_request", "missing `build` object");
      }
      session = client.openSession(body.build);
    } catch (err) {
      return errorResponse(400, "bad_request", `${operation} failed: ${String(err)}`);
    }

    try {
      if (pathname !== "/api/plan") {
        const metrics = parseMetricsField(body.metrics);
        if (metrics instanceof Response) return metrics;
        if (pathname === "/api/eval") return jsonResponse(session.eval(metrics));
        const { patches } = body;
        if (!Array.isArray(patches)) {
          return errorResponse(400, "bad_request", "missing `patches` array");
        }
        if (pathname === "/api/what-if") return jsonResponse(session.whatIf(patches, metrics));
        if (!patches.every(Array.isArray)) {
          return errorResponse(400, "bad_request", "`patches` must be an array of arrays");
        }
        return jsonResponse(session.evalBatch(patches, metrics));
      }

      const { kind, candidates } = body;
      if (kind === "tree") return jsonResponse(session.planTree(body.request as TreeRequest));
      const metric = (body.metric ?? "combined_dps") as MetricId;
      if (typeof metric !== "string" || metric.length === 0) {
        return errorResponse(400, "bad_request", "`metric` must be a non-empty string");
      }
      const topK = parseTopKField(body.top_k);
      if (topK instanceof Response) return topK;
      if (!Array.isArray(candidates)) {
        return errorResponse(400, "bad_request", "missing `candidates` array");
      }
      if (kind === "supports") return jsonResponse(session.planSupports(candidates, metric, topK));
      if (kind === "passives") return jsonResponse(session.planPassives(candidates, metric, topK));
      if (kind === "bases") {
        const slot = SLOT_KINDS.find((kind) => kind === body.slot);
        if (!slot) return errorResponse(400, "bad_request", "plan bases requires a valid `slot`");
        return jsonResponse(session.planBaseItems(slot, candidates, metric, topK));
      }
      return errorResponse(400, "bad_request", "unknown plan `kind` (supports|passives|bases|tree)");
    } catch (err) {
      return errorResponse(400, "eval_error", String(err));
    } finally {
      session.close();
    }
  };
}

export interface WorkerEnv {
  POBR_WASM?: PobrWasmBindings;
}

/** Default Cloudflare Workers fetch entrypoint. */
export default {
  async fetch(request: Request, env?: WorkerEnv): Promise<Response> {
    if (!env?.POBR_WASM) {
      const { pathname } = new URL(request.url);
      if (request.method === "OPTIONS") {
        return new Response(null, { status: 204, headers: CORS_HEADERS });
      }
      if (pathname === "/health" && request.method === "GET") {
        return jsonResponse({ status: "ok", runtime: "pobr-edge-worker", wasm_bound: false });
      }
      return errorResponse(
        503,
        "wasm_uninitialized",
        "POBR_WASM bindings not provided in Worker env",
      );
    }
    return createWorkerHandler(env.POBR_WASM)(request);
  },
};
