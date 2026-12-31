import type { DisplayLocaleMaps } from "./catalog";
import { cleanPoeMarkup } from "./format";
import { isAllocatablePlannerNode, isSameTreePlane, isVisibleTreeNode } from "./passiveGraph";
import { isReward } from "./questRewards";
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
  /^(?:Rarity|稀\s*有\s*度)\s*[:：]\s*(?:UNIQUE|传奇|傳奇)|Against the Darkness|抗衡黑暗|力抗黑暗|From Nothing|无根之源|無根之源|Controlled Metamorphosis|受控的(?:蜕变|蛻變)|Timeless Jewel|Heroic Tragedy|Undying Hate|永恒珠宝|永恆珠寶|英雄的悲歌|不朽之恨|Prism of Belief|Heart of the Well|Megalomaniac/im;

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
  const label = ring ?? /(?:Upgrades Radius to |将范围升级为|升級範圍至|將範圍升級至)(.+)/i.exec(text)?.[1]
    ?? /^(?:Radius|半径|半徑|范围|範圍)[:：]\s*(.+)/im.exec(text)?.[1];
  const size = label ? SIZES.find(([, pattern]) => pattern.test(label.trim()))?.[0] :
    TIMELESS_JEWEL_RE.test(text) ? "VeryLarge" :
    /Against the Darkness|抗衡黑暗|力抗黑暗|Time-Lost (?:Ruby|Diamond|Sapphire|Emerald)|失落的(?:红玉|蓝玉|宝钻|翡翠)|時迭(?:紅寶石|藍寶石|鑽石|綠寶石)/i.test(text)
      ? "Small" : undefined;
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

