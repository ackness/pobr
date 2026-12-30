import { PAPER_SLOT_MAP, type PaperSlotId } from "./presets";
import type { SlotKind, TargetRef } from "./types";

export const WORKBENCH_ROUTES = [
  "overview",
  "skills",
  "items",
  "tree",
  "config",
  "compare",
  "calcs",
  "build",
] as const;

export type WorkbenchRoute = (typeof WORKBENCH_ROUTES)[number];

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
  "coverage",
  "json",
] as const;
export type CalcsTab = (typeof CALCS_TABS)[number];

export const COVERAGE_FILTERS = [
  "all",
  "input",
  "live",
  "complex",
  "combat",
  "flask",
  "buff",
  "parse",
] as const;
export type CoverageFilter = (typeof COVERAGE_FILTERS)[number];

export interface RouteParams {
  slot?: PaperSlotId;
  tab?: ItemsTab | CalcsTab;
  group?: string;
  gem?: string;
  node?: number;
  socket?: number;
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

  return {
    route,
    params: sanitizeRouteParams(route, {
      slot: slotRaw && PAPER_SLOT_MAP.has(slotRaw as PaperSlotId) ? (slotRaw as PaperSlotId) : undefined,
      tab: (tabRaw ?? undefined) as ItemsTab | CalcsTab | undefined,
      group: sp.get("group") ?? undefined,
      gem: sp.get("gem") ?? undefined,
      node: readPositiveInt(sp.get("node")),
      socket: readPositiveInt(sp.get("socket")),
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

export function slotKindToPaperSlot(slot: SlotKind | string): PaperSlotId | null {
  if (PAPER_SLOT_MAP.has(slot as PaperSlotId)) return slot as PaperSlotId;
  return SLOT_KIND_TO_PAPER[slot as SlotKind] ?? null;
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
    case "coverage":
      return {
        route: "calcs",
        params: sanitizeRouteParams("calcs", {
          tab: "coverage",
          filter: (COVERAGE_FILTERS as readonly string[]).includes(ref.category)
            ? (ref.category as CoverageFilter)
            : undefined,
        }),
      };
    case "source": {
      const direct = sourceToRoute(undefined, ref.instance_id);
      if (direct) return direct;
      return { route: "calcs", params: { tab: "attribution", q: ref.instance_id } };
    }
  }
}
