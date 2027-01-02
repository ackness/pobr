import { parseJewelText } from "./equipment";
import type { ParsedItemMeta } from "./pobXmlMeta";
import { clearJewelPairs, cloneBuildSpec } from "./presets";
import type { BuildSpec, EvalReport, SourcePacket, UnsupportedEntry } from "./types";
import { createEntryId, type BuildStageEntry } from "./workspaceStore";

export function allocateJewelPath(build: BuildSpec, nodes?: readonly number[] | null): BuildSpec {
  if (!nodes?.length) return build;
  const allocated = new Set(build.allocated_passives);
  const count = allocated.size;
  for (const id of nodes) allocated.add(id);
  return allocated.size === count ? build : { ...build, allocated_passives: [...allocated] };
}

function copySocketPayload(build: BuildSpec, from: number, to: number): BuildSpec {
  const next = cloneBuildSpec(build);
  const packets = next.socketed_jewels?.find(([id]) => id === from)?.[1];
  const anoints = next.socketed_jewel_anoints?.find(([id]) => id === from)?.[1];
  const grants = (next.radius_jewel_grants ?? []).filter(([id]) => id === from).map(([, ...grant]) => grant);
  const uniqueRadius = next.unique_radius_jewel_sockets?.includes(from) ?? false;
  next.socketed_jewels = (next.socketed_jewels ?? []).filter(([id]) => id !== to);
  if (packets?.length) next.socketed_jewels.push([to, packets]);
  if (next.socketed_jewel_anoints || anoints?.length) {
    next.socketed_jewel_anoints = (next.socketed_jewel_anoints ?? []).filter(([id]) => id !== to);
    if (anoints?.length) next.socketed_jewel_anoints.push([to, anoints]);
  }
  if (next.radius_jewel_grants || grants.length) {
    next.radius_jewel_grants = (next.radius_jewel_grants ?? []).filter(([id]) => id !== to);
    for (const grant of grants) next.radius_jewel_grants.push([to, ...grant]);
  }
  if (next.unique_radius_jewel_sockets || uniqueRadius) {
    next.unique_radius_jewel_sockets = (next.unique_radius_jewel_sockets ?? []).filter((id) => id !== to);
    if (uniqueRadius) next.unique_radius_jewel_sockets.push(to);
  }
  return allocateJewelPath(next, [to]);
}

export function equipPlacementProbe(
  stage: BuildStageEntry,
  node: number,
  item?: ParsedItemMeta,
  packet?: SourcePacket,
  omitted = 0,
): Array<[BuildSpec, number]> {
  const next = replaceJewel(stage, node, item, packet, omitted);
  return [[allocateJewelPath(next.build, [node]), node]];
}

export function swapPlacementProbes(build: BuildSpec, from: number, to: number): Array<[BuildSpec, number]> {
  const probes: Array<[BuildSpec, number]> = [[copySocketPayload(build, from, to), to]];
  const toOccupied =
    (build.socketed_jewels?.some(([id, pkts]) => id === to && pkts.length > 0) ?? false) ||
    (build.socketed_jewel_anoints?.some(([id, nodes]) => id === to && nodes.length > 0) ?? false) ||
    (build.radius_jewel_grants?.some(([id]) => id === to) ?? false) ||
    (build.unique_radius_jewel_sockets?.includes(to) ?? false);
  if (toOccupied) probes.push([copySocketPayload(build, to, from), from]);
  return probes;
}

export function hasInvalidSinisterJewel(report: EvalReport, sockets: readonly number[]): boolean {
  const ids = new Set(
    sockets.flatMap((id) => [`socket_jewel:${id}`, `socket_jewel_anoint:${id}`, `radius_jewel:${id}`]),
  );
  return report.coverage_gate.unsupported.some(
    (u) => u.reason === "invalid_sinister_jewel" && ids.has(u.instance_id),
  );
}

export function swapJewels(stage: BuildStageEntry, from: number, to: number) {
  if (from === to) return stage;
  const ids = { ...stage.jewelSocketItemIds };
  const hasFromPayload =
    Boolean(ids[from]) ||
    Boolean(stage.build.socketed_jewels?.some(([id]) => id === from)) ||
    Boolean(stage.build.socketed_jewel_anoints?.some(([id]) => id === from)) ||
    Boolean(stage.build.radius_jewel_grants?.some(([id]) => id === from));
  if (!hasFromPayload) return stage;
  const fromId = ids[from];
  const toId = ids[to];
  if (fromId) ids[to] = fromId;
  else delete ids[to];
  if (toId) ids[from] = toId;
  else delete ids[from];

  const build = cloneBuildSpec(stage.build);
  for (const rows of [build.socketed_jewels, build.socketed_jewel_anoints, build.radius_jewel_grants]) {
    for (const row of rows ?? []) {
      if (row[0] === from) row[0] = to;
      else if (row[0] === to) row[0] = from;
    }
  }
  if (build.unique_radius_jewel_sockets?.length) {
    build.unique_radius_jewel_sockets = [...new Set(
      build.unique_radius_jewel_sockets.map((id) => (id === from ? to : id === to ? from : id)),
    )];
  }
  return { ...stage, build, jewelSocketItemIds: ids };
}

