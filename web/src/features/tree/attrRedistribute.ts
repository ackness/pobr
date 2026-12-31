export const TRAVEL_ATTRS = ["str", "dex", "int"] as const;
export type TravelAttr = (typeof TRAVEL_ATTRS)[number];
export type AttrCounts = Record<TravelAttr, number>;

export function countTravelAttrs(attrNodes: ReadonlyMap<number, string>): AttrCounts {
  const counts: AttrCounts = { str: 0, dex: 0, int: 0 };
  for (const code of attrNodes.values()) {
    if (code === "str" || code === "dex" || code === "int") {
      counts[code] += 1;
    } else {
      counts.str += 1;
    }
  }
  return counts;
}

/** Shifts one travel node into or out of `attr` while keeping total count invariant. */
export function stepTravelAttr(
  counts: AttrCounts,
  attr: TravelAttr,
  delta: 1 | -1,
): AttrCounts {
  const total = counts.str + counts.dex + counts.int;
  if (total <= 0) return { ...counts };
  const others = TRAVEL_ATTRS.filter((code) => code !== attr);

  if (delta === 1) {
    if (counts[attr] >= total) return { ...counts };
    const donor = others.reduce((best, code) => (counts[code] > counts[best] ? code : best), others[0]!);
    if (counts[donor] <= 0) return { ...counts };
    return { ...counts, [attr]: counts[attr] + 1, [donor]: counts[donor] - 1 };
  }

  if (counts[attr] <= 0) return { ...counts };
  const receiver = others.reduce((best, code) => (counts[code] < counts[best] ? code : best), others[0]!);
  return { ...counts, [attr]: counts[attr] - 1, [receiver]: counts[receiver] + 1 };
}

export function evenAttrCounts(total: number): AttrCounts {
  const safe = Math.max(0, Math.trunc(total));
  const base = Math.floor(safe / 3);
  const rem = safe % 3;
  return {
    str: base + (rem >= 1 ? 1 : 0),
    dex: base + (rem >= 2 ? 1 : 0),
    int: base,
  };
}

export function allAttrCounts(total: number, attr: TravelAttr): AttrCounts {
  const safe = Math.max(0, Math.trunc(total));
  return {
    str: attr === "str" ? safe : 0,
    dex: attr === "dex" ? safe : 0,
    int: attr === "int" ? safe : 0,
  };
}

/**
 * Assigns target Str/Dex/Int counts across allocated travel node IDs deterministically,
 * keeping existing node assignments whenever quota remains.
 */
export function distributeTravelAttrs(
  nodeIds: readonly number[],
  current: ReadonlyMap<number, string>,
  target: AttrCounts,
): Array<[number, TravelAttr]> {
  const sorted = [...new Set(nodeIds)].sort((a, b) => a - b);
  const total = sorted.length;
  if (total === 0) return [];

  const remaining: AttrCounts = {
    str: Math.max(0, Math.trunc(target.str)),
    dex: Math.max(0, Math.trunc(target.dex)),
    int: Math.max(0, Math.trunc(target.int)),
  };

  // Clamp overflow or top up shortfall so quotas match total node count.
  let sum = remaining.str + remaining.dex + remaining.int;
  if (sum > total) {
    let overflow = sum - total;
    for (const attr of TRAVEL_ATTRS) {
      const cut = Math.min(remaining[attr], overflow);
      remaining[attr] -= cut;
      overflow -= cut;
    }
  } else if (sum < total) {
    remaining.str += total - sum;
  }

  const assigned = new Map<number, TravelAttr>();
  for (const id of sorted) {
    const cur = current.get(id)?.toLowerCase();
    if ((cur === "str" || cur === "dex" || cur === "int") && remaining[cur] > 0) {
      assigned.set(id, cur);
      remaining[cur] -= 1;
    }
  }

  for (const id of sorted) {
    if (assigned.has(id)) continue;
    const next = TRAVEL_ATTRS.find((attr) => remaining[attr] > 0) ?? "str";
    assigned.set(id, next);
    if (remaining[next] > 0) remaining[next] -= 1;
  }

  return sorted.map((id) => [id, assigned.get(id)!]);
}
