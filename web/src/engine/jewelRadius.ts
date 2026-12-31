import type { DisplayLocaleMaps } from "./catalog";
import { cleanPoeMarkup } from "./format";
import { isAllocatablePlannerNode, isSameTreePlane, isVisibleTreeNode } from "./passiveGraph";
import type { UiCatalog, UiPassiveNode } from "./types";

export interface JewelCircle {
  socketId: number;
  center: UiPassiveNode;
  radius: number;
  inner?: number;
  size?: string;
  isUnique?: boolean;
  keystoneCentered?: boolean;
  nonUniqueRadiusPct?: number;
}

export interface JewelCircleOptions {
  allocated?: ReadonlySet<number>;
  isUnique?: boolean;
  nonUniqueRadiusPct?: number;
}

export interface JewelCoverageCounts {
  notable: { allocated: number; total: number };
  normal: { allocated: number; total: number };
  keystone: { allocated: number; total: number };
}

export interface JewelRadiusScope {
  notable: boolean;
  normal: boolean;
  keystone: boolean;
  includesUnallocated: boolean;
  supported: boolean;
}

export type JewelSocketFilter = "all" | "allocated" | "empty" | "occupied" | "reachable";

export interface SocketSearchBaseOptions {
  catalog: Pick<UiCatalog, "passives" | "jewel_radii">;
  allocated: ReadonlySet<number>;
  occupiedSockets?: ReadonlySet<number>;
  filter?: JewelSocketFilter;
  maxPoints?: number | null;
  isUnique?: boolean;
  translations?: DisplayLocaleMaps;
  weaponSetNodes?: readonly [readonly number[], readonly number[], readonly number[]];
  activeWeaponSet?: 1 | 2 | 3;
  knownPaths?: Record<number, number[]>;
  startNode?: number;
  localizePassive?: (id: number) => string;
  formatSocketLabel?: (notableName: string) => string;
}

export interface SocketMatchBase {
  socket: UiPassiveNode;
  label: string;
  circle: JewelCircle;
  allocated: boolean;
  occupied: boolean;
  reachable: boolean;
  path: number[] | null;
  pointCost: number | null;
  zeroCost: boolean;
  counts: JewelCoverageCounts;
  inCircleIds: number[];
  allocatedIds: number[];
}

export interface JewelSocketSearchOptions extends SocketSearchBaseOptions {
  rawText: string;
  occupiedSockets: ReadonlySet<number>;
  sourceSocketId?: number;
}

export interface JewelSocketMatch extends SocketMatchBase {
  isSource: boolean;
  affectedIds: number[];
  scope: JewelRadiusScope;
}

export interface JewelSocketSearchResult {
  keystoneCentered: boolean;
  radius: number | null;
  /** Unscaled base radius (without Baryanic Leylines multiplier), required for `BuildSpec.radius_jewel_grants`. */
  baseRadius: number | null;
  inner?: number;
  nonUniqueRadiusPct: number;
  scope: JewelRadiusScope | null;
  matches: JewelSocketMatch[];
  zeroCostMoves: JewelSocketMatch[];
  pointCostMoves: JewelSocketMatch[];
}

export interface PassiveToSocketSearchOptions extends SocketSearchBaseOptions {
  radiusSize?: string;
  ring?: boolean;
  rawText?: string;
  requiredPassives?: readonly (number | string)[];
  excludedPassives?: readonly (number | string)[];
  minAllocatedNormal?: number;
  minAllocatedNotable?: number;
  minAllocatedKeystone?: number;
  localizePassive: (id: number) => string;
}

export interface PassiveNodeRef {
  id: number;
  name: string;
  kind: UiPassiveNode["kind"];
  allocated: boolean;
}

export interface PassiveSocketMatch extends SocketMatchBase {
  matchedRequired: PassiveNodeRef[];
  allocatedNotables: PassiveNodeRef[];
  allocatedKeystones: PassiveNodeRef[];
  allocatedNormals: PassiveNodeRef[];
}

export type PassiveStatCategory =
  | "attributes"
  | "life_es_mana"
  | "defences"
  | "resistances"
  | "offence"
  | "crit"
  | "speed"
  | "ailments"
  | "minions"
  | "utility";

export interface AggregatedStatLine {
  raw: string;
  text: string;
  count: number;
  category: PassiveStatCategory;
  nodeIds: number[];
}

export interface AggregatedStatGroup {
  category: PassiveStatCategory;
  lines: AggregatedStatLine[];
  totalOccurrences: number;
}

export interface AggregateTreeStatsOptions {
  passives: readonly UiPassiveNode[];
  allocated: ReadonlySet<number>;
  translateMod?: (raw: string) => string;
  attributeChoices?: ReadonlyMap<number, string> | readonly [number, string][];
  formatAttributeStat?: (code: "str" | "dex" | "int") => string;
}

