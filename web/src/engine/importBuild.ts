import { MAX_BUILD_BYTES, type PlannerImport } from "./buildExchange";
import { type CatalogIndex, type LocaleNameMaps } from "./catalog";
import { parsePob2CodeMetadata, type ParsedBuildMeta } from "./pobXmlMeta";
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
import { ENEMY_TIER_SCENARIOS } from "./buildEdits";
import { importQuestInputs } from "./questRewards";

export async function importStage(
  rawInput: string,
  adapter: EngineAdapter,
  catalog: CatalogIndex | null,
  localeNames: LocaleNameMaps,
  localizeAscendancy: (id: string, fallback: string) => string,
  stageName: string,
  messages?: { fileTooLarge?: string; wasmRequired?: string },
) {
  const trimmed = rawInput.trim();
  if (trimmed.length > MAX_BUILD_BYTES) {
    throw new Error(messages?.fileTooLarge ?? "Build file exceeds maximum size");
  }
  let result: ImportedBuild;
  let xmlMeta: ParsedBuildMeta | null = null;
  let planner: PlannerImport["meta"] | undefined;

  let wegameBundle: WeGameBundle | null = parseWeGameJsonBundle(trimmed);
  if (!wegameBundle && isWeGameShareUrl(trimmed)) {
    wegameBundle = await fetchWeGameShare(trimmed);
  }

  if (wegameBundle) {
    if (!adapter.importWeGameJson) {
      throw new Error(messages?.wasmRequired ?? "WeGame import requires the WASM engine adapter");
    }
    const rawJson = JSON.stringify(wegameBundle);
    result = await adapter.importWeGameJson(rawJson);
    const zhCnMap = localeNames["zh-CN"];
    const zhNameToSkillId = (zhName: string, isSupport: boolean): string | undefined => {
      if (!catalog) return undefined;
      const clean = zhName.trim();
      const match = catalog.raw.skills.find((s) => {
        if (Boolean(s.is_support) !== isSupport) return false;
        const zhBase = s.base_id ? zhCnMap?.base_items?.[s.base_id] : undefined;
        const zhAct = s.active_id ? zhCnMap?.active_skills?.[s.active_id] : undefined;
        return (
          zhBase === clean || zhAct === clean || s.name.toLowerCase() === clean.toLowerCase()
        );
      });
      return match?.id;
    };
    xmlMeta = parseWeGameMetadata(wegameBundle, catalog, result.summary, zhNameToSkillId);
  } else if (trimmed.startsWith("{")) {
    if (!adapter.importPlannerFile) {
      throw new Error(messages?.wasmRequired ?? "Planner .build import requires the WASM engine adapter");
    }
    const imported = await adapter.importPlannerFile(trimmed);
    result = imported;
    planner = imported.meta;
  } else {
    const code = isBuildShortLink(trimmed) ? await fetchShortLinkCode(trimmed) : trimmed;
    // Inflate metadata only after the engine has checked the compressed and XML size limits.
    result = await adapter.importBuildCode(code);
    xmlMeta = await parsePob2CodeMetadata(code);
  }

  const ascName = xmlMeta?.ascendancyName || result.summary.ascendancy_name || "";
  const clsName = xmlMeta?.className || result.summary.class_name || "";
  const title =
    planner?.name ||
    localizeAscendancy(ascName || clsName, ascName || clsName) ||
    result.summary.main_skill ||
    `BD Lv.${result.summary.level}`;

  const meta = planner ?? xmlMeta;
  const groups = meta?.skillGroups ?? [];
  const activeIdx = Math.min(
    Math.max(0, (meta?.mainSocketGroup ?? 1) - 1),
    Math.max(0, groups.length - 1),
  );
  const activeGroupId = groups[activeIdx]?.id ?? groups[0]?.id ?? null;

  // Fill only absent enemy accuracy/hit/ailment_threshold from Boss tier so EHP & Evade Chance
  // compute immediately out-of-the-box without overriding any explicit PoB2 XML config values.
  const importedBuild =
    xmlMeta?.questInputs && !xmlMeta.hasNativeInputs
      ? importQuestInputs(result.build, xmlMeta.questInputs)
      : result.build;
  const stage = createBlankStage(importedBuild, stageName);
  const sc = { ...(stage.build.scenario ?? {}) };
  const bossDef = ENEMY_TIER_SCENARIOS.boss;
  sc.enemy_accuracy ??= bossDef.enemy_accuracy;
  if (!sc.enemy_hit_damage || sc.enemy_hit_damage.reduce((a, b) => a + b, 0) <= 0) {
    sc.enemy_hit_damage = [...bossDef.enemy_hit_damage];
  }
  sc.enemy_ailment_threshold ??= bossDef.enemy_ailment_threshold;
  if (!xmlMeta?.hasNativeInputs) stage.build.scenario = sc;

  const nextStage: BuildStageEntry = {
    ...stage,
    ascendancyName: ascName,
    notes: meta?.notes ?? "",
    plannerSource: planner?.plannerSource,
    importSummary: result.summary,
    skillGroups: groups,
    activeSkillGroupId: activeGroupId,
    vaultItems: xmlMeta?.items ?? [],
    slotItemIds: xmlMeta?.slotItemIds ?? {},
    weaponSetSlotIds: xmlMeta?.weaponSetSlotIds ?? [{}, {}, {}],
    jewelSocketItemIds: xmlMeta?.jewelSocketItemIds ?? {},
    weaponSetNodes: meta?.weaponSetNodes ?? [[], [], []],
    activeWeaponSet: meta?.activeWeaponSet ?? 1,
  };
  return { result, title, nextStage };
}
