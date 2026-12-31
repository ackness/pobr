import {
  fitsSlot,
  occupiedSlots,
  type Impact,
} from "../../engine/equipment";
import { cleanPoeMarkup } from "../../engine/format";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import {
  heroDamageMetric,
  isSquireSlot,
  PAPER_SLOT_MAP,
  PAPER_SLOTS,
  type PaperSlotId,
  type PaperSlotMeta,
} from "../../engine/presets";
import {
  classifyJewelFamily,
  detectJewelRadiusSize,
  nearestNotableForSocket,
} from "../../engine/jewelRadius";
import type { Candidate } from "../../engine/trade";
import type { UiBaseItem, UiPassiveNode } from "../../engine/types";
import {
  ALL_RESIST_METRICS,
  ATTR_KEYS,
  DEFICIT_KEYS,
  ELE_RESIST_METRICS,
  RESIST_TRADE_STAT_IDS,
  type AttrKey,
  type DeficitKey,
  type EquippedModOption,
  type ResistMetric,
} from "./tradeCatalog";
import type { TranslationKey } from "../../i18n";

export * from "./tradeCatalog";

export interface CharacterGoals {
  fire_res: number;
  cold_res: number;
  lightning_res: number;
  chaos_res: number;
  str: number;
  dex: number;
  int: number;
}

export const DEFAULT_CHARACTER_GOALS: CharacterGoals = {
  fire_res: 75,
  cold_res: 75,
  lightning_res: 75,
  chaos_res: 0,
  str: 0,
  dex: 0,
  int: 0,
};

export type DeficitMetrics = Partial<Record<DeficitKey, number>>;

export interface SlotDeficitItem {
  key: DeficitKey;
  isResist: boolean;
  currentValue?: number;
  withoutSlotValue?: number;
  slotContribution?: number;
  goal: number;
  /** Required minimum on this single item to keep character at `goal`. Never falls back to raw `goal` when unknown. */
  deficit: number;
  known: boolean;
  tradeStatId?: string;
  localOnly: boolean;
}

/**
 * Computes single-item minimum deficits needed to stay at character-wide `goals`
 * when the target slot is unequipped. Character-wide goals stay strictly separate
 * from item-level minimums: unknown metrics produce `deficit: 0, known: false`.
 */
export function computeSlotDeficits(
  baseline: DeficitMetrics,
  withoutSlot: DeficitMetrics,
  goals: CharacterGoals,
): SlotDeficitItem[] {
  return DEFICIT_KEYS.map((key) => {
    const isResist = key.endsWith("_res");
    const goal = Number.isFinite(goals[key]) ? goals[key] : 0;
    const without = withoutSlot[key];
    const current = baseline[key];
    const known = typeof without === "number" && Number.isFinite(without);
    const deficit = known ? Math.max(0, Math.ceil(goal - without)) : 0;
    const slotContribution =
      known && typeof current === "number" && Number.isFinite(current)
        ? current - without
        : undefined;
    const tradeStatId = isResist ? RESIST_TRADE_STAT_IDS[key as ResistMetric] : undefined;
    return {
      key,
      isResist,
      currentValue: typeof current === "number" && Number.isFinite(current) ? current : undefined,
      withoutSlotValue: known ? without : undefined,
      slotContribution,
      goal,
      deficit,
      known,
      tradeStatId,
      localOnly: !tradeStatId,
    };
  });
}

export interface CustomStatFilterRow {
  uid: string;
  statId: string;
  min: string;
  label?: string;
  group?: string;
  isLocal?: boolean;
}

export interface DeficitOverride {
  enabled: boolean;
  min: string;
}

export type TriStateFilter = "any" | "yes" | "no";
export type JewelFamilyFilter = "" | "ruby" | "emerald" | "sapphire" | "time_lost" | "timeless";
export type JewelRadiusFilter = "" | "Small" | "Medium" | "Large" | "VeryLarge" | "Massive";
export type CategoryFilterGroup = "weapon" | "armour" | "jewel" | "other";

export interface CategoryFilters {
  minPdps: string;
  minEdps: string;
  minAps: string;
  minArmour: string;
  minEvasion: string;
  minEs: string;
  minRuneSockets: string;
  jewelFamily: JewelFamilyFilter;
  jewelRadius: JewelRadiusFilter;
  corrupted: TriStateFilter;
  fractured: TriStateFilter;
  desecrated: TriStateFilter;
  minItemLevel: string;
}

export const EMPTY_CATEGORY_FILTERS: CategoryFilters = {
  minPdps: "",
  minEdps: "",
  minAps: "",
  minArmour: "",
  minEvasion: "",
  minEs: "",
  minRuneSockets: "",
  jewelFamily: "",
  jewelRadius: "",
  corrupted: "any",
  fractured: "any",
  desecrated: "any",
  minItemLevel: "",
};