export type JewelFamily =
  | "all"
  | "time_lost"
  | "against_the_darkness"
  | "controlled_metamorphosis"
  | "from_nothing"
  | "timeless"
  | "ruby"
  | "emerald"
  | "sapphire"
  | "diamond"
  | "other";

export type JewelRadiusFilter =
  | "all"
  | "any_radius"
  | "non_radius"
  | "ring"
  | (typeof RADIUS_SIZE_ORDER)[number];

export interface SocketJewelCandidateInput {
  id: string;
  source: "vault" | "paste";
  title: string;
  baseName: string;
  rawText: string;
  modLines: readonly string[];
  isUnique?: boolean;
  sourceSocketId?: number;
  price?: { amount: number; currency: string };
}

export interface SocketJewelFilterOptions {
  family?: JewelFamily;
  radius?: JewelRadiusFilter;
  modQuery?: string;
  minRoll?: number | null;
  maxPrice?: number | null;
  priceCurrency?: string;
  translateMod?: (line: string) => string;
}

export interface SocketJewelSearchOptions<T extends SocketJewelCandidateInput = SocketJewelCandidateInput> {
  socket: UiPassiveNode;
  candidates: readonly T[];
  catalog: Pick<UiCatalog, "passives" | "jewel_radii">;
  allocated: ReadonlySet<number>;
  filters?: SocketJewelFilterOptions;
  translations?: DisplayLocaleMaps;
  weaponSetNodes?: readonly [readonly number[], readonly number[], readonly number[]];
  activeWeaponSet?: 1 | 2 | 3;
  localizePassive?: (id: number) => string;
}

export interface MatchedSocketJewelCandidate<T extends SocketJewelCandidateInput = SocketJewelCandidateInput> {
  candidate: T;
  family: Exclude<JewelFamily, "all">;
  circle: JewelCircle | null;
  /** Unscaled base radius (without Baryanic Leylines multiplier) for engine grant payloads. */
  baseRadius: number;
  scope: JewelRadiusScope | null;
  affectedIds: number[];
  allocatedNotables: PassiveNodeRef[];
  affectedNodes: PassiveNodeRef[];
  counts: JewelCoverageCounts | null;
  matchedModLine?: string;
  matchedRoll?: number;
}

export interface EquippedRadiusJewelInfo {
  socketId: number;
  name: string;
  circle: JewelCircle;
  scope?: JewelRadiusScope;
  rawText?: string;
}

export interface RefundJewelImpactEntry {
  socketId: number;
  jewelName: string;
  droppedNodeIds: number[];
  droppedNotables: number;
  droppedNormals: number;
  droppedKeystones: number;
  socketRemoved: boolean;
  radiusShrunk: boolean;
}

export interface RefundJewelImpactOptions {
  removedIds: readonly number[];
  passives: readonly UiPassiveNode[];
  allocated: ReadonlySet<number>;
  equippedRadiusJewels: readonly EquippedRadiusJewelInfo[];
  jewelRadii?: UiCatalog["jewel_radii"];
  weaponSetNodes?: readonly [readonly number[], readonly number[], readonly number[]];
  activeWeaponSet?: 1 | 2 | 3;
}

export const RADIUS_SIZE_ORDER = [
  "VerySmall", "Small", "MediumSmall", "Medium", "MediumLarge", "Large", "VeryLarge", "Massive",
] as const;

const SIZES = [
  ["VerySmall", /^(?:very[\s-]+small|极小|極小)/i],
  ["Small", /^(?:small|小)/i],
  ["MediumSmall", /^(?:medium[\s-]+small|中小|中至小)/i],
  ["MediumLarge", /^(?:medium[\s-]+large|中大|中至大)/i],
  ["Medium", /^(?:medium|中)/i],
  ["VeryLarge", /^(?:very[\s-]+large|极大|極大|非常大)/i],
  ["Massive", /^(?:massive|巨大)/i],
  ["Large", /^(?:large|大)/i],
] as const;

const UNIQUE_JEWEL_RE =
  /^(?:Rarity|稀\s*有\s*度)\s*[:：]\s*(?:UNIQUE|RELIC|传奇|傳奇|独特|獨特|遗物|遺物)|Against the Darkness|抗衡黑暗|力抗黑暗|From Nothing|无根之源|無根之源|Controlled Metamorphosis|受控的(?:蜕变|蛻變)|Timeless Jewel|Heroic Tragedy|Undying Hate|永恒珠宝|永恆珠寶|英雄的悲歌|不朽之恨|Prism of Belief|Heart of the Well|Megalomaniac/im;

const TIMELESS_JEWEL_RE =
  /Timeless Jewel|Heroic Tragedy|Undying Hate|永恒珠宝|永恆珠寶|英雄的悲歌|不朽之恨/i;

