import type { CatalogIndex } from "../../engine/catalog";
import { findItemBase, parseJewelText, resolveEquipmentLines } from "../../engine/equipment";
import { RADIUS_GRANT_PREFIX } from "../../engine/format";
import { hasInvalidSinisterJewel, replaceJewel, swapJewels } from "../../engine/jewels";
import type { JewelSocketMatch } from "../../engine/jewelRadius";
import { detectModLocale, type ParsedItemMeta } from "../../engine/pobXmlMeta";
import { cloneBuildSpec } from "../../engine/presets";
import type {
  BuildSpec,
  EngineAdapter,
  EvalReport,
  LineDecode,
  MetricId,
  SlotKind,
  SourcePacket,
} from "../../engine/types";
import { createEntryId, type BuildStageEntry } from "../../engine/workspaceStore";
import type { Locale } from "../../i18n/types";

export interface EvaluatedSocket {
  delta: number;
  pct: number;
  perPoint: number | null;
  complete: boolean;
  illegal: boolean;
}

export interface DecodedPasteJewel {
  parsed: ParsedItemMeta;
  packet: SourcePacket;
  grants: Array<[number, boolean, string, number]>;
  resolved: number;
  omitted: number;
}

export function jewelPacket(
  item: ParsedItemMeta,
  base: ReturnType<typeof findItemBase>,
  slots: SourcePacket["slots"],
  locale: Locale,
  socket: number,
): SourcePacket {
  return {
    instance_id: `ui_jewel:${item.id}`,
    domain: { kind: "clipboard", slot: "jewel", locale },
    slots,
    provenance: {
      entity_id: base?.id ?? (item.title || `jewel_${socket}`),
      origin: "authored",
      unique: item.rarity === "NORMAL" && !base ? undefined : item.rarity === "UNIQUE",
      unique_name: item.rarity === "UNIQUE" ? item.title : undefined,
      raw_text: item.rawText.trim(),
    },
  };
}

type DecodeFn = (
  text: string,
  locale: Locale,
  slot: SlotKind,
  signal?: AbortSignal,
) => Promise<LineDecode[]>;

export async function decodeRadiusJewelPaste(
  raw: string,
  targetSocket: number,
  radius: number,
  locale: Locale,
  catalog: CatalogIndex | null,
  localeNames: Parameters<typeof findItemBase>[2],
  decodeItemText: DecodeFn,
  signal?: AbortSignal,
): Promise<DecodedPasteJewel> {
  const parsed = parseJewelText(createEntryId("jwl"), raw);
  const allLines = [...parsed.implicits, ...parsed.explicits];
  const normalLines: string[] = [];
  const radiusLines: Array<{ notable: boolean; rest: string }> = [];
  for (const line of allLines) {
    const m = RADIUS_GRANT_PREFIX.exec(line.trim());
    if (m) {
      radiusLines.push({ notable: /notable|核心/i.test(m[0]), rest: line.trim().slice(m[0].length) });
    } else {
      normalLines.push(line);
    }
  }
  const text = normalLines.join("\n");
  const language = detectModLocale(allLines.join("\n"), locale);
  const decoded = text.trim() ? await decodeItemText(text, language, "jewel", signal) : [];
  const normalParsed: ParsedItemMeta = { ...parsed, implicits: [], explicits: normalLines };
  const normalRes = resolveEquipmentLines(normalParsed, decoded);
  const grants: Array<[number, boolean, string, number]> = [];
  const slots = [];
  for (const slot of normalRes.slots) {
    if (slot.stat_id === "local_jewel_display_radius_change") continue;
    if (radius > 0 && slot.stat_id === "local_jewel_notable_passive_in_radius_effect_+%") {
      grants.push([radius, true, slot.stat_id, slot.value]);
      continue;
    }
    if (radius > 0 && slot.stat_id === "local_jewel_small_passive_in_radius_effect_+%") {
      grants.push([radius, false, slot.stat_id, slot.value]);
      continue;
    }
    slots.push(slot);
  }
  let resolved = normalRes.resolved;
  let omitted = normalRes.omitted;
  if (radius > 0) {
    for (const entry of radiusLines) {
      const res = await decodeItemText(entry.rest, language, "jewel", signal);
      let lineResolved = false;
      for (const row of res) {
        if (row.status !== "resolved" || !row.slots.length) continue;
        lineResolved = true;
        for (const slot of row.slots) grants.push([radius, entry.notable, slot.stat_id, slot.value]);
      }
      if (lineResolved) resolved += 1;
      else omitted += 1;
    }
  } else {
    omitted += radiusLines.length;
  }
  const base = findItemBase(parsed, catalog, localeNames);
  const packet = jewelPacket(parsed, base, slots, language, targetSocket);
  return { parsed, packet, grants, resolved, omitted };
}

export function toEquippableJewel(decoded: DecodedPasteJewel): {
  item: ParsedItemMeta;
  packet?: SourcePacket;
  omitted: number;
} {
  if (decoded.grants.length === 0) {
    return { item: decoded.parsed, packet: decoded.packet, omitted: decoded.omitted };
  }
  const unsupported = decoded.omitted
    ? [{
        instance_id: decoded.packet.instance_id,
        stat_id: "item_lines",
        value: decoded.omitted,
        reason: "unresolved_item_lines",
      }]
    : [];
  const item: ParsedItemMeta = {
    ...decoded.parsed,
    ...(unsupported.length ? { diagnosticPrefix: decoded.packet.instance_id } : {}),
    storedJewel: {
      // Keep 0-slot packets (e.g. radius-only uniques) so core `jewel_limits` sees provenance.
      packets: [decoded.packet],
      anoints: [],
      grants: decoded.grants,
      unsupported,
      ...(decoded.parsed.rarity === "UNIQUE" ? { uniqueRadius: true } : {}),
    },
  };
  return { item, packet: undefined, omitted: 0 };
}

