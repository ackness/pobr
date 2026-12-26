import type { WorkerCall } from "./wasmWorker";
import type { BuildDocument, PlannerExport, PlannerImport, PobImport } from "./buildExchange";
import type {
  BatchEvalResult,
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
  SlotKind,
  TreeRequest,
  TreeResult,
  WhatIfReport,
} from "./types";

interface WorkerResp {
  id: number;
  ok: boolean;
  result?: unknown;
  error?: string;
}

/**
 * Zero-backend browser engine adapter running `pobr-wasm` in a dedicated Web Worker.
 * Shares the exact `EngineAdapter` interface with `HttpEngineAdapter`.
 */
export class WasmEngineAdapter implements EngineAdapter {
  private worker: Worker | null = null;
  private nextId = 1;
  private readonly pending = new Map<
    number,
    { resolve: (value: unknown) => void; reject: (err: Error) => void }
  >();

  private ensureWorker(): Worker {
    if (this.worker) return this.worker;
    if (typeof Worker === "undefined") {
      throw new Error("Web Workers are unavailable in this environment");
    }
    const w = new Worker(new URL("./wasmWorker.ts", import.meta.url), {
      type: "module",
    });
    w.onmessage = (event: MessageEvent<WorkerResp>) => {
      const msg = event.data;
      const entry = this.pending.get(msg.id);
      if (!entry) return;
      this.pending.delete(msg.id);
      if (msg.ok) {
        entry.resolve(msg.result);
      } else {
        entry.reject(new Error(msg.error ?? "WASM worker error"));
      }
    };
    w.onerror = (event) => {
      if (w === this.worker) this.dispose(new Error(event.message || "WASM worker crashed"));
    };
    this.worker = w;
    return w;
  }

  private call<T>(payload: WorkerCall, signal?: AbortSignal): Promise<T> {
    if (signal?.aborted) {
      return Promise.reject(new DOMException("Aborted", "AbortError"));
    }
    const w = this.ensureWorker();
    const id = this.nextId++;
    return new Promise<T>((resolve, reject) => {
      const onAbort = () => {
        this.pending.delete(id);
        reject(new DOMException("Aborted", "AbortError"));
      };
      if (signal) {
        signal.addEventListener("abort", onAbort, { once: true });
      }
      this.pending.set(id, {
        resolve: (value) => {
          signal?.removeEventListener("abort", onAbort);
          resolve(value as T);
        },
        reject: (err) => {
          signal?.removeEventListener("abort", onAbort);
          reject(err);
        },
      });
      try {
        w.postMessage({ id, ...payload });
      } catch (error) {
        this.pending.delete(id);
        signal?.removeEventListener("abort", onAbort);
        reject(error);
      }
    });
  }

  health(signal?: AbortSignal): Promise<HealthResponse> {
    return this.call<HealthResponse>({ op: "health" }, signal);
  }

  eval(build: BuildSpec, metrics: MetricId[], signal?: AbortSignal): Promise<EvalReport> {
    return this.call<EvalReport>({ op: "eval", build, metrics }, signal);
  }

  evalBatch(
    build: BuildSpec,
    patches: SimulationPatch[][],
    metrics: MetricId[],
    signal?: AbortSignal,
  ): Promise<BatchEvalResult> {
    return this.call<BatchEvalResult>(
      { op: "evalBatch", build, patches, metrics },
      signal,
    );
  }

  whatIf(
    build: BuildSpec,
    patches: SimulationPatch[],
    metrics: MetricId[],
    signal?: AbortSignal,
  ): Promise<WhatIfReport> {
    return this.call<WhatIfReport>({ op: "whatIf", build, patches, metrics }, signal);
  }

  planTree(build: BuildSpec, request: TreeRequest, signal?: AbortSignal) {
    return this.call<TreeResult>({ op: "planTree", build, request }, signal);
  }

  plan(req: PlanRequest, signal?: AbortSignal): Promise<CandidatePlanReport> {
    return this.call<CandidatePlanReport>({ op: "plan", req }, signal);
  }

  importBuildCode(code: string, signal?: AbortSignal): Promise<PobImport> {
    return this.call<PobImport>({ op: "importBuildCode", code }, signal);
  }

  exportBuildCode(doc: BuildDocument) {
    return this.call<string>({ op: "exportBuildCode", doc });
  }

  exportPlannerFile(doc: BuildDocument) {
    return this.call<PlannerExport>({ op: "exportPlannerFile", doc });
  }

  importPlannerFile(rawJson: string) {
    return this.call<PlannerImport>({ op: "importPlannerFile", rawJson });
  }

  importWeGameJson(rawJson: string, signal?: AbortSignal): Promise<ImportedBuild> {
    return this.call<ImportedBuild>({ op: "importWeGameJson", rawJson }, signal);
  }

  decodeItemText(
    text: string,
    locale: "en" | "zh-CN" | "zh-TW",
    slot: SlotKind,
    signal?: AbortSignal,
  ): Promise<LineDecode[]> {
    return this.call<LineDecode[]>(
      { op: "decodeItemText", text, locale, slot },
      signal,
    );
  }

  async setLocale(locale: "en" | "zh-CN" | "zh-TW"): Promise<void> {
    await this.call({ op: "setLocale", locale });
  }

  dispose(error: Error = new DOMException("Engine disposed", "AbortError")): void {
    this.worker?.terminate();
    this.worker = null;
    for (const entry of this.pending.values()) entry.reject(error);
    this.pending.clear();
  }
}