const NON_UNIQUE_RADIUS_PATTERNS = [
  /non-unique\s+jewels\s+have\s+(\d+(?:\.\d+)?)%\s+increased\s+radius/i,
  /(\d+(?:\.\d+)?)%\s+increased\s+(?:radius\s+of\s+non-unique\s+jewels|non-unique\s+jewel\s+radius)/i,
  /非(?:传奇|傳奇)(?:珠宝|珠寶).*?(\d+(?:\.\d+)?)%/i,
] as const;

function stripVariantText(raw: string): string {
  const variant = /^Selected Variant:\s*(\d+)/im.exec(raw)?.[1];
  return cleanPoeMarkup(raw)
    .split(/\r?\n/)
    .filter((line) => {
      const variants = /\{variant:([\d,]+)\}/i.exec(line)?.[1];
      return !variants || variants.split(",").includes(variant ?? "1");
    })
    .join("\n")
    .replace(/\{[^}]+\}/g, "");
}

export function isUniqueRadiusJewelText(raw: string): boolean {
  return UNIQUE_JEWEL_RE.test(cleanPoeMarkup(raw));
}

export function nonUniqueJewelRadiusPct(
  nodes: readonly UiPassiveNode[],
  allocated: ReadonlySet<number>,
): number {
  let pct = 0;
  for (const node of nodes) {
    if (!allocated.has(node.id)) continue;
    let matched = false;
    for (const stat of node.stats ?? []) {
      const clean = cleanPoeMarkup(stat);
      for (const pattern of NON_UNIQUE_RADIUS_PATTERNS) {
        const hit = pattern.exec(clean);
        if (!hit) continue;
        pct += Number(hit[1]);
        matched = true;
        break;
      }
      if (matched) break;
    }
    if (!matched && /baryanic leylines/i.test(node.name)) pct += 40;
  }
  return pct;
}

export function jewelCircleForSize(
  socket: UiPassiveNode,
  size: string,
  radii: UiCatalog["jewel_radii"],
  options?: { ring?: boolean; isUnique?: boolean; nonUniqueRadiusPct?: number },
): JewelCircle | undefined {
  if (!radii || socket.asc || socket.kind !== "jewel_socket") return;
  const entry = radii[size];
  if (!entry) return;
  const [baseRadius, inner, outer] = entry;
  const ring = Boolean(options?.ring);
  const isUnique = options?.isUnique ?? ring;
  const pct = options?.nonUniqueRadiusPct ?? 0;
  if (ring) return { socketId: socket.id, center: socket, inner, radius: outer, size, isUnique };
  const radius = !isUnique && pct !== 0
    ? Math.round(baseRadius * Math.max(0, 1 + pct / 100))
    : baseRadius;
  return {
    socketId: socket.id,
    center: socket,
    radius,
    size,
    isUnique,
    ...(pct !== 0 && !isUnique ? { nonUniqueRadiusPct: pct } : {}),
  };
}

export function detectJewelRadiusSize(raw: string): (typeof RADIUS_SIZE_ORDER)[number] | null {
  const text = stripVariantText(raw);
  if (/From Nothing|无根之源|無根之源/i.test(text)) {
    return /Passives in Radius of .+? can be Allocated|^.+?\s*(?:范围内的天赋|範圍內的天賦)(?:可以|无需|無需)|^範圍.+?內的天賦可以/im.test(text)
      ? "Small"
      : null;
  }
  const ring =
    /Only affects Passives in (.+?) Ring/i.exec(text)?.[1] ??
    /只影响(.+?)环形范围内的天赋/.exec(text)?.[1] ??
    /只會影響(.+?)範圍內的天賦/.exec(text)?.[1];
  const label =
    ring ??
    /(?:Upgrades Radius to |将范围升级为|升級範圍至|將範圍升級至)(.+)/i.exec(text)?.[1] ??
    /^(?:Radius|半径|半徑|范围|範圍)[:：]\s*(.+)/im.exec(text)?.[1];
  if (label) {
    return SIZES.find(([, pattern]) => pattern.test(label.trim()))?.[0] ?? null;
  }
  if (TIMELESS_JEWEL_RE.test(text)) return "VeryLarge";
  if (
    /Against the Darkness|抗衡黑暗|力抗黑暗|Time-Lost (?:Ruby|Diamond|Sapphire|Emerald)|失落的(?:红玉|蓝玉|宝钻|翡翠)|時迭(?:紅寶石|藍寶石|鑽石|綠寶石)/i.test(
      text,
    )
  ) {
    return "Small";
  }
  return null;
}

