/**
 * Shareable comparison snapshot codec (`pobr-cmp1:`), split-view layout persistence,
 * passive tree compare-overlay handoff, and cross-realm comparison helpers.
 *
 * Strictly strips private fields (seller info, notes, WeGame share URLs, account tokens)
 * and allowlists canonical BuildSpec properties so imported snapshots stay compatible
 * with Rust's `#[serde(deny_unknown_fields)]`.
 */
import { isRealmId, type RealmId } from "../../engine/realm";
import {
  METRIC_IDS,
  type BuildSpec,
  type MetricId,
  type ScenarioSpec,
  type SourceDomain,
  type SourcePacket,
  type SourceProvenance,
  type SupportSpec,
} from "../../engine/types";
import {
  createBlankStage,
  validScenario,
  validStage,
  type BuildStageEntry,
} from "../../engine/workspaceStore";

/* ── Split-view layout persistence ── */

export const SPLIT_LAYOUT_STORAGE_KEY = "pobr.splitLayout.v1";

export interface SplitLayoutPrefs {
  gearTradeSplit: boolean;
  treeJewelSplit: boolean;
}

export const DEFAULT_SPLIT_LAYOUT: SplitLayoutPrefs = {
  gearTradeSplit: false,
  treeJewelSplit: false,
};

function resolveLocalStorage(storage?: Storage | null): Storage | null {
  if (storage !== undefined) return storage;
  try {
    return typeof globalThis.localStorage !== "undefined" ? globalThis.localStorage : null;
  } catch {
    return null;
  }
}

function resolveSessionStorage(storage?: Storage | null): Storage | null {
  if (storage !== undefined) return storage;
  try {
    return typeof globalThis.sessionStorage !== "undefined" ? globalThis.sessionStorage : null;
  } catch {
    return null;
  }
}

export function loadSplitLayout(storage?: Storage | null): SplitLayoutPrefs {
  const store = resolveLocalStorage(storage);
  if (!store) return { ...DEFAULT_SPLIT_LAYOUT };
  try {
    const raw = store.getItem(SPLIT_LAYOUT_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_SPLIT_LAYOUT };
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed)) return { ...DEFAULT_SPLIT_LAYOUT };
    return {
      gearTradeSplit: parsed.gearTradeSplit === true,
      treeJewelSplit: parsed.treeJewelSplit === true,
    };
  } catch {
    return { ...DEFAULT_SPLIT_LAYOUT };
  }
}

export function saveSplitLayout(prefs: SplitLayoutPrefs, storage?: Storage | null): boolean {
  const store = resolveLocalStorage(storage);
  if (!store) return false;
  try {
    store.setItem(
      SPLIT_LAYOUT_STORAGE_KEY,
      JSON.stringify({
        gearTradeSplit: Boolean(prefs.gearTradeSplit),
        treeJewelSplit: Boolean(prefs.treeJewelSplit),
      }),
    );
    return true;
  } catch {
    return false;
  }
}

export function updateSplitLayout(
  patch: Partial<SplitLayoutPrefs>,
  storage?: Storage | null,
): SplitLayoutPrefs {
  const next: SplitLayoutPrefs = { ...loadSplitLayout(storage), ...patch };
  saveSplitLayout(next, storage);
  return next;
}

/* ── Passive tree compare overlay handoff (sessionStorage) ── */

export const TREE_COMPARE_OVERLAY_KEY = "pobr.treeCompareOverlay.v1";

export interface TreeCompareOverlay {
  label: string;
  /** Passive IDs allocated in current build only. */
  added: number[];
  /** Passive IDs allocated in target build only. */
  removed: number[];
  createdAt: number;
}

function sanitizeNodeIdList(raw: unknown): number[] {
  if (!Array.isArray(raw)) return [];
  const out: number[] = [];
  const seen = new Set<number>();
  for (const v of raw) {
    if (typeof v === "number" && Number.isInteger(v) && v > 0 && !seen.has(v)) {
      seen.add(v);
      out.push(v);
      if (out.length >= 2048) break;
    }
  }
  return out;
}