export const CATEGORY_FILTER_LABEL_KEYS: Record<keyof CategoryFilters, TranslationKey> = {
  minPdps: "tradePage.filterPdps",
  minEdps: "tradePage.filterEdps",
  minAps: "tradePage.filterAps",
  minArmour: "tradePage.filterArmour",
  minEvasion: "tradePage.filterEvasion",
  minEs: "tradePage.filterEs",
  minRuneSockets: "tradePage.filterRuneSockets",
  jewelFamily: "tradePage.filterJewelFamily",
  jewelRadius: "tradePage.filterJewelRadius",
  corrupted: "tradePage.filterCorrupted",
  fractured: "tradePage.filterFractured",
  desecrated: "tradePage.filterDesecrated",
  minItemLevel: "tradePage.filterMinIlvl",
};

export interface LocalFilterCondition {
  id: string;
  label: string;
  kind: "deficit" | "equipped_mod" | "jewel_family" | "jewel_radius";
  minValue?: number;
  attrKey?: AttrKey;
  rawText?: string;
  jewelFamily?: Exclude<JewelFamilyFilter, "">;
  jewelRadius?: Exclude<JewelRadiusFilter, "">;
}

const TRADE_STAT_ID_RE =
  /^(?:(?:explicit|implicit|enchant|rune|fractured|desecrated|crafted)\.(?:stat_\d{1,12}(?:\|\d{1,10})?|forgemarked\|\d{1,6})|pseudo\.pseudo_[a-z0-9_]{1,64}|skill\.[a-z0-9_]{1,64})$/;

export function isValidTradeStatId(id: string): boolean {
  return TRADE_STAT_ID_RE.test(id);
}

export function categoryFilterGroup(category: string): CategoryFilterGroup {
  if (category.startsWith("weapon.")) return "weapon";
  if (category.startsWith("armour.") && category !== "armour.quiver") return "armour";
  if (category === "jewel") return "jewel";
  return "other";
}

const VALID_TRI_STATES = new Set<TriStateFilter>(["any", "yes", "no"]);
const VALID_JEWEL_FAMILIES = new Set<JewelFamilyFilter>([
  "",
  "ruby",
  "emerald",
  "sapphire",
  "time_lost",
  "timeless",
]);
const VALID_JEWEL_RADII = new Set<JewelRadiusFilter>([
  "",
  "Small",
  "Medium",
  "Large",
  "VeryLarge",
  "Massive",
]);

function cleanNumString(raw: unknown): string {
  if (typeof raw !== "string") return "";
  const trimmed = raw.trim().slice(0, 16);
  if (!trimmed) return "";
  const num = Number(trimmed);
  return Number.isFinite(num) && num > 0 ? trimmed : "";
}

export function sanitizeCategoryFilters(raw: unknown): CategoryFilters {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return { ...EMPTY_CATEGORY_FILTERS };
  }
  const obj = raw as Record<string, unknown>;
  return {
    minPdps: cleanNumString(obj.minPdps),
    minEdps: cleanNumString(obj.minEdps),
    minAps: cleanNumString(obj.minAps),
    minArmour: cleanNumString(obj.minArmour),
    minEvasion: cleanNumString(obj.minEvasion),
    minEs: cleanNumString(obj.minEs),
    minRuneSockets: cleanNumString(obj.minRuneSockets),
    jewelFamily: VALID_JEWEL_FAMILIES.has(obj.jewelFamily as JewelFamilyFilter)
      ? (obj.jewelFamily as JewelFamilyFilter)
      : "",
    jewelRadius: VALID_JEWEL_RADII.has(obj.jewelRadius as JewelRadiusFilter)
      ? (obj.jewelRadius as JewelRadiusFilter)
      : "",
    corrupted: VALID_TRI_STATES.has(obj.corrupted as TriStateFilter)
      ? (obj.corrupted as TriStateFilter)
      : "any",
    fractured: VALID_TRI_STATES.has(obj.fractured as TriStateFilter)
      ? (obj.fractured as TriStateFilter)
      : "any",
    desecrated: VALID_TRI_STATES.has(obj.desecrated as TriStateFilter)
      ? (obj.desecrated as TriStateFilter)
      : "any",
    minItemLevel: cleanNumString(obj.minItemLevel),
  };
}

export interface ClearedCategoryFilter {
  field: keyof CategoryFilters;
  value: string;
}

/**
 * Clears category-specific filters incompatible with `nextCategory` and returns every cleared
 * filter explicitly so the UI can show a visible notice instead of silently dropping conditions.
 */
