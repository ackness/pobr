import { SLOT_NAME_TO_PAPER } from "./pobXmlMeta";
import { PAPER_SLOT_MAP, type PaperSlotId } from "./presets";
import type { MetricId, SlotKind, TargetRef } from "./types";

export const WORKBENCH_ROUTES = [
  "overview",
  "skills",
  "items",
  "tree",
  "trade",
  "config",
  "compare",
  "calcs",
  "notes",
  "build",
] as const;

export type WorkbenchRoute = (typeof WORKBENCH_ROUTES)[number];

export const TRADE_TABS = ["equipped", "search", "saved"] as const;
export type TradeTab = (typeof TRADE_TABS)[number];

export const ITEMS_TABS = [
  "details",
  "edit",
  "bases",
  "unique",
  "trade",
  "paste",
] as const;
export type ItemsTab = (typeof ITEMS_TABS)[number];

export const CALCS_TABS = [
  "metrics",
  "full",
  "attribution",
  "scaling",
  "coverage",
  "json",
] as const;
export type CalcsTab = (typeof CALCS_TABS)[number];

export const COVERAGE_FILTERS = [
  "all",
  "input",
  "live",
  "complex",
  "deferred",
  "inactive",
  "combat",
  "flask",
  "buff",
  "parse",
] as const;
export type CoverageFilter = (typeof COVERAGE_FILTERS)[number];

export interface RouteParams {
  slot?: PaperSlotId;
  tab?: ItemsTab | CalcsTab | TradeTab;
  group?: string;
  gem?: string;
  node?: number;
  socket?: number;
  returnRoute?: WorkbenchRoute;
  filter?: CoverageFilter;
  q?: string;
  target?: string;
  field?: string;
}

export interface RouteTarget {
  route: WorkbenchRoute;
  params: RouteParams;
}

export interface RouteIntent extends RouteTarget {
  /** Monotonic arrival sequence so repeating the same link re-runs arrival effects. */
  seq: number;
}

const MAX_PARAM_LEN = 200;

function readText(raw: string | null): string | undefined {
  if (!raw) return undefined;
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > MAX_PARAM_LEN) return undefined;
  return trimmed;
}

function readPositiveInt(raw: string | null): number | undefined {
  if (!raw || !/^\d{1,10}$/.test(raw.trim())) return undefined;
  const parsed = Number(raw.trim());
  return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : undefined;
}

export function sanitizeRouteParams(route: WorkbenchRoute, raw: RouteParams | undefined): RouteParams {
  if (!raw) return {};
  const out: RouteParams = {};
  switch (route) {
    case "items": {
      if (raw.slot && PAPER_SLOT_MAP.has(raw.slot)) out.slot = raw.slot;
      if (raw.tab && (ITEMS_TABS as readonly string[]).includes(raw.tab)) {
        out.tab = raw.tab as ItemsTab;
      }
      break;
    }
    case "skills": {
      const group = readText(raw.group ?? null);
      const gem = readText(raw.gem ?? null);
      if (group) out.group = group;
      if (gem) out.gem = gem;
      break;
    }
    case "tree": {
      if (raw.socket !== undefined && Number.isSafeInteger(raw.socket) && raw.socket > 0) {
        out.socket = raw.socket;
      }
      if (raw.node !== undefined && Number.isSafeInteger(raw.node) && raw.node > 0) {
        out.node = raw.node;
      }
      break;
    }
    case "trade": {
      if (raw.slot && PAPER_SLOT_MAP.has(raw.slot)) out.slot = raw.slot;
      if (raw.socket !== undefined && Number.isSafeInteger(raw.socket) && raw.socket > 0) {
        out.socket = raw.socket;
      }
      if (raw.tab && (TRADE_TABS as readonly string[]).includes(raw.tab)) {
        out.tab = raw.tab as TradeTab;
      }
      if (
        raw.returnRoute &&
        raw.returnRoute !== "trade" &&
        (WORKBENCH_ROUTES as readonly string[]).includes(raw.returnRoute)
      ) {
        out.returnRoute = raw.returnRoute;
      }
      break;
    }
    case "calcs": {
      if (raw.tab && (CALCS_TABS as readonly string[]).includes(raw.tab)) {
        out.tab = raw.tab as CalcsTab;
      }
      if (raw.filter && (COVERAGE_FILTERS as readonly string[]).includes(raw.filter)) {
        out.filter = raw.filter;
      }
      const q = readText(raw.q ?? null);
      if (q) out.q = q;
      break;
    }
    case "compare": {
      const target = readText(raw.target ?? null);
      if (target) out.target = target;
      break;
    }
    case "config": {
      const field = readText(raw.field ?? null);
      if (field) out.field = field;
      break;
    }
    default:
      break;
  }
  return out;
}