export function writeTreeCompareOverlay(
  overlay: TreeCompareOverlay,
  storage?: Storage | null,
): boolean {
  const store = resolveSessionStorage(storage);
  if (!store) return false;
  try {
    const clean: TreeCompareOverlay = {
      label: sanitizeLabel(overlay.label, 120) || "Target",
      added: sanitizeNodeIdList(overlay.added),
      removed: sanitizeNodeIdList(overlay.removed),
      createdAt: Number.isFinite(overlay.createdAt) ? overlay.createdAt : Date.now(),
    };
    store.setItem(TREE_COMPARE_OVERLAY_KEY, JSON.stringify(clean));
    return true;
  } catch {
    return false;
  }
}

export function readTreeCompareOverlay(storage?: Storage | null): TreeCompareOverlay | null {
  const store = resolveSessionStorage(storage);
  if (!store) return null;
  try {
    const raw = store.getItem(TREE_COMPARE_OVERLAY_KEY);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed)) return null;
    const label = sanitizeLabel(parsed.label, 120);
    const added = sanitizeNodeIdList(parsed.added);
    const removed = sanitizeNodeIdList(parsed.removed);
    if (!label || (added.length === 0 && removed.length === 0)) return null;
    const createdAt =
      typeof parsed.createdAt === "number" && Number.isFinite(parsed.createdAt)
        ? parsed.createdAt
        : Date.now();
    return { label, added, removed, createdAt };
  } catch {
    return null;
  }
}

export function clearTreeCompareOverlay(storage?: Storage | null): void {
  const store = resolveSessionStorage(storage);
  if (!store) return;
  try {
    store.removeItem(TREE_COMPARE_OVERLAY_KEY);
  } catch {
    // Ignore storage restrictions.
  }
}

/* ── Passive tree sidebar intent handoff (sessionStorage) ── */

export const TREE_SIDEBAR_INTENT_KEY = "pobr.treeSidebarIntent.v1";

export type TreeSidebarIntent = "route" | "power" | "attr" | "summary";

const VALID_TREE_INTENTS = new Set<TreeSidebarIntent>(["route", "power", "attr", "summary"]);

export function writeTreeSidebarIntent(
  tab: TreeSidebarIntent,
  storage?: Storage | null,
): boolean {
  const store = resolveSessionStorage(storage);
  if (!store) return false;
  try {
    store.setItem(TREE_SIDEBAR_INTENT_KEY, tab);
    return true;
  } catch {
    return false;
  }
}

export function consumeTreeSidebarIntent(storage?: Storage | null): TreeSidebarIntent | null {
  const store = resolveSessionStorage(storage);
  if (!store) return null;
  try {
    const raw = store.getItem(TREE_SIDEBAR_INTENT_KEY);
    if (!raw) return null;
    store.removeItem(TREE_SIDEBAR_INTENT_KEY);
    return VALID_TREE_INTENTS.has(raw as TreeSidebarIntent) ? (raw as TreeSidebarIntent) : null;
  } catch {
    return null;
  }
}

/* ── Patch mismatch & dual-language helpers ── */

export interface PatchMismatchInfo {
  loadedPatch: string;
  comparedPatch: string;
}

function normalizePatchTag(raw: string | undefined | null): string {
  if (!raw) return "";
  const trimmed = raw.trim();
  if (!trimmed || trimmed.toLowerCase() === "unknown") return "";
  return trimmed;
}

export function detectPatchMismatch(
  loadedPatch: string | undefined | null,
  comparedPatch: string | undefined | null,
): PatchMismatchInfo | null {
  const loaded = normalizePatchTag(loadedPatch);
  const compared = normalizePatchTag(comparedPatch);
  if (!loaded || !compared) return null;
  if (loaded.toLowerCase() === compared.toLowerCase()) return null;
  return { loadedPatch: loaded, comparedPatch: compared };
}