export function clearIncompatibleCategoryFilters(
  filters: CategoryFilters,
  nextCategory: string,
): { next: CategoryFilters; cleared: ClearedCategoryFilter[] } {
  const group = categoryFilterGroup(nextCategory);
  const next: CategoryFilters = { ...filters };
  const cleared: ClearedCategoryFilter[] = [];

  const dropIf = <K extends keyof CategoryFilters>(
    field: K,
    allowed: boolean,
    emptyValue: CategoryFilters[K],
  ) => {
    if (allowed) return;
    const current = next[field];
    if (current !== emptyValue && String(current).trim() !== "") {
      cleared.push({ field, value: String(current).trim() });
      next[field] = emptyValue;
    }
  };

  dropIf("minPdps", group === "weapon", "");
  dropIf("minEdps", group === "weapon", "");
  dropIf("minAps", group === "weapon", "");
  dropIf("minArmour", group === "armour", "");
  dropIf("minEvasion", group === "armour", "");
  dropIf("minEs", group === "armour", "");
  dropIf("minRuneSockets", group === "weapon" || group === "armour", "");
  dropIf("jewelFamily", group === "jewel", "");
  dropIf("jewelRadius", group === "jewel", "");

  return { next, cleared };
}

export interface CategoryRemoteBadge {
  field: keyof CategoryFilters;
  value: string;
}

export interface CategoryQueryPayload {
  equipment?: Record<string, { min: number }>;
  misc?: Record<string, { min: number } | boolean>;
  remoteBadges: CategoryRemoteBadge[];
  localConditions: LocalFilterCondition[];
}

function positiveNumber(raw: string, opts?: { integer?: boolean; max?: number }): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const n = Number(trimmed);
  if (!Number.isFinite(n) || n <= 0) return null;
  if (opts?.max !== undefined && n > opts.max) return null;
  return opts?.integer ? Math.floor(n) : n;
}

/**
 * Splits active category & item-state filters into proxy-verified remote `equipment`/`misc`
 * query sections and local sample-only conditions (e.g., jewel family & radius).
 */
export function buildCategoryQueryPayload(
  category: string,
  filters: CategoryFilters,
): CategoryQueryPayload {
  const group = categoryFilterGroup(category);
  const equipment: Record<string, { min: number }> = {};
  const misc: Record<string, { min: number } | boolean> = {};
  const remoteBadges: CategoryRemoteBadge[] = [];
  const localConditions: LocalFilterCondition[] = [];

  if (group === "weapon") {
    const pdps = positiveNumber(filters.minPdps, { max: 1e7 });
    if (pdps !== null) {
      equipment.pdps = { min: pdps };
      remoteBadges.push({ field: "minPdps", value: `≥ ${pdps}` });
    }
    const edps = positiveNumber(filters.minEdps, { max: 1e7 });
    if (edps !== null) {
      equipment.edps = { min: edps };
      remoteBadges.push({ field: "minEdps", value: `≥ ${edps}` });
    }
    const aps = positiveNumber(filters.minAps, { max: 100 });
    if (aps !== null) {
      equipment.aps = { min: aps };
      remoteBadges.push({ field: "minAps", value: `≥ ${aps}` });
    }
  } else if (group === "armour") {
    const ar = positiveNumber(filters.minArmour, { max: 1e7 });
    if (ar !== null) {
      equipment.ar = { min: ar };
      remoteBadges.push({ field: "minArmour", value: `≥ ${ar}` });
    }
    const ev = positiveNumber(filters.minEvasion, { max: 1e7 });
    if (ev !== null) {
      equipment.ev = { min: ev };
      remoteBadges.push({ field: "minEvasion", value: `≥ ${ev}` });
    }
    const es = positiveNumber(filters.minEs, { max: 1e7 });
    if (es !== null) {
      equipment.es = { min: es };
      remoteBadges.push({ field: "minEs", value: `≥ ${es}` });
    }
  }

  if (group === "weapon" || group === "armour") {
    const runes = positiveNumber(filters.minRuneSockets, { integer: true, max: 10 });
    if (runes !== null && runes >= 1) {
      equipment.rune_sockets = { min: runes };
      remoteBadges.push({ field: "minRuneSockets", value: `≥ ${runes}` });
    }
  }

  if (group === "jewel") {
    if (filters.jewelFamily) {
      localConditions.push({
        id: `cat:jewelFamily:${filters.jewelFamily}`,
        label: `Jewel: ${filters.jewelFamily}`,
        kind: "jewel_family",
        jewelFamily: filters.jewelFamily,
      });
    }
    if (filters.jewelRadius) {
      localConditions.push({
        id: `cat:jewelRadius:${filters.jewelRadius}`,
        label: `Radius: ${filters.jewelRadius}`,
        kind: "jewel_radius",
        jewelRadius: filters.jewelRadius,
      });
    }
  }

  const ilvl = positiveNumber(filters.minItemLevel, { integer: true, max: 1000 });
  if (ilvl !== null && ilvl >= 1) {
    misc.ilvl = { min: ilvl };
    remoteBadges.push({ field: "minItemLevel", value: `≥ ${ilvl}` });
  }
  if (filters.corrupted !== "any") {
    misc.corrupted = filters.corrupted === "yes";
    remoteBadges.push({ field: "corrupted", value: filters.corrupted });
  }
  if (filters.fractured !== "any") {
    misc.fractured_item = filters.fractured === "yes";
    remoteBadges.push({ field: "fractured", value: filters.fractured });
  }
  if (filters.desecrated !== "any") {
    misc.desecrated = filters.desecrated === "yes";
    remoteBadges.push({ field: "desecrated", value: filters.desecrated });
  }

  return {
    ...(Object.keys(equipment).length ? { equipment } : {}),
    ...(Object.keys(misc).length ? { misc } : {}),
    remoteBadges,
    localConditions,
  };
}

