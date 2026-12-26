import type { Locale } from "../i18n/types";
import { type CatalogIndex } from "./catalog";
import { detectModLocale, type WeaponSetHandSlots } from "./pobXmlMeta";
import {
  assignBasesToPaperSlots,
  clearPaperSlotBase,
  cloneBuildSpec,
  engineSlotForBase,
  matchesSlotPacket,
  setPaperSlotBase,
  setPaperSlotPacket,
  type PaperSlotId,
} from "./presets";
import { type EngineAdapter, type SlotKind, type SourcePacket, type SourceSlot } from "./types";
import { type BuildStageEntry } from "./workspaceStore";
import type { UpdateStage } from "./useWorkspace";

export async function switchWeapons(
  stage: BuildStageEntry,
  targetSet: 1 | 2 | 3,
  catalog: CatalogIndex | null,
  localizeBase: (id: string) => string,
  locale: Locale,
  decodeItemText: NonNullable<EngineAdapter["decodeItemText"]>,
  updateStage: UpdateStage,
) {
  const prevSet: 1 | 2 | 3 = stage.activeWeaponSet ?? 1;
  if (prevSet === targetSet) return;

  const wsSlots: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] = [
    { ...(stage.weaponSetSlotIds?.[0] ?? {}) },
    { ...(stage.weaponSetSlotIds?.[1] ?? {}) },
    { ...(stage.weaponSetSlotIds?.[2] ?? {}) },
  ];
  // Losslessly stash outgoing weapon1/weapon2 exact bases, armour overrides & packets so I -> II -> I is bit-exact!
  const assignedNow = assignBasesToPaperSlots(stage.build.equipped_bases, catalog?.baseById);
  const collectHandPackets = (
    hand: "weapon1" | "weapon2",
    itemId: string | undefined,
  ): SourcePacket[] =>
    (stage.build.packets ?? [])
      .filter((p) => matchesSlotPacket(p.instance_id, hand, itemId))
      .map((p) => structuredClone(p));
  const findArmourOverride = (
    binding: { slot: SlotKind; baseId: string } | undefined,
  ): [SlotKind, string, [number, number, number, number]] | undefined => {
    if (!binding) return undefined;
    const hit = stage.build.item_armour_overrides?.find(
      ([s, oid]) => s === binding.slot && oid === binding.baseId,
    );
    return structuredClone(hit);
  };

  const outW1 = stage.slotItemIds?.weapon1 ?? wsSlots[prevSet - 1]?.weapon1;
  const outW2 = stage.slotItemIds?.weapon2 ?? wsSlots[prevSet - 1]?.weapon2;
  const b1 = assignedNow.get("weapon1");
  const b2 = assignedNow.get("weapon2");
  wsSlots[prevSet - 1] = {
    weapon1: outW1,
    weapon2: outW2,
    w1Base: b1 ? [b1.slot, b1.baseId] : undefined,
    w2Base: b2 ? [b2.slot, b2.baseId] : undefined,
    w1Quality: stage.build.weapon_quality?.[0] ?? 0,
    w2Quality: stage.build.weapon_quality?.[1] ?? 0,
    w1ArmourOverride: findArmourOverride(b1),
    w2ArmourOverride: findArmourOverride(b2),
    w1Packets: collectHandPackets("weapon1", outW1),
    w2Packets: collectHandPackets("weapon2", outW2),
    unsupported: stage.build.import_unsupported?.filter(({ instance_id }) =>
      matchesSlotPacket(instance_id, "weapon1", outW1) || matchesSlotPacket(instance_id, "weapon2", outW2),
    ),
  };
  const incoming = wsSlots[targetSet - 1] ?? {};
  const vaultById = new Map((stage.vaultItems ?? []).map((v) => [v.id, v]));

  const normalizeLineForDecode = (line: string) =>
    line
      .replace(/^\{[^}]+\}\s*/g, "")
      .replace(
        /\(\s*([+-]?\d+(?:\.\d+)?)\s*-\s*([+-]?\d+(?:\.\d+)?)\s*\)/g,
        (_, a: string, b: string) =>
          String(Math.round(((Number(a) + Number(b)) / 2) * 10) / 10),
      )
      .trim();

  const parseHeaderDefences = (
    props: ReadonlyArray<{ label: string; value: string }>,
  ): [number, number, number, number] | null => {
    const def: [number, number, number, number] = [0, 0, 0, 0];
    for (const p of props) {
      const n = Number.parseFloat(p.value.replace(/[^\d.]/g, ""));
      if (!Number.isFinite(n) || n <= 0) continue;
      const k = p.label.toLowerCase();
      if (k === "armour" || k === "护甲" || k === "護甲") def[0] = n;
      else if (k === "evasion" || k === "evasion rating" || k === "闪避值" || k === "閃避值") {
        def[1] = n;
      } else if (k === "energy shield" || k === "能量护盾" || k === "能量護盾") {
        def[2] = n;
      } else if (
        k === "block chance" ||
        k === "chance to block" ||
        k === "格挡几率" ||
        k === "格擋機率"
      ) {
        def[3] = n;
      }
    }
    return def.some((v) => v > 0) ? def : null;
  };

  const resolveHand = async (
    hand: "weapon1" | "weapon2",
    itemId: string | undefined,
    stashedBase: [SlotKind, string] | undefined,
    stashedQuality: number | undefined,
    stashedArmourOverride: [SlotKind, string, [number, number, number, number]] | undefined,
    stashedPackets: SourcePacket[] | undefined,
  ): Promise<{
    itemId?: string;
    slot?: SlotKind;
    baseId: string | null;
    quality: number;
    armourOverride?: [SlotKind, string, [number, number, number, number]];
    rawText?: string;
    packets: SourcePacket[];
    omitted?: number;
  }> => {
    if (!itemId && !stashedBase) return { baseId: null, quality: 0, packets: [] };
    const item = itemId ? vaultById.get(itemId) : undefined;
    if (stashedBase || stashedPackets) {
      return {
        itemId,
        slot: stashedBase?.[0],
        baseId: stashedBase?.[1] ?? null,
        quality: stashedQuality ?? item?.quality ?? 0,
        armourOverride: structuredClone(stashedArmourOverride),
        rawText: item?.rawText,
        packets: structuredClone(stashedPackets ?? []),
      };
    }
    if (!item) return { baseId: null, quality: 0, packets: [] };
    const low = item.baseName.trim().toLowerCase();
    const baseHit = catalog?.raw.bases.find(
      (b) =>
        !b.id.includes("Gamble") &&
        (b.name.toLowerCase() === low || localizeBase(b.id).toLowerCase() === low),
    );
    const baseId = baseHit?.id ?? null;
    const equipSlot: SlotKind = hand === "weapon1" ? "weapon_main" : "weapon_off";
    const engSlot = baseId ? engineSlotForBase(hand, baseId, catalog?.baseById) : equipSlot;
    const headerDef = parseHeaderDefences(item.properties ?? []);
    const armourOverride: [SlotKind, string, [number, number, number, number]] | undefined =
      baseId && headerDef ? [equipSlot, baseId, headerDef] : undefined;
    const modLines = [...item.implicits, ...item.explicits]
      .map(normalizeLineForDecode)
      .filter((l) => l.length > 0 && !/^(Bonded:|Grants Skill:|Allocates )/i.test(l));
    const modLocale = detectModLocale(modLines.join("\n"), locale);
    let slots: SourceSlot[] = [];
    let omitted = modLines.length;
    if (modLines.length > 0) {
      try {
        const decoded = await decodeItemText(modLines.join("\n"), modLocale, engSlot);
        omitted = Math.max(0, modLines.length - decoded.filter((d) => d.status === "resolved").length);
        slots = decoded.flatMap((d) => (d.status === "resolved" ? d.slots : []));
      } catch {
        // Keep base swap even if optional decoder is unavailable
      }
    }
    return {
      itemId,
      slot: equipSlot,
      baseId,
      quality: item.quality ?? 0,
      armourOverride,
      rawText: item.rawText,
      omitted,
      packets:
        slots.length > 0
          ? [
              {
                instance_id: `ui_slot:${hand}`,
                domain: {
                  kind: "clipboard",
                  slot: engSlot,
                  locale: modLocale,
                },
                slots,
                provenance: {
                  entity_id: baseId ?? item.title,
                  origin: "authored",
                  raw_text: item.rawText,
                },
              },
            ]
          : [],
    };
  };

  const [h1, h2] = await Promise.all([
    resolveHand(
      "weapon1",
      incoming.weapon1,
      incoming.w1Base,
      incoming.w1Quality,
      incoming.w1ArmourOverride,
      incoming.w1Packets,
    ),
    resolveHand(
      "weapon2",
      incoming.weapon2,
      incoming.w2Base,
      incoming.w2Quality,
      incoming.w2ArmourOverride,
      incoming.w2Packets,
    ),
  ]);

  updateStage((cur) => {
    let nextBuild = cloneBuildSpec(cur.build);
    const nextSlotIds = { ...(cur.slotItemIds ?? {}) };
    const nextSlotTexts = { ...(cur.slotItemTexts ?? {}) };

    for (const [hand, res] of [["weapon1", h1] as const, ["weapon2", h2] as const]) {
      const prevId = cur.slotItemIds?.[hand];

      nextBuild = res.baseId
        ? setPaperSlotBase(nextBuild, hand, res.baseId, catalog?.baseById, res.slot)
        : clearPaperSlotBase(nextBuild, hand, catalog?.baseById, prevId);
      if (res.armourOverride) {
        const [os, oid, odef] = res.armourOverride;
        nextBuild.item_armour_overrides = [
          ...(nextBuild.item_armour_overrides ?? []).filter(
            ([s, id]) => !(s === os && id === oid),
          ),
          [os, oid, [...odef] as [number, number, number, number]],
        ];
      }
      // Strip outgoing packets for this hand and restore all incoming packets losslessly!
      nextBuild = setPaperSlotPacket(nextBuild, hand, null, prevId);
      if (res.packets.length > 0) {
        nextBuild.packets = [...(nextBuild.packets ?? []), ...res.packets];
      }
      if (res.omitted) {
        (nextBuild.import_unsupported ??= []).push({
          instance_id: `ui_slot:${hand}`,
          stat_id: "item_lines",
          value: res.omitted,
          reason: "unresolved_item_lines",
        });
      }
      if (res.itemId) nextSlotIds[hand] = res.itemId;
      else delete nextSlotIds[hand];
      if (res.rawText) nextSlotTexts[hand] = res.rawText;
      else delete nextSlotTexts[hand];
    }
    if (incoming.unsupported?.length) {
      (nextBuild.import_unsupported ??= []).push(...incoming.unsupported);
    }
    nextBuild.weapon_quality = [h1.quality, h2.quality];
    if (cur.weaponSetNodes?.some((nodes) => nodes.length)) {
      const exclusive = new Set(cur.weaponSetNodes.flat());
      nextBuild.allocated_passives = [
        ...(nextBuild.allocated_passives ?? []).filter((id) => !exclusive.has(id)),
        ...cur.weaponSetNodes[targetSet - 1],
      ];
    }

    const sc = { ...(nextBuild.scenario ?? {}) };
    const conds: NonNullable<typeof sc.conditions> = (sc.conditions ?? []).filter(
      (c) => c !== "weapon_set_one" && c !== "weapon_set_two",
    );
    if (targetSet === 1) conds.push("weapon_set_one");
    else if (targetSet === 2) conds.push("weapon_set_two");
    sc.conditions = conds;
    nextBuild.scenario = sc;

    const nextVault = (cur.vaultItems ?? []).map((v) => {
      if (v.id === h1.itemId) return { ...v, assignedSlot: "weapon1" as PaperSlotId };
      if (v.id === h2.itemId) return { ...v, assignedSlot: "weapon2" as PaperSlotId };
      if (v.assignedSlot === "weapon1" || v.assignedSlot === "weapon2") {
        return { ...v, assignedSlot: undefined };
      }
      return v;
    });

    return {
      ...cur,
      activeWeaponSet: targetSet,
      weaponSetSlotIds: wsSlots,
      slotItemIds: nextSlotIds,
      slotItemTexts: nextSlotTexts,
      vaultItems: nextVault,
      build: nextBuild,
    };
  });
}
