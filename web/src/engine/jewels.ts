import type { ParsedItemMeta } from "./pobXmlMeta";
import { cloneBuildSpec } from "./presets";
import type { SourcePacket, UnsupportedEntry } from "./types";
import type { BuildStageEntry } from "./workspaceStore";

export function swapJewels(stage: BuildStageEntry, from: number, to: number) {
  const ids = { ...stage.jewelSocketItemIds };
  if (from === to || !ids[from]) return stage;
  const old = ids[to];
  ids[to] = ids[from];
  if (old) ids[from] = old;
  else delete ids[from];

  const build = cloneBuildSpec(stage.build);
  for (const rows of [build.socketed_jewels, build.socketed_jewel_anoints, build.radius_jewel_grants]) {
    for (const row of rows ?? []) {
      if (row[0] === from) row[0] = to;
      else if (row[0] === to) row[0] = from;
    }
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
  const packets = build.socketed_jewels?.find(([id]) => id === node)?.[1] ?? [];
  const anoints = build.socketed_jewel_anoints?.find(([id]) => id === node)?.[1] ?? [];
  const grants = (build.radius_jewel_grants ?? []).filter(([id]) => id === node).map(([, ...grant]) => grant);
  const belongs = ({ instance_id: key }: UnsupportedEntry) =>
    packets.some((p) => p.instance_id === key) ||
    (previous && key.startsWith(`import_item_${previous}_`));
  const unsupported = build.import_unsupported?.filter(belongs) ?? [];
  if (unsupported.length) build.import_unsupported = build.import_unsupported!.filter((row) => !belongs(row));
  build.socketed_jewels = (build.socketed_jewels ?? []).filter(([id]) => id !== node);
  if (anoints.length) build.socketed_jewel_anoints = build.socketed_jewel_anoints!.filter(([id]) => id !== node);
  if (grants.length) build.radius_jewel_grants = build.radius_jewel_grants!.filter(([id]) => id !== node);

  // A clipboard decode cannot recreate radius grants or anoints from the original build.
  const vaultItems = (stage.vaultItems ?? []).map((entry) => {
    if (entry.id === previous && (packets.length || anoints.length || grants.length || unsupported.length)) {
      return { ...entry, storedJewel: { packets, anoints, grants, unsupported } };
    }
    return entry.id === item?.id ? { ...entry, storedJewel: undefined } : entry;
  });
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
      build.socketed_jewels.push([node, saved.packets]);
      if (saved.anoints.length) (build.socketed_jewel_anoints ??= []).push([node, saved.anoints]);
      for (const grant of saved.grants) (build.radius_jewel_grants ??= []).push([node, ...grant]);
      if (saved.unsupported.length) (build.import_unsupported ??= []).push(...saved.unsupported);
    }
  } else delete ids[node];
  return { ...stage, build, jewelSocketItemIds: ids, vaultItems };
}