export interface StageWithPatch extends BuildStageEntry {
  game_patch?: string;
  gamePatch?: string;
}

export function extractStageGamePatch(stage: StageWithPatch | undefined): string | undefined {
  if (!stage) return undefined;
  if (typeof stage.game_patch === "string") {
    const clean = normalizePatchTag(stage.game_patch);
    if (clean) return clean;
  }
  if (typeof stage.gamePatch === "string") {
    const clean = normalizePatchTag(stage.gamePatch);
    if (clean) return clean;
  }
  return undefined;
}

/**
 * Formats a localized label paired with its original/alternate-language label when both differ.
 */
export function formatDualLanguageTerm(
  localized: string,
  original: string | undefined | null,
): string {
  const loc = localized.trim();
  const orig = original?.trim() ?? "";
  if (!loc) return orig;
  if (!orig || loc.toLowerCase() === orig.toLowerCase()) return loc;
  return `${loc} (${orig})`;
}

/* ── Shareable comparison snapshot (`pobr-cmp1:`) ── */

export const COMPARE_SNAPSHOT_PREFIX = "pobr-cmp1:";
export const MAX_COMPARE_SNAPSHOT_CHARS = 262_144;
export const MAX_COMPARE_SNAPSHOT_BYTES = 262_144;

export interface CompareSnapshotSide {
  label: string;
  realm: RealmId;
  build: BuildSpec;
  metrics: Partial<Record<MetricId, number>>;
  complete: boolean;
  unsupportedCount: number;
}

export interface CompareSnapshotV1 {
  version: 1;
  createdAt: string;
  gamePatch: string;
  goalMetric: MetricId;
  useCommonEncounter: boolean;
  current: CompareSnapshotSide;
  target: CompareSnapshotSide;
}

export type CompareSnapshotDecodeResult =
  | { ok: true; snapshot: CompareSnapshotV1 }
  | { ok: false; error: "empty" | "too_large" | "invalid" };

const METRIC_ID_SET = new Set<string>(METRIC_IDS);

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

// Patterns that must never survive into a shared snapshot.
const WEGAME_OR_URL_RE = /https?:\/\/\S+/gi;
const SENSITIVE_TOKEN_RE =
  /\b(?:poesessid|account[_-]?token|access[_-]?token|auth[_-]?token|cookie|bearer|whisper[_-]?token)\s*[:=]\s*\S+/gi;
const SELLER_WHISPER_LINE_RE = /^\s*(?:@\S+|Note\s*[:：]|Seller\s*[:：]|Account\s*[:：]|Whisper\s*[:：]).*$/gim;