export function replaceJewel(
  stage: BuildStageEntry, node: number, item?: ParsedItemMeta, packet?: SourcePacket, omitted = 0,
): BuildStageEntry {
  const ids = { ...stage.jewelSocketItemIds };
  const previous = ids[node];
  if (item && (Object.values(ids).includes(item.id) || (!packet && !item.storedJewel))) return stage;
  const build = cloneBuildSpec(stage.build);
  const socket = build.socketed_jewels?.find(([id]) => id === node);
  if (socket || item) clearJewelPairs(build);
  const packets = socket?.[1] ?? [];
  const anoints = build.socketed_jewel_anoints?.find(([id]) => id === node)?.[1] ?? [];
  const grants = (build.radius_jewel_grants ?? []).filter(([id]) => id === node).map(([, ...grant]) => grant);
  const uniqueRadius = build.unique_radius_jewel_sockets?.includes(node) ?? false;
  const prevItem = previous ? stage.vaultItems?.find((entry) => entry.id === previous) : undefined;
  const packetPrefixes = packets
    .map((p) => p.instance_id.match(/^(wg_tree_jewel:\d+):(?:local|global|meta)$/)?.[1])
    .filter((prefix): prefix is string => Boolean(prefix));
  const belongs = ({ instance_id: key }: UnsupportedEntry) =>
    packets.some((p) => p.instance_id === key) ||
    (previous !== undefined && key.startsWith(`import_item_${previous}_`)) ||
    (prevItem?.diagnosticPrefix !== undefined && key.startsWith(prevItem.diagnosticPrefix)) ||
    packetPrefixes.some((prefix) => key.startsWith(`${prefix}:`));
  const unsupported = build.import_unsupported?.filter(belongs) ?? [];
  if (unsupported.length) build.import_unsupported = build.import_unsupported!.filter((row) => !belongs(row));
  build.socketed_jewels = (build.socketed_jewels ?? []).filter(([id]) => id !== node);
  if (anoints.length) build.socketed_jewel_anoints = build.socketed_jewel_anoints!.filter(([id]) => id !== node);
  if (grants.length) build.radius_jewel_grants = build.radius_jewel_grants!.filter(([id]) => id !== node);
  if (uniqueRadius) {
    build.unique_radius_jewel_sockets = build.unique_radius_jewel_sockets!.filter((id) => id !== node);
  }

  // A clipboard decode cannot recreate radius grants, anoints, or import diagnostics.
  const hasPayload = packets.length > 0 || anoints.length > 0 || grants.length > 0 || unsupported.length > 0;
  const storedPayload = {
    packets,
    anoints,
    grants,
    unsupported,
    ...(uniqueRadius ? { uniqueRadius: true } : {}),
  };
  let stored = false;
  const vaultItems = (stage.vaultItems ?? []).map((entry) => {
    if (entry.id === previous && hasPayload) {
      stored = true;
      return { ...entry, storedJewel: storedPayload };
    }
    return entry.id === item?.id ? { ...entry, storedJewel: undefined } : entry;
  });
  if (hasPayload && !stored) {
    const raw = packets.find((p) => p.provenance?.raw_text)?.provenance?.raw_text;
    const id = createEntryId("jwl");
    const detached: ParsedItemMeta = raw
      ? parseJewelText(id, raw)
      : {
          id,
          rarity: uniqueRadius ? "UNIQUE" : "RARE",
          title: `Jewel #${node}`,
          baseName: "Jewel",
          runeCount: 0,
          corrupted: false,
          desecrated: false,
          fractured: false,
          implicits: [],
          explicits: [],
          rawText: "",
        };
    if (packetPrefixes[0]) detached.diagnosticPrefix = `${packetPrefixes[0]}:`;
    detached.storedJewel = storedPayload;
    vaultItems.unshift(detached);
  }
  if (item) {
    ids[node] = item.id;
    if (!vaultItems.some((entry) => entry.id === item.id)) vaultItems.unshift(item);
    if (packet) {
      build.socketed_jewels.push([node, [packet]]);
      if (omitted) (build.import_unsupported ??= []).push({
        instance_id: packet.instance_id, stat_id: "item_lines", value: omitted, reason: "unresolved_item_lines",
      });
    } else if (item.storedJewel) {
      const saved = item.storedJewel;
      if (saved.packets.length) build.socketed_jewels.push([node, saved.packets]);
      if (saved.anoints.length) (build.socketed_jewel_anoints ??= []).push([node, saved.anoints]);
      for (const grant of saved.grants) (build.radius_jewel_grants ??= []).push([node, ...grant]);
      if (saved.grants.length > 0 && (saved.uniqueRadius ?? item.rarity === "UNIQUE")) {
        (build.unique_radius_jewel_sockets ??= []).push(node);
      }
      if (saved.unsupported.length) (build.import_unsupported ??= []).push(...saved.unsupported);
    }
  } else delete ids[node];
  return { ...stage, build, jewelSocketItemIds: ids, vaultItems };
}
