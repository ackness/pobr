import { coverageCounts, coverageEntries } from "../../engine/coverage";
import type { CatalogIndex } from "../../engine/catalog";
import { decodeEquipment, findItemBase, parseEquipmentText, parseJewelText } from "../../engine/equipment";
import { formatSocketLabelById } from "../../engine/jewelRadius";
import { detectModLocale, type ParsedItemMeta, type ParsedSkillGroup } from "../../engine/pobXmlMeta";
import { assignBasesToPaperSlots, detectEnemyTier, matchesSlotPacket, PAPER_SLOTS, type EnemyTierId, type PaperSlotId } from "../../engine/presets";
import { isReward } from "../../engine/questRewards";
import type { RouteTarget } from "../../engine/routes";
import type { BuildSpec, EngineAdapter, EvalReport, ImportSummary, LineDecode, MetricId, UnsupportedEntry } from "../../engine/types";
import type { Locale } from "../../i18n/types";
import { variableIsSet } from "../../lib/scenarioFields";

export type ReviewProvenance = "verified" | "inferred";
export type CnModDiagnosisCategory = "translation" | "parsing" | "unsupported_mechanic";
export type PanelExplanationBucket = "aligned" | "missing_data" | "different_assumptions" | "unexplained_difference";

const CJK_RE = /[\u4e00-\u9fff]/;

const WEGAME_INV_TO_PAPER: Record<string, PaperSlotId> = {
  Weapon: "weapon1", Weapon2: "weapon1", Weapon3: "weapon1",
  Offhand: "weapon2", Offhand2: "weapon2", Offhand3: "weapon2",
  Helm: "helmet", BodyArmour: "bodyarmour", Gloves: "gloves", Boots: "boots",
  Amulet: "amulet", Ring: "ring1", Ring2: "ring2", Ring3: "ring3",
  Belt: "belt", Flask: "flask1",
  IncursionArmLeft: "arm1", IncursionArmRight: "arm2", IncursionLegLeft: "leg1", IncursionLegRight: "leg2",
};

export const PARSE_REASONS = new Set([
  "unmatched_item_line", "ambiguous_item_line", "unresolved_item_lines",
  "unknown_base_item", "ambiguous_base_item", "unknown_skill",
]);

function formatSocketLabel(
  socketId: number,
  catalog: CatalogIndex | null,
  localizePassive: (id: number) => string,
  formatSocketNear?: (notableName: string) => string,
): string {
  return formatSocketLabelById(socketId, catalog?.raw.passives, catalog?.passiveById, localizePassive, formatSocketNear);
}

export interface WeGameImportCheckInput {
  sourceRealm?: string;
  importSummary?: ImportSummary | null;
  build?: Pick<BuildSpec, "packets" | "import_unsupported">;
  vaultItems?: readonly Pick<ParsedItemMeta, "id" | "diagnosticPrefix">[];
}

export function isWeGameImportStage(input: WeGameImportCheckInput): boolean {
  return (
    input.sourceRealm === "cn" ||
    Boolean(input.build?.packets?.some((p) => p.instance_id.startsWith("wg_"))) ||
    Boolean(input.build?.import_unsupported?.some((u) => u.instance_id.startsWith("wg_"))) ||
    Boolean(input.vaultItems?.some((item) => item.id.startsWith("wg_") || item.diagnosticPrefix?.startsWith("wg_")))
  );
}

export interface WeGameJewelBinding {
  socketId: number;
  label: string;
  jewelTitle: string;
  itemId?: string;
  packetCount: number;
  route: RouteTarget;
}

export interface WeGameSkillChoice {
  groupId: string;
  skillId: string;
  level: number;
  quality: number;
  supportCount: number;
  active: boolean;
}

