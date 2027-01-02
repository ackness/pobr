import { parseEquipmentText } from "../../engine/equipment";
import { jewelSocketLabel } from "../../engine/jewelRadius";
import type { ParsedGemMeta, ParsedItemMeta, ParsedSkillGroup } from "../../engine/pobXmlMeta";
import { assignBasesToPaperSlots, PAPER_SLOTS, selectedVariables, type ScenarioSettings, type PaperSlotId } from "../../engine/presets";
import type {
  BuildSpec,
  ConditionKey,
  ProjectilePath,
  ScenarioSpec,
  UiBaseItem,
  UiPassiveKind,
  UiPassiveNode,
  UiSkillEntry,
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
  field: "class_name" | "level" | "skill_level" | "skill_set_index" | "active_weapon_set";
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
  | { kind: "var"; field: string; current: number | "maximum" | null; target: number | "maximum" | null };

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
  current: Pick<BuildSpec, "class_name" | "level" | "skill_level" | "skill_set_index">,
  target: Pick<BuildSpec, "class_name" | "level" | "skill_level" | "skill_set_index">,
  opts?: { currentWeaponSet?: 1 | 2 | 3; targetWeaponSet?: 1 | 2 | 3 },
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
  if (curSkill?.[0] && curSkill[0] === refSkill?.[0]) {
    const curSet = current.skill_set_index ?? 0;
    const refSet = target.skill_set_index ?? 0;
    if (curSet !== refSet) {
      out.push({ field: "skill_set_index", current: curSet, target: refSet });
    }
  }
  if (
    opts?.currentWeaponSet !== undefined &&
    opts?.targetWeaponSet !== undefined &&
    opts.currentWeaponSet !== opts.targetWeaponSet
  ) {
    out.push({
      field: "active_weapon_set",
      current: opts.currentWeaponSet,
      target: opts.targetWeaponSet,
    });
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
  current: ScenarioSettings,
  target: ScenarioSettings,
): ScenarioDiffRow[] {
  const cur = current.scenario ?? {};
  const ref = target.scenario ?? {};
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

  const curVars = selectedVariables(current);
  const refVars = selectedVariables(target);
  const allVars = [...new Set([...curVars.keys(), ...refVars.keys()])].sort();
  for (const key of allVars) {
    const a = curVars.get(key) ?? null;
    const b = refVars.get(key) ?? null;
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

/* ── Socketed jewels diff ── */

export type JewelDiffStatus = "added" | "removed" | "changed";

export interface JewelSocketDiff {
  socketId: number;
  socketLabel: string;
  status: JewelDiffStatus;
  curItem?: ParsedItemMeta;
  refItem?: ParsedItemMeta;
  curPacketCount: number;
  refPacketCount: number;
}

export interface JewelStageSlice {
  build: Pick<BuildSpec, "socketed_jewels" | "socketed_jewel_anoints" | "radius_jewel_grants">;
  vaultItems?: BuildStageEntry["vaultItems"];
  jewelSocketItemIds?: BuildStageEntry["jewelSocketItemIds"];
}

export interface JewelDiffOptions {
  passives?: readonly UiPassiveNode[];
  passiveById?: ReadonlyMap<number, UiPassiveNode>;
  localizePassive?: (id: number) => string;
  formatSocketNear?: (notableName: string) => string;
}

interface ResolvedSocketJewel {
  item?: ParsedItemMeta;
  packetCount: number;
  signature: string;
}

function resolveSocketJewel(
  socketId: number,
  slice: JewelStageSlice,
  vaultById: ReadonlyMap<string, ParsedItemMeta>,
): ResolvedSocketJewel | null {
  const itemId = slice.jewelSocketItemIds?.[socketId];
  const item = itemId ? vaultById.get(itemId) : undefined;
  const packets = slice.build.socketed_jewels?.find(([id]) => id === socketId)?.[1] ?? [];
  const anoints = slice.build.socketed_jewel_anoints?.find(([id]) => id === socketId)?.[1] ?? [];
  const grants = (slice.build.radius_jewel_grants ?? []).filter(([id]) => id === socketId);

  if (!item && packets.length === 0 && anoints.length === 0 && grants.length === 0) return null;

  const rawText = item?.rawText?.trim() ?? "";
  const packetSig = packets.map((p) =>
    p.slots
      .map((s) => `${s.stat_id}:${s.value}:${s.is_local ? 1 : 0}`)
      .sort()
      .join(","),
  );
  const signature = JSON.stringify({
    rawText,
    packets: rawText ? [] : packetSig,
    anoints: [...anoints].sort((a, b) => a - b),
    grants: grants.map(([, r, n, s, v]) => `${r}:${n ? 1 : 0}:${s}:${v}`).sort(),
  });

  return {
    item,
    packetCount: packets.length,
    signature,
  };
}

function collectSocketIds(slice: JewelStageSlice, target: Set<number>) {
  for (const key of Object.keys(slice.jewelSocketItemIds ?? {})) {
    const id = Number(key);
    if (Number.isInteger(id)) target.add(id);
  }
  for (const [id] of slice.build.socketed_jewels ?? []) target.add(id);
  for (const [id] of slice.build.socketed_jewel_anoints ?? []) target.add(id);
  for (const [id] of slice.build.radius_jewel_grants ?? []) target.add(id);
}

const JEWEL_STATUS_ORDER: Record<JewelDiffStatus, number> = {
  changed: 0,
  added: 1,
  removed: 2,
};

export function diffSocketedJewels(
  current: JewelStageSlice,
  reference: JewelStageSlice,
  options: JewelDiffOptions = {},
): JewelSocketDiff[] {
  const socketIds = new Set<number>();
  collectSocketIds(current, socketIds);
  collectSocketIds(reference, socketIds);
  if (socketIds.size === 0) return [];

  const curVault = new Map((current.vaultItems ?? []).map((item) => [item.id, item]));
  const refVault = new Map((reference.vaultItems ?? []).map((item) => [item.id, item]));
  const passives = options.passives;
  const byId =
    options.passiveById ??
    (passives ? new Map(passives.map((node) => [node.id, node])) : undefined);
  const localize =
    options.localizePassive ?? ((id: number) => byId?.get(id)?.name ?? `#${id}`);

  const labelFor = (socketId: number) => {
    const socket = byId?.get(socketId);
    if (socket && passives?.length) {
      return jewelSocketLabel(socket, passives, localize, options.formatSocketNear);
    }
    return `#${socketId}`;
  };

  const diffs: JewelSocketDiff[] = [];
  for (const socketId of socketIds) {
    const cur = resolveSocketJewel(socketId, current, curVault);
    const ref = resolveSocketJewel(socketId, reference, refVault);
    if (!cur && !ref) continue;
    if (cur && ref && cur.signature === ref.signature) continue;

    const status: JewelDiffStatus = cur && ref ? "changed" : cur ? "added" : "removed";
    diffs.push({
      socketId,
      socketLabel: labelFor(socketId),
      status,
      curItem: cur?.item,
      refItem: ref?.item,
      curPacketCount: cur?.packetCount ?? 0,
      refPacketCount: ref?.packetCount ?? 0,
    });
  }

  return diffs.sort(
    (a, b) =>
      JEWEL_STATUS_ORDER[a.status] - JEWEL_STATUS_ORDER[b.status] ||
      a.socketLabel.localeCompare(b.socketLabel) ||
      a.socketId - b.socketId,
  );
}

/* ── Skill groups & gem links diff ── */

export type SkillGroupDiffStatus = "added" | "removed" | "changed";

export interface SkillGemRef {
  skillId: string;
  nameSpec: string;
  level: number;
  quality: number;
  enabled: boolean;
}

export interface SkillSupportDelta {
  skillId: string;
  nameSpec: string;
  curLevel: number;
  refLevel: number;
  curQuality: number;
  refQuality: number;
}

export interface SkillGroupDiff {
  key: string;
  status: SkillGroupDiffStatus;
  activeSkillId: string | null;
  label: string;
  curEnabled: boolean;
  refEnabled: boolean;
  curLevel: number | null;
  refLevel: number | null;
  curQuality: number | null;
  refQuality: number | null;
  curCount: number | null;
  refCount: number | null;
  curWeaponSets: [boolean, boolean, boolean] | null;
  refWeaponSets: [boolean, boolean, boolean] | null;
  weaponSetsChanged: boolean;
  curSupports: SkillGemRef[];
  refSupports: SkillGemRef[];
  addedSupports: SkillGemRef[];
  removedSupports: SkillGemRef[];
  changedSupports: SkillSupportDelta[];
}

export interface SkillStageSlice {
  build: Pick<
    BuildSpec,
    | "skill_level"
    | "skill_quality"
    | "linked_supports"
    | "linked_support_levels"
    | "active_buffs"
    | "active_buff_qualities"
    | "reservation_groups"
    | "active_buff_supports"
  >;
  skillGroups?: readonly ParsedSkillGroup[];
}

function normalizeWeaponSets(
  sets: [boolean, boolean, boolean] | null | undefined,
): [boolean, boolean, boolean] {
  if (!sets) return [true, true, true];
  return [Boolean(sets[0]), Boolean(sets[1]), Boolean(sets[2])];
}

function weaponSetsEqual(
  a: [boolean, boolean, boolean],
  b: [boolean, boolean, boolean],
): boolean {
  return a[0] === b[0] && a[1] === b[1] && a[2] === b[2];
}

function synthesizeSkillGroups(build: SkillStageSlice["build"]): ParsedSkillGroup[] {
  const groups: ParsedSkillGroup[] = [];
  if (build.skill_level) {
    const [skillId, level] = build.skill_level;
    const supportLevels = new Map(build.linked_support_levels ?? []);
    const gems: ParsedGemMeta[] = [
      {
        skillId,
        nameSpec: skillId,
        level,
        quality: build.skill_quality ?? 0,
        enabled: true,
        statSetIndex: 0,
        isSupport: false,
      },
      ...(build.linked_supports ?? []).map((supId): ParsedGemMeta => ({
        skillId: supId,
        nameSpec: supId,
        level: supportLevels.get(supId) ?? 1,
        quality: 0,
        enabled: true,
        statSetIndex: 0,
        isSupport: true,
      })),
    ];
    groups.push({
      id: `synth:main:${skillId}`,
      label: skillId,
      enabled: true,
      mainActiveSkill: 1,
      gems,
    });
  }
  const buffQualities = new Map(build.active_buff_qualities ?? []);
  const buffSupports = new Map<string, string[]>();
  for (const [buffId, supId] of build.active_buff_supports ?? []) {
    const list = buffSupports.get(buffId);
    if (list) list.push(supId);
    else buffSupports.set(buffId, [supId]);
  }
  for (const [buffId, level] of build.active_buffs ?? []) {
    if (build.skill_level?.[0] === buffId) continue;
    const gems: ParsedGemMeta[] = [
      {
        skillId: buffId,
        nameSpec: buffId,
        level,
        quality: buffQualities.get(buffId) ?? 0,
        enabled: true,
        statSetIndex: 0,
        isSupport: false,
      },
      ...(buffSupports.get(buffId) ?? []).map((supId): ParsedGemMeta => ({
        skillId: supId,
        nameSpec: supId,
        level: 1,
        quality: 0,
        enabled: true,
        statSetIndex: 0,
        isSupport: true,
      })),
    ];
    groups.push({
      id: `synth:buff:${buffId}`,
      label: buffId,
      enabled: true,
      mainActiveSkill: 1,
      gems,
    });
  }
  return groups;
}

interface NormalizedSkillGroup {
  baseKey: string;
  activeSkillId: string | null;
  label: string;
  enabled: boolean;
  level: number | null;
  quality: number | null;
  count: number | null;
  weaponSets: [boolean, boolean, boolean];
  supports: SkillGemRef[];
}

type SkillTypes = ReadonlyMap<string, Pick<UiSkillEntry, "types">>;

function normalizeSkillGroup(group: ParsedSkillGroup, skills?: SkillTypes): NormalizedSkillGroup {
  const actives = group.gems.filter((g) => !g.isSupport && (g.skillId || g.nameSpec));
  const enabledActives = actives.filter((g) => g.enabled);
  const pickIndex = Math.max(0, (group.mainActiveSkill || 1) - 1);
  const primary =
    enabledActives[pickIndex] ??
    enabledActives[0] ??
    actives[pickIndex] ??
    actives[0];
  const activeSkillId = primary?.skillId || null;
  const label = primary?.nameSpec || primary?.skillId || group.label || group.slot || group.id;
  const baseKey = activeSkillId || `label:${label.trim().toLowerCase()}`;

  const supports: SkillGemRef[] = group.gems
    .filter((g) => g.isSupport && g.enabled && (g.skillId || g.nameSpec))
    .map((g) => ({
      skillId: g.skillId || g.nameSpec,
      nameSpec: g.nameSpec || g.skillId,
      level: g.level,
      quality: g.quality,
      enabled: g.enabled,
    }))
    .sort((a, b) => a.skillId.localeCompare(b.skillId) || b.level - a.level);

  return {
    baseKey,
    activeSkillId,
    label,
    enabled: group.enabled,
    level: primary ? primary.level : null,
    quality: primary ? primary.quality : null,
    count: primary && (!skills || skills.get(primary.skillId)?.types?.includes("MultipleReservation"))
      ? primary.count ?? null : null,
    weaponSets: normalizeWeaponSets(group.sets),
    supports,
  };
}

function keyGroups(groups: readonly ParsedSkillGroup[], skills?: SkillTypes): Map<string, NormalizedSkillGroup> {
  const counts = new Map<string, number>();
  const out = new Map<string, NormalizedSkillGroup>();
  for (const group of groups) {
    if (!group.gems.length && !group.label.trim()) continue;
    const norm = normalizeSkillGroup(group, skills);
    const idx = counts.get(norm.baseKey) ?? 0;
    counts.set(norm.baseKey, idx + 1);
    const key = idx === 0 ? norm.baseKey : `${norm.baseKey}#${idx}`;
    out.set(key, norm);
  }
  return out;
}

const SKILL_STATUS_ORDER: Record<SkillGroupDiffStatus, number> = {
  changed: 0,
  added: 1,
  removed: 2,
};

export function diffSkillGroups(
  current: SkillStageSlice,
  reference: SkillStageSlice,
  skills?: SkillTypes,
): SkillGroupDiff[] {
  const groups = ({ build, skillGroups }: SkillStageSlice) =>
    skillGroups?.length ? skillGroups : build.reservation_groups?.length ? build.reservation_groups : synthesizeSkillGroups(build);
  const curMap = keyGroups(groups(current), skills);
  const refMap = keyGroups(groups(reference), skills);
  const allKeys = new Set([...curMap.keys(), ...refMap.keys()]);
  const mainSkillId = current.build.skill_level?.[0] ?? reference.build.skill_level?.[0] ?? null;

  const diffs: SkillGroupDiff[] = [];
  for (const key of allKeys) {
    const cur = curMap.get(key);
    const ref = refMap.get(key);
    if (cur && !ref) {
      diffs.push({
        key,
        status: "added",
        activeSkillId: cur.activeSkillId,
        label: cur.label,
        curEnabled: cur.enabled,
        refEnabled: false,
        curLevel: cur.level,
        refLevel: null,
        curQuality: cur.quality,
        refQuality: null,
        curCount: cur.count,
        refCount: null,
        curWeaponSets: cur.weaponSets,
        refWeaponSets: null,
        weaponSetsChanged: false,
        curSupports: cur.supports,
        refSupports: [],
        addedSupports: cur.supports,
        removedSupports: [],
        changedSupports: [],
      });
      continue;
    }
    if (!cur && ref) {
      diffs.push({
        key,
        status: "removed",
        activeSkillId: ref.activeSkillId,
        label: ref.label,
        curEnabled: false,
        refEnabled: ref.enabled,
        curLevel: null,
        refLevel: ref.level,
        curQuality: null,
        refQuality: ref.quality,
        curCount: null,
        refCount: ref.count,
        curWeaponSets: null,
        refWeaponSets: ref.weaponSets,
        weaponSetsChanged: false,
        curSupports: [],
        refSupports: ref.supports,
        addedSupports: [],
        removedSupports: ref.supports,
        changedSupports: [],
      });
      continue;
    }
    if (!cur || !ref) continue;

    const curSupMap = new Map(cur.supports.map((s) => [s.skillId, s]));
    const refSupMap = new Map(ref.supports.map((s) => [s.skillId, s]));
    const addedSupports: SkillGemRef[] = [];
    const removedSupports: SkillGemRef[] = [];
    const changedSupports: SkillSupportDelta[] = [];

    for (const [id, sup] of curSupMap) {
      const other = refSupMap.get(id);
      if (!other) {
        addedSupports.push(sup);
      } else if (sup.level !== other.level || sup.quality !== other.quality) {
        changedSupports.push({
          skillId: id,
          nameSpec: sup.nameSpec || other.nameSpec,
          curLevel: sup.level,
          refLevel: other.level,
          curQuality: sup.quality,
          refQuality: other.quality,
        });
      }
    }
    for (const [id, sup] of refSupMap) {
      if (!curSupMap.has(id)) removedSupports.push(sup);
    }

    const weaponSetsChanged = !weaponSetsEqual(cur.weaponSets, ref.weaponSets);
    const hasDiff =
      cur.enabled !== ref.enabled ||
      cur.level !== ref.level ||
      cur.quality !== ref.quality ||
      cur.count !== ref.count ||
      weaponSetsChanged ||
      addedSupports.length > 0 ||
      removedSupports.length > 0 ||
      changedSupports.length > 0;

    if (!hasDiff) continue;

    diffs.push({
      key,
      status: "changed",
      activeSkillId: cur.activeSkillId ?? ref.activeSkillId,
      label: cur.label || ref.label,
      curEnabled: cur.enabled,
      refEnabled: ref.enabled,
      curLevel: cur.level,
      refLevel: ref.level,
      curQuality: cur.quality,
      refQuality: ref.quality,
      curCount: cur.count,
      refCount: ref.count,
      curWeaponSets: cur.weaponSets,
      refWeaponSets: ref.weaponSets,
      weaponSetsChanged,
      curSupports: cur.supports,
      refSupports: ref.supports,
      addedSupports,
      removedSupports,
      changedSupports,
    });
  }

  return diffs.sort((a, b) => {
    const aMain = a.activeSkillId && a.activeSkillId === mainSkillId ? 0 : 1;
    const bMain = b.activeSkillId && b.activeSkillId === mainSkillId ? 0 : 1;
    return (
      aMain - bMain ||
      SKILL_STATUS_ORDER[a.status] - SKILL_STATUS_ORDER[b.status] ||
      a.label.localeCompare(b.label)
    );
  });
}

/* ── Refresh preview diff summary ── */

export interface StageRefreshDiffOptions extends JewelDiffOptions {
  skillById?: SkillTypes;
  baseById?: ReadonlyMap<string, UiBaseItem>;
}

export interface StageRefreshDiff {
  gear: GearSlotDiff[];
  passives: PassiveDiffResult;
  skills: SkillGroupDiff[];
  jewels: JewelSocketDiff[];
  scenario: ScenarioDiffRow[];
  levelBefore: number;
  levelAfter: number;
  classBefore: string | null;
  classAfter: string | null;
  ascBefore: string;
  ascAfter: string;
}

/**
 * Computes the concrete delta when replacing `currentStage` with `incomingStage`.
 * Positive/added entries represent what the incoming stage adds; removed entries
 * represent what the current stage has that the incoming stage drops.
 */
export function diffStageRefresh(
  currentStage: BuildStageEntry,
  incomingStage: BuildStageEntry,
  options: StageRefreshDiffOptions = {},
): StageRefreshDiff {
  const gear = diffEquippedSlots(incomingStage, currentStage, options.baseById);
  const passives = diffPassives(
    incomingStage.build.allocated_passives,
    currentStage.build.allocated_passives,
    options.passiveById,
    options.localizePassive,
  );
  const skills = diffSkillGroups(incomingStage, currentStage, options.skillById);
  const jewels = diffSocketedJewels(incomingStage, currentStage, options);
  const scenario = diffScenario(incomingStage.build, currentStage.build);

  return {
    gear,
    passives,
    skills,
    jewels,
    scenario,
    levelBefore: currentStage.build.level,
    levelAfter: incomingStage.build.level,
    classBefore: currentStage.build.class_name ?? null,
    classAfter: incomingStage.build.class_name ?? null,
    ascBefore: currentStage.ascendancyName ?? currentStage.importSummary?.ascendancy_name ?? "",
    ascAfter: incomingStage.ascendancyName ?? incomingStage.importSummary?.ascendancy_name ?? "",
  };
}
