import { MAX_BUILD_BYTES, parseBuildFile, pobStageMetadata } from "./buildExchange";
import { loadUiCatalog, type CatalogIndex } from "./catalog";
import type { ParsedBuildMeta } from "./pobXmlMeta";
import {
  fetchShortLinkCode,
  fetchWeGameShare,
  isBuildShortLink,
  isWeGameShareUrl,
  parseWeGameJsonBundle,
  parseWeGameMetadata,
  type WeGameBundle,
} from "./wegameMeta";
import { type EngineAdapter, type ImportedBuild } from "./types";
import { createBlankStage, type BuildStageEntry } from "./workspaceStore";
import { ENEMY_TIER_SCENARIOS } from "./presets";

/** Preserve a known destination stage's realm metadata when replacing with a metadata-less format (PoB2 / .build). */
export function preserveStageRealm(
  nextStage: BuildStageEntry,
  previousStage?: Pick<BuildStageEntry, "sourceRealm" | "verifiedLeague" | "marketOverride">,
): BuildStageEntry {
  if (!previousStage) return nextStage;
  const sourceRealm = nextStage.sourceRealm ?? previousStage.sourceRealm;
  const verifiedLeague =
    nextStage.verifiedLeague ??
    (nextStage.sourceRealm === undefined ? previousStage.verifiedLeague : undefined);
  const marketOverride = nextStage.marketOverride ?? previousStage.marketOverride;
  return {
    ...nextStage,
    ...(sourceRealm ? { sourceRealm } : {}),
    ...(verifiedLeague ? { verifiedLeague } : {}),
    ...(marketOverride ? { marketOverride } : {}),
  };
}

export async function importStage(
  input: string | File,
  adapter: EngineAdapter,
  catalog: CatalogIndex | null,
  localizeAscendancy: (id: string, fallback: string) => string,
  stageName: string,
  messages?: { fileTooLarge?: string; wasmRequired?: string },
) {
  const size = typeof input === "string" ? new Blob([input]).size : input.size;
  if (size > MAX_BUILD_BYTES) throw new Error(messages?.fileTooLarge ?? "Build file exceeds maximum size");
  const trimmed = (typeof input === "string" ? input : await input.text()).trim();
  const filename = typeof input === "string" ? "" : input.name;
  let resolvedCatalog = catalog;
  let wegameBundle: WeGameBundle | null = parseWeGameJsonBundle(trimmed);
  if (!wegameBundle && (/\.(?:json|build)$/i.test(filename) || trimmed.startsWith("{"))) {
    const native = parseBuildFile(trimmed, filename);
    if (native) {
      await adapter.eval(native, ["max_life"]);
      const loadedPatch = resolvedCatalog?.raw?.meta?.game_patch?.trim();
      const gamePatch = loadedPatch && loadedPatch.toLowerCase() !== "unknown" ? loadedPatch : undefined;
      const title = filename.replace(/\.json$/i, "") || native.class_name || stageName;
      const blank = createBlankStage(native, stageName);
      return {
        result: null,
        title,
        nextStage: gamePatch ? { ...blank, gamePatch } : blank,
      };
    }
  }
  let result: ImportedBuild;
  let display: ParsedBuildMeta | null = null;

  if (!wegameBundle && isWeGameShareUrl(trimmed)) {
    wegameBundle = await fetchWeGameShare(trimmed);
  }

  if (wegameBundle) {
    if (!adapter.importWeGameJson) {
      throw new Error(messages?.wasmRequired ?? "WeGame import requires the WASM engine adapter");
    }
    const [imported, ensuredCatalog] = await Promise.all([
      adapter.importWeGameJson(JSON.stringify(wegameBundle)),
      resolvedCatalog ? Promise.resolve(resolvedCatalog) : loadUiCatalog(),
    ]);
    result = imported;
    resolvedCatalog = ensuredCatalog;
    display = parseWeGameMetadata(wegameBundle, resolvedCatalog, result.meta, result.build.equipped_bases);
  } else if (trimmed.startsWith("{")) {
    if (!adapter.importPlannerFile) {
      throw new Error(messages?.wasmRequired ?? "Planner .build import requires the WASM engine adapter");
    }
    result = await adapter.importPlannerFile(trimmed);
  } else {
    const code = isBuildShortLink(trimmed) ? await fetchShortLinkCode(trimmed) : trimmed;
    result = await adapter.importBuildCode(code);
    display = pobStageMetadata(result);
  }

  const loadedPatch = resolvedCatalog?.raw?.meta?.game_patch?.trim();
  const gamePatch = loadedPatch && loadedPatch.toLowerCase() !== "unknown" ? loadedPatch : undefined;

  const { meta, summary } = result;
  const name = summary.ascendancy_name || summary.class_name || "";
  const title = meta.name || localizeAscendancy(name, name) || summary.main_skill || `BD Lv.${summary.level}`;

  const stage = createBlankStage(result.build, stageName);
  // Web starts with a Boss encounter for missing inputs. Keep native scenarios verbatim.
  if (!meta.hasNativeInputs) {
    const sc = (stage.build.scenario ??= {});
    const boss = ENEMY_TIER_SCENARIOS.boss;
    sc.enemy_accuracy ??= boss.enemy_accuracy;
    if (!sc.enemy_hit_damage?.some((damage) => damage > 0)) {
      sc.enemy_hit_damage = [...boss.enemy_hit_damage];
    }
    sc.enemy_ailment_threshold ??= boss.enemy_ailment_threshold;
  }

  const nextStage: BuildStageEntry = {
    ...stage,
    ascendancyName: summary.ascendancy_name,
    notes: meta.notes,
    plannerSource: meta.plannerSource ?? undefined,
    importSummary: summary,
    skillGroups: meta.skillGroups,
    activeSkillGroupId: meta.skillGroups[meta.mainSocketGroup - 1]?.id ?? null,
    vaultItems: display?.items ?? [],
    slotItemIds: display?.slotItemIds ?? {},
    weaponSetSlotIds: display?.weaponSetSlotIds ?? [{}, {}, {}],
    jewelSocketItemIds: display?.jewelSocketItemIds ?? {},
    weaponSetNodes: meta.weaponSetNodes,
    activeWeaponSet: meta.activeWeaponSet,
    ...(gamePatch ? { gamePatch } : {}),
    ...(wegameBundle ? { sourceRealm: "cn" as const } : {}),
  };
  return { result, title, nextStage };
}