export function buildTradeQueryStats(
  deficits: readonly SlotDeficitItem[],
  deficitOverrides: Readonly<Record<string, DeficitOverride>>,
  customFilters: readonly CustomStatFilterRow[],
  keptMods: readonly EquippedModOption[],
): { apiStats: Array<{ id: string; min?: number }>; localConditions: LocalFilterCondition[] } {
  const byId = new Map<string, number | undefined>();
  const localConditions: LocalFilterCondition[] = [];

  const pushApi = (id: string, min?: number) => {
    if (!TRADE_STAT_ID_RE.test(id)) return;
    if (min === undefined) {
      if (!byId.has(id)) byId.set(id, undefined);
      return;
    }
    if (!Number.isFinite(min)) return;
    const prev = byId.get(id);
    byId.set(id, prev === undefined ? min : Math.max(prev, min));
  };

  for (const d of deficits) {
    const ov = deficitOverrides[d.key];
    const enabled = ov ? ov.enabled : d.known && d.deficit > 0;
    if (!enabled) continue;
    // Never default an unknown metric to its character-wide goal.
    const rawMin = ov ? Number(ov.min) : d.known ? d.deficit : NaN;
    if (!Number.isFinite(rawMin) || rawMin <= 0) continue;
    if (d.tradeStatId) {
      pushApi(d.tradeStatId, rawMin);
    } else {
      localConditions.push({
        id: `deficit:${d.key}`,
        label: `${d.key.toUpperCase()} >= ${rawMin}`,
        kind: "deficit",
        minValue: rawMin,
        attrKey: d.key as AttrKey,
      });
    }
  }

  for (const row of customFilters) {
    if (!TRADE_STAT_ID_RE.test(row.statId)) continue;
    const trimmed = row.min.trim();
    if (!trimmed) {
      pushApi(row.statId, undefined);
      continue;
    }
    const min = Number(trimmed);
    if (Number.isFinite(min)) pushApi(row.statId, min);
  }

  for (const mod of keptMods) {
    if (mod.matchedFilterId && mod.matchedValue !== undefined && mod.matchedValue > 0) {
      pushApi(mod.matchedFilterId, mod.matchedValue);
    } else {
      localConditions.push({
        id: `mod:${mod.id}`,
        label: mod.text,
        kind: "equipped_mod",
        rawText: mod.text,
      });
    }
  }

  const apiStats = [...byId.entries()]
    .slice(0, 40)
    .map(([id, min]) => (min !== undefined ? { id, min } : { id }));
  return { apiStats, localConditions };
}

const ATTR_BONUS_PATTERNS: Record<AttrKey | "all", readonly RegExp[]> = {
  str: [/\+(\d+)\s*to\s*strength/i, /\+(\d+)\s*力量/, /力量\s*\+(\d+)/],
  dex: [/\+(\d+)\s*to\s*dexterity/i, /\+(\d+)\s*敏捷/, /敏捷\s*\+(\d+)/],
  int: [/\+(\d+)\s*to\s*intelligence/i, /\+(\d+)\s*(?:智慧|智力)/, /(?:智慧|智力)\s*\+(\d+)/],
  all: [/\+(\d+)\s*to\s*all\s*attributes/i, /\+(\d+)\s*(?:全属性|全屬性|所有属性|所有屬性)/, /(?:全属性|全屬性|所有属性|所有屬性)\s*\+(\d+)/],
};

function sumItemAttributeBonus(lines: readonly string[], key: AttrKey): number {
  let total = 0;
  for (const line of lines) {
    for (const pat of [...ATTR_BONUS_PATTERNS[key], ...ATTR_BONUS_PATTERNS.all]) {
      const m = pat.exec(line);
      if (m) total += Number(m[1]) || 0;
    }
  }
  return total;
}

export const JEWEL_FAMILY_OPTIONS: readonly {
  value: JewelFamilyFilter;
  labelKey: TranslationKey;
}[] = [
  { value: "", labelKey: "tradePage.jewelFamilyAny" },
  { value: "ruby", labelKey: "tradePage.jewelFamilyRuby" },
  { value: "emerald", labelKey: "tradePage.jewelFamilyEmerald" },
  { value: "sapphire", labelKey: "tradePage.jewelFamilySapphire" },
  { value: "time_lost", labelKey: "tradePage.jewelFamilyTimeLost" },
  { value: "timeless", labelKey: "tradePage.jewelFamilyTimeless" },
];