function stripPrivateText(raw: string): string {
  return raw
    .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, "")
    .replace(SELLER_WHISPER_LINE_RE, "")
    .replace(WEGAME_OR_URL_RE, "")
    .replace(SENSITIVE_TOKEN_RE, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

function sanitizeLabel(raw: unknown, maxLen: number): string {
  if (typeof raw !== "string") return "";
  return stripPrivateText(raw).replace(/\s+/g, " ").trim().slice(0, maxLen);
}

function isMetricId(value: unknown): value is MetricId {
  return typeof value === "string" && METRIC_ID_SET.has(value);
}

function sanitizeMetrics(raw: unknown): Partial<Record<MetricId, number>> {
  if (!isRecord(raw)) return {};
  const out: Partial<Record<MetricId, number>> = {};
  for (const [key, val] of Object.entries(raw)) {
    if (!isMetricId(key)) continue;
    if (typeof val === "number" && Number.isFinite(val)) {
      out[key] = val;
    }
  }
  return out;
}

function sanitizeProvenance(raw: unknown): SourceProvenance | null {
  if (!isRecord(raw)) return null;
  if (typeof raw.entity_id !== "string" || typeof raw.origin !== "string") return null;
  const origin = stripPrivateText(raw.origin).slice(0, 128);
  const out: SourceProvenance = {
    entity_id: raw.entity_id.slice(0, 160),
    origin,
  };
  if (typeof raw.counts_corrupted_item === "boolean") {
    out.counts_corrupted_item = raw.counts_corrupted_item;
  }
  if (typeof raw.unique === "boolean") out.unique = raw.unique;
  if (typeof raw.ring === "number" && [1, 2, 3].includes(raw.ring)) out.ring = raw.ring;
  if (typeof raw.mod_tags === "string") out.mod_tags = raw.mod_tags.slice(0, 256);
  if (typeof raw.raw_text === "string") {
    const cleaned = stripPrivateText(raw.raw_text).slice(0, 512);
    if (cleaned) out.raw_text = cleaned;
  }
  if (Array.isArray(raw.rolls) && raw.rolls.every((n) => typeof n === "number" && Number.isFinite(n))) {
    out.rolls = [...raw.rolls];
  }
  if (
    Array.isArray(raw.reflection) &&
    raw.reflection.length === 2 &&
    typeof raw.reflection[0] === "string" &&
    typeof raw.reflection[1] === "string"
  ) {
    out.reflection = [raw.reflection[0], raw.reflection[1]];
  }
  if (isRecord(raw.charm)) {
    const { slot, quality, unique } = raw.charm;
    if (
      typeof slot === "number" &&
      Number.isInteger(slot) &&
      typeof quality === "number" &&
      Number.isInteger(quality)
    ) {
      out.charm = {
        slot,
        quality,
        ...(typeof unique === "boolean" ? { unique } : {}),
      };
    }
  }
  if (isRecord(raw.augments) && Array.isArray(raw.augments.names)) {
    const names = raw.augments.names.filter((s): s is string => typeof s === "string");
    const effects = isRecord(raw.augments.effects)
      ? Object.fromEntries(
          Object.entries(raw.augments.effects).filter(
            (entry): entry is [string, number] =>
              typeof entry[1] === "number" && Number.isFinite(entry[1]),
          ),
        )
      : undefined;
    out.augments = {
      names,
      ...(typeof raw.augments.as_if === "string" ? { as_if: raw.augments.as_if } : {}),
      ...(typeof raw.augments.soul_core_as_well === "string"
        ? { soul_core_as_well: raw.augments.soul_core_as_well }
        : {}),
      ...(typeof raw.augments.idol_bonded === "boolean"
        ? { idol_bonded: raw.augments.idol_bonded }
        : {}),
      ...(effects ? { effects } : {}),
    };
  }
  return out;
}

function sanitizeDomain(raw: unknown): SourceDomain | null {
  if (!isRecord(raw) || typeof raw.kind !== "string") return null;
  const out: SourceDomain = { kind: raw.kind };
  if (typeof raw.effect_id === "string") out.effect_id = raw.effect_id;
  if (typeof raw.set_id === "string") out.set_id = raw.set_id;
  if (typeof raw.slot === "string") out.slot = raw.slot as SourceDomain["slot"];
  if (typeof raw.locale === "string") out.locale = raw.locale;
  return out;
}

function sanitizePacket(raw: unknown): SourcePacket | null {
  if (!isRecord(raw) || typeof raw.instance_id !== "string") return null;
  const domain = sanitizeDomain(raw.domain);
  const provenance = sanitizeProvenance(raw.provenance);
  if (!domain || !provenance || !Array.isArray(raw.slots)) return null;
  const slots: SourcePacket["slots"] = [];
  for (const s of raw.slots) {
    if (!isRecord(s) || typeof s.stat_id !== "string") return null;
    if (typeof s.value !== "number" || !Number.isFinite(s.value)) return null;
    slots.push({
      stat_id: s.stat_id,
      value: s.value,
      is_local: s.is_local === true,
    });
  }
  return {
    instance_id: raw.instance_id.slice(0, 160),
    domain,
    slots,
    provenance,
  };
}

function sanitizeScenario(raw: unknown): { ok: true; value: ScenarioSpec | undefined } | { ok: false } {
  if (raw === undefined) return { ok: true, value: undefined };
  if (!isRecord(raw)) return { ok: false };
  const allowedKeys = [
    "charm_event",
    "active_mark",
    "projectile",
    "enemy_level",
    "enemy_armour",
    "enemy_evasion",
    "enemy_accuracy",
    "enemy_distance",
    "enemy_ailment_threshold",
    "enemy_phys_overwhelm",
    "base_resistance_penalty",
    "apply_crit_average",
    "armour_applies_to_elem",
    "enemy_resists",
    "enemy_exposures",
    "enemy_hit_damage",
    "conditions",
    "vars",
  ] as const;
  const out: ScenarioSpec = {};
  const target: Record<string, unknown> = out;
  for (const key of allowedKeys) {
    const val = raw[key];
    if (val === undefined) continue;
    target[key] = structuredClone(val);
  }
  if (!validScenario(out)) return { ok: false };
  return { ok: true, value: Object.keys(out).length > 0 ? out : undefined };
}

/**
 * Canonical Rust `BuildSpec` field allowlist (excluding private/unknown/`#[serde(skip)]` fields).
 * Packets, socketed jewels, supports, import_unsupported, and scenario are deep-sanitized separately.
 */
const PASSTHROUGH_BUILD_KEYS = [
  "class_name",
  "base_pool_level",
  "base_armour",
  "base_evasion",
  "base_block_chance",
  "item_armour_overrides",
  "skip_base_implicits",
  "passive_attribute_choices",
  "socketed_jewel_anoints",
  "rune_slots",
  "flask_quality",
  "flask_unique",
  "weapon_quality",
  "dual_wield_mode",
  "weapons",
  "skill_set",
  "triggers",
  "trigger_group",
  "skill_can_poison",
  "base_ignite_dps",
  "allocated_passives",
  "equipped_bases",
  "skill_level",
  "socketed_skills",
  "socketed_supports",
  "skill_nodes",
  "skill_parent",
  "skill_quality",
  "skill_corrupted",
  "skill_detached_from_meta",
  "corrupted_buffs",
  "skill_set_index",
  "linked_supports",
  "linked_support_levels",
  "linked_group_actives",
  "linked_group_active_gems",
  "linked_group_supports",
  "meta_links",
  "standalone_banners",
  "active_buffs",
  "active_buff_qualities",
  "active_buff_supports",
  "buff_group_actives",
  "duplicate_buff_groups",
  "squire_weapons",
  "has_squire",
  "skill_base_multiplier",
  "skill_attack_speed_multiplier",
  "skill_added_attack_time_ms",
  "spell_base",
  "minion",
  "active_minion",
  "passive_variant_overrides",
  "life_reserved_groups",
  "radius_jewel_grants",
  "unique_radius_jewel_sockets",
  "use_max_charges",
] as const;

function sanitizeImportUnsupported(raw: unknown): BuildSpec["import_unsupported"] | null {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw)) return null;
  const out: NonNullable<BuildSpec["import_unsupported"]> = [];
  for (const item of raw) {
    if (
      !isRecord(item) ||
      typeof item.instance_id !== "string" ||
      typeof item.stat_id !== "string" ||
      typeof item.reason !== "string" ||
      typeof item.value !== "number" ||
      !Number.isFinite(item.value)
    ) {
      return null;
    }
    out.push({
      instance_id: stripPrivateText(item.instance_id).slice(0, 160),
      stat_id: stripPrivateText(item.stat_id).slice(0, 240),
      reason: stripPrivateText(item.reason).slice(0, 120),
      value: item.value,
    });
  }
  return out.length > 0 ? out : undefined;
}