export function parseHash(rawHash: string): RouteTarget {
  const cleaned = rawHash.replace(/^#\/?/, "");
  const queryIndex = cleaned.indexOf("?");
  const path = queryIndex >= 0 ? cleaned.slice(0, queryIndex) : cleaned;
  const query = queryIndex >= 0 ? cleaned.slice(queryIndex + 1) : "";
  const route: WorkbenchRoute =
    WORKBENCH_ROUTES.find((candidate) => candidate === path) ?? "overview";

  if (!query) return { route, params: {} };
  const sp = new URLSearchParams(query);
  const slotRaw = sp.get("slot");
  const tabRaw = sp.get("tab");
  const filterRaw = sp.get("filter");
  const returnRaw = sp.get("returnRoute");

  return {
    route,
    params: sanitizeRouteParams(route, {
      slot: slotRaw && PAPER_SLOT_MAP.has(slotRaw as PaperSlotId) ? (slotRaw as PaperSlotId) : undefined,
      tab: (tabRaw ?? undefined) as ItemsTab | CalcsTab | TradeTab | undefined,
      group: sp.get("group") ?? undefined,
      gem: sp.get("gem") ?? undefined,
      node: readPositiveInt(sp.get("node")),
      socket: readPositiveInt(sp.get("socket")),
      returnRoute: (returnRaw ?? undefined) as WorkbenchRoute | undefined,
      filter: (filterRaw ?? undefined) as CoverageFilter | undefined,
      q: sp.get("q") ?? undefined,
      target: sp.get("target") ?? undefined,
      field: sp.get("field") ?? undefined,
    }),
  };
}

export function buildHash(route: WorkbenchRoute, rawParams?: RouteParams): string {
  const params = sanitizeRouteParams(route, rawParams);
  const sp = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== "") sp.set(key, String(value));
  }
  const qs = sp.toString();
  return qs ? `#/${route}?${qs}` : `#/${route}`;
}

const SLOT_KIND_TO_PAPER: Partial<Record<SlotKind, PaperSlotId>> = {
  weapon_main: "weapon1",
  weapon_off: "weapon2",
  armour: "bodyarmour",
  shield: "weapon2",
  quiver: "weapon2",
  jewellery: "amulet",
  flask: "flask1",
  charm: "charm1",
};

const POB_SLOT_LOWER = new Map<string, PaperSlotId>(
  Object.entries(SLOT_NAME_TO_PAPER).map(([name, paper]) => [name.toLowerCase(), paper]),
);

const RUST_COVERAGE_TO_FILTER: Record<string, CoverageFilter> = {
  missing_scenario_input: "input",
  in_game_random_effect: "live",
  complex_mechanic: "complex",
  unmodeled_buff: "buff",
  item_parse: "parse",
  parse: "parse",
  flask_charm: "flask",
  unmodeled_combat: "combat",
  other: "all",
};

export function slotKindToPaperSlot(slot: SlotKind | string): PaperSlotId | null {
  const trimmed = slot.trim();
  if (!trimmed) return null;
  if (PAPER_SLOT_MAP.has(trimmed as PaperSlotId)) return trimmed as PaperSlotId;
  if (trimmed in SLOT_NAME_TO_PAPER) return SLOT_NAME_TO_PAPER[trimmed]!;
  const lower = trimmed.toLowerCase();
  if (PAPER_SLOT_MAP.has(lower as PaperSlotId)) return lower as PaperSlotId;
  const pob = POB_SLOT_LOWER.get(lower);
  if (pob) return pob;
  return SLOT_KIND_TO_PAPER[lower as SlotKind] ?? null;
}

export function sourceToRoute(
  source: { category: string; id: string } | undefined,
  instanceId?: string,
): RouteTarget | null {
  // Specific passive instance_id takes precedence over coarse "tree" bucket.
  if (instanceId) {
    const passiveMatch = /^passive:(\d+)/.exec(instanceId);
    if (passiveMatch) {
      const node = Number(passiveMatch[1]);
      if (Number.isSafeInteger(node) && node > 0) {
        return { route: "tree", params: { node } };
      }
    }
  }
  if (!source) return null;
  if (source.category === "gear" && PAPER_SLOT_MAP.has(source.id as PaperSlotId)) {
    return { route: "items", params: { slot: source.id as PaperSlotId, tab: "details" } };
  }
  if (source.category === "jewels") {
    const socket = readPositiveInt(source.id);
    return socket ? { route: "tree", params: { socket } } : { route: "tree", params: {} };
  }
  if (source.category === "tree") {
    return { route: "tree", params: {} };
  }
  if (source.category === "supports" || source.category === "buffs") {
    return { route: "skills", params: { gem: source.id } };
  }
  if (source.id.startsWith("active_skill:")) {
    const gem = source.id.slice("active_skill:".length);
    return gem ? { route: "skills", params: { gem } } : { route: "skills", params: {} };
  }
  return null;
}