export function jewelCircle(
  socket: UiPassiveNode,
  raw: string,
  { passives: nodes, jewel_radii: radii }: Pick<UiCatalog, "passives" | "jewel_radii">,
  translations?: DisplayLocaleMaps,
  options?: JewelCircleOptions,
): JewelCircle | undefined {
  if (!radii || socket.asc || socket.kind !== "jewel_socket") return;
  const text = stripVariantText(raw);
  const isUnique = options?.isUnique ?? isUniqueRadiusJewelText(text);
  const keystone = (
    /Passives in Radius of (.+?) can be Allocated/i.exec(text)?.[1] ??
    /^(.+?)\s*(?:范围内的天赋|範圍內的天賦)(?:可以|无需|無需)/m.exec(text)?.[1] ??
    /^範圍(.+?)內的天賦可以/m.exec(text)?.[1]
  )?.trim();
  if (keystone) {
    // From Nothing is centered on the named keystone, independent of socket position.
    const target = keystone.toLowerCase();
    const center = nodes.find((n) => !n.asc && n.kind === "keystone" &&
      [n.name, translations?.["zh-CN"]?.entries[n.name], translations?.["zh-TW"]?.entries[n.name]]
        .some((name) => name && cleanPoeMarkup(name).toLowerCase() === target));
    return center && radii.Small
      ? { socketId: socket.id, center, radius: radii.Small[0], size: "Small", isUnique: true, keystoneCentered: true }
      : undefined;
  }
  if (/From Nothing|无根之源|無根之源/i.test(text)) return;
  const ring = /Only affects Passives in (.+?) Ring/i.exec(text)?.[1]
    ?? /只影响(.+?)环形范围内的天赋/.exec(text)?.[1]
    ?? /只會影響(.+?)範圍內的天賦/.exec(text)?.[1];
  const size = detectJewelRadiusSize(raw);
  if (!size || !radii[size]) return;
  const nonUniquePct = options?.nonUniqueRadiusPct ??
    (options?.allocated ? nonUniqueJewelRadiusPct(nodes, options.allocated) : 0);
  return jewelCircleForSize(socket, size, radii, { ring: Boolean(ring), isUnique, nonUniqueRadiusPct: nonUniquePct });
}

export function jewelAffectedScope(raw: string, circle: JewelCircle): JewelRadiusScope {
  const text = stripVariantText(raw);
  if (circle.keystoneCentered || circle.inner != null || /can be Allocated without being connected|无需连结|無需連結/i.test(text)) {
    return { notable: true, normal: true, keystone: true, includesUnallocated: true, supported: true };
  }
  if (TIMELESS_JEWEL_RE.test(text)) {
    return { notable: true, normal: true, keystone: true, includesUnallocated: false, supported: false };
  }
  const notable = /Notable Passive Skills in Radius|Notables in Radius|范围内的核心天赋|範圍內的核心天賦/i.test(text);
  const normal = /Small Passive Skills in Radius|Small Passives in Radius|范围内的小型天赋|範圍內的小型天賦/i.test(text);
  const keystone = /Keystone Passive Skills in Radius|Keystones in Radius|范围内的基石天赋|範圍內的關鍵天賦/i.test(text);
  if (notable || normal || keystone) {
    return { notable, normal, keystone, includesUnallocated: false, supported: true };
  }
  return { notable: true, normal: true, keystone: true, includesUnallocated: false, supported: true };
}

export function jewelCoverage(
  nodes: readonly UiPassiveNode[],
  allocated: ReadonlySet<number>,
  circle: JewelCircle,
): JewelCoverageCounts {
  return inspectCircle(nodes, allocated, circle, ALL_ALLOCATED_SCOPE).counts;
}

export const ALL_ALLOCATED_SCOPE: JewelRadiusScope = {
  notable: true, normal: true, keystone: true, includesUnallocated: false, supported: true,
};

export function nearestNotableForSocket(
  socket: UiPassiveNode,
  passives: readonly UiPassiveNode[],
): UiPassiveNode | undefined {
  let best: UiPassiveNode | undefined;
  let bestDistSq = Infinity;
  const plane = socket.asc ?? null;
  for (const node of passives) {
    if (
      node.id === socket.id || node.kind !== "notable" ||
      (node.asc ?? null) !== plane || !isAllocatablePlannerNode(node, plane)
    ) continue;
    const dx = node.x - socket.x;
    const dy = node.y - socket.y;
    const distSq = dx * dx + dy * dy;
    if (distSq < bestDistSq || (distSq === bestDistSq && best && node.id < best.id)) {
      best = node;
      bestDistSq = distSq;
    }
  }
  return best;
}

export function jewelSocketLabel(
  socket: UiPassiveNode,
  passives: readonly UiPassiveNode[],
  localizePassive: (id: number) => string,
  formatNear?: (notableName: string) => string,
): string {
  const notable = nearestNotableForSocket(socket, passives);
  if (notable) {
    const name = cleanPoeMarkup(localizePassive(notable.id)).trim() || cleanPoeMarkup(notable.name).trim();
    if (name) return formatNear ? formatNear(name) : `Socket near ${name}`;
  }
  return `#${socket.id}`;
}

