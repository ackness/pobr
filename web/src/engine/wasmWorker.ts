/// <reference lib="webworker" />
/**
 * Dedicated module Web Worker running `pobr-wasm` locally inside the browser.
 * Loads `/wasm/pobr_wasm.js`, `/data/game-pack.json`, and locale CSD packs once,
 * then executes `eval`, `evalBatch`, `whatIf`, `plan`, `importBuildCode`, and `decodeItemText`
 * off the UI thread with deterministic session cleanup.
 */

import type { Locale } from "../i18n/types";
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
  default: (options: { module_or_path: string }) => Promise<unknown>;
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

export type WorkerCall =
  | { op: "health" }
  | { op: "setLocale"; locale: Locale }
  | { op: "eval"; build: BuildSpec; metrics: MetricId[] }
  | {
      op: "evalBatch";
      build: BuildSpec;
      patches: SimulationPatch[][];
      metrics: MetricId[];
    }
  | {
      op: "whatIf";
      build: BuildSpec;
      patches: SimulationPatch[];
      metrics: MetricId[];
    }
  | { op: "planTree"; build: BuildSpec; request: TreeRequest }
  | { op: "plan"; req: PlanRequest }
  | { op: "importBuildCode"; code: string }
  | { op: "importWeGameJson" | "importPlannerFile"; rawJson: string }
  | { op: "exportBuildCode" | "exportPlannerFile"; doc: BuildDocument }
  | {
      op: "decodeItemText";
      text: string;
      locale: Locale;
      slot: SlotKind;
    };

let wasmReady: ReturnType<typeof loadEngine> | undefined;
let activeLocale: Locale = "en";

async function fetchBytes(path: string) {
  const response = await fetch(path);
  if (!response.ok) throw new Error(`fetch ${path} failed (HTTP ${response.status})`);
  return new Uint8Array(await response.arrayBuffer());
}

async function loadEngine() {
  const js = new URL("/wasm/pobr_wasm.js", self.location.origin).href;
  const [wasm, pack] = await Promise.all([
    import(/* @vite-ignore */ js).then(async (mod: WasmExports) => {
      await mod.default({ module_or_path: "/wasm/pobr_wasm_bg.wasm" });
      return mod;
    }),
    fetchBytes("/data/game-pack.json"),
  ]);
  const meta = JSON.parse(wasm.loadPack(pack));

  // English clipboard templates ship with the game pack. Names and other languages
  // are only needed by particular codecs, never by the numerical evaluator.
  const locales = new Map<Locale, Promise<void>>();
  function loadLocale(lang: Locale) {
    if (!locales.has(lang)) {
      locales.set(lang, fetchBytes(`/data/locale-${lang}.json`).then((bytes) => {
        wasm.loadLocalePack(bytes);
      }));
    }
    return locales.get(lang);
  }
  return { wasm, patch: meta.game_patch ?? "unknown", loadLocale };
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

self.onmessage = async (event: MessageEvent<WorkerCall & { id: number }>) => {
  const msg = event.data;
  try {
    wasmReady ??= loadEngine().catch((err) => {
      wasmReady = undefined;
      throw err;
    });
    const { wasm, patch, loadLocale } = await wasmReady;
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
        await loadLocale("en");
        result = wasm.exportBuildCode(JSON.stringify(msg.doc));
        break;
      case "exportPlannerFile":
        result = JSON.parse(wasm.exportPlannerFile(JSON.stringify(msg.doc)));
        break;
      case "importPlannerFile":
      case "importWeGameJson":
        await loadLocale(msg.op === "importPlannerFile" ? "en" : "zh-CN");
        result = JSON.parse(wasm[msg.op](msg.rawJson));
        break;
      case "decodeItemText":
        if (msg.locale !== "en") await loadLocale(msg.locale);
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
