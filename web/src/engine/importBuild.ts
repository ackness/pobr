import { MAX_BUILD_BYTES, parseBuildFile, pobStageMetadata, type PlannerImport } from "./buildExchange";
import { loadChineseNames, type CatalogIndex, type LocaleNameMaps } from "./catalog";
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
import { ENEMY_TIER_SCENARIOS } from "./buildEdits";

export async function importStage(
  input: string | File,
  adapter: EngineAdapter,
  catalog: CatalogIndex | null,
  localeNames: LocaleNameMaps,
  localizeAscendancy: (id: string, fallback: string) => string,
  stageName: string,
  messages?: { fileTooLarge?: string; wasmRequired?: string },
) {
  const size = typeof input === "string" ? new Blob([input]).size : input.size;
  if (size > MAX_BUILD_BYTES) throw new Error(messages?.fileTooLarge ?? "Build file exceeds maximum size");
  const trimmed = (typeof input === "string" ? input : await input.text()).trim();
  const filename = typeof input === "string" ? "" : input.name;
  let wegameBundle: WeGameBundle | null = parseWeGameJsonBundle(trimmed);
  if (!wegameBundle && (/\.(?:json|build)$/i.test(filename) || trimmed.startsWith("{"))) {
    const native = parseBuildFile(trimmed, filename);
    if (native) {
      await adapter.eval(native, []);
      const title = filename.replace(/\.json$/i, "") || native.class_name || stageName;
      return { result: null, title, nextStage: createBlankStage(native, stageName) };
    }
  }
  let result: ImportedBuild;
  let display: ParsedBuildMeta | null = null;
  let planner: PlannerImport["meta"] | undefined;

  if (!wegameBundle && isWeGameShareUrl(trimmed)) {
    wegameBundle = await fetchWeGameShare(trimmed);
  }

  if (wegameBundle) {
    if (!adapter.importWeGameJson) {
      throw new Error(messages?.wasmRequired ?? "WeGame import requires the WASM engine adapter");
    }
    const rawJson = JSON.stringify(wegameBundle);
    result = await adapter.importWeGameJson(rawJson);
    const zhCnMap = localeNames["zh-CN"].base_items ? localeNames["zh-CN"] : await loadChineseNames();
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
    display = parseWeGameMetadata(wegameBundle, catalog, result.summary, zhNameToSkillId);
  } else if (trimmed.startsWith("{")) {
    if (!adapter.importPlannerFile) {
      throw new Error(messages?.wasmRequired ?? "Planner .build import requires the WASM engine adapter");
    }
    const imported = await adapter.importPlannerFile(trimmed);
    result = imported;
    planner = imported.meta;
  } else {
    const code = isBuildShortLink(trimmed) ? await fetchShortLinkCode(trimmed) : trimmed;
    const imported = await adapter.importBuildCode(code);
    result = imported;
    display = pobStageMetadata(imported);
  }

  const ascName = display?.ascendancyName || result.summary.ascendancy_name || "";
  const clsName = display?.className || result.summary.class_name || "";
  const title =
    planner?.name ||
    localizeAscendancy(ascName || clsName, ascName || clsName) ||
    result.summary.main_skill ||
    `BD Lv.${result.summary.level}`;

  const meta = planner ?? display;
  const groups = meta?.skillGroups ?? [];
  const activeGroupId = groups[(meta?.mainSocketGroup ?? 1) - 1]?.id ?? null;

  const stage = createBlankStage(result.build, stageName);
  // Web starts with a Boss encounter for missing inputs. Keep native scenarios verbatim.
  if (!display?.hasNativeInputs) {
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
    ascendancyName: ascName,
    notes: meta?.notes ?? "",
    plannerSource: planner?.plannerSource,
    importSummary: result.summary,
    skillGroups: groups,
    activeSkillGroupId: activeGroupId,
    vaultItems: display?.items ?? [],
    slotItemIds: display?.slotItemIds ?? {},
    weaponSetSlotIds: display?.weaponSetSlotIds ?? [{}, {}, {}],
    jewelSocketItemIds: display?.jewelSocketItemIds ?? {},
    weaponSetNodes: meta?.weaponSetNodes ?? [[], [], []],
    activeWeaponSet: meta?.activeWeaponSet ?? 1,
  };
  return { result, title, nextStage };
}