export function buildSocketLabelMap(
  passives: readonly UiPassiveNode[],
  localizePassive: (id: number) => string,
  formatNear?: (notableName: string) => string,
): Map<number, string> {
  const notables = passives.filter(
    (node) => !node.asc && node.kind === "notable" && isAllocatablePlannerNode(node, null),
  );
  const labels = new Map<number, string>();
  for (const node of passives) {
    if (node.kind === "jewel_socket" && !node.asc) {
      labels.set(node.id, jewelSocketLabel(node, notables, localizePassive, formatNear));
    }
  }
  return labels;
}

export function formatSocketLabelById(
  socketId: number,
  passives: readonly UiPassiveNode[] | undefined,
  passiveById: ReadonlyMap<number, UiPassiveNode> | undefined,
  localizePassive: (id: number) => string,
  formatNear?: (notableName: string) => string,
): string {
  const socketNode = passiveById?.get(socketId);
  if (socketNode && passives?.length) {
    return jewelSocketLabel(socketNode, passives, localizePassive, formatNear);
  }
  return `#${socketId}`;
}

export function activeWeaponSetAllocated(
  allocated: ReadonlySet<number>,
  weaponSetNodes?: readonly [readonly number[], readonly number[], readonly number[]],
  activeWeaponSet: 1 | 2 | 3 = 1,
): ReadonlySet<number> {
  if (!weaponSetNodes || weaponSetNodes.every((list) => list.length === 0)) return allocated;
  const activeIdx = activeWeaponSet - 1;
  const activeExclusive = new Set(weaponSetNodes[activeIdx] ?? []);
  const inactiveExclusive = new Set<number>();
  for (let i = 0; i < weaponSetNodes.length; i++) {
    if (i === activeIdx) continue;
    for (const id of weaponSetNodes[i]!) {
      if (!activeExclusive.has(id)) inactiveExclusive.add(id);
    }
  }
  if (inactiveExclusive.size === 0) return allocated;
  const next = new Set<number>();
  for (const id of allocated) if (!inactiveExclusive.has(id)) next.add(id);
  return next;
}

export function computeShortestSocketPaths(
  passives: readonly UiPassiveNode[],
  allocated: ReadonlySet<number>,
  targetIds: ReadonlySet<number>,
  startNode?: number,
): Map<number, number[]> {
  const result = new Map<number, number[]>();
  const remaining = new Set<number>();
  for (const id of targetIds) {
    if (allocated.has(id)) result.set(id, []);
    else remaining.add(id);
  }
  if (remaining.size === 0) return result;

  const byId = new Map<number, UiPassiveNode>();
  const adj = new Map<number, number[]>();
  const addEdge = (a: number, b: number) => {
    const list = adj.get(a);
    if (list) list.push(b);
    else adj.set(a, [b]);
  };
  for (const node of passives) if (isVisibleTreeNode(node, null)) byId.set(node.id, node);
  for (const node of byId.values()) {
    for (const nextId of node.out ?? []) {
      const next = byId.get(nextId);
      if (next && isSameTreePlane(node, next, null)) {
        addEdge(node.id, nextId);
        addEdge(nextId, node.id);
      }
    }
  }

  const visited = new Set<number>();
  const parent = new Map<number, number>();
  const queue: number[] = [];
  for (const id of allocated) {
    if (byId.has(id) && !visited.has(id)) {
      visited.add(id);
      queue.push(id);
    }
  }
  if (startNode != null && byId.has(startNode) && !visited.has(startNode)) {
    visited.add(startNode);
    queue.push(startNode);
  }

  for (let head = 0; head < queue.length && remaining.size > 0; head++) {
    const cur = queue[head]!;
    for (const nextId of adj.get(cur) ?? []) {
      if (visited.has(nextId)) continue;
      const nextNode = byId.get(nextId);
      if (!nextNode || !isAllocatablePlannerNode(nextNode, null)) continue;
      visited.add(nextId);
      parent.set(nextId, cur);
      if (remaining.has(nextId)) {
        const path: number[] = [];
        for (let cursor: number | undefined = nextId; cursor !== undefined && !allocated.has(cursor) && cursor !== startNode; cursor = parent.get(cursor)) {
          path.push(cursor);
        }
        path.reverse();
        result.set(nextId, path);
        remaining.delete(nextId);
      }
      queue.push(nextId);
    }
  }
  return result;
}

