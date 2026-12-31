import type { WorkerCall } from "./wasmWorker";
import type { BuildDocument } from "./buildExchange";
import type {
  EngineAdapter,
  HealthResponse,
  ImportedBuild,
  PlannerExport,
  SkillDetailReport,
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
  private readonly skillDetailCache = new Map<string, Promise<SkillDetailReport>>();
  private readonly skillDetailResolved = new Map<string, SkillDetailReport>();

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

  eval: EngineAdapter["eval"] = (build, metrics, signal) =>
    this.call({ op: "eval", build, metrics }, signal);

  evalBatch: NonNullable<EngineAdapter["evalBatch"]> = (build, patches, metrics, signal) =>
    this.call({ op: "evalBatch", build, patches, metrics }, signal);

  whatIf: EngineAdapter["whatIf"] = (build, patches, metrics, signal) =>
    this.call({ op: "whatIf", build, patches, metrics }, signal);

  planTree: EngineAdapter["planTree"] = (build, request, signal) =>
    this.call({ op: "planTree", build, request }, signal);

  plan: EngineAdapter["plan"] = (req, signal) =>
    this.call({ op: "plan", req }, signal);

  importBuildCode: EngineAdapter["importBuildCode"] = (code, signal) =>
    this.call({ op: "importBuildCode", code }, signal);

  decodeItemText: NonNullable<EngineAdapter["decodeItemText"]> = (text, locale, slot, signal) =>
    this.call({ op: "decodeItemText", text, locale, slot }, signal);

  inspectBuild: NonNullable<EngineAdapter["inspectBuild"]> = (build, meta, locale = "en", signal) =>
    this.call({ op: "inspectBuild", build, meta, locale }, signal);

  diagnoseBuild: NonNullable<EngineAdapter["diagnoseBuild"]> = (
    build,
    meta,
    locale = "en",
    deep = false,
    signal,
  ) => this.call({ op: "diagnoseBuild", build, meta, locale, deep }, signal);

  searchCatalog: NonNullable<EngineAdapter["searchCatalog"]> = (
    kind,
    query = {},
    locale = "en",
    signal,
  ) => this.call({ op: "searchCatalog", kind, query, locale }, signal);

  peekSkillDetail: NonNullable<EngineAdapter["peekSkillDetail"]> = (
    effectId,
    setIndex = 0,
    levels = [],
  ) => {
    const cached = this.skillDetailResolved.get(`${effectId}|${setIndex}`);
    if (!cached) return null;
    if (!levels.length) return cached;
    const wanted = new Set(levels);
    return {
      ...cached,
      levels: cached.levels.filter((row) => wanted.has(row.level)),
    };
  };

  skillDetail: NonNullable<EngineAdapter["skillDetail"]> = (
    effectId,
    setIndex = 0,
    levels = [],
    locale = "en",
    signal,
  ) => {
    if (signal?.aborted) {
      return Promise.reject(new DOMException("Aborted", "AbortError"));
    }
    const cacheKey = `${effectId}|${setIndex}`;
    const slice = (report: SkillDetailReport): SkillDetailReport => {
      if (!levels.length) return report;
      const wanted = new Set(levels);
      return {
        ...report,
        levels: report.levels.filter((row) => wanted.has(row.level)),
      };
    };
    const resolved = this.skillDetailResolved.get(cacheKey);
    if (resolved) return Promise.resolve(slice(resolved));
    let fullPromise = this.skillDetailCache.get(cacheKey);
    if (!fullPromise) {
      // Request all levels once and deduplicate concurrent Spirit + GemDetailCard calls.
      fullPromise = this.call<SkillDetailReport>({
        op: "skillDetail",
        effectId,
        setIndex,
        levels: [],
        locale,
      })
        .then((report) => {
          this.skillDetailResolved.set(cacheKey, report);
          return report;
        })
        .catch((err) => {
          this.skillDetailCache.delete(cacheKey);
          throw err;
        });
      this.skillDetailCache.set(cacheKey, fullPromise);
    }
    if (!signal) return fullPromise.then(slice);
    return new Promise<SkillDetailReport>((resolve, reject) => {
      const onAbort = () => reject(new DOMException("Aborted", "AbortError"));
      signal.addEventListener("abort", onAbort, { once: true });
      fullPromise!.then(
        (report) => {
          signal.removeEventListener("abort", onAbort);
          if (!signal.aborted) resolve(slice(report));
        },
        (err) => {
          signal.removeEventListener("abort", onAbort);
          if (!signal.aborted) reject(err);
        },
      );
    });
  };

  exportBuildCode(doc: BuildDocument) {
    return this.call<string>({ op: "exportBuildCode", doc });
  }

  exportPlannerFile(doc: BuildDocument) {
    return this.call<PlannerExport>({ op: "exportPlannerFile", doc });
  }

  importPlannerFile(rawJson: string) {
    return this.call<ImportedBuild>({ op: "importPlannerFile", rawJson });
  }

  importWeGameJson(rawJson: string, signal?: AbortSignal): Promise<ImportedBuild> {
    return this.call<ImportedBuild>({ op: "importWeGameJson", rawJson }, signal);
  }

  async setLocale(locale: "en" | "zh-CN" | "zh-TW"): Promise<void> {
    await this.call({ op: "setLocale", locale });
  }

  dispose(error: Error = new DOMException("Engine disposed", "AbortError")): void {
    this.worker?.terminate();
    this.worker = null;
    this.skillDetailCache.clear();
    this.skillDetailResolved.clear();
    for (const entry of this.pending.values()) entry.reject(error);
    this.pending.clear();
  }
}
