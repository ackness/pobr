import { coverageEntries, type LedgerEntry } from "../../engine/coverage";
import type { useBuild } from "../../engine/BuildProvider";
import {
  assignBasesToPaperSlots,
  matchesSlotPacket,
  PAPER_SLOTS,
  type PaperSlotId,
} from "../../engine/presets";
import {
  PRIMARY_METRICS,
  type EvalReport,
  type SimulationPatch,
  type MetricId,
} from "../../engine/types";

type Context = ReturnType<typeof useBuild>;
type SourceInputs = Pick<Context, "build" | "catalog" | "slotItemIds" | "slotItemTexts" | "jewelSocketItemIds">;
export const CATEGORIES = ["gear", "tree", "supports", "buffs", "jewels", "other"] as const;
type Category = (typeof CATEGORIES)[number];
export interface Source {
  category: Category;
  id: string;
  itemId?: string;
  patches: SimulationPatch[];
  ambiguous: string[];
  stats: Array<{
    instance_id: string;
    stat_id: string;
    value: number;
    reason?: string;
    bucket?: LedgerEntry["bucket"];
  }>;
}

export function inspectSources(
  { build, catalog, slotItemIds, slotItemTexts, jewelSocketItemIds }: SourceInputs,
  report: EvalReport,
) {
  const sources = new Map<string, Source>();
  const byInstance = new Map<string, Source>();
  const source = (category: Category, id: string, itemId?: string) => {
    const key = `${category}:${id}`;
    if (!sources.has(key))
      sources.set(key, { category, id, itemId, patches: [], stats: [], ambiguous: [] });
    return sources.get(key)!;
  };
  const gear = (slot: PaperSlotId) => source("gear", slot, slotItemIds[slot]);
  const bases = assignBasesToPaperSlots(build.equipped_bases, catalog?.baseById, {
    slotItemIds, slotItemTexts,
  });
  const baseSlots = new Map<number, PaperSlotId>();
  for (const [slot, { index }] of bases) {
    baseSlots.set(index, slot);
    gear(slot).patches.push({ op: "unequip_base_at", index });
  }
  for (const { slot } of build.squire_weapons ?? []) {
    gear(slot === "weapon_main" ? "squire_weapon1" : "squire_weapon2").patches.push({
      op: "remove_squire_weapon",
      slot,
    });
  }
  const jewel = (id: number) => source("jewels", String(id), jewelSocketItemIds[id]);
  const sockets = new Set<number>();
  for (const [id, packets] of build.socketed_jewels ?? []) {
    sockets.add(id);
    for (const packet of packets) byInstance.set(packet.instance_id, jewel(id));
  }
  for (const [id, nodes] of build.socketed_jewel_anoints ?? []) {
    sockets.add(id);
    for (const node of nodes)
      if (!build.allocated_passives?.includes(node))
        byInstance.set(`passive:${node}`, jewel(id));
  }
  for (const [id] of build.radius_jewel_grants ?? []) sockets.add(id);
  for (const graph_id of sockets)
    jewel(graph_id).patches.push({ op: "remove_jewel", graph_id });
  // Keep occupied sockets allocated so the tree probe does not strip the jewels as well.
  for (const graph_id of new Set(build.allocated_passives)) {
    if (!sockets.has(graph_id))
      source("tree", "tree").patches.push({ op: "deallocate_passive", graph_id });
  }
  for (const id of new Set(report.linked_supports ?? build.linked_supports)) {
    source("supports", id).patches.push({ op: "remove_linked_support", id });
  }
  for (const { id, packet } of build.supports ?? []) {
    const s = source("supports", id);
    byInstance.set(packet.instance_id, s);
    s.patches.push({ op: "remove_support", id });
  }
  for (const id of new Set(build.active_buffs?.map(([id]) => id))) {
    source("buffs", id).patches.push({ op: "remove_buff", id });
  }
  function locate(instance: string): Source {
    const known = byInstance.get(instance);
    if (known) return known;
    const [kind, key, id] = instance.split(":");
    if (kind === "base" || kind === "implicit") {
      const slot = baseSlots.get(Number(key));
      if (slot) return gear(slot);
    }
    const slot = PAPER_SLOTS.find(({ id }) => matchesSlotPacket(instance, id, slotItemIds[id]));
    if (slot) return gear(slot.id);
    for (const [node, item] of Object.entries(jewelSocketItemIds)) {
      if (instance.startsWith(`import_item_${item}_`)) return jewel(Number(node));
    }
    if (/^(socket_jewel(?:_\w+)?|wg_tree_jewel)$/.test(kind) && key) return jewel(Number(key));
    if (kind === "passive") return byInstance.get(`passive:${key}`) ?? source("tree", "tree");
    if (
      ["tree_attribute_overrides", "attr_override", "variant_override", "wg_override"].includes(
        kind,
      )
    )
      return source("tree", "tree");
    if ((kind === "linked_support" || kind === "support") && id) return source("supports", id);
    if ((kind === "linked_support_lv" || kind === "sup") && key) return source("supports", key);
    if (["active_buff", "active_buff_q", "buff_support"].includes(kind) && key)
      return source("buffs", key);
    return source("other", instance);
  }
  for (const { instance_id, domain, provenance } of build.packets ?? []) {
    const owner = provenance?.reflection?.[0] ?? instance_id;
    const s = domain?.slot === "jewel" ? source("jewels", instance_id) : locate(owner);
    byInstance.set(instance_id, s);
    s.patches.push({ op: "remove_packet", instance_id });
  }
  for (const [instance_id, slots] of Object.entries(report.source_stats ?? {})) {
    const s = locate(instance_id);
    byInstance.set(instance_id, s);
    for (const { stat_id, value } of slots) s.stats.push({ instance_id, stat_id, value });
  }
  for (const u of coverageEntries(report.coverage_gate)) {
    const s = locate(u.instance_id);
    byInstance.set(u.instance_id, s);
    const match = s.stats.find(
      (x) => !x.reason && x.instance_id === u.instance_id && x.stat_id === u.stat_id && x.value === u.value,
    );
    if (match) Object.assign(match, u);
    else s.stats.push(u);
  }
  for (const instance_id of report.coverage_gate.ambiguous) {
    const s = locate(instance_id);
    byInstance.set(instance_id, s);
    s.ambiguous.push(instance_id);
  }
  return { sources: [...sources.values()], byInstance };
}

