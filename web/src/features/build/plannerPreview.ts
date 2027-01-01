import type { CatalogIndex } from "../../engine/catalog";
import { formatSocketLabelById } from "../../engine/jewelRadius";
import { assignBasesToPaperSlots, PAPER_SLOTS, PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { isReward } from "../../engine/questRewards";
import type { ActiveMarket } from "../../engine/realm";
import type { BuildStageEntry } from "../../engine/workspaceStore";
import type { Locale } from "../../i18n/types";
import { diffEquippedSlots, diffPassives, diffSkillGroups, diffSocketedJewels } from "../compare/compareDiff";
import { buildOfficialTradeUrl } from "../trade/tradeCatalog";

/* ── .build Planner JSON Level Preview ── */

export type PlannerLevelInterval = number | [number, number];

export interface PlannerDetailEntry {
  id: string;
  weapon_set?: number;
  additional_text?: string;
  level_interval?: PlannerLevelInterval;
  support_skills?: Array<string | PlannerDetailEntry>;
}

export interface PlannerInventoryHint {
  inventory_id: string;
  slot_x?: number;
  slot_y?: number;
  unique_name?: string;
  additional_text?: string;
  level_interval?: PlannerLevelInterval;
}

export interface ParsedPlannerFile {
  name: string;
  author?: string;
  link?: string;
  description?: string;
  ascendancy?: string;
  passives: PlannerDetailEntry[];
  skills: PlannerDetailEntry[];
  inventory_slots: PlannerInventoryHint[];
}

export interface PlannerSkillPreviewItem {
  id: string;
  label: string;
  weaponSet: number;
  supports: string[];
  activeAtLevel: boolean;
  levelLabel?: string;
  note?: string;
}

export interface PlannerGearSuggestionItem {
  slotId: string;
  label: string;
  suggestionOnly: boolean;
  activeAtLevel: boolean;
  requiredLevel?: number;
  levelLabel?: string;
  summary: string;
}

export type MissingLiveValueKind = "rolled_mods" | "jewels" | "encounter" | "gem_levels" | "ascendancy";

export interface LevelPreviewReport {
  sourceKind: "planner" | "stage";
  buildName: string;
  level: number;
  levelingPointBudget: number;
  activePassiveCount: number;
  totalPassiveCount: number;
  excessOverLevelingBudget: number;
  samplePassives: string[];
  skills: PlannerSkillPreviewItem[];
  activeSkillCount: number;
  gatedSkillCount: number;
  gearSuggestions: PlannerGearSuggestionItem[];
  missingLiveValues: MissingLiveValueKind[];
}

function parseInterval(raw: unknown): PlannerLevelInterval | undefined {
  if (typeof raw === "number" && Number.isFinite(raw) && raw >= 1) return Math.floor(raw);
  if (
    Array.isArray(raw) && raw.length === 2 &&
    typeof raw[0] === "number" && typeof raw[1] === "number" &&
    Number.isFinite(raw[0]) && Number.isFinite(raw[1]) && raw[0] <= raw[1]
  ) {
    return [Math.floor(raw[0]), Math.floor(raw[1])];
  }
  return undefined;
}

function normalizeEntry(raw: unknown): PlannerDetailEntry | null {
  if (typeof raw === "string" && raw.trim()) return { id: raw.trim() };
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const obj = raw as Record<string, unknown>;
  if (typeof obj.id !== "string" || !obj.id.trim()) return null;
  const supports = Array.isArray(obj.support_skills)
    ? obj.support_skills.map(normalizeEntry).filter((s): s is PlannerDetailEntry => s !== null)
    : undefined;
  return {
    id: obj.id.trim(),
    weapon_set: typeof obj.weapon_set === "number" ? obj.weapon_set : 0,
    additional_text: typeof obj.additional_text === "string" ? obj.additional_text : undefined,
    level_interval: parseInterval(obj.level_interval),
    ...(supports?.length ? { support_skills: supports } : {}),
  };
}

function isIntervalActiveAtLevel(interval: PlannerLevelInterval | undefined, level: number): boolean {
  if (interval === undefined) return true;
  return typeof interval === "number" ? level >= interval : level >= interval[0] && level <= interval[1];
}

function formatInterval(interval: PlannerLevelInterval | undefined): string | undefined {
  if (interval === undefined) return undefined;
  return typeof interval === "number" ? `Lv.${interval}+` : `Lv.${interval[0]}–${interval[1]}`;
}

export function parsePlannerJsonForPreview(rawJson: string): ParsedPlannerFile {
  const cleaned = rawJson.replace(/^\uFEFF/, "").trim();
  if (!cleaned) throw new Error("Empty .build content");
  const parsed: unknown = JSON.parse(cleaned);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw new Error("Expected a JSON object");
  const obj = parsed as Record<string, unknown>;
  const name = typeof obj.name === "string" ? obj.name.trim() : "";
  if (!name) throw new Error("Missing planner build name");
  if (!Array.isArray(obj.passives) || !Array.isArray(obj.skills)) throw new Error("Missing passives or skills arrays");

  const inventory_slots: PlannerInventoryHint[] = Array.isArray(obj.inventory_slots)
    ? obj.inventory_slots
        .filter((h): h is Record<string, unknown> => Boolean(h) && typeof h === "object" && !Array.isArray(h) && typeof (h as Record<string, unknown>).inventory_id === "string")
        .map((h) => ({
          inventory_id: String(h.inventory_id).trim(),
          slot_x: typeof h.slot_x === "number" ? h.slot_x : 0,
          slot_y: typeof h.slot_y === "number" ? h.slot_y : 0,
          unique_name: typeof h.unique_name === "string" ? h.unique_name : undefined,
          additional_text: typeof h.additional_text === "string" ? h.additional_text : undefined,
          level_interval: parseInterval(h.level_interval),
        }))
        .filter((h) => h.inventory_id.length > 0)
    : [];

  return {
    name,
    author: typeof obj.author === "string" ? obj.author : undefined,
    link: typeof obj.link === "string" ? obj.link : undefined,
    description: typeof obj.description === "string" ? obj.description : undefined,
    ascendancy: typeof obj.ascendancy === "string" ? obj.ascendancy : undefined,
    passives: obj.passives.map(normalizeEntry).filter((e): e is PlannerDetailEntry => e !== null),
    skills: obj.skills.map(normalizeEntry).filter((e): e is PlannerDetailEntry => e !== null),
    inventory_slots,
  };
}

const clampLevel = (level: number) => Math.max(1, Math.min(100, Math.round(Number.isFinite(level) ? level : 1)));
const shortAssetLabel = (id: string) => (id.split("/").pop() ?? id).replace(/([a-z])([A-Z])/g, "$1 $2");

export function previewPlannerAtLevel(
  planner: ParsedPlannerFile,
  rawLevel: number,
  options?: { catalog?: CatalogIndex | null; localizePassive?: (id: number) => string },
): LevelPreviewReport {
  const level = clampLevel(rawLevel);
  const levelingPointBudget = Math.max(0, level - 1);
  const passiveByKey = new Map((options?.catalog?.raw.passives ?? []).map((n) => [n.key, n]));

  const activePassives = planner.passives.filter((p) => isIntervalActiveAtLevel(p.level_interval, level));
  const samplePassives = activePassives.slice(0, 10).map((entry) => {
    const node = passiveByKey.get(entry.id);
    return node ? (options?.localizePassive ? options.localizePassive(node.id) : node.name) : shortAssetLabel(entry.id);
  });

  const skills: PlannerSkillPreviewItem[] = planner.skills.map((entry) => ({
    id: entry.id,
    label: shortAssetLabel(entry.id),
    weaponSet: entry.weapon_set ?? 0,
    supports: (entry.support_skills ?? [])
      .map((s) => (typeof s === "string" ? { id: s } : s))
      .filter((s) => isIntervalActiveAtLevel(s.level_interval, level))
      .map((s) => shortAssetLabel(s.id)),
    activeAtLevel: isIntervalActiveAtLevel(entry.level_interval, level),
    levelLabel: formatInterval(entry.level_interval),
    note: entry.additional_text,
  }));

  const gearSuggestions: PlannerGearSuggestionItem[] = planner.inventory_slots.map((slot) => ({
    slotId: slot.inventory_id,
    label: slot.inventory_id,
    suggestionOnly: true,
    activeAtLevel: isIntervalActiveAtLevel(slot.level_interval, level),
    levelLabel: formatInterval(slot.level_interval),
    summary: [slot.unique_name, slot.additional_text?.split("\n")[0]].filter(Boolean).join(" · ") || slot.inventory_id,
  }));

  const missingLiveValues: MissingLiveValueKind[] = ["rolled_mods", "jewels", "encounter"];
  if (planner.skills.some((s) => !s.additional_text || !/^Level\s+\d+/i.test(s.additional_text))) missingLiveValues.push("gem_levels");
  if (!planner.ascendancy) missingLiveValues.push("ascendancy");

  const activeSkillCount = skills.filter((s) => s.activeAtLevel).length;
  return {
    sourceKind: "planner",
    buildName: planner.name,
    level,
    levelingPointBudget,
    activePassiveCount: activePassives.length,
    totalPassiveCount: planner.passives.length,
    excessOverLevelingBudget: Math.max(0, activePassives.length - levelingPointBudget),
    samplePassives,
    skills,
    activeSkillCount,
    gatedSkillCount: skills.length - activeSkillCount,
    gearSuggestions,
    missingLiveValues,
  };
}

export function previewCurrentStageAtLevel(
  stage: BuildStageEntry,
  buildName: string,
  rawLevel: number,
  options?: {
    catalog?: CatalogIndex | null;
    localizePassive?: (id: number) => string;
    localizeSkill?: (id: string) => string;
    localizeBase?: (id: string) => string;
  },
): LevelPreviewReport {
  if (stage.plannerSource) {
    try {
      return previewPlannerAtLevel(parsePlannerJsonForPreview(stage.plannerSource), rawLevel, options);
    } catch {
      // Fall back to live stage synthesis when stored plannerSource is invalid.
    }
  }

  const level = clampLevel(rawLevel);
  const levelingPointBudget = Math.max(0, level - 1);
  const allocated = (stage.build.allocated_passives ?? []).filter((id) => !isReward(id));
  const locSkill = (id: string, fallback?: string) => options?.localizeSkill ? options.localizeSkill(id) : (fallback || id);
  const gemReq = (gemLv: number) => (gemLv <= 1 ? 1 : Math.min(90, gemLv * 4 - 2));

  const skills: PlannerSkillPreviewItem[] = [];
  for (const group of stage.skillGroups ?? []) {
    if (!group.enabled) continue;
    const activeGems = group.gems.filter((g) => !g.isSupport && g.enabled);
    const chosen = activeGems[Math.max(0, group.mainActiveSkill - 1)] ?? activeGems[0];
    if (!chosen) continue;
    skills.push({
      id: chosen.skillId,
      label: locSkill(chosen.skillId, chosen.nameSpec),
      weaponSet: group.sets ? group.sets.findIndex(Boolean) + 1 : 0,
      supports: group.gems.filter((g) => g.isSupport && g.enabled).map((s) => locSkill(s.skillId, s.nameSpec)),
      activeAtLevel: level >= gemReq(chosen.level),
      levelLabel: `Gem Lv.${chosen.level}`,
    });
  }
  if (skills.length === 0 && stage.build.skill_level) {
    const [skillId, gemLv] = stage.build.skill_level;
    skills.push({
      id: skillId,
      label: locSkill(skillId),
      weaponSet: stage.activeWeaponSet ?? 1,
      supports: (stage.build.linked_supports ?? []).map((id) => locSkill(id)),
      activeAtLevel: level >= gemReq(gemLv),
      levelLabel: `Gem Lv.${gemLv}`,
    });
  }

  const vaultById = new Map((stage.vaultItems ?? []).map((item) => [item.id, item]));
  const boundBases = assignBasesToPaperSlots(stage.build.equipped_bases, options?.catalog?.baseById, {
    slotItemIds: stage.slotItemIds,
    slotItemTexts: stage.slotItemTexts,
  });

  const gearSuggestions: PlannerGearSuggestionItem[] = [];
  for (const slot of PAPER_SLOTS) {
    const item = stage.slotItemIds?.[slot.id] ? vaultById.get(stage.slotItemIds[slot.id]!) : undefined;
    const base = boundBases.get(slot.id);
    if (!item && !base) continue;
    const requiredLevel = item?.levelReq ?? (base ? options?.catalog?.baseById.get(base.baseId)?.drop_level : undefined);
    gearSuggestions.push({
      slotId: slot.id,
      label: slot.id,
      suggestionOnly: !item,
      activeAtLevel: requiredLevel === undefined || level >= requiredLevel,
      requiredLevel,
      summary: item?.title || (base && options?.localizeBase ? options.localizeBase(base.baseId) : base?.baseId) || slot.id,
    });
  }

  const missingLiveValues: MissingLiveValueKind[] = [];
  if (!stage.vaultItems?.length) missingLiveValues.push("rolled_mods");
  if (!stage.build.socketed_jewels?.length) missingLiveValues.push("jewels");
  if (!stage.ascendancyName) missingLiveValues.push("ascendancy");

  const activeSkillCount = skills.filter((s) => s.activeAtLevel).length;
  return {
    sourceKind: "stage",
    buildName,
    level,
    levelingPointBudget,
    activePassiveCount: Math.min(allocated.length, levelingPointBudget),
    totalPassiveCount: allocated.length,
    excessOverLevelingBudget: Math.max(0, allocated.length - levelingPointBudget),
    samplePassives: allocated.slice(0, 10).map((id) => (options?.localizePassive ? options.localizePassive(id) : `#${id}`)),
    skills,
    activeSkillCount,
    gatedSkillCount: skills.length - activeSkillCount,
    gearSuggestions,
    missingLiveValues,
  };
}

/* ── Structured .build Export Omission Report ── */

export type ExportOmissionCategory = "passive_variants" | "passives" | "gem_corruption" | "weapon_masks" | "skills" | "items";

export interface CategorizedOmissions {
  category: ExportOmissionCategory;
  entries: string[];
}

export function categorizePlannerExportWarnings(warnings: readonly string[]): CategorizedOmissions[] {
  const buckets = new Map<ExportOmissionCategory, string[]>();
  const push = (cat: ExportOmissionCategory, value: string) => {
    const list = buckets.get(cat);
    if (list) list.push(value);
    else buckets.set(cat, [value]);
  };
  for (const raw of warnings) {
    const s = raw.trim();
    if (!s) continue;
    if (s.startsWith("Variant ")) push("passive_variants", s.slice(8));
    else if (s.startsWith("Passive ")) push("passives", s.slice(8));
    else if (s.startsWith("Gem corruption ")) push("gem_corruption", s.slice(15));
    else if (s.startsWith("Weapon mask ")) push("weapon_masks", s.slice(12));
    else if (/^(?:Jewel |Squire |Prospero|Charm [4-6]|Incursion|Arm |Leg )/i.test(s) || s.includes("Slot")) push("items", s);
    else push("skills", s);
  }
  const order: ExportOmissionCategory[] = ["items", "skills", "gem_corruption", "weapon_masks", "passives", "passive_variants"];
  return order.filter((cat) => buckets.has(cat)).map((cat) => ({ category: cat, entries: buckets.get(cat)! }));
}

/* ── Privacy-Safe Localized Markdown Upgrade Checklist ── */

const PRIVATE_URL_RE =
  /https?:\/\/(?:[a-z0-9-]+\.)*(?:wegame\.com\.cn|wegame\.com|qq\.com|pathofexile\.com\/account\/view-profile)[^\s)>\]"'`]*/gi;