export function inspectCircle(
  nodes: readonly UiPassiveNode[],
  activeAllocated: ReadonlySet<number>,
  circle: JewelCircle,
  scope: JewelRadiusScope,
) {
  const counts: JewelCoverageCounts = {
    notable: { allocated: 0, total: 0 },
    normal: { allocated: 0, total: 0 },
    keystone: { allocated: 0, total: 0 },
  };
  const inCircleNodes: UiPassiveNode[] = [];
  const inCircleIds: number[] = [];
  const allocatedIds: number[] = [];
  const affectedIds: number[] = [];
  const inner = circle.inner ?? 0;

  for (const node of nodes) {
    if (
      node.id === circle.center.id || node.asc ||
      (node.kind !== "normal" && node.kind !== "notable" && node.kind !== "keystone") ||
      !isAllocatablePlannerNode(node, null)
    ) continue;
    const distance = Math.hypot(node.x - circle.center.x, node.y - circle.center.y);
    if (distance < inner || distance > circle.radius) continue;
    inCircleNodes.push(node);
    inCircleIds.push(node.id);
    counts[node.kind].total++;
    const isAlloc = activeAllocated.has(node.id);
    if (isAlloc) {
      counts[node.kind].allocated++;
      allocatedIds.push(node.id);
    }
    if (scope[node.kind] && (isAlloc || scope.includesUnallocated)) affectedIds.push(node.id);
  }
  return { inCircleNodes, inCircleIds, allocatedIds, affectedIds, counts };
}

const AGAINST_DARKNESS_RE = /Against the Darkness|抗衡黑暗|力抗黑暗/i;
const CONTROLLED_META_RE = /Controlled Metamorphosis|受控的(?:蜕变|蛻變)/i;
const FROM_NOTHING_RE = /From Nothing|无根之源|無根之源/i;
const TIME_LOST_RE =
  /Time-Lost\s+(?:Ruby|Emerald|Sapphire|Diamond)|失落的(?:红玉|翡翠|蓝玉|宝钻)|時迭(?:紅寶石|綠寶石|藍寶石|鑽石)/i;
const STANDARD_RUBY_RE = /\bRuby\b|红玉|紅寶石/i;
const STANDARD_EMERALD_RE = /\bEmerald\b|翡翠|綠寶石/i;
const STANDARD_SAPPHIRE_RE = /\bSapphire\b|蓝玉|藍寶石/i;
const STANDARD_DIAMOND_RE = /\bDiamond\b|宝钻|鑽石/i;
const LISTING_PRICE_RE =
  /(?:^|\n)\s*(?:Note|备注|備註)\s*[:：]\s*~(?:price|b\/o)\s+(\d+(?:\.\d+)?)\s+([a-zA-Z_-]+)/i;
const SIGNED_NUMBER_RE = /[+-]?\d+(?:\.\d+)?/g;

export function classifyJewelFamily(
  rawText: string,
  baseName = "",
  title = "",
): Exclude<JewelFamily, "all"> {
  const combined = cleanPoeMarkup(`${title}\n${baseName}\n${rawText}`);
  if (AGAINST_DARKNESS_RE.test(combined)) return "against_the_darkness";
  if (CONTROLLED_META_RE.test(combined)) return "controlled_metamorphosis";
  if (FROM_NOTHING_RE.test(combined)) return "from_nothing";
  if (TIMELESS_JEWEL_RE.test(combined)) return "timeless";
  if (TIME_LOST_RE.test(combined)) return "time_lost";
  const baseCheck = cleanPoeMarkup(`${baseName}\n${title}`);
  if (STANDARD_RUBY_RE.test(baseCheck) || STANDARD_RUBY_RE.test(combined)) return "ruby";
  if (STANDARD_EMERALD_RE.test(baseCheck) || STANDARD_EMERALD_RE.test(combined)) return "emerald";
  if (STANDARD_SAPPHIRE_RE.test(baseCheck) || STANDARD_SAPPHIRE_RE.test(combined)) return "sapphire";
  if (STANDARD_DIAMOND_RE.test(baseCheck) || STANDARD_DIAMOND_RE.test(combined)) return "diamond";
  return "other";
}

export function parseListingPriceLine(
  rawText: string,
): { amount: number; currency: string } | undefined {
  const match = LISTING_PRICE_RE.exec(rawText);
  if (!match) return undefined;
  const amount = Number(match[1]);
  const currency = match[2]!.toLowerCase();
  return Number.isFinite(amount) && amount >= 0 && currency ? { amount, currency } : undefined;
}

function matchesRadiusFilter(circle: JewelCircle | null, filter: JewelRadiusFilter | undefined): boolean {
  if (!filter || filter === "all") return true;
  if (filter === "any_radius") return circle !== null;
  if (filter === "non_radius") return circle === null;
  if (filter === "ring") return circle !== null && circle.inner != null;
  return circle !== null && circle.size === filter;
}