const ALL_ALLOCATED_SCOPE: JewelRadiusScope = {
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

function inspectCircle(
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

function prepareSocketContext(options: SocketSearchBaseOptions) {
  const passives = options.catalog.passives;
  const occupied = options.occupiedSockets ?? new Set<number>();
  const activeAllocated = activeWeaponSetAllocated(
    options.allocated, options.weaponSetNodes, options.activeWeaponSet ?? 1,
  );
  const nonUniquePct = nonUniqueJewelRadiusPct(passives, activeAllocated);
  const sockets = passives.filter(
    (n) => n.kind === "jewel_socket" && !n.asc &&
      (Boolean(n.out?.length) || options.allocated.has(n.id) || occupied.has(n.id)),
  );
  const localize = options.localizePassive ?? ((id: number) => passives.find((n) => n.id === id)?.name ?? `#${id}`);
  const labels = buildSocketLabelMap(passives, localize, options.formatSocketLabel);
  const bfsPaths = options.knownPaths
    ? null
    : computeShortestSocketPaths(passives, options.allocated, new Set(sockets.map((s) => s.id)), options.startNode);
  return { passives, occupied, activeAllocated, nonUniquePct, sockets, localize, labels, bfsPaths };
}

function socketStatus(
  socketId: number,
  allocated: ReadonlySet<number>,
  occupied: ReadonlySet<number>,
  knownPaths: Record<number, number[]> | undefined,
  bfsPaths: Map<number, number[]> | null,
  filter: JewelSocketFilter,
  maxPoints: number | null | undefined,
) {
  const isAllocated = allocated.has(socketId);
  const isOccupied = occupied.has(socketId);
  const path = isAllocated ? [] : (knownPaths?.[socketId]?.length ? knownPaths[socketId]! : bfsPaths?.get(socketId) ?? null);
  const pointCost = isAllocated ? 0 : path ? path.length : null;
  if (filter === "allocated" && !isAllocated) return null;
  if (filter === "empty" && isOccupied) return null;
  if (filter === "occupied" && !isOccupied) return null;
  if (filter === "reachable" && pointCost === null) return null;
  if (maxPoints != null && (pointCost === null || pointCost > maxPoints)) return null;
  return { allocated: isAllocated, occupied: isOccupied, reachable: pointCost !== null, path, pointCost, zeroCost: pointCost === 0 };
}

export function searchSocketsForJewel(options: JewelSocketSearchOptions): JewelSocketSearchResult {
  const ctx = prepareSocketContext(options);
  const empty: JewelSocketSearchResult = {
    keystoneCentered: false, radius: null, nonUniqueRadiusPct: ctx.nonUniquePct,
    scope: null, matches: [], zeroCostMoves: [], pointCostMoves: [],
  };
  if (ctx.sockets.length === 0) return empty;

  const circleOpts = { isUnique: options.isUnique, nonUniqueRadiusPct: ctx.nonUniquePct };
  const probe = jewelCircle(ctx.sockets[0]!, options.rawText, options.catalog, options.translations, circleOpts);
  if (!probe) return empty;

  const scope = jewelAffectedScope(options.rawText, probe);
  const matches: JewelSocketMatch[] = [];
  for (const socket of ctx.sockets) {
    const circle = jewelCircle(socket, options.rawText, options.catalog, options.translations, circleOpts);
    if (!circle) continue;
    const status = socketStatus(
      socket.id, options.allocated, ctx.occupied, options.knownPaths, ctx.bfsPaths,
      options.filter ?? "all", options.maxPoints,
    );
    if (!status) continue;
    const inspected = inspectCircle(ctx.passives, ctx.activeAllocated, circle, scope);
    matches.push({
      socket,
      label: ctx.labels.get(socket.id) ?? `#${socket.id}`,
      circle,
      isSource: socket.id === options.sourceSocketId,
      ...status,
      inCircleIds: inspected.inCircleIds,
      allocatedIds: inspected.allocatedIds,
      affectedIds: inspected.affectedIds,
      scope,
      counts: inspected.counts,
    });
  }

  matches.sort((a, b) =>
    Number(b.zeroCost) - Number(a.zeroCost) ||
    b.affectedIds.length - a.affectedIds.length ||
    b.counts.notable.allocated - a.counts.notable.allocated ||
    b.counts.normal.allocated - a.counts.normal.allocated ||
    (a.pointCost ?? Infinity) - (b.pointCost ?? Infinity) ||
    a.socket.id - b.socket.id,
  );

  return {
    keystoneCentered: Boolean(probe.keystoneCentered),
    radius: probe.radius,
    inner: probe.inner,
    nonUniqueRadiusPct: ctx.nonUniquePct,
    scope,
    matches,
    zeroCostMoves: matches.filter((m) => m.zeroCost),
    pointCostMoves: matches.filter((m) => !m.zeroCost),
  };
}

function buildPassiveMatcher(
  queries: readonly (number | string)[],
  passives: readonly UiPassiveNode[],
  localizePassive: (id: number) => string,
): Array<Set<number>> {
  const namesById = new Map<number, { loc: string; raw: string }>();
  for (const node of passives) {
    if (node.asc || (node.kind !== "normal" && node.kind !== "notable" && node.kind !== "keystone")) continue;
    namesById.set(node.id, {
      loc: cleanPoeMarkup(localizePassive(node.id)).trim().toLowerCase(),
      raw: cleanPoeMarkup(node.name).trim().toLowerCase(),
    });
  }
  const groups: Array<Set<number>> = [];
  for (const entry of queries) {
    const matched = new Set<number>();
    if (typeof entry === "number" || /^\d+$/.test(String(entry).trim())) {
      matched.add(Number(entry));
      groups.push(matched);
      continue;
    }
    const q = cleanPoeMarkup(String(entry)).trim().toLowerCase();
    if (!q) continue;
    for (const [id, names] of namesById) if (names.loc === q || names.raw === q) matched.add(id);
    if (matched.size === 0) {
      for (const [id, names] of namesById) if (names.loc.includes(q) || names.raw.includes(q)) matched.add(id);
    }
    groups.push(matched);
  }
  return groups;
}

export function searchSocketsForPassives(options: PassiveToSocketSearchOptions): PassiveSocketMatch[] {
  const ctx = prepareSocketContext(options);
  if (ctx.sockets.length === 0) return [];

  const requiredGroups = buildPassiveMatcher(options.requiredPassives ?? [], ctx.passives, ctx.localize);
  const excludedIds = new Set<number>();
  for (const group of buildPassiveMatcher(options.excludedPassives ?? [], ctx.passives, ctx.localize)) {
    for (const id of group) excludedIds.add(id);
  }

  const radiusSize = options.radiusSize ?? "Small";
  const ring = Boolean(options.ring);
  const minNormal = options.minAllocatedNormal ?? 0;
  const minNotable = options.minAllocatedNotable ?? 0;
  const minKeystone = options.minAllocatedKeystone ?? 0;
  const results: PassiveSocketMatch[] = [];

  for (const socket of ctx.sockets) {
    const circle = options.rawText?.trim()
      ? jewelCircle(socket, options.rawText, options.catalog, options.translations, {
          isUnique: options.isUnique, nonUniqueRadiusPct: ctx.nonUniquePct,
        })
      : jewelCircleForSize(socket, radiusSize, options.catalog.jewel_radii, {
          ring, isUnique: options.isUnique ?? ring, nonUniqueRadiusPct: ctx.nonUniquePct,
        });
    if (!circle) continue;
    const status = socketStatus(
      socket.id, options.allocated, ctx.occupied, options.knownPaths, ctx.bfsPaths,
      options.filter ?? "all", options.maxPoints,
    );
    if (!status) continue;
    const inspected = inspectCircle(ctx.passives, ctx.activeAllocated, circle, ALL_ALLOCATED_SCOPE);
    if (
      inspected.counts.normal.allocated < minNormal ||
      inspected.counts.notable.allocated < minNotable ||
      inspected.counts.keystone.allocated < minKeystone
    ) continue;

    const inCircleSet = new Set(inspected.inCircleIds);
    if ([...excludedIds].some((id) => inCircleSet.has(id))) continue;

    const matchedRequiredIds = new Set<number>();
    const missingRequired = requiredGroups.some((group) => {
      let found = false;
      for (const id of group) {
        if (!inCircleSet.has(id)) continue;
        matchedRequiredIds.add(id);
        found = true;
      }
      return !found;
    });
    if (missingRequired) continue;

    const matchedRequired: PassiveNodeRef[] = [];
    const allocatedNotables: PassiveNodeRef[] = [];
    const allocatedKeystones: PassiveNodeRef[] = [];
    const allocatedNormals: PassiveNodeRef[] = [];
    for (const node of inspected.inCircleNodes) {
      const ref: PassiveNodeRef = {
        id: node.id,
        name: cleanPoeMarkup(ctx.localize(node.id)),
        kind: node.kind,
        allocated: ctx.activeAllocated.has(node.id),
      };
      if (matchedRequiredIds.has(node.id)) matchedRequired.push(ref);
      if (!ref.allocated) continue;
      if (node.kind === "notable") allocatedNotables.push(ref);
      else if (node.kind === "keystone") allocatedKeystones.push(ref);
      else allocatedNormals.push(ref);
    }

    results.push({
      socket,
      label: ctx.labels.get(socket.id) ?? `#${socket.id}`,
      circle,
      ...status,
      counts: inspected.counts,
      matchedRequired,
      allocatedNotables,
      allocatedKeystones,
      allocatedNormals,
      inCircleIds: inspected.inCircleIds,
      allocatedIds: inspected.allocatedIds,
    });
  }

  results.sort((a, b) =>
    Number(b.zeroCost) - Number(a.zeroCost) ||
    b.matchedRequired.length - a.matchedRequired.length ||
    b.counts.notable.allocated - a.counts.notable.allocated ||
    b.counts.normal.allocated - a.counts.normal.allocated ||
    (a.pointCost ?? Infinity) - (b.pointCost ?? Infinity) ||
    a.socket.id - b.socket.id,
  );
  return results;
}

const STAT_CATEGORY_ORDER: readonly PassiveStatCategory[] = [
  "attributes", "life_es_mana", "defences", "resistances", "offence",
  "crit", "speed", "ailments", "minions", "utility",
];

const DEFAULT_ATTR_STAT: Record<"str" | "dex" | "int", string> = {
  str: "+5 to Strength",
  dex: "+5 to Dexterity",
  int: "+5 to Intelligence",
};

function classifyPassiveStat(raw: string): PassiveStatCategory {
  const s = raw.toLowerCase();
  if (/\b(?:strength|dexterity|intelligence|all attributes)\b/.test(s)) return "attributes";
  if (/\bresistance/.test(s)) return "resistances";
  if (/\b(?:minion|companion|totem|allies in your presence)\b/.test(s)) return "minions";
  if (/\bcritical\b/.test(s)) return "crit";
  if (/\b(?:ignite|freeze|chill|shock|bleed|poison|electrocute|ailment|armour break)\b/.test(s)) return "ailments";
  if (/\b(?:maximum life|maximum energy shield|maximum mana|spirit|life regen|mana regen|energy shield recharge|recoup|leech|mana cost|life cost)\b/.test(s)) {
    return "life_es_mana";
  }
  if (/\b(?:armour|evasion|block|deflect|ward|stun threshold|damage taken|avoid)\b/.test(s)) return "defences";
  if (/\b(?:attack speed|cast speed|skill speed|movement speed|action speed|cooldown recovery)\b/.test(s)) return "speed";
  if (/\b(?:damage|accuracy|area of effect|projectile|spell|attack|weapon|penetration|exposure|curse|mark|warcry|rage|charge)\b/.test(s)) {
    return "offence";
  }
  return "utility";
}

export function aggregateAllocatedTreeStats({
  passives,
  allocated,
  translateMod = (raw) => raw,
  attributeChoices,
  formatAttributeStat,
}: AggregateTreeStatsOptions): AggregatedStatGroup[] {
  const choiceMap: ReadonlyMap<number, string> =
    attributeChoices && "get" in attributeChoices
      ? attributeChoices
      : new Map(attributeChoices ?? []);
  const byKey = new Map<string, AggregatedStatLine>();

  const record = (raw: string, text: string, nodeId: number) => {
    const key = raw.trim();
    if (!key) return;
    const existing = byKey.get(key);
    if (existing) {
      existing.count++;
      existing.nodeIds.push(nodeId);
      return;
    }
    byKey.set(key, {
      raw: key,
      text: text.trim() || key,
      count: 1,
      category: classifyPassiveStat(key),
      nodeIds: [nodeId],
    });
  };

  for (const node of passives) {
    if (!allocated.has(node.id) || isReward(node.id)) continue;
    if (node.kind === "class_start" || node.kind === "ascendancy_start") continue;
    if (node.is_attr) {
      const rawChoice = choiceMap.get(node.id)?.toLowerCase();
      const code: "str" | "dex" | "int" = rawChoice === "dex" || rawChoice === "int" ? rawChoice : "str";
      const canonical = DEFAULT_ATTR_STAT[code];
      record(canonical, formatAttributeStat ? formatAttributeStat(code) : translateMod(canonical), node.id);
      continue;
    }
    for (const stat of node.stats ?? []) {
      const canonical = cleanPoeMarkup(stat).trim();
      if (!canonical) continue;
      record(canonical, cleanPoeMarkup(translateMod(stat)), node.id);
    }
  }

  const grouped = new Map<PassiveStatCategory, AggregatedStatLine[]>();
  for (const line of byKey.values()) {
    const list = grouped.get(line.category);
    if (list) list.push(line);
    else grouped.set(line.category, [line]);
  }

  const groups: AggregatedStatGroup[] = [];
  for (const category of STAT_CATEGORY_ORDER) {
    const lines = grouped.get(category);
    if (!lines?.length) continue;
    lines.sort((a, b) => b.count - a.count || a.text.localeCompare(b.text));
    groups.push({ category, lines, totalOccurrences: lines.reduce((sum, l) => sum + l.count, 0) });
  }
  return groups;
}