export function sanitizePrivateLinks(text: string): { text: string; strippedCount: number } {
  let strippedCount = 0;
  const sanitized = text.replace(PRIVATE_URL_RE, () => {
    strippedCount += 1;
    return "[private link omitted]";
  });
  return { text: sanitized, strippedCount };
}

interface ChecklistLabels {
  heading: string; targetLine: string; marketLine: string; tradeLink: string;
  gearHeading: string; gearNoDiff: string; gearTargetRolls: string;
  passivesHeading: string; passivesAllocate: string; passivesRefund: string; passivesCurrent: string;
  skillsHeading: string; skillsNoDiff: string; jewelsHeading: string; notesHeading: string; emptySlot: string;
}

const LABELS_BY_LOCALE: Record<Locale, ChecklistLabels> = {
  en: {
    heading: "Upgrade Checklist", targetLine: "Target", marketLine: "Active Market", tradeLink: "Official Trade",
    gearHeading: "Gear Upgrades", gearNoDiff: "No gear slot differences detected.", gearTargetRolls: "Target rolls",
    passivesHeading: "Passive Tree Order & Changes", passivesAllocate: "Allocate", passivesRefund: "Refund",
    passivesCurrent: "Allocated keystones & notables", skillsHeading: "Skills, Gems & Links",
    skillsNoDiff: "No skill group differences detected.", jewelsHeading: "Socketed Jewels", notesHeading: "Notes", emptySlot: "(Empty)",
  },
  "zh-CN": {
    heading: "构筑升级清单", targetLine: "目标构筑", marketLine: "当前市集", tradeLink: "官方市集搜索",
    gearHeading: "装备升级项", gearNoDiff: "未检测到装备槽位差异。", gearTargetRolls: "目标词缀参考",
    passivesHeading: "天赋树加点与调整", passivesAllocate: "新增投入", passivesRefund: "洗点移除",
    passivesCurrent: "当前核心与基石天赋", skillsHeading: "技能、宝石与连接",
    skillsNoDiff: "未检测到技能组差异。", jewelsHeading: "天赋树珠宝插槽", notesHeading: "构筑备注", emptySlot: "（空）",
  },
  "zh-TW": {
    heading: "構築升級清單", targetLine: "目標構築", marketLine: "目前市集", tradeLink: "官方市集搜尋",
    gearHeading: "裝備升級項", gearNoDiff: "未偵測到裝備欄位差異。", gearTargetRolls: "目標詞綴參考",
    passivesHeading: "天賦樹配置與調整", passivesAllocate: "新增投入", passivesRefund: "重置移除",
    passivesCurrent: "目前核心與關鍵天賦", skillsHeading: "技能、寶石與連線",
    skillsNoDiff: "未偵測到技能組差異。", jewelsHeading: "天賦樹珠寶插槽", notesHeading: "構築備註", emptySlot: "（空）",
  },
};