function matchModAndRoll(
  lines: readonly string[],
  modQuery: string,
  minRoll: number | null,
  translateMod?: (line: string) => string,
): { matched: boolean; line?: string; roll?: number } {
  if (!modQuery && minRoll == null) return { matched: true };
  for (const rawLine of lines) {
    const clean = cleanPoeMarkup(rawLine).trim();
    if (!clean) continue;
    const translated = translateMod ? cleanPoeMarkup(translateMod(rawLine)).trim() : "";
    if (
      modQuery &&
      !clean.toLowerCase().includes(modQuery) &&
      !translated.toLowerCase().includes(modQuery)
    ) {
      continue;
    }
    const nums = [...clean.matchAll(SIGNED_NUMBER_RE)]
      .map((m) => Number(m[0]))
      .filter((n) => Number.isFinite(n));
    const bestRoll = nums.length ? Math.max(...nums) : undefined;
    if (minRoll != null) {
      if (bestRoll == null || bestRoll < minRoll) continue;
      return { matched: true, line: clean, roll: bestRoll };
    }
    return { matched: true, line: clean, roll: bestRoll };
  }
  return { matched: false };
}

export function filterSocketJewelCandidates<T extends SocketJewelCandidateInput>({
  socket,
  candidates,
  catalog,
  allocated,
  filters,
  translations,
  weaponSetNodes,
  activeWeaponSet = 1,
  localizePassive,
}: SocketJewelSearchOptions<T>): MatchedSocketJewelCandidate<T>[] {
  const activeAllocated = activeWeaponSetAllocated(allocated, weaponSetNodes, activeWeaponSet);
  const nonUniquePct = nonUniqueJewelRadiusPct(catalog.passives, activeAllocated);
  const localize =
    localizePassive ?? ((id: number) => catalog.passives.find((n) => n.id === id)?.name ?? `#${id}`);

  const familyFilter = filters?.family ?? "all";
  const radiusFilter = filters?.radius ?? "all";
  const modQuery = filters?.modQuery?.trim().toLowerCase() ?? "";
  const minRoll =
    filters?.minRoll != null && Number.isFinite(filters.minRoll) ? filters.minRoll : null;
  const maxPrice =
    filters?.maxPrice != null && Number.isFinite(filters.maxPrice) && filters.maxPrice >= 0
      ? filters.maxPrice
      : null;
  const priceCurrency = filters?.priceCurrency?.trim().toLowerCase() ?? "";

  const pastedCurrencies = new Set<string>();
  for (const candidate of candidates) {
    if (
      candidate.source === "paste" &&
      candidate.price &&
      Number.isFinite(candidate.price.amount) &&
      candidate.price.amount > 0 &&
      candidate.price.currency.trim()
    ) {
      pastedCurrencies.add(candidate.price.currency.trim().toLowerCase());
    }
  }

  const matched: MatchedSocketJewelCandidate<T>[] = [];
  for (const candidate of candidates) {
    const family = classifyJewelFamily(candidate.rawText, candidate.baseName, candidate.title);
    if (familyFilter !== "all" && family !== familyFilter) continue;

    if (candidate.source === "paste") {
      const price = candidate.price;
      const hasValidPrice = Boolean(
        price && Number.isFinite(price.amount) && price.amount > 0 && price.currency.trim().length > 0,
      );
      if (priceCurrency && priceCurrency !== "any") {
        if (!hasValidPrice || price!.currency.trim().toLowerCase() !== priceCurrency) continue;
      }
      if (maxPrice != null) {
        // Never let unpriced listings bypass a budget cap, and never compare raw numbers across mixed currencies.
        if (!hasValidPrice) continue;
        if ((!priceCurrency || priceCurrency === "any") && pastedCurrencies.size > 1) continue;
        if (price!.amount > maxPrice) continue;
      }
    }

    const circle =
      jewelCircle(socket, candidate.rawText, catalog, translations, {
        isUnique: candidate.isUnique,
        nonUniqueRadiusPct: nonUniquePct,
      }) ?? null;
    if (!matchesRadiusFilter(circle, radiusFilter)) continue;

    const lines = candidate.modLines.length
      ? candidate.modLines
      : candidate.rawText.split(/\r?\n/);
    const modCheck = matchModAndRoll(lines, modQuery, minRoll, filters?.translateMod);
    if (!modCheck.matched) continue;

    const unscaled = circle
      ? jewelCircle(socket, candidate.rawText, catalog, translations, {
          isUnique: candidate.isUnique,
          nonUniqueRadiusPct: 0,
        })
      : null;
    const baseRadius = unscaled?.radius ?? circle?.radius ?? 0;

    let scope: JewelRadiusScope | null = null;
    let affectedIds: number[] = [];
    let counts: JewelCoverageCounts | null = null;
    const allocatedNotables: PassiveNodeRef[] = [];
    const affectedNodes: PassiveNodeRef[] = [];

    if (circle) {
      scope = jewelAffectedScope(candidate.rawText, circle);
      const inspected = inspectCircle(catalog.passives, activeAllocated, circle, scope);
      affectedIds = inspected.affectedIds;
      counts = inspected.counts;
      const affectedSet = new Set(inspected.affectedIds);
      for (const node of inspected.inCircleNodes) {
        const isAlloc = activeAllocated.has(node.id);
        const ref: PassiveNodeRef = {
          id: node.id,
          name: cleanPoeMarkup(localize(node.id)),
          kind: node.kind,
          allocated: isAlloc,
        };
        if (affectedSet.has(node.id)) affectedNodes.push(ref);
        if (isAlloc && node.kind === "notable") allocatedNotables.push(ref);
      }
    }

    matched.push({
      candidate,
      family,
      circle,
      baseRadius,
      scope,
      affectedIds,
      allocatedNotables,
      affectedNodes,
      counts,
      matchedModLine: modCheck.line,
      matchedRoll: modCheck.roll,
    });
  }

  return matched;
}

