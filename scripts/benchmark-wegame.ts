// Diagnostic XML projection only. Never feed projected stats back into the native WeGame run.
import { readFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { equippedItems } from "../web/src/engine/buildExchange";
import { buildCatalogIndex } from "../web/src/engine/catalog";
import { findItemBase } from "../web/src/engine/equipment";
import { serializeItemRawText } from "../web/src/engine/pobXmlMeta";
import { matchesSlotPacket } from "../web/src/engine/presets";
import { formatStatPairs, indexStatDescriptions } from "../web/src/engine/statDescriptions";
import type { ImportedBuild } from "../web/src/engine/types";
import { parseWeGameMetadata, type WeGameBundle } from "../web/src/engine/wegameMeta";

function load(name: string) {
  return JSON.parse(readFileSync(new URL(`../web/public/data/${name}.json`, import.meta.url), "utf8"));
}

const catalog = buildCatalogIndex(load("ui-catalog"));
const names = load("locale-zh-CN").base_items;
const english = load("locale-en");
const descriptions = indexStatDescriptions({ csd: english.csd })!;
const specificGems = load("game-pack").specific_gems;

function project(bundle: WeGameBundle, { build, meta }: ImportedBuild) {
  const view = parseWeGameMetadata(bundle, catalog, meta, build.equipped_bases);
  const items: [string, string][] = [];
  const jewelInputs: Record<string, string> = {};
  let omittedStats = 0;
  let omittedItems = 0;
  const jewels = new Map(build.socketed_jewels);
  const anoints = new Map(build.socketed_jewel_anoints);
  for (const binding of equippedItems({ ...view, activeWeaponSet: meta.activeWeaponSet })) {
    const item = view.items.find((candidate) => candidate.id === binding.id);
    if (!item || (binding.set && binding.set !== meta.activeWeaponSet)) continue;
    const base = findItemBase(item, catalog, (id) => names[id] ?? "");
    if (!base) {
      omittedItems++;
      continue;
    }
    const packets = binding.node !== undefined ? jewels.get(Number(binding.node)) : build.packets?.filter(
      (packet) => binding.paper && matchesSlotPacket(packet.instance_id, binding.paper, item.id),
    );
    const lines: string[] = [];
    const properties: { label: string; value: string }[] = [];
    if (binding.node !== undefined) {
      const node = String(binding.node);
      const allocated = anoints.get(Number(node)) ?? [];
      for (const id of allocated) {
        const passive = catalog.passiveById.get(id);
        if (passive?.name) lines.push(`Allocates ${passive.name}`);
        else {
          omittedStats++;
          jewelInputs[node] = "projection_gap";
        }
      }
      const grants = build.radius_jewel_grants?.filter(([gid]) => gid === Number(node)) ?? [];
      const size = Object.entries(catalog.raw.jewel_radii ?? {}).find(([, [r]]) => r === grants[0]?.[1])?.[0];
      if (size) properties.push({ label: "Radius", value: size });
      for (const [, radius, notable, stat, value] of grants) {
        const [part] = formatStatPairs([descriptions], [[stat, value]]);
        if (!size || radius !== grants[0]![1] || !part?.text) {
          omittedStats++;
          jewelInputs[node] = "projection_gap";
          continue;
        }
        const scope = notable ? "Notable" : "Small";
        const scaling = stat === "local_jewel_notable_passive_in_radius_effect_+%" ||
          stat === "local_jewel_small_passive_in_radius_effect_+%";
        lines.push(scaling ? part.text : `${scope} Passive Skills in Radius also grant ${part.text}`);
      }
      const issues = build.import_unsupported?.filter((u) => u.instance_id.startsWith(`wg_tree_jewel:${node}:`)) ?? [];
      if (issues.some((u) => u.reason === "unmatched_item_line")) jewelInputs[node] = "decode_gap";
      else if (issues.some((u) => u.reason === "ambiguous_item_line")) jewelInputs[node] = "ambiguous";
      else if (!packets?.length && !grants.length && !allocated.length) {
        const mods = item.modLines ?? [];
        const notice = mods.length === 1 && mods[0]!.text.endsWith("范围内的天赋可以在 未连结至天赋树的情况下配置");
        jewelInputs[node] = notice ? "structural" : mods.length ? "projection_gap" : "missing_input";
      }
    }
    for (const packet of packets ?? []) {
      // The native sceptre packet is a displayed total. A formatted modifier would apply it twice.
      if (packet.instance_id.startsWith("wg_spirit:") && base.id.includes("/Sceptres/")) {
        const [slot] = packet.slots;
        if (packet.provenance?.entity_id === base.id && packet.slots.length === 1 &&
            slot?.stat_id === "base_spirit" && Number.isSafeInteger(slot.value) && slot.value >= 0) {
          properties.push({ label: "Spirit", value: String(slot.value) });
        } else omittedStats += packet.slots.length;
        continue;
      }
      const pairs = packet.slots.flatMap(({ stat_id, value }) => {
        if (binding.node !== undefined && stat_id.startsWith("local_historic_jewel_override_")) {
          // A passive reference cannot be rendered as an ordinary numeric modifier.
          omittedStats++;
          jewelInputs[String(binding.node)] ??= "deferred";
          return [];
        }
        return [[stat_id, value] as const];
      });
      for (const part of formatStatPairs([descriptions], pairs)) {
        const selector = part.ids.indexOf("unique_jewel_specific_skill_level_+_skill");
        const level = part.ids.indexOf("unique_jewel_specific_skill_level_+_level");
        if (selector >= 0 && level >= 0 && binding.node !== undefined) {
          const base = specificGems[part.values[selector]!];
          const name = base === "Metadata/Items/Gems/SkillGemSummonSpectre" ? "Summon Spectre" : english.base_items[base];
          const amount = part.values[level]!;
          if (name && !name.includes("{") && Number.isSafeInteger(amount) && amount > 0) {
            lines.push(`+${amount} to Level of all ${name} Skills`);
          } else {
            omittedStats += part.ids.length;
            jewelInputs[String(binding.node)] ??= "projection_gap";
          }
        } else if (part.text) lines.push(part.text);
        else omittedStats += part.ids.length;
      }
    }
    // Preserve the actual title for named items. No inferred rolls, grants or English unique names.
    const named = item.rarity === "RARE" || item.rarity === "UNIQUE";
    const text = serializeItemRawText({
      ...item, title: named ? item.title.replace(/[\r\n]/g, " ") : base.name,
      baseName: base.name, baseTypeId: base.id, requirements: {}, properties, runes: [], grantedSkills: [],
    }, [], lines);
    items.push([binding.slot, text]);
  }
  const active = build.skill_level?.[0];
  return { items, omittedStats, omittedItems, jewelInputs, activeId: active && catalog.skillById.get(active)?.active_id };
}

for await (const line of createInterface({ input: process.stdin })) {
  const { bundle, doc } = JSON.parse(line);
  console.log(JSON.stringify({ ok: true, result: project(bundle, doc) }));
}
