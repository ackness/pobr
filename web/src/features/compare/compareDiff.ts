import { variableIsSet } from "../../lib/scenarioFields";
import { parseEquipmentText } from "../../engine/equipment";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { assignBasesToPaperSlots, PAPER_SLOTS, type PaperSlotId } from "../../engine/presets";
import type {
  BuildSpec,
  ConditionKey,
  ProjectilePath,
  ScenarioSpec,
  UiBaseItem,
  UiPassiveKind,
  UiPassiveNode,
} from "../../engine/types";
import type { BuildStageEntry } from "../../engine/workspaceStore";

export type PassiveDiffKind = "keystone" | "notable" | "jewel_socket" | "small";

export interface PassiveDiffItem {
  id: number;
  kind: PassiveDiffKind;
}

export interface PassiveDiffResult {
  added: PassiveDiffItem[];
  removed: PassiveDiffItem[];
  sharedCount: number;
}

export interface BuildMismatch {
  field: "class_name" | "level" | "skill_level";
  current: string | number | [string, number] | null;
  target: string | number | [string, number] | null;
}

export type ScenarioScalarField =
  | "enemy_level"
  | "enemy_armour"
  | "enemy_evasion"
  | "enemy_accuracy"
  | "enemy_ailment_threshold"
  | "enemy_distance";

export type ScenarioTupleField = "enemy_resists" | "enemy_exposures" | "enemy_hit_damage";

export type ScenarioDiffRow =
  | { kind: "scalar"; field: ScenarioScalarField; current: number | null; target: number | null }
  | { kind: "tuple"; field: ScenarioTupleField; current: readonly number[] | null; target: readonly number[] | null }
  | { kind: "mark"; field: "active_mark"; current: string | null; target: string | null }
  | { kind: "charm"; field: "charm_event"; current: ScenarioSpec["charm_event"] | null; target: ScenarioSpec["charm_event"] | null }
  | { kind: "projectile"; field: "projectile"; current: ProjectilePath | null; target: ProjectilePath | null }
  | { kind: "condition"; field: ConditionKey; current: boolean; target: boolean }
  | { kind: "var"; field: string; current: number | null; target: number | null };

const KIND_ORDER: Record<PassiveDiffKind, number> = {
  keystone: 0,
  notable: 1,
  jewel_socket: 2,
  small: 3,
};

const SCALAR_FIELDS: readonly ScenarioScalarField[] = [
  "enemy_level",
  "enemy_armour",
  "enemy_evasion",
  "enemy_accuracy",
  "enemy_ailment_threshold",
  "enemy_distance",
];

const TUPLE_FIELDS: readonly ScenarioTupleField[] = [
  "enemy_resists",
  "enemy_exposures",
  "enemy_hit_damage",
];

function classifyPassiveKind(kind: UiPassiveKind | undefined): PassiveDiffKind {
  if (kind === "keystone" || kind === "notable" || kind === "jewel_socket") return kind;
  return "small";
}

function sortPassiveDiff(
  ids: readonly number[],
  passiveById?: ReadonlyMap<number, UiPassiveNode>,
  localize?: (id: number) => string,
): PassiveDiffItem[] {
  return ids
    .map((id) => ({
      id,
      kind: classifyPassiveKind(passiveById?.get(id)?.kind),
    }))
    .sort((a, b) => {
      const byKind = KIND_ORDER[a.kind] - KIND_ORDER[b.kind];
      if (byKind !== 0) return byKind;
      const nameA = localize ? localize(a.id) : (passiveById?.get(a.id)?.name ?? "");
      const nameB = localize ? localize(b.id) : (passiveById?.get(b.id)?.name ?? "");
      return nameA.localeCompare(nameB) || a.id - b.id;
    });
}

export function diffPassives(
  current: readonly number[] | undefined,
  target: readonly number[] | undefined,
  passiveById?: ReadonlyMap<number, UiPassiveNode>,
  localize?: (id: number) => string,
): PassiveDiffResult {
  const curSet = new Set(current ?? []);
  const refSet = new Set(target ?? []);
  const addedIds: number[] = [];
  const removedIds: number[] = [];
  let sharedCount = 0;

  for (const id of curSet) {
    if (refSet.has(id)) sharedCount += 1;
    else addedIds.push(id);
  }
  for (const id of refSet) {
    if (!curSet.has(id)) removedIds.push(id);
  }

  return {
    added: sortPassiveDiff(addedIds, passiveById, localize),
    removed: sortPassiveDiff(removedIds, passiveById, localize),
    sharedCount,
  };
}

export function diffBuildMismatches(
  current: Pick<BuildSpec, "class_name" | "level" | "skill_level">,
  target: Pick<BuildSpec, "class_name" | "level" | "skill_level">,
): BuildMismatch[] {
  const out: BuildMismatch[] = [];
  const curClass = current.class_name ?? null;
  const refClass = target.class_name ?? null;
  if (curClass !== refClass) {
    out.push({ field: "class_name", current: curClass, target: refClass });
  }
  if (current.level !== target.level) {
    out.push({ field: "level", current: current.level, target: target.level });
  }
  const curSkill = current.skill_level ?? null;
  const refSkill = target.skill_level ?? null;
  if (curSkill?.[0] !== refSkill?.[0] || curSkill?.[1] !== refSkill?.[1]) {
    out.push({ field: "skill_level", current: curSkill, target: refSkill });
  }
  return out;
}

function tuplesEqual(
  a: readonly number[] | null | undefined,
  b: readonly number[] | null | undefined,
): boolean {
  if (!a && !b) return true;
  if (!a || !b || a.length !== b.length) return false;
  return a.every((v, i) => v === b[i]);
}