export function mergeProtectedNodeIds(
  ...sources: ReadonlyArray<Iterable<number> | null | undefined>
): number[] {
  const merged = new Set<number>();
  for (const src of sources) {
    if (!src) continue;
    for (const id of src) {
      if (Number.isSafeInteger(id) && id > 0) merged.add(id);
    }
  }
  return [...merged].sort((a, b) => a - b);
}

export function filterUnprotectedNodeIds<T extends { id: number }>(
  nodes: readonly T[],
  protectedIds: Iterable<number>,
): T[] {
  const protectedSet = protectedIds instanceof Set ? protectedIds : new Set(protectedIds);
  if (protectedSet.size === 0) return [...nodes];
  return nodes.filter((node) => !protectedSet.has(node.id));
}

export function computeRefundJewelImpact({
  removedIds,
  passives,
  allocated,
  equippedRadiusJewels,
  jewelRadii,
  weaponSetNodes,
  activeWeaponSet = 1,
}: RefundJewelImpactOptions): RefundJewelImpactEntry[] {
  if (!removedIds.length || !equippedRadiusJewels.length) return [];
  const removedSet = new Set(removedIds);
  const activeAllocated = activeWeaponSetAllocated(allocated, weaponSetNodes, activeWeaponSet);
  const nextAllocated = new Set<number>();
  for (const id of activeAllocated) {
    if (!removedSet.has(id)) nextAllocated.add(id);
  }
  const prevNonUniquePct = jewelRadii ? nonUniqueJewelRadiusPct(passives, activeAllocated) : 0;
  const nextNonUniquePct = jewelRadii ? nonUniqueJewelRadiusPct(passives, nextAllocated) : prevNonUniquePct;

  const impacts: RefundJewelImpactEntry[] = [];
  for (const jewel of equippedRadiusJewels) {
    const scope =
      jewel.scope ??
      (jewel.rawText ? jewelAffectedScope(jewel.rawText, jewel.circle) : ALL_ALLOCATED_SCOPE);
    const socketRemoved = removedSet.has(jewel.socketId);
    const before = inspectCircle(passives, activeAllocated, jewel.circle, scope);

    let shrunkInCircle: Set<number> | null = null;
    let radiusShrunk = false;
    if (
      !socketRemoved &&
      jewelRadii &&
      !jewel.circle.isUnique &&
      jewel.circle.inner == null &&
      jewel.circle.size &&
      nextNonUniquePct < prevNonUniquePct
    ) {
      const shrunk = jewelCircleForSize(jewel.circle.center, jewel.circle.size, jewelRadii, {
        isUnique: false,
        nonUniqueRadiusPct: nextNonUniquePct,
      });
      if (shrunk && shrunk.radius < jewel.circle.radius) {
        radiusShrunk = true;
        shrunkInCircle = new Set(inspectCircle(passives, nextAllocated, shrunk, scope).inCircleIds);
      }
    }

    const droppedNodeIds: number[] = [];
    let droppedNotables = 0;
    let droppedNormals = 0;
    let droppedKeystones = 0;

    for (const node of before.inCircleNodes) {
      if (!activeAllocated.has(node.id)) continue;
      if (node.kind !== "notable" && node.kind !== "normal" && node.kind !== "keystone") continue;
      if (!scope[node.kind]) continue;
      const dropped =
        socketRemoved ||
        removedSet.has(node.id) ||
        (shrunkInCircle !== null && !shrunkInCircle.has(node.id));
      if (!dropped) continue;
      droppedNodeIds.push(node.id);
      if (node.kind === "notable") droppedNotables++;
      else if (node.kind === "keystone") droppedKeystones++;
      else if (node.kind === "normal") droppedNormals++;
    }

    if (droppedNodeIds.length > 0 || socketRemoved) {
      droppedNodeIds.sort((a, b) => a - b);
      impacts.push({
        socketId: jewel.socketId,
        jewelName: jewel.name,
        droppedNodeIds,
        droppedNotables,
        droppedNormals,
        droppedKeystones,
        socketRemoved,
        radiusShrunk,
      });
    }
  }

  impacts.sort((a, b) => b.droppedNodeIds.length - a.droppedNodeIds.length || a.socketId - b.socketId);
  return impacts;
}

export { aggregateAllocatedTreeStats, searchSocketsForJewel, searchSocketsForPassives } from "./jewelSearch";