export function sanitizeSnapshotBuild(raw: unknown): BuildSpec | null {
  if (!isRecord(raw)) return null;
  const level = raw.level;
  const baseLife = raw.base_life;
  const baseMana = raw.base_mana;
  const baseEs = raw.base_es;
  if (
    typeof level !== "number" ||
    !Number.isInteger(level) ||
    level < 1 ||
    level > 100 ||
    typeof baseLife !== "number" ||
    !Number.isFinite(baseLife) ||
    typeof baseMana !== "number" ||
    !Number.isFinite(baseMana) ||
    typeof baseEs !== "number" ||
    !Number.isFinite(baseEs)
  ) {
    return null;
  }

  const out: BuildSpec = {
    level,
    base_life: baseLife,
    base_mana: baseMana,
    base_es: baseEs,
  };

  const target: Record<string, unknown> = out;
  for (const key of PASSTHROUGH_BUILD_KEYS) {
    const val = raw[key];
    if (val !== undefined) {
      target[key] = structuredClone(val);
    }
  }

  if (Array.isArray(raw.packets)) {
    const packets: SourcePacket[] = [];
    for (const item of raw.packets) {
      const clean = sanitizePacket(item);
      if (clean) packets.push(clean);
    }
    if (packets.length > 0) out.packets = packets;
  }

  if (Array.isArray(raw.socketed_jewels)) {
    const jewels: Array<[number, SourcePacket[]]> = [];
    for (const entry of raw.socketed_jewels) {
      if (!Array.isArray(entry) || entry.length !== 2) continue;
      const [nodeId, list] = entry;
      if (typeof nodeId !== "number" || !Number.isInteger(nodeId) || !Array.isArray(list)) continue;
      const cleanList = list
        .map(sanitizePacket)
        .filter((p): p is SourcePacket => p !== null);
      jewels.push([nodeId, cleanList]);
    }
    if (jewels.length > 0) out.socketed_jewels = jewels;
  }

  if (Array.isArray(raw.supports)) {
    const supports: SupportSpec[] = [];
    for (const item of raw.supports) {
      if (!isRecord(item) || typeof item.id !== "string") continue;
      const packet = sanitizePacket(item.packet);
      if (packet) supports.push({ id: item.id, packet });
    }
    if (supports.length > 0) out.supports = supports;
  }

  const importUnsupported = sanitizeImportUnsupported(raw.import_unsupported);
  if (importUnsupported === null) return null;
  if (importUnsupported) out.import_unsupported = importUnsupported;

  const scenarioRes = sanitizeScenario(raw.scenario);
  if (!scenarioRes.ok) return null;
  if (scenarioRes.value) out.scenario = scenarioRes.value;

  if (!validStage(createBlankStage(out, "snapshot"))) return null;

  return out;
}

