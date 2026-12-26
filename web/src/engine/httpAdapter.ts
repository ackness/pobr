import type {
  SimulationPatch,
  BuildSpec,
  CandidatePlanReport,
  EngineAdapter,
  EvalReport,
  HealthResponse,
  ImportedBuild,
  LineDecode,
  MetricId,
  PlanRequest,
  SampleBuild,
  SlotKind,
  TreeRequest,
  TreeResult,
  WhatIfReport,
} from "./types";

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

  async health(signal?: AbortSignal): Promise<HealthResponse> {
    return this.requestJson<HealthResponse>("/health", {
      method: "GET",
      signal,
    });
  }

  async eval(
    build: BuildSpec,
    metrics: MetricId[],
    signal?: AbortSignal,
  ): Promise<EvalReport> {
    return this.requestJson<EvalReport>("/api/eval", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ build, metrics }),
      signal,
    });
  }

  async whatIf(
    build: BuildSpec,
    patches: SimulationPatch[],
    metrics: MetricId[],
    signal?: AbortSignal,
  ): Promise<WhatIfReport> {
    return this.requestJson<WhatIfReport>("/api/what-if", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ build, patches, metrics }),
      signal,
    });
  }

  planTree(build: BuildSpec, request: TreeRequest, signal?: AbortSignal) {
    return this.requestJson<TreeResult>("/api/plan", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ kind: "tree", build, request }),
      signal,
    });
  }

  async plan(
    req: PlanRequest,
    signal?: AbortSignal,
  ): Promise<CandidatePlanReport> {
    return this.requestJson<CandidatePlanReport>("/api/plan", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(req),
      signal,
    });
  }

  async importBuildCode(
    code: string,
    signal?: AbortSignal,
  ): Promise<ImportedBuild> {
    return this.requestJson<ImportedBuild>("/api/import-code", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ code }),
      signal,
    });
  }

  async decodeItemText(
    text: string,
    locale: "en" | "zh-CN" | "zh-TW",
    slot: SlotKind,
    signal?: AbortSignal,
  ): Promise<LineDecode[]> {
    return this.requestJson<LineDecode[]>("/api/decode-item", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ text, locale, slot }),
      signal,
    });
  }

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