export interface UpgradeChecklistInput {
  locale: Locale;
  currentName: string;
  currentStage: BuildStageEntry;
  targetName?: string;
  targetStage?: BuildStageEntry | null;
  activeMarket: Pick<ActiveMarket, "realm" | "league">;
  includePrivateInfo?: boolean;
  catalog?: CatalogIndex | null;
  slotLabel?: (slot: PaperSlotId) => string;
  localizeBase?: (id: string) => string;
  localizePassive?: (id: number) => string;
  localizeSkill?: (id: string) => string;
  localizeAscendancy?: (id: string, fallback: string) => string;
  formatSocketNear?: (notableName: string) => string;
}

export interface UpgradeChecklistResult {
  markdown: string;
  tradeUrl: string;
  strippedPrivateLinks: number;
  omittedNotes: boolean;
}

export function generateUpgradeChecklistMarkdown(input: UpgradeChecklistInput): UpgradeChecklistResult {
  const {
    locale, currentName, currentStage, targetName, targetStage, activeMarket,
    includePrivateInfo = false, catalog,
    slotLabel = (slot) => PAPER_SLOT_MAP.get(slot)?.id ?? slot,
    localizeBase = (id) => id,
    localizePassive = (id) => catalog?.passiveById.get(id)?.name ?? `#${id}`,
    localizeSkill = (id) => catalog?.skillById.get(id)?.name ?? id,
    localizeAscendancy = (_id, fallback) => fallback,
    formatSocketNear,
  } = input;

  const L = LABELS_BY_LOCALE[locale];
  const tradeUrl = buildOfficialTradeUrl(activeMarket.realm, activeMarket.league);
  let strippedPrivateLinks = 0;
  const clean = (raw: string): string => {
    if (includePrivateInfo) return raw;
    const res = sanitizePrivateLinks(raw);
    strippedPrivateLinks += res.strippedCount;
    return res.text;
  };

  const lines: string[] = [];
  const asc = currentStage.ascendancyName || currentStage.build.class_name || "Character";
  const marketLabel = `${activeMarket.realm === "cn" ? "CN" : "INTL"} · ${activeMarket.league || "Standard"}`;

  lines.push(`# ${L.heading}: ${clean(currentName)}`, "");
  lines.push(`- ${localizeAscendancy(asc, asc)} · Lv.${currentStage.build.level}`);
  if (targetStage && targetName) lines.push(`- ${L.targetLine}: ${clean(targetName)} (Lv.${targetStage.build.level})`);
  lines.push(`- ${L.marketLine}: ${marketLabel} — [${L.tradeLink}](${tradeUrl})`);

  // 1. Gear Upgrades
  lines.push("", `## ${L.gearHeading}`);
  if (targetStage) {
    const gearDiff = diffEquippedSlots(targetStage, currentStage, catalog?.baseById);
    if (gearDiff.length === 0) lines.push(`- ${L.gearNoDiff}`);
    for (const row of gearDiff) {
      const have = clean(row.refItem?.title || (row.refBaseId ? localizeBase(row.refBaseId) : L.emptySlot));
      const want = clean(row.curItem?.title || (row.curBaseId ? localizeBase(row.curBaseId) : L.emptySlot));
      lines.push(`- [ ] **${slotLabel(row.slot)}**: ${have} -> **${want}** ([${L.tradeLink}](${tradeUrl}))`);
      const rolls = row.curItem ? [...row.curItem.implicits, ...row.curItem.explicits].slice(0, 4) : [];
      if (rolls.length > 0) lines.push(`  - ${L.gearTargetRolls}: ${rolls.map(clean).join("; ")}`);
    }
  } else {
    const vaultById = new Map((currentStage.vaultItems ?? []).map((item) => [item.id, item]));
    const boundBases = assignBasesToPaperSlots(currentStage.build.equipped_bases, catalog?.baseById, {
      slotItemIds: currentStage.slotItemIds,
      slotItemTexts: currentStage.slotItemTexts,
    });
    for (const slot of PAPER_SLOTS.filter((s) => s.section === "body")) {
      const item = currentStage.slotItemIds?.[slot.id] ? vaultById.get(currentStage.slotItemIds[slot.id]!) : undefined;
      const base = boundBases.get(slot.id);
      const label = clean(item?.title || (base ? localizeBase(base.baseId) : L.emptySlot));
      lines.push(`- [ ] **${slotLabel(slot.id)}**: ${label} ([${L.tradeLink}](${tradeUrl}))`);
    }
  }

  // 2. Passive Tree Order & Changes
  lines.push("", `## ${L.passivesHeading}`);
  if (targetStage) {
    const pDiff = diffPassives(targetStage.build.allocated_passives, currentStage.build.allocated_passives, catalog?.passiveById, localizePassive);
    lines.push(`- +${pDiff.added.length} / -${pDiff.removed.length} (shared: ${pDiff.sharedCount})`);
    for (const node of pDiff.added.filter((n) => n.kind === "keystone" || n.kind === "notable").slice(0, 16)) {
      lines.push(`- [ ] ${L.passivesAllocate}: ${localizePassive(node.id)}`);
    }
    for (const node of pDiff.removed.filter((n) => n.kind === "keystone" || n.kind === "notable").slice(0, 10)) {
      lines.push(`- [ ] ${L.passivesRefund}: ${localizePassive(node.id)}`);
    }
  } else {
    const allocated = (currentStage.build.allocated_passives ?? []).filter((id) => !isReward(id));
    lines.push(`- ${L.passivesCurrent}: ${allocated.length} pts (Lv.${currentStage.build.level} budget: ${Math.max(0, currentStage.build.level - 1)} + quest)`);
    for (const id of allocated.filter((n) => { const k = catalog?.passiveById.get(n)?.kind; return k === "keystone" || k === "notable"; }).slice(0, 16)) {
      lines.push(`- [ ] ${localizePassive(id)}`);
    }
  }

  // 3. Skills, Gems & Links
  lines.push("", `## ${L.skillsHeading}`);
  if (targetStage) {
    const sDiff = diffSkillGroups(targetStage, currentStage, catalog?.skillById);
    if (sDiff.length === 0) lines.push(`- ${L.skillsNoDiff}`);
    for (const s of sDiff) {
      const name = s.activeSkillId ? localizeSkill(s.activeSkillId) : clean(s.label);
      const parts: string[] = [];
      if (s.curLevel !== undefined && s.refLevel !== undefined && s.curLevel !== s.refLevel) parts.push(`Lv.${s.refLevel} -> Lv.${s.curLevel}`);
      else if (s.curLevel !== undefined) parts.push(`Lv.${s.curLevel}`);
      if (s.curCount !== s.refCount) parts.push(`×${s.refCount ?? "?"} -> ×${s.curCount ?? "?"}`);
      if (s.addedSupports.length) parts.push(`+${s.addedSupports.map((g) => localizeSkill(g.skillId)).join(", ")}`);
      if (s.removedSupports.length) parts.push(`-${s.removedSupports.map((g) => localizeSkill(g.skillId)).join(", ")}`);
      lines.push(`- [ ] **${name}** (${s.status}${parts.length ? ` · ${parts.join(" · ")}` : ""})`);
    }
  } else {
    const groups = (currentStage.skillGroups ?? []).filter((g) => g.enabled);
    for (const g of groups) {
      const actives = g.gems.filter((gem) => !gem.isSupport && gem.enabled);
      const main = actives[Math.max(0, g.mainActiveSkill - 1)] ?? actives[0];
      if (!main) continue;
      const supports = g.gems.filter((gem) => gem.isSupport && gem.enabled).map((gem) => localizeSkill(gem.skillId));
      lines.push(`- [ ] **${localizeSkill(main.skillId)}** (Lv.${main.level} Q${main.quality}%)${supports.length ? ` — ${supports.join(" + ")}` : ""}`);
    }
    if (groups.length === 0 && currentStage.build.skill_level) {
      const [id, lv] = currentStage.build.skill_level;
      const supports = (currentStage.build.linked_supports ?? []).map(localizeSkill);
      lines.push(`- [ ] **${localizeSkill(id)}** (Lv.${lv})${supports.length ? ` — ${supports.join(" + ")}` : ""}`);
    }
  }

  // 4. Socketed Jewels
  const jewelDiffs = targetStage
    ? diffSocketedJewels(targetStage, currentStage, { passives: catalog?.raw.passives, passiveById: catalog?.passiveById, localizePassive, formatSocketNear })
    : [];
  const standaloneSockets = !targetStage ? Object.entries(currentStage.jewelSocketItemIds ?? {}) : [];
  if (jewelDiffs.length > 0 || standaloneSockets.length > 0) {
    lines.push("", `## ${L.jewelsHeading}`);
    if (targetStage) {
      for (const j of jewelDiffs) lines.push(`- [ ] **${j.socketLabel}** (${j.status}): ${clean(j.curItem?.title || L.emptySlot)}`);
    } else {
      const vaultById = new Map((currentStage.vaultItems ?? []).map((item) => [item.id, item]));
      for (const [key, itemId] of standaloneSockets) {
        const socketId = Number(key);
        const label = formatSocketLabelById(
          socketId,
          catalog?.raw.passives,
          catalog?.passiveById,
          localizePassive,
          formatSocketNear,
        );
        const item = vaultById.get(itemId);
        lines.push(`- [ ] **${label}**: ${clean(item?.title || item?.baseName || itemId)}`);
      }
    }
  }

  // 5. Private Notes (opt-in ONLY)
  const rawNotes = currentStage.notes?.trim() ?? "";
  const omittedNotes = !includePrivateInfo && rawNotes.length > 0;
  if (includePrivateInfo && rawNotes.length > 0) lines.push("", `## ${L.notesHeading}`, "", rawNotes);

  return { markdown: lines.join("\n"), tradeUrl, strippedPrivateLinks, omittedNotes };
}