function sanitizeSnapshotSide(raw: unknown): CompareSnapshotSide | null {
  if (!isRecord(raw)) return null;
  const label = sanitizeLabel(raw.label, 120);
  if (!label) return null;
  const realm: RealmId = isRealmId(raw.realm) ? raw.realm : "intl";
  const build = sanitizeSnapshotBuild(raw.build);
  if (!build) return null;
  const metrics = sanitizeMetrics(raw.metrics);
  const complete = typeof raw.complete === "boolean" ? raw.complete : false;
  const rawUnsupported = raw.unsupportedCount;
  const unsupportedCount =
    typeof rawUnsupported === "number" && Number.isInteger(rawUnsupported) && rawUnsupported >= 0
      ? rawUnsupported
      : 0;
  return {
    label,
    realm,
    build,
    metrics,
    complete,
    unsupportedCount,
  };
}

function encodeUtf8Base64Url(text: string): string {
  const bytes = new TextEncoder().encode(text);
  const chunks: string[] = [];
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    chunks.push(String.fromCharCode(...bytes.subarray(i, i + chunkSize)));
  }
  return btoa(chunks.join("")).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function decodeUtf8Base64Url(encoded: string): string {
  const padded =
    encoded.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (encoded.length % 4)) % 4);
  const binary = atob(padded);
  if (binary.length > MAX_COMPARE_SNAPSHOT_BYTES) {
    throw new Error("too_large");
  }
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

export interface CompareSnapshotInput {
  createdAt?: string;
  gamePatch?: string;
  goalMetric: MetricId;
  useCommonEncounter: boolean;
  current: CompareSnapshotSide;
  target: CompareSnapshotSide;
}

