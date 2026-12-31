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
  PAPER_SLOTS,
  type PaperSlotId,
  type PaperSlotMeta,
} from "../../engine/presets";
import { nearestNotableForSocket } from "../../engine/jewelRadius";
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

export interface LocalFilterCondition {
  id: string;
  label: string;
  kind: "deficit" | "equipped_mod";
  minValue?: number;
  attrKey?: AttrKey;
  rawText?: string;
}

const TRADE_STAT_ID_RE =
  /^(?:(?:explicit|implicit|enchant|rune|fractured|desecrated|crafted)\.(?:stat_\d{1,12}(?:\|\d{1,10})?|forgemarked\|\d{1,6})|pseudo\.pseudo_[a-z0-9_]{1,64}|skill\.[a-z0-9_]{1,64})$/;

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

export function matchesLocalConditions(
  item: ParsedItemMeta,
  conditions: readonly LocalFilterCondition[],
): { matched: number; total: number; missingLabels: string[] } {
  const active = conditions.filter(
    (c) => (c.kind === "equipped_mod" && c.rawText) || (c.kind === "deficit" && c.attrKey && (c.minValue ?? 0) > 0),
  );
  if (!active.length) return { matched: 0, total: 0, missingLabels: [] };
  const rawLines = [...item.implicits, ...item.explicits].map((l) => cleanPoeMarkup(l).trim());
  const normalizedLines = rawLines.map((l) =>
    l.replace(/[+-]?\d+(?:\.\d+)?/g, "#").toLowerCase(),
  );
  let matched = 0;
  const missingLabels: string[] = [];
  for (const cond of active) {
    if (cond.kind === "deficit" && cond.attrKey && cond.minValue !== undefined) {
      if (sumItemAttributeBonus(rawLines, cond.attrKey) >= cond.minValue) matched += 1;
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

export function findWeakestSlotId(
  rows: ReadonlyArray<{ slot: PaperSlotId; contribution: RemovalContribution }>,
): PaperSlotId | null {
  if (rows.length < 2) return null;
  let weakest: { slot: PaperSlotId; score: number } | null = null;
  for (const { slot, contribution } of rows) {
    const dps = contribution.dpsPct ?? 0;
    const def = contribution.ehpPct ?? contribution.lifePct ?? 0;
    const score = dps + def;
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