export const JEWEL_RADIUS_OPTIONS: readonly {
  value: JewelRadiusFilter;
  labelKey: TranslationKey;
}[] = [
  { value: "", labelKey: "tradePage.jewelRadiusAny" },
  { value: "Small", labelKey: "tradePage.jewelRadiusSmall" },
  { value: "Medium", labelKey: "tradePage.jewelRadiusMedium" },
  { value: "Large", labelKey: "tradePage.jewelRadiusLarge" },
  { value: "VeryLarge", labelKey: "tradePage.jewelRadiusVeryLarge" },
  { value: "Massive", labelKey: "tradePage.jewelRadiusMassive" },
];

export function formatCurrencyLabel(
  currency: string,
  t: (key: TranslationKey) => string,
): string {
  if (currency === "divine" || currency === "exalted" || currency === "chaos") {
    return t(`trade.${currency}` as TranslationKey);
  }
  return currency;
}

export function matchesLocalConditions(
  item: ParsedItemMeta,
  conditions: readonly LocalFilterCondition[],
): { matched: number; total: number; missingLabels: string[] } {
  const active = conditions.filter(
    (c) =>
      (c.kind === "equipped_mod" && c.rawText) ||
      (c.kind === "deficit" && c.attrKey && (c.minValue ?? 0) > 0) ||
      (c.kind === "jewel_family" && c.jewelFamily) ||
      (c.kind === "jewel_radius" && c.jewelRadius),
  );
  if (!active.length) return { matched: 0, total: 0, missingLabels: [] };
  const rawLines = [...item.implicits, ...item.explicits].map((l) => cleanPoeMarkup(l).trim());
  const normalizedLines = rawLines.map((l) =>
    l.replace(/[+-]?\d+(?:\.\d+)?/g, "#").toLowerCase(),
  );
  const fullText = [item.title, item.baseName, item.rawText].filter(Boolean).join("\n");
  let matched = 0;
  const missingLabels: string[] = [];
  for (const cond of active) {
    if (cond.kind === "deficit" && cond.attrKey && cond.minValue !== undefined) {
      if (sumItemAttributeBonus(rawLines, cond.attrKey) >= cond.minValue) matched += 1;
      else missingLabels.push(cond.label);
      continue;
    }
    if (cond.kind === "jewel_family" && cond.jewelFamily) {
      const detected = classifyJewelFamily(item.rawText, item.baseName, item.title);
      const isMatch =
        cond.jewelFamily === "time_lost"
          ? detected === "time_lost" || detected === "against_the_darkness"
          : detected === cond.jewelFamily;
      if (isMatch) matched += 1;
      else missingLabels.push(cond.label);
      continue;
    }
    if (cond.kind === "jewel_radius" && cond.jewelRadius) {
      if (detectJewelRadiusSize(fullText) === cond.jewelRadius) matched += 1;
      else missingLabels.push(cond.label);
      continue;
    }
    const template = cond.rawText!.replace(/[+-]?\d+(?:\.\d+)?/g, "#").toLowerCase().trim();
    if (normalizedLines.some((line) => line === template || line.includes(template))) matched += 1;
    else missingLabels.push(cond.label);
  }
  return { matched, total: active.length, missingLabels };
}

type SlotLookupEngine = Parameters<typeof occupiedSlots>[0];

/**
 * Returns every compatible equipment slot for `base` independently.
 * For rings, always includes `ring1` and `ring2`, plus `ring3` when occupied,
 * selected, or explicitly unlocked.
 */
export function compatibleTradeSlots(
  engine: SlotLookupEngine,
  base: UiBaseItem,
  selectedSlot?: PaperSlotId,
  unlockedExtraSlots?: ReadonlySet<PaperSlotId>,
): PaperSlotMeta[] {
  const occupied = new Set(occupiedSlots(engine).map((s) => s.id));
  const compatible = PAPER_SLOTS.filter(({ id }) => fitsSlot(id, base));
  const squire =
    selectedSlot !== undefined &&
    isSquireSlot(selectedSlot) &&
    compatible.some(({ section }) => section === "squire");
  const choices: PaperSlotMeta[] = [];
  for (const slot of compatible) {
    if ((slot.section === "squire") !== squire) continue;
    const isUnlockedExtra =
      slot.section === "extra" &&
      (occupied.has(slot.id) || slot.id === selectedSlot || unlockedExtraSlots?.has(slot.id));
    if (slot.section !== "extra" || isUnlockedExtra) {
      choices.push(slot);
    }
  }
  if (selectedSlot) {
    const idx = choices.findIndex((s) => s.id === selectedSlot);
    if (idx > 0) {
      const [picked] = choices.splice(idx, 1);
      choices.unshift(picked!);
    }
  }
  return choices;
}