export interface WeGameReviewSummary {
  verified: {
    provenance: "verified";
    mainSkillId: string | null;
    mainSkillLevel: number;
    effectiveSkillLevel: number | null;
    mainSkillQuality: number;
    mainSkillProvenance: ReviewProvenance;
    supportCount: number;
    activeGroupId: string | null;
    skillChoices: WeGameSkillChoice[];
    activeWeaponSet: 1 | 2 | 3;
    weaponSetHasItems: [boolean, boolean, boolean];
    weaponSetProvenance: ReviewProvenance;
    jewelBindings: WeGameJewelBinding[];
    gearCount: number;
    passiveCount: number;
  };
  inferred: {
    provenance: "inferred";
    enemyTier: EnemyTierId | "custom";
    enemyResists: readonly number[];
    activeConditions: readonly string[];
    activeVarCount: number;
    hasActiveMark: boolean;
    hasCharmEvent: boolean;
    configRoute: RouteTarget;
  };
}

export interface BuildWeGameReviewInput {
  build: BuildSpec;
  evalReport?: EvalReport | null;
  catalog: CatalogIndex | null;
  skillGroups: readonly ParsedSkillGroup[];
  activeSkillGroupId: string | null;
  activeWeaponSet: 1 | 2 | 3;
  weaponSetSlotIds?: readonly [{ weapon1?: string; weapon2?: string }, { weapon1?: string; weapon2?: string }, { weapon1?: string; weapon2?: string }];
  jewelSocketItemIds: Record<number, string>;
  vaultItems: readonly ParsedItemMeta[];
  localizePassive: (id: number) => string;
  formatSocketNear?: (notableName: string) => string;
}

export function buildWeGameReviewSummary(input: BuildWeGameReviewInput): WeGameReviewSummary {
  const {
    build, evalReport, catalog, skillGroups, activeSkillGroupId,
    activeWeaponSet, weaponSetSlotIds, jewelSocketItemIds, vaultItems,
    localizePassive, formatSocketNear,
  } = input;

  const vaultById = new Map(vaultItems.map((item) => [item.id, item]));
  const skillChoices: WeGameSkillChoice[] = [];
  for (const group of skillGroups) {
    if (!group.enabled) continue;
    const activeGems = group.gems.filter((g) => !g.isSupport && g.enabled);
    const chosen = activeGems[Math.max(0, group.mainActiveSkill - 1)] ?? activeGems[0];
    if (!chosen) continue;
    skillChoices.push({
      groupId: group.id,
      skillId: chosen.skillId,
      level: chosen.level,
      quality: chosen.quality,
      supportCount: group.gems.filter((g) => g.isSupport && g.enabled).length,
      active: group.id === activeSkillGroupId,
    });
  }

  const activeChoice = skillChoices.find((c) => c.active);
  const socketIds = new Set<number>();
  for (const key of Object.keys(jewelSocketItemIds)) {
    const id = Number(key);
    if (Number.isInteger(id)) socketIds.add(id);
  }
  for (const [id] of build.socketed_jewels ?? []) socketIds.add(id);
  for (const [id] of build.socketed_jewel_anoints ?? []) socketIds.add(id);
  for (const [id] of build.radius_jewel_grants ?? []) socketIds.add(id);

  const jewelBindings: WeGameJewelBinding[] = [...socketIds]
    .sort((a, b) => a - b)
    .map((socketId) => {
      const itemId = jewelSocketItemIds[socketId];
      const item = itemId ? vaultById.get(itemId) : undefined;
      return {
        socketId,
        label: formatSocketLabel(socketId, catalog, localizePassive, formatSocketNear),
        jewelTitle: item?.title || item?.baseName || `#${socketId}`,
        itemId,
        packetCount: build.socketed_jewels?.find(([id]) => id === socketId)?.[1].length ?? 0,
        route: { route: "tree", params: { socket: socketId } },
      };
    });

  const weaponSetHasItems: [boolean, boolean, boolean] = [
    Boolean(weaponSetSlotIds?.[0]?.weapon1 || weaponSetSlotIds?.[0]?.weapon2),
    Boolean(weaponSetSlotIds?.[1]?.weapon1 || weaponSetSlotIds?.[1]?.weapon2),
    Boolean(weaponSetSlotIds?.[2]?.weapon1 || weaponSetSlotIds?.[2]?.weapon2),
  ];
  const populatedWeaponSetCount = weaponSetHasItems.filter(Boolean).length;
  const mainSkillId = build.skill_level?.[0] ?? activeChoice?.skillId ?? null;
  const mainSkillLevel = build.skill_level?.[1] ?? activeChoice?.level ?? 1;
  const effectiveSkillLevel =
    mainSkillId && evalReport?.skill_level?.[0] === mainSkillId
      ? evalReport.skill_level[1]
      : null;

  const sc = build.scenario;
  return {
    verified: {
      provenance: "verified",
      mainSkillId,
      mainSkillLevel,
      effectiveSkillLevel,
      mainSkillQuality: build.skill_quality ?? activeChoice?.quality ?? 0,
      // WeGame shares do not mark an active main skill or active weapon set (`wegame.rs`),
      // so multi-choice imports are heuristically inferred and tagged for player confirmation.
      mainSkillProvenance: skillChoices.length > 1 ? "inferred" : "verified",
      supportCount: (evalReport?.linked_supports ?? build.linked_supports ?? []).length + (build.supports?.length ?? 0),
      activeGroupId: activeSkillGroupId,
      skillChoices,
      activeWeaponSet,
      weaponSetHasItems,
      weaponSetProvenance: populatedWeaponSetCount > 1 ? "inferred" : "verified",
      jewelBindings,
      gearCount: build.equipped_bases?.length ?? 0,
      passiveCount: build.allocated_passives?.filter((id) => !isReward(id)).length ?? 0,
    },
    inferred: {
      provenance: "inferred",
      enemyTier: detectEnemyTier(sc),
      enemyResists: sc?.enemy_resists ?? [0, 0, 0, 0, 0],
      activeConditions: sc?.conditions ?? [],
      activeVarCount: Object.entries(sc?.vars ?? {}).filter(([k, v]) => variableIsSet(k, v)).length,
      hasActiveMark: Boolean(sc?.active_mark),
      hasCharmEvent: Boolean(sc?.charm_event),
      configRoute: { route: "config", params: {} },
    },
  };
}

