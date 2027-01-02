/// <reference lib="webworker" />
/// <reference types="vite/client" />
import { createWasmClient, type PobrWasmBindings } from "../../../packages/sdk/src/index";
import type { Locale } from "../i18n/types";
import type { BuildDocument } from "./buildExchange";
import type {
  SimulationPatch,
  BuildSpec,
  CatalogKind,
  CatalogQuery,
  ImportedBuild,
  MetricId,
  PlanRequest,
  SkillDetailReport,
  SlotKind,
  TreeRequest,
} from "./types";

interface WasmExports extends PobrWasmBindings {
  default: (options: { module_or_path: string }) => Promise<unknown>;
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
    }
  | { op: "inspectBuild"; build: BuildSpec; meta?: unknown; locale: Locale }
  | { op: "diagnoseBuild"; build: BuildSpec; meta?: unknown; locale: Locale; deep: boolean }
  | { op: "searchCatalog"; kind: CatalogKind; query: CatalogQuery; locale: Locale }
  | { op: "skillDetail"; effectId: string; setIndex: number; levels: number[]; locale: Locale };

let wasmReady: ReturnType<typeof loadEngine> | undefined;
let activeLocale: Locale = "en";
const skillDetailCache = new Map<string, SkillDetailReport>();

function sliceSkillDetail(report: SkillDetailReport, levels: readonly number[]): SkillDetailReport {
  if (!levels.length) return report;
  const wanted = new Set(levels);
  return {
    ...report,
    levels: report.levels.filter((row) => wanted.has(row.level)),
  };
}

async function fetchBytes(path: string) {
  const response = await fetch(path);
  if (!response.ok) throw new Error(`fetch ${path} failed (HTTP ${response.status})`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  // Some static hosts already decode .gz files via Content-Encoding.
  if (bytes[0] !== 0x1f || bytes[1] !== 0x8b) return bytes;
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

async function loadEngine() {
  const js = new URL("/wasm/pobr_wasm.js", self.location.origin).href;
  const [wasm, pack] = await Promise.all([
    import(/* @vite-ignore */ js).then(async (mod: WasmExports) => {
      await mod.default({ module_or_path: "/wasm/pobr_wasm_bg.wasm" });
      return mod;
    }),
    fetchBytes(import.meta.env.PROD ? "/data/game-pack.gz" : "/data/game-pack.json"),
  ]);
  const client = createWasmClient(wasm);
  const meta = client.loadPack(pack);

  // English clipboard templates ship with the game pack. Names and other languages
  // are only needed by particular codecs, never by the numerical evaluator.
  const locales = new Map<Locale, Promise<void> | "ready">();
  function loadLocale(lang: Locale) {
    if (!locales.has(lang)) {
      locales.set(lang, fetchBytes(`/data/locale-${lang}.json`).then((bytes) => {
        client.loadLocalePack(bytes);
        locales.set(lang, "ready");
      }).catch((error) => {
        locales.delete(lang);
        throw error;
      }));
    }
    return locales.get(lang);
  }
  const itemLocales = ["zh-CN", "zh-TW"] as const;
  const loadItemLocales = () => Promise.all(itemLocales.map(loadLocale));
  async function importCode(code: string) {
    const result = client.importBuildCode(code) as ImportedBuild;
    if (itemLocales.every((lang) => locales.get(lang) === "ready")) return result;
    // A previous clipboard paste may have loaded only one of two matching languages.
    const han = (s: string) => /\p{Script=Han}/u.test(s);
    if (Object.values(result.meta.vaultItems ?? {}).some(han) ||
        result.build.import_unsupported?.some((entry) => han(entry.stat_id))) {
      await loadItemLocales();
      return client.importBuildCode(code);
    }
    return result;
  }
  const health = {
    status: "ok",
    runtime: "pobr-wasm-worker",
    core_version: wasm.coreVersion?.(),
    pack: meta.game_patch ?? "unknown",
  };
  return { client, health, loadLocale, loadItemLocales, importCode };
}

async function dispatch(msg: WorkerCall, engine: Awaited<ReturnType<typeof loadEngine>>) {
  const { client, loadLocale } = engine;
  switch (msg.op) {
    case "health":
      return { ...engine.health, locale: activeLocale };
    case "setLocale":
      activeLocale = msg.locale;
      return { ok: true };
    case "importBuildCode":
      return engine.importCode(msg.code);
    case "exportBuildCode":
    case "exportPlannerFile":
      await loadLocale("en");
      return client[msg.op](msg.doc);
    case "importPlannerFile":
    case "importWeGameJson":
      await (msg.op === "importPlannerFile" ? loadLocale("en") : engine.loadItemLocales());
      return client[msg.op](msg.rawJson);
    case "decodeItemText":
      if (msg.locale !== "en") await loadLocale(msg.locale);
      return client.decodeItemText(msg.text, msg.locale, msg.slot);
    case "searchCatalog":
      // Monster identity and canonical name live in GamePack.
      if (msg.kind !== "monsters") await loadLocale(msg.locale);
      return client.searchCatalog(msg.kind, msg.query, msg.locale);
    case "skillDetail": {
      // skill_detail reads numeric/stat data directly from GamePack without blocking on 5.6 MB locale JSON.
      const cacheKey = `${msg.effectId}|${msg.setIndex}`;
      let full = skillDetailCache.get(cacheKey);
      if (!full) {
        full = client.skillDetail(msg.effectId, msg.setIndex, [], msg.locale) as SkillDetailReport;
        skillDetailCache.set(cacheKey, full);
      }
      return sliceSkillDetail(full, msg.levels);
    }
  }

  const session = client.openSession(msg.op === "plan" ? msg.req.build : msg.build);
  try {
    switch (msg.op) {
      case "eval": return session.eval(msg.metrics);
      case "evalBatch": return session.evalBatch(msg.patches, msg.metrics);
      case "whatIf": return session.whatIf(msg.patches, msg.metrics);
      case "inspectBuild":
        await loadLocale(msg.locale);
        return session.inspect(msg.meta, msg.locale);
      case "diagnoseBuild":
        await loadLocale(msg.locale);
        return session.diagnose(msg.meta, msg.locale, msg.deep);
      case "planTree": return session.planTree(msg.request);
      case "plan": {
        const { req } = msg;
        const { metric, top_k } = req;
        switch (req.kind) {
          case "supports": return session.planSupports(req.candidates, metric, top_k);
          case "passives": return session.planPassives(req.candidates, metric, top_k);
          case "bases": return session.planBaseItems(req.slot, req.candidates, metric, top_k);
        }
      }
    }
  } finally {
    session.close();
  }
}

self.onmessage = async (event: MessageEvent<WorkerCall & { id: number }>) => {
  const msg = event.data;
  try {
    wasmReady ??= loadEngine().catch((err) => {
      wasmReady = undefined;
      throw err;
    });
    const result = await dispatch(msg, await wasmReady);
    self.postMessage({ id: msg.id, ok: true, result });
  } catch (err) {
    self.postMessage({
      id: msg.id,
      ok: false,
      error: err instanceof Error ? err.message : String(err),
    });
  }
};