export type SlotEvalReason =
  | { kind: "resist_fail"; metric: ResistMetric; after: number; goal: number; shortfall: number }
  | { kind: "resist_unknown"; metric: ResistMetric; goal: number }
  | { kind: "level_req_fail"; required: number; actual: number; shortfall: number }
  | { kind: "attr_req_fail"; attr: AttrKey; required: number; actual: number; shortfall: number }
  | { kind: "attr_req_unknown"; attr: AttrKey; required: number }
  | { kind: "attr_goal_fail"; attr: AttrKey; after: number; goal: number; shortfall: number }
  | { kind: "requirements_missing" }
  | { kind: "pass" };

export interface SlotEvaluationSummary {
  slot: PaperSlotId;
  dpsMetric: "combined_dps" | "minion_dps";
  dpsDelta: number;
  dpsPct: number | null;
  lifeDelta: number;
  esDelta: number;
  ehpDelta: number;
  ehpPct: number | null;
  lowestResist: { metric: ResistMetric; value: number } | null;
  afterResists: Partial<Record<ResistMetric, number>>;
  complete: boolean;
  omitted: number;
  passed: boolean;
  hasUnknownRequirements: boolean;
  reasons: SlotEvalReason[];
}

export interface SlotEvalOptions {
  characterLevel?: number;
  afterAttributes?: Partial<Record<AttrKey, number>>;
  omitted?: number;
}

function metricDelta(impact: Impact, key: keyof Impact["before"]["metrics"]): number {
  const before = impact.before.metrics[key];
  const after = impact.after.metrics[key];
  return before === undefined || after === undefined ? NaN : after - before;
}

function metricPct(before: number | undefined, delta: number): number | null {
  if (before === undefined || !Number.isFinite(before) || before <= 0 || !Number.isFinite(delta)) {
    return null;
  }
  return (delta / before) * 100;
}

export function summarizeSlotEvaluation(
  slot: PaperSlotId,
  impact: Impact,
  item: ParsedItemMeta,
  goals: CharacterGoals,
  options: SlotEvalOptions = {},
): SlotEvaluationSummary {
  const dpsMetric = heroDamageMetric(impact.before);
  const dpsDelta = metricDelta(impact, dpsMetric);
  const dpsPct = metricPct(impact.before.metrics[dpsMetric], dpsDelta);
  const lifeDelta = metricDelta(impact, "max_life");
  const esDelta = metricDelta(impact, "max_es");
  const ehpDelta = metricDelta(impact, "ehp");
  const ehpPct = metricPct(impact.before.metrics.ehp, ehpDelta);

  const afterResists: Partial<Record<ResistMetric, number>> = {};
  let lowestResist: { metric: ResistMetric; value: number } | null = null;
  const reasons: SlotEvalReason[] = [];
  let hasFail = false;

  for (const res of ALL_RESIST_METRICS) {
    const val = impact.after.metrics[res];
    if (typeof val === "number" && Number.isFinite(val)) {
      afterResists[res] = val;
      if (ELE_RESIST_METRICS.includes(res) && (!lowestResist || val < lowestResist.value)) {
        lowestResist = { metric: res, value: val };
      }
    }
    const goal = goals[res];
    if (goal <= 0) continue;
    if (val === undefined || !Number.isFinite(val)) {
      reasons.push({ kind: "resist_unknown", metric: res, goal });
    } else if (val < goal) {
      hasFail = true;
      reasons.push({
        kind: "resist_fail",
        metric: res,
        after: val,
        goal,
        shortfall: Math.ceil(goal - val),
      });
    }
  }

  let hasUnknownRequirements = false;
  const hasAnyItemReq =
    item.levelReq !== undefined ||
    ATTR_KEYS.some((attr) => item.requirements?.[attr] !== undefined);

  if (!hasAnyItemReq) {
    hasUnknownRequirements = true;
    reasons.push({ kind: "requirements_missing" });
  } else {
    if (
      item.levelReq !== undefined &&
      options.characterLevel !== undefined &&
      options.characterLevel < item.levelReq
    ) {
      hasFail = true;
      reasons.push({
        kind: "level_req_fail",
        required: item.levelReq,
        actual: options.characterLevel,
        shortfall: item.levelReq - options.characterLevel,
      });
    }
    for (const attr of ATTR_KEYS) {
      const req = item.requirements?.[attr];
      if (req === undefined) continue;
      const actual = options.afterAttributes?.[attr];
      if (actual === undefined || !Number.isFinite(actual)) {
        hasUnknownRequirements = true;
        reasons.push({ kind: "attr_req_unknown", attr, required: req });
      } else if (actual < req) {
        hasFail = true;
        reasons.push({
          kind: "attr_req_fail",
          attr,
          required: req,
          actual,
          shortfall: Math.ceil(req - actual),
        });
      }
    }
  }

  for (const attr of ATTR_KEYS) {
    const goal = goals[attr];
    if (goal <= 0) continue;
    const afterVal = options.afterAttributes?.[attr];
    if (afterVal !== undefined && Number.isFinite(afterVal) && afterVal < goal) {
      hasFail = true;
      reasons.push({
        kind: "attr_goal_fail",
        attr,
        after: afterVal,
        goal,
        shortfall: Math.ceil(goal - afterVal),
      });
    }
  }

  const omitted = options.omitted ?? 0;
  const complete = impact.before.complete && impact.after.complete && omitted === 0;
  if (!hasFail && !hasUnknownRequirements && !reasons.length) {
    reasons.push({ kind: "pass" });
  }

  return {
    slot,
    dpsMetric,
    dpsDelta,
    dpsPct,
    lifeDelta,
    esDelta,
    ehpDelta,
    ehpPct,
    lowestResist,
    afterResists,
    complete,
    omitted,
    passed: !hasFail,
    hasUnknownRequirements,
    reasons,
  };
}