export interface UnresolvedCnModEntry {
  key: string;
  instanceId: string;
  statId: string;
  value?: number;
  reason: string;
  category: CnModDiagnosisCategory;
  rawLine: string;
  slot?: PaperSlotId;
  jewelSocketId?: number;
  jewelSocketLabel?: string;
  jewelTitle?: string;
  ownerLabel: string;
  route: RouteTarget;
}

export function classifyCnModIssue(entry: Pick<UnsupportedEntry, "stat_id" | "reason">, rawLine = entry.stat_id): CnModDiagnosisCategory {
  const { reason } = entry;
  if (reason === "unmatched_item_line" || reason === "ambiguous_item_line" || reason === "unknown_base_item" || reason === "unknown_skill") {
    return CJK_RE.test(rawLine) ? "translation" : "parsing";
  }
  return PARSE_REASONS.has(reason) ? "parsing" : "unsupported_mechanic";
}

function slotOwner(slot: PaperSlotId, item?: ParsedItemMeta) {
  return {
    slot,
    item,
    ownerLabel: item?.title || slot,
    route: { route: "items" as const, params: { slot, tab: "details" as const } },
  };
}

function resolveEntryOwner(
  instanceId: string,
  slotItemIds: Partial<Record<PaperSlotId, string>>,
  jewelSocketItemIds: Record<number, string>,
  vaultById: ReadonlyMap<string, ParsedItemMeta>,
  catalog: CatalogIndex | null,
  localizePassive: (id: number) => string,
  formatSocketNear?: (notableName: string) => string,
): {
  slot?: PaperSlotId;
  jewelSocketId?: number;
  jewelSocketLabel?: string;
  jewelTitle?: string;
  item?: ParsedItemMeta;
  ownerLabel: string;
  route: RouteTarget;
} {
  const directSlot = PAPER_SLOTS.find(({ id }) => matchesSlotPacket(instanceId, id, slotItemIds[id]));
  if (directSlot) {
    return slotOwner(directSlot.id, slotItemIds[directSlot.id] ? vaultById.get(slotItemIds[directSlot.id]!) : undefined);
  }

  const wgItem = /^(?:wg_item|wg_base|wg_spirit):(\d+):([^:]+)/.exec(instanceId);
  if (wgItem) {
    const eqId = `wg_eq_${Number(wgItem[1]) + 1}`;
    const mappedSlot = PAPER_SLOTS.find(({ id }) => slotItemIds[id] === eqId)?.id ?? WEGAME_INV_TO_PAPER[wgItem[2]!];
    const item = vaultById.get(eqId);
    return mappedSlot
      ? slotOwner(mappedSlot, item)
      : { item, ownerLabel: item?.title || wgItem[2]!, route: { route: "items", params: {} } };
  }

  const wgGearJewel = /^wg_gear_jewel:(\d+):(\d+)/.exec(instanceId);
  if (wgGearJewel) {
    const eqId = `wg_eq_${Number(wgGearJewel[1]) + 1}`;
    const mappedSlot = PAPER_SLOTS.find(({ id }) => slotItemIds[id] === eqId)?.id;
    const item = vaultById.get(eqId);
    return mappedSlot
      ? slotOwner(mappedSlot, item)
      : { item, ownerLabel: item?.title || instanceId, route: { route: "items", params: {} } };
  }

  const treeJewel = /^(?:wg_tree_jewel|socket_jewel(?:_\w+)?):(\d+)/.exec(instanceId);
  let matchedSocket = treeJewel ? Number(treeJewel[1]) : undefined;
  if (matchedSocket === undefined) {
    for (const [node, itemId] of Object.entries(jewelSocketItemIds)) {
      const item = vaultById.get(itemId);
      if (instanceId.startsWith(`import_item_${itemId}_`) || (item?.diagnosticPrefix && instanceId.startsWith(item.diagnosticPrefix))) {
        matchedSocket = Number(node);
        break;
      }
    }
  }
  if (matchedSocket !== undefined) {
    const item = jewelSocketItemIds[matchedSocket] ? vaultById.get(jewelSocketItemIds[matchedSocket]!) : undefined;
    const label = formatSocketLabel(matchedSocket, catalog, localizePassive, formatSocketNear);
    return {
      jewelSocketId: matchedSocket,
      jewelSocketLabel: label,
      jewelTitle: item?.title || undefined,
      item,
      ownerLabel: item?.title ? `${label} · ${item.title}` : label,
      route: { route: "tree", params: { socket: matchedSocket } },
    };
  }
  return { ownerLabel: instanceId, route: { route: "calcs", params: { tab: "coverage" } } };
}

