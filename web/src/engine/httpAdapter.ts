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

export function normalizeApiBase(raw: string): string {
  return raw.trim().replace(/\/+$/, "");
}

type FetchLike = (
  input: string | URL | Request,
  init?: RequestInit,
) => Promise<Response>;

export class HttpEngineAdapter implements EngineAdapter {
  private readonly apiBase: string;
  private readonly fetchImpl: FetchLike;

  constructor(apiBase = "", fetchImpl?: FetchLike) {
    this.apiBase = normalizeApiBase(apiBase);
    this.fetchImpl = fetchImpl ?? ((input, init) => globalThis.fetch(input, init));
  }

  private url(path: string): string {
    return `${this.apiBase}${path}`;
  }

  private async requestJson<T>(
    path: string,
    init: RequestInit,
  ): Promise<T> {
    const target = this.url(path);
    const response = await this.fetchImpl(target, init);
    if (!response.ok) {
      let detail = response.statusText || "Request failed";
      try {
        const text = await response.text();
        if (text) {
          detail = text.slice(0, 320);
        }
      } catch {
        // keep statusText
      }
      throw new EngineApiError(response.status, target, detail);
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
    return info;
  }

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
      const target = this.url("/api/sample-builds");
      const response = await this.fetchImpl(target, { method: "GET", signal });
      if (!response.ok) {
        return [];
      }
      const data = (await response.json()) as { samples?: SampleBuild[] };
      return Array.isArray(data.samples) ? data.samples : [];
    } catch {
      return [];
    }
  }
}