export interface RemovalContribution {
  dpsMetric: "combined_dps" | "minion_dps";
  dpsDelta: number;
  dpsPct: number | null;
  ehpDelta: number;
  ehpPct: number | null;
  lifeDelta: number;
  lifePct: number | null;
  esDelta: number;
  complete: boolean;
}

/**
 * Converts a slot-removal `Impact` (`before` = equipped, `after` = removed)
 * into positive contribution metrics (`before - after`).
 */
export function computeRemovalContribution(impact: Impact): RemovalContribution {
  const dpsMetric = heroDamageMetric(impact.before);
  const beforeDps = impact.before.metrics[dpsMetric];
  const afterDps = impact.after.metrics[dpsMetric];
  const dpsDelta = beforeDps !== undefined && afterDps !== undefined ? beforeDps - afterDps : NaN;

  const beforeEhp = impact.before.metrics.ehp;
  const afterEhp = impact.after.metrics.ehp;
  const ehpDelta = beforeEhp !== undefined && afterEhp !== undefined ? beforeEhp - afterEhp : NaN;

  const beforeLife = impact.before.metrics.max_life;
  const afterLife = impact.after.metrics.max_life;
  const lifeDelta = beforeLife !== undefined && afterLife !== undefined ? beforeLife - afterLife : NaN;

  const beforeEs = impact.before.metrics.max_es;
  const afterEs = impact.after.metrics.max_es;
  const esDelta = beforeEs !== undefined && afterEs !== undefined ? beforeEs - afterEs : NaN;

  return {
    dpsMetric,
    dpsDelta,
    dpsPct: metricPct(beforeDps, dpsDelta),
    ehpDelta,
    ehpPct: metricPct(beforeEhp, ehpDelta),
    lifeDelta,
    lifePct: metricPct(beforeLife, lifeDelta),
    esDelta,
    complete: impact.before.complete && impact.after.complete,
  };
}

export type WeakestSlotFocus = "combined" | "dps" | "ehp";

export function findWeakestSlotId(
  rows: ReadonlyArray<{ slot: PaperSlotId; contribution: RemovalContribution }>,
  focus: WeakestSlotFocus = "combined",
): PaperSlotId | null {
  // Utility slots (flasks & all charms, including extra charm4-6) rarely carry direct sheet
  // DPS/EHP and should not steal the weakest combat gear slot indicator.
  const eligible = rows.filter(({ slot }) => {
    const kind = PAPER_SLOT_MAP.get(slot)?.engineSlot;
    return kind !== "flask" && kind !== "charm";
  });
  if (eligible.length < 2) return null;
  let weakest: { slot: PaperSlotId; score: number } | null = null;
  for (const { slot, contribution } of eligible) {
    const dps = contribution.dpsPct ?? 0;
    const def = contribution.ehpPct ?? contribution.lifePct ?? 0;
    const score = focus === "dps" ? dps : focus === "ehp" ? def : dps + def;
    if (!Number.isFinite(score)) continue;
    if (!weakest || score < weakest.score) weakest = { slot, score };
  }
  return weakest?.slot ?? null;
}

export function nearestNotableName(
  socketId: number,
  passives: readonly UiPassiveNode[] | undefined,
  translateName: (text: string) => string,
): string | null {
  if (!passives?.length) return null;
  const socket = passives.find((n) => n.id === socketId);
  if (!socket) return null;
  const notable = nearestNotableForSocket(socket, passives);
  return notable ? translateName(notable.name) : null;
}

export type TradeGainMetric = "dps" | "ehp" | "life" | "es";
export type TradeSortMode = "gain" | "price" | "efficiency";

export interface CurrencyBucketSummary {
  currency: string;
  count: number;
}

export interface RankableListing {
  candidate: Candidate;
  evaluations: readonly SlotEvaluationSummary[];
}

export interface RankedTradeListings<T extends RankableListing> {
  ranked: T[];
  otherCurrencyPriced: T[];
  unpriced: T[];
  currencies: CurrencyBucketSummary[];
  activeCurrency: string | null;
  evaluatedCount: number;
  pricedCount: number;
}

const CURRENCY_ORDER: Record<string, number> = {
  divine: 0,
  exalted: 1,
  chaos: 2,
};

export function isListingPriced(candidate: Candidate): boolean {
  const p = candidate.price;
  return Boolean(p && Number.isFinite(p.amount) && p.amount > 0 && p.currency.trim().length > 0);
}