function isRelevantCnDiagnostic(entry: UnsupportedEntry): boolean {
  return PARSE_REASONS.has(entry.reason) || /^(?:wg_|ui_slot:|import_item_|socket_jewel)/.test(entry.instance_id);
}

export function collectUnresolvedCnMods(input: {
  build: BuildSpec;
  evalReport?: Pick<EvalReport, "coverage_gate"> | null;
  slotItemIds: Partial<Record<PaperSlotId, string>>;
  jewelSocketItemIds: Record<number, string>;
  vaultItems: readonly ParsedItemMeta[];
  catalog: CatalogIndex | null;
  localizePassive: (id: number) => string;
  formatSocketNear?: (notableName: string) => string;
}): UnresolvedCnModEntry[] {
  const { build, evalReport, slotItemIds, jewelSocketItemIds, vaultItems, catalog, localizePassive, formatSocketNear } = input;
  const vaultById = new Map(vaultItems.map((item) => [item.id, item]));
  const rawEntries = [...(build.import_unsupported ?? []), ...(evalReport?.coverage_gate?.unsupported ?? [])];

  const seen = new Set<string>();
  const results: UnresolvedCnModEntry[] = [];
  const push = (
    instanceId: string,
    statId: string,
    reason: string,
    value?: number,
    fallbackRaw?: string,
  ) => {
    const key = `${instanceId}|${statId}|${reason}`;
    if (seen.has(key)) return;
    seen.add(key);
    const owner = resolveEntryOwner(instanceId, slotItemIds, jewelSocketItemIds, vaultById, catalog, localizePassive, formatSocketNear);
    const rawLine = statId === "item_lines" && owner.item?.explicits.length ? owner.item.explicits.join(" / ") : (fallbackRaw ?? statId);
    results.push({
      key, instanceId, statId, value, reason, rawLine,
      category: classifyCnModIssue({ stat_id: statId, reason }, rawLine),
      slot: owner.slot,
      jewelSocketId: owner.jewelSocketId,
      jewelSocketLabel: owner.jewelSocketLabel,
      jewelTitle: owner.jewelTitle,
      ownerLabel: owner.ownerLabel,
      route: owner.route,
    });
  };

  for (const entry of rawEntries) if (isRelevantCnDiagnostic(entry)) push(entry.instance_id, entry.stat_id, entry.reason, entry.value);
  for (const ambiguousId of evalReport?.coverage_gate?.ambiguous ?? []) push(ambiguousId, "ambiguous", "ambiguous_item_line", undefined, ambiguousId);
  return results;
}

