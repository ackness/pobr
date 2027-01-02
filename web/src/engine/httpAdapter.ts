import type { EngineAdapter, HealthResponse, SampleBuild } from "./types";

export const API_BASE_STORAGE_KEY = "pobr.apiBase.v1";

export class EngineApiError extends Error {
  readonly status: number;
  readonly url: string;
  readonly detail: string;

  constructor(status: number, url: string, detail: string) {
    super(`HTTP ${status} (${url}): ${detail}`);
    this.name = "EngineApiError";
    this.status = status;
    this.url = url;
    this.detail = detail;
  }
}

export function normalizeApiBase(raw: string): string | null {
  const base = raw.trim().replace(/\/+$/, "");
  if (!base) return "";
  if (/[?#\\\s]/.test(base) || base.startsWith("//")) return null;
  try {
    const url = new URL(base, "https://example.invalid");
    if (url.username || url.password || !/^https?:$/.test(url.protocol)) return null;
    return base.startsWith("/") || /^https?:\/\//i.test(base) ? base : null;
  } catch {
    return null;
  }
}

type FetchLike = (
  input: string | URL | Request,
  init?: RequestInit,
) => Promise<Response>;

export class HttpEngineAdapter implements EngineAdapter {
  private readonly apiBase: string;
  private readonly fetchImpl: FetchLike;

  constructor(apiBase = "", fetchImpl?: FetchLike) {
    const base = normalizeApiBase(apiBase);
    if (base === null) throw new Error("Invalid engine endpoint");
    this.apiBase = base;
    this.fetchImpl = fetchImpl ?? ((input, init) => globalThis.fetch(input, init));
  }

  private url(path: string): string {
    return `${this.apiBase}${path}`;
  }

  private async requestJson<T>(
    path: string,
    init: RequestInit,
  ): Promise<T> {
    const response = await this.fetchImpl(this.url(path), {
      ...init, credentials: "omit", redirect: "error", referrerPolicy: "no-referrer",
    });
    if (!response.ok) {
      // Proxy bodies can contain internal paths or credentials. Only show short status words.
      let detail = "Request failed";
      try {
        const text = await response.text();
        if (/^[a-z]{1,16}(?: [a-z]{1,16}){0,7}$/i.test(text)) detail = text;
      } catch {
        // Keep the generic status.
      }
      throw new EngineApiError(response.status, path, detail);
    }
    return (await response.json()) as T;
  }

  private async post<T>(path: string, payload: unknown, signal?: AbortSignal): Promise<T> {
    return this.requestJson<T>(path, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(payload),
      signal,
    });
  }

  async health(signal?: AbortSignal): Promise<HealthResponse> {
    const info = await this.requestJson<HealthResponse>("/health", { method: "GET", signal });
    if (info?.status !== "ok" || info.wasm_bound === false) {
      throw new Error("Calculation engine unavailable");
    }
    if (typeof info.core_version !== "string" || !/^\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(info.core_version)) {
      delete info.core_version;
    }
    return info;
  }

  searchCatalog: NonNullable<EngineAdapter["searchCatalog"]> = (kind, query, locale, signal) =>
    this.post("/api/catalog", { kind, query, locale }, signal);

  eval: EngineAdapter["eval"] = (build, metrics, signal) =>
    this.post("/api/eval", { build, metrics }, signal);

  evalBatch: NonNullable<EngineAdapter["evalBatch"]> = (build, patches, metrics, signal) =>
    this.post("/api/eval-batch", { build, patches, metrics }, signal);

  whatIf: EngineAdapter["whatIf"] = (build, patches, metrics, signal) =>
    this.post("/api/what-if", { build, patches, metrics }, signal);

  planTree: EngineAdapter["planTree"] = (build, request, signal) =>
    this.post("/api/plan", { kind: "tree", build, request }, signal);

  plan: EngineAdapter["plan"] = (req, signal) =>
    this.post("/api/plan", req, signal);

  importBuildCode: EngineAdapter["importBuildCode"] = (code, signal) =>
    this.post("/api/import-code", { code }, signal);

  decodeItemText: NonNullable<EngineAdapter["decodeItemText"]> = (text, locale, slot, signal) =>
    this.post("/api/decode-item", { text, locale, slot }, signal);

  async fetchSampleBuilds(signal?: AbortSignal): Promise<SampleBuild[]> {
    try {
      const data = await this.requestJson<{ samples?: SampleBuild[] }>("/api/sample-builds", { signal });
      return Array.isArray(data.samples) ? data.samples : [];
    } catch {
      return [];
    }
  }
}