export function targetRefToRoute(ref: TargetRef): RouteTarget | null {
  switch (ref.kind) {
    case "slot": {
      const jewelMatch = /^jewel\s+(\d+)$/i.exec(ref.slot.trim());
      if (jewelMatch) {
        const socket = readPositiveInt(jewelMatch[1]!);
        if (socket) return { route: "tree", params: { socket } };
      }
      const slot = slotKindToPaperSlot(ref.slot);
      return slot
        ? { route: "items", params: { slot, tab: "details" } }
        : { route: "items", params: {} };
    }
    case "passive":
      return { route: "tree", params: sanitizeRouteParams("tree", { node: ref.graph_id }) };
    case "jewel_socket":
      return { route: "tree", params: sanitizeRouteParams("tree", { socket: ref.graph_id }) };
    case "skill":
      return {
        route: "skills",
        params: sanitizeRouteParams("skills", { group: ref.group_id, gem: ref.skill_id }),
      };
    case "scenario_field":
      return { route: "config", params: sanitizeRouteParams("config", { field: ref.field }) };
    case "coverage": {
      const mapped = (COVERAGE_FILTERS as readonly string[]).includes(ref.category)
        ? (ref.category as CoverageFilter)
        : RUST_COVERAGE_TO_FILTER[ref.category];
      return {
        route: "calcs",
        params: sanitizeRouteParams("calcs", {
          tab: "coverage",
          filter: mapped,
        }),
      };
    }
    case "source": {
      const direct = sourceToRoute(undefined, ref.instance_id);
      if (direct) return direct;
      return { route: "calcs", params: { tab: "attribution", q: ref.instance_id } };
    }
  }
}

const METRIC_ATTRIBUTION_QUERY: Partial<Record<MetricId, string>> = {
  max_life: "life",
  max_es: "energy_shield",
  max_mana: "mana",
  fire_res: "resist",
  cold_res: "resist",
  lightning_res: "resist",
  chaos_res: "resist",
  armour: "physical_damage_reduction",
  evasion: "evasion",
  evade_chance: "evasion",
  block_chance: "block",
  crit_chance: "critical_strike",
  crit_mult: "critical_strike",
  combined_aps: "speed",
  main_hand_aps: "speed",
  off_hand_aps: "speed",
  ignite_dps: "ignite",
  ignite_chance: "ignite",
  ignite_mult: "ignite",
  bleed_dps: "bleed",
  bleed_chance: "bleed",
  bleed_duration: "bleed",
  poison_dps: "poison",
  poison_chance: "poison",
  shock_effect: "shock",
  shock_chance: "shock",
  shock_duration: "shock",
  strength: "strength",
  dexterity: "dexterity",
  intelligence: "intelligence",
  spirit: "spirit",
  movement_speed: "movement",
  life_regen: "life_regeneration",
  mana_regen: "mana_regeneration",
  es_regen: "energy_shield_regeneration",
  projectile_count: "projectile",
  projectile_chains: "projectile",
  area_of_effect: "area_of_effect",
  skill_duration: "duration",
  skill_duration_sec: "duration",
  minion_dps: "minion",
  minion_avg_hit: "minion",
  minion_max_life: "minion",
  minion_aps: "minion",
  minion_elem_resist: "minion",
  minion_chaos_resist: "minion",
};

const MAX_HIT_METRICS = new Set<MetricId>([
  "worst_max_hit",
  "phys_max_hit",
  "fire_max_hit",
  "cold_max_hit",
  "lightning_max_hit",
  "chaos_max_hit",
]);

const DAMAGE_HIT_METRICS = new Set<MetricId>([
  "hit_dps",
  "main_hand_avg_hit",
  "off_hand_avg_hit",
]);

/** Maps a headline or detailed metric to its target Calculations view without empty filters. */
export function metricCalcTarget(
  metric: MetricId,
  from: "rail" | "metrics" = "rail",
): RouteTarget {
  const attrQuery = METRIC_ATTRIBUTION_QUERY[metric];
  if (attrQuery) {
    return { route: "calcs", params: { tab: "attribution", q: attrQuery } };
  }
  if (DAMAGE_HIT_METRICS.has(metric)) {
    return { route: "calcs", params: { tab: "attribution", q: "damage" } };
  }
  if (metric === "combined_dps" || metric === "ehp") {
    return { route: "calcs", params: { tab: "attribution" } };
  }
  if (MAX_HIT_METRICS.has(metric)) {
    return from === "rail"
      ? { route: "calcs", params: { tab: "metrics", q: "max_hit" } }
      : { route: "calcs", params: { tab: "attribution" } };
  }
  return from === "rail"
    ? { route: "calcs", params: { tab: "metrics", q: metric } }
    : { route: "calcs", params: { tab: "attribution" } };
}