export interface LocalRecheckTargetResult {
  key: string;
  label: string;
  slot?: PaperSlotId;
  jewelSocketId?: number;
  totalLines: number;
  resolvedCount: number;
  unmatchedLines: string[];
  ambiguousLines: string[];
}

export interface LocalRecheckSummary {
  checkedCount: number;
  totalResolved: number;
  totalRemaining: number;
  results: LocalRecheckTargetResult[];
}

function summarizeLines(lines: readonly LineDecode[]) {
  let resolvedCount = 0;
  const unmatchedLines: string[] = [];
  const ambiguousLines: string[] = [];
  for (const line of lines) {
    if (line.status === "resolved") resolvedCount += 1;
    else if (line.status === "unmatched") unmatchedLines.push(line.raw_line);
    else ambiguousLines.push(line.raw_line);
  }
  return { totalLines: lines.length, resolvedCount, unmatchedLines, ambiguousLines };
}

export async function recheckUnresolvedItemsLocally(input: {
  build: BuildSpec;
  catalog: CatalogIndex | null;
  decodeItemText: NonNullable<EngineAdapter["decodeItemText"]>;
  localizeBase: (id: string) => string;
  localizePassive: (id: number) => string;
  slotItemIds: Partial<Record<PaperSlotId, string>>;
  slotItemTexts: Record<string, string>;
  jewelSocketItemIds: Record<number, string>;
  vaultItems: readonly ParsedItemMeta[];
  unresolvedEntries: readonly UnresolvedCnModEntry[];
  locale: Locale;
  signal?: AbortSignal;
}): Promise<LocalRecheckSummary> {
  const {
    build, catalog, decodeItemText, localizeBase, localizePassive,
    slotItemIds, slotItemTexts, jewelSocketItemIds, vaultItems,
    unresolvedEntries, locale, signal,
  } = input;
  signal?.throwIfAborted();

  const vaultById = new Map(vaultItems.map((item) => [item.id, item]));
  const boundBases = assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById, { slotItemIds, slotItemTexts });
  const targetSlots = new Set<PaperSlotId>();
  const targetSockets = new Set<number>();

  for (const entry of unresolvedEntries) {
    if (entry.slot) targetSlots.add(entry.slot);
    if (entry.jewelSocketId !== undefined) targetSockets.add(entry.jewelSocketId);
  }
  if (targetSlots.size === 0 && targetSockets.size === 0) {
    for (const slot of PAPER_SLOTS) {
      if (slotItemTexts[slot.id] || slotItemIds[slot.id]) targetSlots.add(slot.id);
    }
    for (const key of Object.keys(jewelSocketItemIds)) {
      const id = Number(key);
      if (Number.isInteger(id)) targetSockets.add(id);
    }
  }

  const results: LocalRecheckTargetResult[] = [];
  for (const slot of targetSlots) {
    signal?.throwIfAborted();
    const itemId = slotItemIds[slot];
    const vaultItem = itemId ? vaultById.get(itemId) : undefined;
    const rawText = slotItemTexts[slot] || vaultItem?.rawText || "";
    if (!rawText.trim()) continue;
    const item = vaultItem ?? parseEquipmentText(itemId ?? `recheck_${slot}`, rawText);
    const baseId = boundBases.get(slot)?.baseId ?? item.baseTypeId ?? findItemBase(item, catalog, localizeBase)?.id ?? null;
    const decoded = await decodeEquipment({ catalog, decodeItemText, build }, slot, item, baseId, locale, signal);
    signal?.throwIfAborted();
    results.push({ key: `slot:${slot}`, label: item.title || slot, slot, ...summarizeLines(decoded.lines) });
  }

  for (const socketId of targetSockets) {
    signal?.throwIfAborted();
    const vaultItem = jewelSocketItemIds[socketId] ? vaultById.get(jewelSocketItemIds[socketId]!) : undefined;
    if (!vaultItem?.rawText.trim()) continue;
    const parsed = parseJewelText(vaultItem.id, vaultItem.rawText);
    const text = [...parsed.implicits, ...parsed.explicits].join("\n").trim();
    if (!text) continue;
    const lines = await decodeItemText(text, detectModLocale(text, locale), "jewel", signal);
    signal?.throwIfAborted();
    const label = formatSocketLabel(socketId, catalog, localizePassive);
    results.push({
      key: `jewel:${socketId}`,
      label: vaultItem.title ? `${label} · ${vaultItem.title}` : label,
      jewelSocketId: socketId,
      ...summarizeLines(lines),
    });
  }

  const totalResolved = results.reduce((sum, r) => sum + r.resolvedCount, 0);
  const totalRemaining = results.reduce((sum, r) => sum + r.unmatchedLines.length + r.ambiguousLines.length, 0);
  return { checkedCount: results.length, totalResolved, totalRemaining, results };
}