function projectilesEqual(
  a: ProjectilePath | null | undefined,
  b: ProjectilePath | null | undefined,
): boolean {
  if (!a && !b) return true;
  if (!a || !b) return false;
  return (
    (a.pierced ?? 0) === (b.pierced ?? 0) &&
    (a.chained ?? 0) === (b.chained ?? 0) &&
    !!a.forked === !!b.forked &&
    !!a.terrain_chain === !!b.terrain_chain
  );
}

export function diffScenario(
  current: ScenarioSpec | undefined,
  target: ScenarioSpec | undefined,
): ScenarioDiffRow[] {
  const cur = current ?? {};
  const ref = target ?? {};
  const rows: ScenarioDiffRow[] = [];

  for (const field of SCALAR_FIELDS) {
    const a = cur[field] ?? null;
    const b = ref[field] ?? null;
    if (a !== b) rows.push({ kind: "scalar", field, current: a, target: b });
  }

  for (const field of TUPLE_FIELDS) {
    const a = cur[field] ?? null;
    const b = ref[field] ?? null;
    if (!tuplesEqual(a, b)) rows.push({ kind: "tuple", field, current: a, target: b });
  }

  const curMark = cur.active_mark || null;
  const refMark = ref.active_mark || null;
  if (curMark !== refMark) {
    rows.push({ kind: "mark", field: "active_mark", current: curMark, target: refMark });
  }

  const curCharm = cur.charm_event ?? null;
  const refCharm = ref.charm_event ?? null;
  if (curCharm !== refCharm) {
    rows.push({ kind: "charm", field: "charm_event", current: curCharm, target: refCharm });
  }

  const curProj = cur.projectile ?? null;
  const refProj = ref.projectile ?? null;
  if (!projectilesEqual(curProj, refProj)) {
    rows.push({ kind: "projectile", field: "projectile", current: curProj, target: refProj });
  }

  const curConds = new Set<ConditionKey>(cur.conditions ?? []);
  const refConds = new Set<ConditionKey>(ref.conditions ?? []);
  const allConds = [...new Set([...curConds, ...refConds])].sort();
  for (const cond of allConds) {
    const inCur = curConds.has(cond);
    const inRef = refConds.has(cond);
    if (inCur !== inRef) {
      rows.push({ kind: "condition", field: cond, current: inCur, target: inRef });
    }
  }

  const curVars = cur.vars ?? {};
  const refVars = ref.vars ?? {};
  const allVars = [...new Set([...Object.keys(curVars), ...Object.keys(refVars)])].sort();
  for (const key of allVars) {
    const a = variableIsSet(key, curVars[key]) ? curVars[key]! : null;
    const b = variableIsSet(key, refVars[key]) ? refVars[key]! : null;
    if (a !== b) rows.push({ kind: "var", field: key, current: a, target: b });
  }

  return rows;
}

export interface GearSlotDiff {
  slot: PaperSlotId;
  curBaseId?: string;
  curItem?: ParsedItemMeta;
  refBaseId?: string;
  refItem?: ParsedItemMeta;
}

export interface GearStageSlice {
  build: Pick<BuildSpec, "equipped_bases" | "has_squire">;
  vaultItems?: BuildStageEntry["vaultItems"];
  slotItemIds?: BuildStageEntry["slotItemIds"];
  slotItemTexts?: BuildStageEntry["slotItemTexts"];
}

function resolveSlotItem(
  slot: PaperSlotId,
  slice: GearStageSlice,
  vaultById: ReadonlyMap<string, ParsedItemMeta>,
): ParsedItemMeta | undefined {
  const itemId = slice.slotItemIds?.[slot];
  if (itemId) {
    const found = vaultById.get(itemId);
    if (found) return found;
  }
  const raw = slice.slotItemTexts?.[slot]?.trim();
  if (raw) return parseEquipmentText(`slot:${slot}`, raw);
  return undefined;
}

export function diffEquippedSlots(
  current: GearStageSlice,
  reference: GearStageSlice,
  baseById?: ReadonlyMap<string, UiBaseItem>,
): GearSlotDiff[] {
  const curBindings = assignBasesToPaperSlots(current.build.equipped_bases, baseById, {
    slotItemIds: current.slotItemIds,
    slotItemTexts: current.slotItemTexts,
  });
  const refBindings = assignBasesToPaperSlots(reference.build.equipped_bases, baseById, {
    slotItemIds: reference.slotItemIds,
    slotItemTexts: reference.slotItemTexts,
  });
  const curVault = new Map((current.vaultItems ?? []).map((item) => [item.id, item]));
  const refVault = new Map((reference.vaultItems ?? []).map((item) => [item.id, item]));
  const includeSquire = !!(current.build.has_squire || reference.build.has_squire);

  const diffs: GearSlotDiff[] = [];
  for (const meta of PAPER_SLOTS) {
    if (meta.section === "squire" && !includeSquire) continue;
    const slot = meta.id;
    const curBaseId = curBindings.get(slot)?.baseId;
    const refBaseId = refBindings.get(slot)?.baseId;
    const curItem = resolveSlotItem(slot, current, curVault);
    const refItem = resolveSlotItem(slot, reference, refVault);
    if (!curBaseId && !refBaseId && !curItem && !refItem) continue;

    const curRaw = curItem?.rawText?.trim() ?? "";
    const refRaw = refItem?.rawText?.trim() ?? "";
    const sameBase = (curBaseId ?? "") === (refBaseId ?? "");
    const sameText = curRaw === refRaw;
    if (sameBase && sameText) continue;

    diffs.push({ slot, curBaseId, curItem, refBaseId, refItem });
  }
  return diffs;
}