export function bestEvaluationGain(
  evaluations: readonly SlotEvaluationSummary[],
  metric: TradeGainMetric,
): number {
  let best = -Infinity;
  for (const ev of evaluations) {
    const val =
      metric === "ehp"
        ? ev.ehpDelta
        : metric === "life"
          ? ev.lifeDelta
          : metric === "es"
            ? ev.esDelta
            : ev.dpsDelta;
    if (Number.isFinite(val) && val > best) best = val;
  }
  return best;
}

export function gainPerCurrencyUnit(gain: number, priceAmount: number): number | null {
  if (!Number.isFinite(gain) || !Number.isFinite(priceAmount) || priceAmount <= 0) return null;
  return gain / priceAmount;
}

export function summarizeListingCurrencies(
  candidates: readonly Candidate[],
): CurrencyBucketSummary[] {
  const counts = new Map<string, number>();
  for (const cand of candidates) {
    if (!isListingPriced(cand)) continue;
    const cur = cand.price!.currency.trim();
    counts.set(cur, (counts.get(cur) ?? 0) + 1);
  }
  return [...counts.entries()]
    .map(([currency, count]) => ({ currency, count }))
    .sort((a, b) => {
      if (b.count !== a.count) return b.count - a.count;
      const ao = CURRENCY_ORDER[a.currency] ?? 99;
      const bo = CURRENCY_ORDER[b.currency] ?? 99;
      return ao !== bo ? ao - bo : a.currency.localeCompare(b.currency);
    });
}

/**
 * Ranks evaluated listings without ever mixing currencies or assuming exchange rates.
 * - Unpriced listings are always separated into `unpriced` below priced items.
 * - `price` and `efficiency` (gain per currency unit) strictly rank listings priced in `activeCurrency`,
 *   moving listings priced in other currencies to `otherCurrencyPriced`.
 * - `gain` ranks all priced listings by the chosen gain metric without comparing prices across currencies.
 */
export function rankTradeListings<T extends RankableListing>(
  listings: readonly T[],
  options: {
    sortMode: TradeSortMode;
    gainMetric: TradeGainMetric;
    currency?: string;
  },
): RankedTradeListings<T> {
  const priced: T[] = [];
  const unpriced: T[] = [];
  for (const item of listings) {
    if (isListingPriced(item.candidate)) priced.push(item);
    else unpriced.push(item);
  }

  const currencies = summarizeListingCurrencies(priced.map((entry) => entry.candidate));
  const requested = options.currency?.trim() || "";
  const activeCurrency =
    requested && currencies.some((c) => c.currency === requested)
      ? requested
      : (currencies[0]?.currency ?? null);

  const byGainDesc = (a: T, b: T) => {
    const ga = bestEvaluationGain(a.evaluations, options.gainMetric);
    const gb = bestEvaluationGain(b.evaluations, options.gainMetric);
    return ga === gb ? 0 : gb - ga;
  };

  unpriced.sort(byGainDesc);

  if (options.sortMode === "gain" || !activeCurrency) {
    const ranked = [...priced].sort(byGainDesc);
    return {
      ranked,
      otherCurrencyPriced: [],
      unpriced,
      currencies,
      activeCurrency,
      evaluatedCount: listings.length,
      pricedCount: priced.length,
    };
  }

  const sameCurrency: T[] = [];
  const otherCurrencyPriced: T[] = [];
  for (const item of priced) {
    if (item.candidate.price!.currency.trim() === activeCurrency) sameCurrency.push(item);
    else otherCurrencyPriced.push(item);
  }

  if (options.sortMode === "price") {
    sameCurrency.sort((a, b) => {
      const diff = a.candidate.price!.amount - b.candidate.price!.amount;
      return diff !== 0 ? diff : byGainDesc(a, b);
    });
  } else {
    // Positive gains rank by gain / price desc; non-positive gains stay below them ordered by raw gain desc.
    sameCurrency.sort((a, b) => {
      const ga = bestEvaluationGain(a.evaluations, options.gainMetric);
      const gb = bestEvaluationGain(b.evaluations, options.gainMetric);
      const pa = a.candidate.price!.amount;
      const pb = b.candidate.price!.amount;
      const aPos = Number.isFinite(ga) && ga > 0;
      const bPos = Number.isFinite(gb) && gb > 0;
      if (aPos !== bPos) return aPos ? -1 : 1;
      if (aPos && bPos) {
        const effDiff = gb / pb - ga / pa;
        if (Math.abs(effDiff) > 1e-9) return effDiff;
      }
      if (gb !== ga) return gb - ga;
      return pa - pb;
    });
  }

  otherCurrencyPriced.sort(byGainDesc);

  return {
    ranked: sameCurrency,
    otherCurrencyPriced,
    unpriced,
    currencies,
    activeCurrency,
    evaluatedCount: listings.length,
    pricedCount: priced.length,
  };
}