export const ATTR_METRICS = [...PRIMARY_METRICS, "minion_dps"] as const;

export interface AblationResult {
  complete: boolean;
  addedUnsupported: number;
  deltas: Partial<Record<MetricId, number>>;
}

export async function ablate(
  sources: Source[],
  report: EvalReport,
  evalBatch: Context["evalBatch"],
  signal: AbortSignal,
) {
  const metrics = ATTR_METRICS.filter((m) => report.metrics[m] !== undefined);
  const probes = sources.filter((s) => s.patches.length);
  const results = new Map<Source, AblationResult>();
  signal.throwIfAborted();
  if (!probes.length || !metrics.length) return results;
  const batch = await evalBatch(probes.map((s) => s.patches), metrics, signal);
  signal.throwIfAborted();
  if (!batch) return null;
  const unavailable = new Set(batch.unavailable_indices);
  if (batch.complete.length !== probes.length ||
      batch.values.length !== probes.length * batch.metric_ids.length ||
      !batch.values.every(Number.isFinite) ||
      [...unavailable].some((i) => !Number.isInteger(i) || i < 0 || i >= batch.values.length) ||
      metrics.some((m) => !batch.metric_ids.includes(m))) {
    return null;
  }
  probes.forEach((source, i) => {
    const deltas: Partial<Record<MetricId, number>> = {};
    for (const m of metrics) {
      const base = report.metrics[m];
      const index = i * batch.metric_ids.length + batch.metric_ids.indexOf(m);
      if (base !== undefined && !unavailable.has(index)) deltas[m] = batch.values[index] - base;
    }
    results.set(source, {
      complete: report.complete && batch.complete[i],
      addedUnsupported: batch.added_unsupported_counts?.[i] ?? 0,
      deltas,
    });
  });
  return results;
}