/* ── Read-only WeGame Panel Comparison Checker ── */

export type PanelMetricKey =
  | "combined_dps" | "main_hand_avg_hit" | "combined_aps" | "crit_chance"
  | "max_life" | "max_es" | "max_mana" | "armour" | "evasion"
  | "fire_res" | "cold_res" | "lightning_res" | "chaos_res";

export interface PanelMetricDef {
  id: PanelMetricKey;
  group: "offence" | "defence";
  unit: "number" | "decimal" | "percent";
  /** Converts core metric unit into in-game panel display unit (e.g. crit_chance 0..1 -> %). */
  coreScale: number;
  absTolerance: number;
  pctTolerance: number;
}

export const PANEL_METRIC_DEFS: readonly PanelMetricDef[] = [
  { id: "combined_dps", group: "offence", unit: "number", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "main_hand_avg_hit", group: "offence", unit: "number", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "combined_aps", group: "offence", unit: "decimal", coreScale: 1, absTolerance: 0.02, pctTolerance: 2 },
  { id: "crit_chance", group: "offence", unit: "percent", coreScale: 100, absTolerance: 1, pctTolerance: 2 },
  { id: "max_life", group: "defence", unit: "number", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "max_es", group: "defence", unit: "number", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "max_mana", group: "defence", unit: "number", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "armour", group: "defence", unit: "number", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "evasion", group: "defence", unit: "number", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "fire_res", group: "defence", unit: "percent", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "cold_res", group: "defence", unit: "percent", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "lightning_res", group: "defence", unit: "percent", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
  { id: "chaos_res", group: "defence", unit: "percent", coreScale: 1, absTolerance: 1, pctTolerance: 2 },
];

export type PanelObservedInputs = Partial<Record<PanelMetricKey, string | number>>;

export interface PanelComparisonRow {
  metric: PanelMetricKey;
  unit: PanelMetricDef["unit"];
  observed: number;
  pobr: number | null;
  delta: number | null;
  deltaPct: number | null;
  bucket: PanelExplanationBucket;
  missingCount: number;
  assumptionReasons: Array<"enemy_tier" | "enemy_resists" | "conditions" | "res_penalty" | "buffs">;
  activeConditionAndVarCount: number;
}

function parseObservedNumber(raw: string | number | undefined): number | null {
  if (raw === undefined) return null;
  if (typeof raw === "number") return Number.isFinite(raw) ? raw : null;
  const cleaned = raw.trim().replace(/[,%\s]/g, "");
  if (!cleaned) return null;
  const parsed = Number(cleaned);
  return Number.isFinite(parsed) ? parsed : null;
}

function collectAssumptionReasons(def: PanelMetricDef, build: BuildSpec): PanelComparisonRow["assumptionReasons"] {
  const sc = build.scenario;
  const reasons: PanelComparisonRow["assumptionReasons"] = [];
  const hasCondsOrVars =
    (sc?.conditions?.length ?? 0) > 0 ||
    Object.entries(sc?.vars ?? {}).some(([k, v]) => variableIsSet(k, v));
  const hasBuffsOrMark = Boolean(sc?.active_mark || sc?.charm_event || build.active_buffs?.length);

  if (def.group === "offence") {
    if (detectEnemyTier(sc) !== "mapping") reasons.push("enemy_tier");
    if (sc?.enemy_resists?.some((r) => r !== 0)) reasons.push("enemy_resists");
  } else if (def.id.endsWith("_res") && typeof sc?.base_resistance_penalty === "number" && sc.base_resistance_penalty !== 0) {
    reasons.push("res_penalty");
  }
  if (hasCondsOrVars) reasons.push("conditions");
  if (hasBuffsOrMark) reasons.push("buffs");
  return reasons;
}

export function compareWeGamePanel(input: {
  observed: PanelObservedInputs;
  build: BuildSpec;
  evalReport?: Pick<EvalReport, "metrics" | "complete" | "coverage_gate"> | null;
}): PanelComparisonRow[] {
  const { observed, build, evalReport } = input;
  const metrics = evalReport?.metrics ?? ({} as Partial<Record<MetricId, number>>);
  const missingCount = Math.max(
    coverageCounts(evalReport?.coverage_gate).unsupported,
    build.import_unsupported?.length ?? 0,
    coverageEntries(evalReport?.coverage_gate).filter((e) => e.bucket === "unsupported").length,
  );
  const hasMissingCoverage = missingCount > 0 || evalReport?.complete === false;

  const activeConditionAndVarCount =
    (build.scenario?.conditions?.length ?? 0) +
    Object.entries(build.scenario?.vars ?? {}).filter(([k, v]) => variableIsSet(k, v)).length;

  const rows: PanelComparisonRow[] = [];
  for (const def of PANEL_METRIC_DEFS) {
    const obs = parseObservedNumber(observed[def.id]);
    if (obs === null) continue;
    const rawPobr = metrics[def.id];
    const pobr = typeof rawPobr === "number" && Number.isFinite(rawPobr) ? rawPobr * def.coreScale : null;
    const assumptionReasons = collectAssumptionReasons(def, build);
    if (pobr === null) {
      rows.push({ metric: def.id, unit: def.unit, observed: obs, pobr: null, delta: null, deltaPct: null, bucket: "missing_data", missingCount, assumptionReasons, activeConditionAndVarCount });
      continue;
    }
    const delta = pobr - obs;
    const deltaPct = Math.abs(obs) > 1e-6 ? (delta / Math.abs(obs)) * 100 : Math.abs(pobr) <= 1e-6 ? 0 : null;
    const isAligned = Math.abs(delta) <= def.absTolerance || (deltaPct !== null && Math.abs(deltaPct) <= def.pctTolerance);
    const bucket: PanelExplanationBucket = isAligned
      ? "aligned"
      : hasMissingCoverage
        ? "missing_data"
        : assumptionReasons.length > 0
          ? "different_assumptions"
          : "unexplained_difference";
    rows.push({ metric: def.id, unit: def.unit, observed: obs, pobr, delta, deltaPct, bucket, missingCount, assumptionReasons, activeConditionAndVarCount });
  }
  return rows;
}