export function encodeCompareSnapshot(input: CompareSnapshotInput): string {
  const current = sanitizeSnapshotSide(input.current);
  const target = sanitizeSnapshotSide(input.target);
  if (!current || !target) {
    throw new Error("Invalid comparison snapshot sides.");
  }
  const goalMetric: MetricId = isMetricId(input.goalMetric) ? input.goalMetric : "combined_dps";
  const createdAt =
    typeof input.createdAt === "string" && input.createdAt.trim()
      ? input.createdAt.trim().slice(0, 48)
      : new Date().toISOString();
  const gamePatch = sanitizeLabel(input.gamePatch ?? "", 48);

  const payload: CompareSnapshotV1 = {
    version: 1,
    createdAt,
    gamePatch,
    goalMetric,
    useCommonEncounter: Boolean(input.useCommonEncounter),
    current,
    target,
  };
  const json = JSON.stringify(payload);
  const byteLength = new TextEncoder().encode(json).length;
  if (byteLength > MAX_COMPARE_SNAPSHOT_BYTES) {
    throw new Error("Comparison snapshot exceeds maximum size.");
  }
  const encoded = COMPARE_SNAPSHOT_PREFIX + encodeUtf8Base64Url(json);
  if (encoded.length > MAX_COMPARE_SNAPSHOT_CHARS) {
    throw new Error("Comparison snapshot exceeds maximum size.");
  }
  return encoded;
}

export function decodeCompareSnapshot(raw: string): CompareSnapshotDecodeResult {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, error: "empty" };
  if (trimmed.length > MAX_COMPARE_SNAPSHOT_CHARS) {
    return { ok: false, error: "too_large" };
  }
  if (!trimmed.startsWith(COMPARE_SNAPSHOT_PREFIX)) {
    return { ok: false, error: "invalid" };
  }
  const body = trimmed.slice(COMPARE_SNAPSHOT_PREFIX.length).trim();
  if (!body || !/^[A-Za-z0-9_-]+$/.test(body)) {
    return { ok: false, error: "invalid" };
  }

  let jsonText: string;
  try {
    jsonText = decodeUtf8Base64Url(body);
  } catch (err) {
    if (err instanceof Error && err.message === "too_large") {
      return { ok: false, error: "too_large" };
    }
    return { ok: false, error: "invalid" };
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch {
    return { ok: false, error: "invalid" };
  }
  if (!isRecord(parsed) || parsed.version !== 1) {
    return { ok: false, error: "invalid" };
  }
  if (typeof parsed.createdAt !== "string" || !parsed.createdAt.trim()) {
    return { ok: false, error: "invalid" };
  }
  if (typeof parsed.useCommonEncounter !== "boolean") {
    return { ok: false, error: "invalid" };
  }
  if (!isMetricId(parsed.goalMetric)) {
    return { ok: false, error: "invalid" };
  }
  const current = sanitizeSnapshotSide(parsed.current);
  const target = sanitizeSnapshotSide(parsed.target);
  if (!current || !target) {
    return { ok: false, error: "invalid" };
  }

  return {
    ok: true,
    snapshot: {
      version: 1,
      createdAt: sanitizeLabel(parsed.createdAt, 48),
      gamePatch: sanitizeLabel(parsed.gamePatch ?? "", 48),
      goalMetric: parsed.goalMetric,
      useCommonEncounter: parsed.useCommonEncounter,
      current,
      target,
    },
  };
}

/**
 * Materializes one side of a decoded comparison snapshot as a clean `BuildStageEntry`
 * ready for `insertBackgroundBuild`, preserving realm and patch metadata without private data.
 */
export function buildStageFromSnapshotSide(
  side: CompareSnapshotSide,
  gamePatch: string,
  stageName: string,
): StageWithPatch {
  const stage: StageWithPatch = {
    ...createBlankStage(side.build, stageName),
    sourceRealm: side.realm,
    ...(gamePatch ? { game_patch: gamePatch } : {}),
  };
  return stage;
}