export function isJewelVaultItem(
  item: ParsedItemMeta,
  catalog: CatalogIndex | null,
  localeNames: Parameters<typeof findItemBase>[2],
): boolean {
  const base = findItemBase(item, catalog, localeNames);
  if (base) return base.slot_group === "jewel";
  return /jewel|ruby|emerald|sapphire|diamond|珠宝|珠寶|红玉|翡翠|蓝玉|宝钻|紅寶石|綠寶石|藍寶石|鑽石/i.test(
    `${item.baseName} ${item.title} ${item.rawText}`,
  );
}

export function listVaultJewels(
  vaultItems: readonly ParsedItemMeta[],
  jewelSocketItemIds: Record<number, string>,
  catalog: CatalogIndex | null,
  localeNames: Parameters<typeof findItemBase>[2],
): Array<{ item: ParsedItemMeta; source?: number }> {
  const equipped = new Map(
    Object.entries(jewelSocketItemIds).map(([sock, id]) => [id, Number(sock)]),
  );
  return vaultItems.flatMap((item) => {
    const source = equipped.get(item.id);
    if (item.assignedSlot) return [];
    if (source == null && !item.storedJewel && !isJewelVaultItem(item, catalog, localeNames)) {
      return [];
    }
    return [{ item, source }];
  });
}

export function buildCandidateSpec(
  baseBuild: BuildSpec,
  vaultItems: readonly ParsedItemMeta[],
  jewelSocketItemIds: Record<number, string>,
  target: number,
  path: readonly number[] | null,
  sourceSocketId?: number,
  sourceItem?: ParsedItemMeta,
  decodedPaste?: DecodedPasteJewel | null,
): BuildSpec | null {
  const stage: BuildStageEntry = {
    id: "probe",
    name: "probe",
    updatedAt: 0,
    build: cloneBuildSpec(baseBuild),
    vaultItems: [...vaultItems],
    jewelSocketItemIds: { ...jewelSocketItemIds },
  };
  let nextSpec: BuildSpec;
  if (sourceSocketId != null) {
    nextSpec = swapJewels(stage, sourceSocketId, target).build;
  } else if (sourceItem?.storedJewel) {
    nextSpec = replaceJewel(stage, target, sourceItem).build;
  } else if (decodedPaste) {
    nextSpec = replaceJewel(stage, target, decodedPaste.parsed, decodedPaste.packet, decodedPaste.omitted).build;
    if (decodedPaste.grants.length > 0) {
      nextSpec.radius_jewel_grants = [
        ...(nextSpec.radius_jewel_grants ?? []).filter(([id]) => id !== target),
        ...decodedPaste.grants.map((g): [number, number, boolean, string, number] => [target, ...g]),
      ];
      if (decodedPaste.parsed.rarity === "UNIQUE") {
        nextSpec.unique_radius_jewel_sockets = [
          ...(nextSpec.unique_radius_jewel_sockets ?? []).filter((id) => id !== target),
          target,
        ];
      }
    }
  } else {
    return null;
  }

  if (path?.length) {
    const allocated = new Set(nextSpec.allocated_passives ?? []);
    for (const id of path) allocated.add(id);
    nextSpec = { ...nextSpec, allocated_passives: [...allocated] };
  }
  return nextSpec;
}

export async function evaluateSocketPlacements(params: {
  adapter: EngineAdapter;
  build: BuildSpec;
  evalReport: EvalReport;
  metric: MetricId;
  matches: readonly JewelSocketMatch[];
  vaultItems: readonly ParsedItemMeta[];
  jewelSocketItemIds: Record<number, string>;
  sourceSocketId?: number;
  sourceItem?: ParsedItemMeta;
  decodedPaste?: DecodedPasteJewel | null;
  signal: AbortSignal;
}): Promise<Map<number, EvaluatedSocket>> {
  const {
    adapter, build, evalReport, metric, matches,
    vaultItems, jewelSocketItemIds, sourceSocketId, sourceItem, decodedPaste, signal,
  } = params;
  const base = evalReport.metrics[metric]!;
  const results = new Map<number, EvaluatedSocket>();

  for (const match of matches) {
    if (signal.aborted) break;
    const target = match.socket.id;
    if (sourceSocketId != null && target === sourceSocketId) {
      results.set(target, { delta: 0, pct: 0, perPoint: null, complete: evalReport.complete, illegal: false });
      continue;
    }
    const nextSpec = buildCandidateSpec(
      build, vaultItems, jewelSocketItemIds, target, match.path,
      sourceSocketId, sourceItem, decodedPaste,
    );
    if (!nextSpec) continue;
    const report = await adapter.eval(nextSpec, [metric], signal);
    if (signal.aborted) break;
    const illegal = hasInvalidSinisterJewel(
      report,
      sourceSocketId != null ? [target, sourceSocketId] : [target],
    );
    const after = report.metrics[metric] ?? base;
    const delta = after - base;
    const pct = Math.abs(base) > 1e-6 ? (delta / Math.abs(base)) * 100 : 0;
    const perPoint = match.pointCost && match.pointCost > 0 ? delta / match.pointCost : null;
    results.set(target, { delta, pct, perPoint, complete: report.complete, illegal });
  }
  return results;
}
