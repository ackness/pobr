/// <reference lib="webworker" />
/**
 * Dedicated module Web Worker running `pobr-wasm` locally inside the browser.
 * Loads `/wasm/pobr_wasm.js`, `/data/game-pack.json`, and locale CSD packs once,
 * then executes `eval`, `evalBatch`, `whatIf`, `plan`, `importBuildCode`, and `decodeItemText`
 * off the UI thread with deterministic session cleanup.
 */

import type { BuildDocument } from "./buildExchange";
import type {
  SimulationPatch,
  BuildSpec,
  MetricId,
  PlanRequest,
  SlotKind,
  TreeRequest,
} from "./types";

interface WasmExports {
  default: (moduleOrPath?: string | URL | RequestInfo) => Promise<unknown>;
  loadPack(bytes: Uint8Array): string;
  loadLocalePack(bytes: Uint8Array): string;
  openSession(buildJson: string): number;
  evalSession(sessionId: number, metricsJson: string): string;
  evalBatch(sessionId: number, patchesJson: string, metricsJson: string): string;
  whatIf(sessionId: number, patchesJson: string, metricsJson: string): string;
  planSupports(
    sessionId: number,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  planTree(sessionId: number, requestJson: string): string;
  planPassives(
    sessionId: number,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  planBaseItems(
    sessionId: number,
    slotJson: string,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  decodeItemText(text: string, localeJson: string, slotJson: string): string;
  importBuildCode(code: string): string;
  importWeGameJson(rawJson: string): string;
  importPlannerFile(rawJson: string): string;
  exportPlannerFile(rawJson: string): string;
  exportBuildCode(rawJson: string): string;
  closeSession(sessionId: number): boolean;
}

type WorkerReq =
  | { id: number; op: "health" }
  | { id: number; op: "setLocale"; locale: "en" | "zh-CN" | "zh-TW" }
  | { id: number; op: "eval"; build: BuildSpec; metrics: MetricId[] }
  | {
      id: number;
      op: "evalBatch";
      build: BuildSpec;
      patches: SimulationPatch[][];
      metrics: MetricId[];
    }
  | {
      id: number;
      op: "whatIf";
      build: BuildSpec;
      patches: SimulationPatch[];
      metrics: MetricId[];
    }
  | { id: number; op: "planTree"; build: BuildSpec; request: TreeRequest }
  | { id: number; op: "plan"; req: PlanRequest }
  | { id: number; op: "importBuildCode"; code: string }
  | { id: number; op: "importWeGameJson" | "importPlannerFile"; rawJson: string }
  | { id: number; op: "exportBuildCode" | "exportPlannerFile"; doc: BuildDocument }
  | {
      id: number;
      op: "decodeItemText";
      text: string;
      locale: "en" | "zh-CN" | "zh-TW";
      slot: SlotKind;
    };

let wasmReady: Promise<{ wasm: WasmExports; patch: string }> | null = null;
const loadedLocales = new Set<string>();
let activeLocale = "en";

async function fetchBytes(url: string): Promise<Uint8Array> {
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`fetch ${url} failed (HTTP ${res.status})`);
  }
  return new Uint8Array(await res.arrayBuffer());
}

async function ensureReady(): Promise<{ wasm: WasmExports; patch: string }> {
  if (wasmReady) return wasmReady;
  wasmReady = (async () => {
    const jsUrl = new URL("/wasm/pobr_wasm.js", self.location.origin).href;
    const wasmUrl = new URL("/wasm/pobr_wasm_bg.wasm", self.location.origin).href;
    const packUrl = new URL("/data/game-pack.json", self.location.origin).href;

    const [mod, packBytes] = await Promise.all([
      import(/* @vite-ignore */ jsUrl) as Promise<WasmExports>,
      fetchBytes(packUrl),
    ]);
    await mod.default(wasmUrl);
    const metaJson = mod.loadPack(packBytes);
    const meta = JSON.parse(metaJson) as { game_patch?: string };

    // Load locale packs opportunistically in parallel so multi-lang paste works out of the box.
    await Promise.all(
      (["en", "zh-CN", "zh-TW"] as const).map(async (lang) => {
        try {
          const bytes = await fetchBytes(
            new URL(`/data/locale-${lang}.json`, self.location.origin).href,
          );
          mod.loadLocalePack(bytes);
          loadedLocales.add(lang);
        } catch {
          // Optional locale packs degrade gracefully to English.
        }
      }),
    );
    return { wasm: mod, patch: meta.game_patch ?? "unknown" };
  })();
  wasmReady.catch(() => {
    wasmReady = null;
  });
  return wasmReady;
}

function withSession<T>(
  wasm: WasmExports,
  build: BuildSpec,
  fn: (sid: number) => T,
): T {
  const sid = wasm.openSession(JSON.stringify(build));
  try {
    return fn(sid);
  } finally {
    wasm.closeSession(sid);
  }
}

self.onmessage = async (event: MessageEvent<WorkerReq>) => {
  const msg = event.data;
  try {
    const { wasm, patch } = await ensureReady();
    let result: unknown;

    switch (msg.op) {
      case "health":
        result = {
          status: "ok",
          runtime: "pobr-wasm-worker",
          pack: patch,
          locale: activeLocale,
        };
        break;
      case "setLocale":
        if (!loadedLocales.has(msg.locale)) {
          try {
            const bytes = await fetchBytes(
              new URL(`/data/locale-${msg.locale}.json`, self.location.origin).href,
            );
            wasm.loadLocalePack(bytes);
            loadedLocales.add(msg.locale);
          } catch {
            // Keep existing loaded locales.
          }
        }
        activeLocale = msg.locale;
        result = { ok: true };
        break;
      case "eval":
        result = withSession(wasm, msg.build, (sid) =>
          JSON.parse(wasm.evalSession(sid, JSON.stringify(msg.metrics))),
        );
        break;
      case "evalBatch":
        result = withSession(wasm, msg.build, (sid) =>
          JSON.parse(
            wasm.evalBatch(
              sid,
              JSON.stringify(msg.patches),
              JSON.stringify(msg.metrics),
            ),
          ),
        );
        break;
      case "whatIf":
        result = withSession(wasm, msg.build, (sid) =>
          JSON.parse(
            wasm.whatIf(
              sid,
              JSON.stringify(msg.patches),
              JSON.stringify(msg.metrics),
            ),
          ),
        );
        break;
      case "planTree":
        result = withSession(wasm, msg.build, (sid) =>
          JSON.parse(wasm.planTree(sid, JSON.stringify(msg.request))),
        );
        break;
      case "plan": {
        const { req } = msg;
        result = withSession(wasm, req.build, (sid) => {
          const metricJson = JSON.stringify(req.metric);
          const candJson = JSON.stringify(req.candidates);
          if (req.kind === "supports") {
            return JSON.parse(wasm.planSupports(sid, candJson, metricJson, req.top_k));
          }
          if (req.kind === "passives") {
            return JSON.parse(wasm.planPassives(sid, candJson, metricJson, req.top_k));
          }
          return JSON.parse(
            wasm.planBaseItems(
              sid,
              JSON.stringify(req.slot ?? "weapon_main"),
              candJson,
              metricJson,
              req.top_k,
            ),
          );
        });
        break;
      }
      case "importBuildCode":
        result = JSON.parse(wasm.importBuildCode(msg.code));
        break;
      case "exportBuildCode":
        result = wasm.exportBuildCode(JSON.stringify(msg.doc));
        break;
      case "exportPlannerFile":
        result = JSON.parse(wasm.exportPlannerFile(JSON.stringify(msg.doc)));
        break;
      case "importPlannerFile":
      case "importWeGameJson":
        result = JSON.parse(wasm[msg.op](msg.rawJson));
        break;
      case "decodeItemText":
        result = JSON.parse(
          wasm.decodeItemText(
            msg.text,
            JSON.stringify(msg.locale),
            JSON.stringify(msg.slot),
          ),
        );
        break;
    }

    self.postMessage({ id: msg.id, ok: true, result });
  } catch (err) {
    self.postMessage({
      id: msg.id,
      ok: false,
      error: err instanceof Error ? err.message : String(err),
    });
  }
};
