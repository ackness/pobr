import { cleanPoeMarkup } from "./format";
import {
  activeWeaponSetAllocated,
  ALL_ALLOCATED_SCOPE,
  buildSocketLabelMap,
  computeShortestSocketPaths,
  inspectCircle,
  jewelAffectedScope,
  jewelCircle,
  jewelCircleForSize,
  nonUniqueJewelRadiusPct,
  type AggregatedStatGroup,
  type AggregatedStatLine,
  type AggregateTreeStatsOptions,
  type JewelSocketFilter,
  type JewelSocketMatch,
  type JewelSocketSearchOptions,
  type JewelSocketSearchResult,
  type PassiveNodeRef,
  type PassiveSocketMatch,
  type PassiveStatCategory,
  type PassiveToSocketSearchOptions,
  type SocketSearchBaseOptions,
} from "./jewelRadius";
import { isReward } from "./questRewards";
import type { UiPassiveNode } from "./types";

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
    keystoneCentered: false, radius: null, baseRadius: null, nonUniqueRadiusPct: ctx.nonUniquePct,
    scope: null, matches: [], zeroCostMoves: [], pointCostMoves: [],
  };
  if (ctx.sockets.length === 0) return empty;

  const circleOpts = { isUnique: options.isUnique, nonUniqueRadiusPct: ctx.nonUniquePct };
  const probe = jewelCircle(ctx.sockets[0]!, options.rawText, options.catalog, options.translations, circleOpts);
  if (!probe) return empty;
  const unscaledProbe = jewelCircle(
    ctx.sockets[0]!, options.rawText, options.catalog, options.translations,
    { isUnique: options.isUnique, nonUniqueRadiusPct: 0 },
  );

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
    baseRadius: unscaledProbe?.radius ?? probe.radius,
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
