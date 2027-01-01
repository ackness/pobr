import { describe, expect, test } from "bun:test";
import {
  decodeEquipment,
  equipmentEntries,
  equipmentProbe,
  evaluateEquipment,
  findItemBase,
  occupiedSlots,
  parseEquipmentText,
  parseJewelText,
  reconcileItemGrants,
  replacementSlots,
  resolveEquipmentLines,
} from "./equipment";
import {
  assignBasesToPaperSlots,
  createBlankBuild,
  replaceSlotItem,
  type DecodedEquipment,
  type PaperSlotId,
} from "./presets";
import type { SimulationPatch, BuildSpec, SourcePacket } from "./types";
import { uniqueDrafts } from "./uniqueDrafts";
import { parseTradeItems } from "./trade";
import { parseRawItemText, serializeItemRawText } from "./pobXmlMeta";
import { switchWeapons } from "./weaponSets";
import type { UpdateStage } from "./useWorkspace";
import { createBlankStage } from "./workspaceStore";

function whiteItem(baseId: string, quality = 0): DecodedEquipment {
  return { baseId, quality, rawText: "", slots: [], locale: "en" };
}

function packet(instance_id: string): SourcePacket {
  return {
    instance_id,
    domain: { kind: "item", slot: "jewellery" },
    slots: [],
    provenance: { entity_id: "item", origin: "authored" },
  };
}

function equipped(...equipped_bases: NonNullable<BuildSpec["equipped_bases"]>): BuildSpec {
  return { ...createBlankBuild(), equipped_bases };
}

function engine(build = createBlankBuild()) {
  return {
    build,
    catalog: null,
    slotItemIds: { ring2: "wg_eq_2", helmet: "17" },
    slotItemTexts: {},
    evalBatch: async () => null,
    evalSpec: async () => {
      throw new Error("unexpected full evaluation");
    },
  };
}
const ring = "Metadata/Items/Rings/FourRing1";
const ring2 = "Metadata/Items/Rings/FourRing2";
const ironRing = { name: "Iron Ring", id: ring, slot_group: "ring" };
const slots = [{ stat_id: "life", value: 20, is_local: false }];

test("jewel pastes keep every modifier with and without a clipboard header", () => {
  const mods = ["+10 to Strength", "8% increased Attack Speed"];
  const text = mods.join("\n");
  for (const header of ["", "Rarity: RARE\nStone Heart\nRuby\n--------\n", "Rarity: RARE\nStone Heart\nRuby\nImplicits: 0\n"]) {
    const raw = header + text;
    const jewel = parseJewelText("1", raw);
    expect(jewel.title).toBe(header ? "Stone Heart" : "Jewel");
    expect(jewel.explicits).toEqual(mods);
    expect(jewel.rawText).toBe(raw);
  }
});

describe("equipment comparison", () => {
  test("amulet swaps remove the granted copy from previews and saved groups", () => {
    const baseId = "Metadata/Items/Amulets/FourAmuletB1a";
    const skillId = "GhostDancePlayer";
    const catalog = {
      baseById: new Map([[baseId, { id: baseId, slot_group: "amulet", no_reservation_grants: true, granted_skills: [skillId] }]]),
      skillById: new Map([[skillId, { id: skillId, is_buff: true, types: ["Buff", "Persistent"] }]]),
    } as import("./catalog").CatalogIndex;
    const granted = { id: "grant", enabled: true, label: "", slot: "Amulet", source: "Item:1", mainActiveSkill: 1,
      gems: [{ skillId, nameSpec: "", level: 20, quality: 0, statSetIndex: 0, enabled: true, isSupport: false }] };
    const build = equipped(["jewellery", baseId]);
    build.reservation_groups = [granted];
    build.active_buffs = [[skillId, 20]];
    build.skill_level = [skillId, 20];
    const ctx = { ...engine(build), catalog };
    const { spec } = equipmentProbe(ctx, { slot: "amulet" });
    expect(spec.active_buffs).toEqual([]);
    expect(spec.skill_level).toBeNull();
    expect(spec.reservation_groups).toEqual([]);
    expect(build.active_buffs).toEqual([[skillId, 20]]);
    const copy = { ...granted, id: "socket", source: undefined, slot: undefined };
    const stage = { ...ctx, skillGroups: [granted, copy], activeSkillGroupId: "grant" };
    const after = reconcileItemGrants(stage, { ...build, equipped_bases: [] }, "amulet", catalog);
    expect(after.skillGroups).toEqual([copy]);
    expect(after.activeSkillGroupId).toBe("socket");
    expect(after.build.active_buffs).toEqual([[skillId, 20]]);
    expect(after.build.reservation_groups).toEqual([copy]);
  });

  test("a wrapped modifier consumes both lines without covering an unrelated roll", () => {
    const item = parseRawItemText("item", "Rarity: RARE\nName\nIron Ring\nImplicits: 0\nFirst\nSecond\nOther");
    const candidate = { slots, source_lines: 2, stat_ids: ["life"], any_local: false, template: "" };
    const last = { status: "unmatched" as const, raw_line: "Other" };
    const picked = { status: "ambiguous" as const, raw_line: "First\nSecond", candidates: [candidate] };
    expect(resolveEquipmentLines(item, [picked, last]).omitted).toBe(2);
    expect(resolveEquipmentLines(item, [picked, last], { 0: 0 }).omitted).toBe(1);
    expect(resolveEquipmentLines(item, [{ status: "resolved", ...candidate }, last])).toEqual({
      slots, omitted: 1, resolved: 1,
    });
  });

  test("a pasted ring previews both positions and keeps only unresolved lines in coverage", async () => {
    const ctx = {
      ...engine(),
      catalog: { baseById: new Map([[ring, ironRing]]) },
      decodeItemText: async (text: string, locale: string, kind: string) => {
        expect([text, locale, kind]).toEqual(["Life\nUnknown", "en", "jewellery"]);
        return [{ status: "ambiguous", candidates: [{ slots }] }, { status: "unmatched" }];
      },
      evalBatch: async (patches: SimulationPatch[][]) => {
        expect(patches).toHaveLength(3);
        return { metric_ids: ["max_life"], values: [50, 70, 60], complete: [true, true, true] };
      },
    };
    const positions = (selected: PaperSlotId) =>
      replacementSlots(ctx, ironRing, selected).map((s) => s.id);
    expect(positions("weapon1")).toEqual(["ring1", "ring2"]);
    expect(positions("ring2")).toEqual(["ring2", "ring1"]);
    const raw =
      "Item Class: Rings\nRarity: Rare\nName\nIron Ring\n--------\nItem Level: 80\n--------\nLife\nUnknown\n--------\nCorrupted";
    const parsed = parseEquipmentText("paste", raw);
    expect(parsed.baseName).toBe(ironRing.name);
    const decoded = await decodeEquipment(ctx, "ring1", parsed, ring, "en");
    expect(decoded.omitted).toBe(2);
    const item = { ...decoded, ...resolveEquipmentLines(parsed, decoded.lines, { 0: 0 }) };
    expect(() => equipmentProbe(ctx, { slot: "weapon1", item })).toThrow(RangeError);
    const rows = await evaluateEquipment(
      ctx,
      positions("weapon1").map((slot) => ({ slot, item })),
    );
    expect(rows.map(({ after }) => [after.metrics.max_life, after.complete])).toEqual([
      [70, false],
      [60, false],
    ]);
    const { spec } = equipmentProbe(ctx, { slot: "ring2", item });
    expect(spec.packets?.[0]).toMatchObject({ slots, provenance: { raw_text: raw, ring: 2, counts_corrupted_item: true } });
    expect(spec.import_unsupported?.[0]).toMatchObject({ instance_id: "ui_slot:ring2", value: 1 });
    const controller = new AbortController();
    const late = decodeEquipment(ctx, "ring2", parsed, ring, "en", controller.signal);
    controller.abort();
    await expect(late).rejects.toThrow();
  });
  test("sceptre Spirit stays with the weapon, including an explicit zero", async () => {
    const baseId = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre4";
    for (const [label, amounts] of [["Spirit", [157]], ["精魂", [0]], ["Spirit", [115, 150]]] as const) {
      const header = amounts.map((n) => `${label}: ${n}`).join("\n");
      const item = parseEquipmentText("1", `Rarity: NORMAL\nOmen Sceptre\n${header}\nImplicits: 0`);
      const decoded = await decodeEquipment({ ...engine(), async decodeItemText() { return []; } }, "weapon2", item, baseId, "en");
      const equipped = replaceSlotItem(createBlankBuild(), "weapon2", undefined, undefined, decoded);
      expect(equipped.packets?.at(-1)).toMatchObject({
        provenance: { entity_id: baseId, unique: false },
        slots: amounts.map((value) => ({ stat_id: "base_spirit", value, is_local: false })),
      });
      const cleared = replaceSlotItem(equipped, "weapon2", undefined, undefined, whiteItem(baseId));
      expect(cleared.packets).toEqual([]);
    }
  });
  test("replacing a white flask keeps its own quality and rarity and clears the old base", () => {
    const old = "Metadata/Items/Flasks/FourFlaskLife1";
    const baseId = "Metadata/Items/Flasks/FourFlaskLife9";
    const build = equipped(["flask", old]);
    build.flask_quality = { [old]: 10 };
    build.flask_unique = { [old]: true };
    const next = replaceSlotItem(build, "flask1", undefined, undefined, { ...whiteItem(baseId, 20), unique: false });
    expect(next.flask_quality).toEqual({ [baseId]: 20 });
    expect(next.flask_unique).toEqual({ [baseId]: false });
    expect(build.flask_unique).toEqual({ [old]: true });
    expect(build.flask_quality).toEqual({ [old]: 10 });
  });
  test("the sixth charm retains its own slot and quality on duplicate bases", () => {
    const baseId = "Metadata/Items/Flasks/FourCharm7";
    const build = equipped(["charm", baseId]);
    const next = replaceSlotItem(build, "charm6", undefined, undefined, {
      ...whiteItem(baseId, 15), unique: true,
      slots: [{ stat_id: "local_flask_use_on_affected_by_slow", value: 1, is_local: true }],
    });
    const hints = { slotItemIds: { charm1: "1", charm6: "6" } };
    expect(assignBasesToPaperSlots(next.equipped_bases, undefined, hints).get("charm6")?.index).toBe(1);
    expect(next.packets?.at(-1)?.provenance.charm).toEqual({ slot: 6, unique: true, quality: 15 });
  });
  test("drops exactly one ring including WeGame spirit and socket packets", () => {
    const build = equipped(["jewellery", ring], ["jewellery", ring2]);
    const siblings = ["wg_item:10:Ring:global", "ui_slot:ring1"];
    build.packets = [
      "wg_item:1:Ring2:global",
      "wg_item:1:Ring2:local",
      "wg_spirit:1:Ring2",
      "wg_gear_jewel:1:0:global",
      ...siblings,
    ].map(packet);
    const { spec, patches } = equipmentProbe(engine(build), { slot: "ring2" });
    expect(patches).toBeUndefined();
    expect(spec.equipped_bases).toEqual([["jewellery", ring]]);
    expect(spec.packets?.map((p) => p.instance_id)).toEqual(siblings);
    expect(build.packets).toHaveLength(6);
    expect(build.equipped_bases).toHaveLength(2);
  });
  test("clears and replaces roll-less corrupted Ring 3 marker packets from PoB2 and WeGame imports", () => {
    for (const [importedId, markerId] of [
      ["2", "import_item_2_corrupted"],
      ["wg_eq_2", "wg_item:1:Ring3:corrupted"],
    ] as const) {
      const build = equipped(["jewellery", ring], ["jewellery", ring2], ["jewellery", ring]);
      build.packets = [
        packet("ui_slot:ring1"),
        {
          ...packet(markerId),
          provenance: { entity_id: ring, origin: "imported", ring: 3, counts_corrupted_item: true },
        },
      ];
      const ctx = { ...engine(build), slotItemIds: { ring3: importedId } };
      const cleared = equipmentProbe(ctx, { slot: "ring3" }).spec;
      expect(cleared.packets?.map((p) => p.instance_id)).toEqual(["ui_slot:ring1"]);
      const replaced = equipmentProbe(ctx, { slot: "ring3", item: whiteItem(ring2) }).spec;
      expect(replaced.packets?.map((p) => p.instance_id)).toEqual(["ui_slot:ring1"]);
    }
  });
  test("keeps a sparse Ring 2 in place when Ring 1 is filled or emptied", () => {
    const build = equipped(["jewellery", ring2]);
    const ctx = { ...engine(build), slotItemIds: { ring2: "wg_eq_2" } };
    expect(occupiedSlots(ctx).map((s) => s.id)).toEqual(["ring2"]);
    const next = replaceSlotItem(build, "ring1", undefined, undefined, whiteItem(ring), ctx);
    expect(assignBasesToPaperSlots(next.equipped_bases).get("ring2")?.baseId).toBe(ring2);
    expect(equipmentProbe(ctx, { slot: "ring2" }).spec.equipped_bases).toEqual([]);
  });
  test("batch includes baseline and packet removal, preserving full-spec fallback order and coverage", async () => {
    const build = equipped(["armour", "Metadata/Items/Armours/Helmets/Helm"], ["weapon_main", "Wand"]);
    build.weapon_quality = [20, 0];
    const helmetPackets = ["import_item_17_1", "import_named_grant_17_1"];
    build.packets = [...helmetPackets, "import_item_170_1"].map(packet);
    const ctx = {
      ...engine(build),
      evalBatch: async (patches: SimulationPatch[][]) => {
        expect(patches).toEqual([
          [],
          [
            ...helmetPackets.map((instance_id) => ({ op: "remove_packet", instance_id })),
            { op: "unequip_base", slot: "armour" },
          ],
        ]);
        return {
          metric_ids: ["max_life", "fire_res"] as const,
          values: [120, 60, 90, 35],
          complete: [true, false],
          unsupported_counts: [0, 1],
        };
      },
      evalSpec: async (spec: BuildSpec) => {
        expect(spec.weapon_quality).toEqual([0, 0]);
        return { metrics: { max_life: 100 }, complete: true };
      },
    };
    const rows = await evaluateEquipment(ctx, [{ slot: "weapon1" }, { slot: "helmet" }]);
    expect(rows.map((r) => r.after.metrics.max_life)).toEqual([100, 90]);
    expect(rows[1].before.metrics.fire_res).toBe(60);
    expect(rows[1].after.complete).toBe(false);
  });
  test("preview carries exact weapon quality and drops old armour override", () => {
    const build = equipped(["weapon_off", "Old"]);
    build.item_armour_overrides = [["weapon_off", "Old", [100, 0, 20, 0]]];
    const { patches, spec } = equipmentProbe(engine(build), {
      slot: "weapon2",
      item: whiteItem("New", 22),
    });
    expect(patches).toBeUndefined();
    expect(spec.weapon_quality).toEqual([0, 22]);
    expect(spec.item_armour_overrides).toEqual([]);
  });
  test("pasted defences replace equally sized overrides in every locale", async () => {
    const id = "Metadata/Items/Armours/Shields/FourShieldStr6EndgameVerisium";
    for (const [armour, ward] of [["Armour", "Runic Ward"], ["护甲", "符文结界"], ["護甲", "符文保護"]]) {
      const raw = `Rarity: NORMAL\nShield\n--------\nQuality: +20%\n${armour}：360\n${ward}: 156\n--------`;
      const parsed = parseEquipmentText("2", raw);
      const build = equipped(["weapon_off", id]);
      build.item_armour_overrides = [["weapon_off", id, [100, 0, 0, 0]]];
      const ctx = engine(build);
      const item = await decodeEquipment(ctx, "weapon2", parsed, id, "en");
      const { spec, patches } = equipmentProbe(ctx, { slot: "weapon2", item });
      expect(patches).toBeUndefined();
      expect(spec.item_armour_overrides).toEqual([["weapon_off", id, [360, 0, 0, 0], 156, 20]]);
      expect(item.omitted).toBe(0);
    }
  });
  test("a late swap cannot overwrite an edit and both weapon sets round trip intact", async () => {
    const build = equipped(["weapon_main", "Axe"], ["jewellery", ring], ["weapon_off", "Sword"]);
    build.weapon_quality = [17, 23];
    build.packets = ["import_item_1_0", "ui_slot:weapon2"].map(packet);
    build.item_armour_overrides = [];
    build.import_unsupported = [];
    build.scenario!.conditions = ["weapon_set_one"];
    const shield = parseRawItemText(
      "2",
      "Rarity: MAGIC\nFine Shield\nArmour: 90\nImplicits: 0\nLife\nUnknown",
    );
    const base = { name: "Shield", id: "shield", slot_group: "shield" };
    const catalog = { raw: { bases: [base] }, baseById: new Map([[base.id, base]]) };
    let stage = createBlankStage(build);
    stage.vaultItems = [shield];
    stage.weaponSetSlotIds = [{ weapon1: "1" }, { weapon2: shield.id }, { weapon1: "spare" }];
    const decode = async () => [{ status: "resolved", slots }, { status: "unmatched" }];
    const commit: UpdateStage = (apply) => {
      stage = apply(stage);
    };
    const swap = (set: 1 | 2) => switchWeapons(stage, set, catalog, String, "en", decode, commit);
    const late = swap(2);
    const edited = { ...stage, notes: "keep" };
    stage = edited;
    await late;
    expect(stage).toBe(edited);
    await swap(2);
    const second = stage.build;
    expect(second).toMatchObject({
      equipped_bases: [
        ["jewellery", ring],
        ["weapon_off", base.id],
      ],
      item_armour_overrides: [["weapon_off", base.id, [90, 0, 0, 0]]],
      packets: [{ domain: { slot: "shield" }, slots }],
      import_unsupported: [{ instance_id: "ui_slot:weapon2", value: 1 }],
    });
    await swap(1);
    expect(stage.build).toEqual(build);
    expect(stage.weaponSetSlotIds?.[2]).toEqual({ weapon1: "spare" });
    await swap(2);
    expect(stage.build).toEqual(second);
  });
  test("keeps skipped lines in coverage until that specific item is replaced", () => {
    const b = createBlankBuild();
    b.import_unsupported = [
      {
        instance_id: "wg_item:1:Ring2:unm:1",
        stat_id: "old",
        value: 0,
        reason: "unmatched_item_line",
      },
      { instance_id: "other", stat_id: "unknown", value: 0, reason: "unsupported" },
    ];
    const next = replaceSlotItem(b, "ring2", undefined, "wg_eq_2", {
      ...whiteItem(ring),
      omitted: 2,
    });
    expect(next.import_unsupported?.map((x) => x.instance_id)).toEqual(["other", "ui_slot:ring2"]);
    const probe = equipmentProbe(engine(next), { slot: "ring2" });
    expect(probe.patches).toBeUndefined();
    expect(probe.spec.import_unsupported).toEqual([b.import_unsupported[1]]);
  });
  test("base implicits are counted once while authored lines, runes and enchants stay active", () => {
    const item = parseRawItemText("item", `Rarity: RARE
Ring
Iron Ring
Implicits: 4
+10 to Strength
{rune}+90 to maximum Life
{enchant}+5 to Dexterity
{custom}+1 to Intelligence
{crafted}+25% to Fire Resistance`);
    expect(equipmentEntries(item, true).map((e) => e.text)).toEqual([
      "+90 to maximum Life",
      "+5 to Dexterity",
      "+1 to Intelligence",
      "+25% to Fire Resistance",
    ]);
    expect(equipmentEntries(item, false).map((e) => e.text)).toEqual([...item.implicits, ...item.explicits]);
  });
  test("a socket stays attached to its item and its Bonded text is not a second roll", async () => {
    const raw = "Rarity: RARE\nTest\nGold Gloves\nRune: Perfect Body Rune\nImplicits: 2\n{rune}+90 to maximum Life\n{rune}Bonded: +20 to maximum Life";
    const ctx = { ...engine(), decodeItemText: async (text: string) => {
      expect(text).toBe("+90 to maximum Life");
      return [{ status: "resolved" as const, slots, stat_ids: ["life"], template: "", any_local: false }];
    }};
    const item = await decodeEquipment(ctx, "gloves", parseRawItemText("1", raw), "gloves", "en");
    expect(item.omitted).toBe(0);
    const { spec } = equipmentProbe(ctx, { slot: "gloves", item });
    expect(spec.packets?.[0].provenance.augments?.names).toEqual(["Perfect Body Rune"]);
  });
  test("rolls facts-backed uniques without changing fixed lines", () => {
    const boots = (n: number) => uniqueDrafts(n).find((i) => i.title === "Kaom's Roots")!;
    expect(boots(0).explicits[0]).toBe("+200 to maximum Life");
    expect(boots(50).explicits[0]).toBe("+275 to maximum Life");
    expect(boots(100).explicits[0]).toBe("+350 to maximum Life");
    expect(boots(0).explicits.slice(1)).toEqual(boots(100).explicits.slice(1));
  });
});
describe("trade item import", () => {
  const source = {
    baseType: "铁戒指",
    frameType: 2,
    name: "测试",
    properties: [{ type: 6, values: [["+20%", 1]] }],
    requirements: [
      { name: "力量", values: [["85", 0]] },
      { name: "Dex", values: [["50", 0]] },
    ],
    implicitMods: [{ description: "冰霜抗性 +12%", flags: { mutated: true } }],
    explicitMods: [
      "火焰抗性 +35%",
      {
        description: "+45 [Life|生命]上限",
        flags: { fractured: true, crafted: true, desecrated: true, forgemarked: true },
      },
    ],
  };
  test("round trips all object flags, requirements and plain lines across API envelopes", () => {
    for (const payload of [
      source,
      [source],
      { item: source },
      { result: [{ item: source }] },
      { items: [source] },
    ]) {
      const [{ item }] = parseTradeItems(JSON.stringify(payload));
      const saved = parseRawItemText("new", item.rawText);
      expect(saved.implicits).toEqual(["冰霜抗性 +12%"]);
      expect(saved.explicits).toEqual(["火焰抗性 +35%", "+45 生命上限"]);
      expect(saved.modLines?.map((l) => l.sources)).toEqual([
        ["mutated"],
        [],
        ["fractured", "crafted", "desecrated", "forgemarked"],
      ]);
      expect(saved.requirements).toEqual({ str: 85, dex: 50 });
      expect(saved.quality).toBe(20);
    }
  });
  test("resolves bases across locales and forwards signed Chinese resistances to the decoder", async () => {
    const [{ item }] = parseTradeItems(JSON.stringify(source));
    const names = {
      en: {},
      "zh-CN": { base_items: { [ring]: "铁戒指" } },
      "zh-TW": { base_items: { [ring]: "鐵戒指" } },
    };
    const variants = ["one", "two"].map((id) => ({
      ...ironRing, id, name: "Runeforged Sacrificial Regalia", armour: [200, 182, 56, 0],
    }));
    for (const baseName of [variants[0].name, `Sturdy ${variants[0].name}`]) {
      expect(findItemBase({ ...item, rarity: "MAGIC", baseName }, { raw: { bases: variants } }, names)).toBeUndefined();
    }
    const alt = { ...ironRing, id: "alternate" };
    const catalog = { raw: { bases: [ironRing, alt] }, baseById: new Map([[alt.id, alt]]) };
    const named = parseRawItemText("item", serializeItemRawText({ ...item, baseTypeId: alt.id }, [], []));
    expect(findItemBase(named, catalog, names)).toBe(alt);
    expect(findItemBase({ ...named, baseTypeId: "unknown" }, catalog, names)).toBeUndefined();
    for (const candidate of [
      item,
      parseEquipmentText("cn", "物品类别: 戒指\n稀 有 度: 魔法\n强壮的铁戒指\n--------\n力量 +5"),
      parseEquipmentText("tw", "物品種類: 戒指\n稀有度：稀有\n測試\n鐵戒指\n--------\n力量 +5"),
    ])
      expect(findItemBase(candidate, { raw: { bases: [ironRing] } }, names)).toEqual(ironRing);
    const ctx = {
      catalog: null,
      build: { ...createBlankBuild(), skip_base_implicits: true },
      decodeItemText: async (text: string, locale: string, kind: string) => {
        expect([text, locale, kind]).toEqual([
          "冰霜抗性 +12%\n火焰抗性 +35%\n+45 生命上限",
          "zh-CN",
          "jewellery",
        ]);
        return [
          { status: "unmatched" },
          { status: "resolved", slots: [{ stat_id: "fire_res", value: 35, is_local: false }] },
          { status: "ambiguous" },
        ];
      },
    };
    const result = await decodeEquipment(ctx, "ring2", item, ring, "en");
    expect(result.slots.map((s) => s.value)).toEqual([35]);
    expect(result.omitted).toBe(2);
  });
  test("rejects ID-only results, invalid and oversized batches", () => {
    for (const raw of [
      '{"result":["id"]}',
      "null",
      "[]",
      "{",
      JSON.stringify(Array(31).fill(source)),
      " ".repeat(1048577),
    ])
      expect(() => parseTradeItems(raw)).toThrow();
  });
  test("decodes wrapped CSD descriptions, falls back to split modifiers, and round-trips granted skills", async () => {
    const apiItem = {
      ...source,
      frameType: 3,
      name: "溃灭之阵",
      baseType: "铁戒指",
      grantedSkills: [{ values: [["等级 20 不灭传承", 25]] }],
      implicitMods: [],
      explicitMods: [
        { description: "[Presence|在场]的[Allies|友军]的[Attack|攻击]附加相当于\n你的主手武器伤害 15% 的伤害" },
        { description: "+10 to Strength\n+20 to maximum Life", flags: { fractured: true } },
      ],
    };
    const [{ item }] = parseTradeItems(JSON.stringify(apiItem));
    expect(item.grantedSkills).toEqual(["获得技能: 等级 20 不灭传承"]);
    const reparsed = parseEquipmentText("equipped", item.rawText);
    expect(reparsed.grantedSkills).toEqual(["获得技能: 等级 20 不灭传承"]);
    expect(reparsed.explicits).toHaveLength(2);
    const ctx = {
      catalog: null,
      build: { ...createBlankBuild(), skip_base_implicits: true },
      decodeItemText: async (text: string) =>
        text.split("\n").map((line) => {
          if (line === "在场的友军的攻击附加相当于 你的主手武器伤害 15% 的伤害") {
            return { status: "resolved" as const, slots: [{ stat_id: "ally_dmg", value: 15, is_local: false }] };
          }
          if (line === "+10 to Strength") {
            return { status: "resolved" as const, slots: [{ stat_id: "str", value: 10, is_local: false }] };
          }
          if (line === "+20 to maximum Life") {
            return { status: "resolved" as const, slots: [{ stat_id: "life", value: 20, is_local: false }] };
          }
          return { status: "unmatched" as const };
        }),
    };
    const decoded = await decodeEquipment(ctx, "ring1", item, ring, "zh-CN");
    expect(decoded.omitted).toBe(0);
    expect(decoded.slots.map((s) => [s.stat_id, s.value])).toEqual([
      ["ally_dmg", 15],
      ["str", 10],
      ["life", 20],
    ]);
    const equipped = parseEquipmentText("vault", decoded.rawText);
    expect(equipped.grantedSkills).toEqual(["获得技能: 等级 20 不灭传承"]);
    expect(equipped.explicits).toEqual([
      "在场的友军的攻击附加相当于 你的主手武器伤害 15% 的伤害",
      "+10 to Strength",
      "+20 to maximum Life",
    ]);

    // Splitting a multi-line rune updates `Implicits:` so the trailing base implicit stays implicit on reload.
    const runeItem = parseTradeItems(JSON.stringify({
      ...source,
      runeMods: ["+10 to Strength\n+20 to maximum Life"],
      implicitMods: ["Adds 1 to 4 Physical Damage to Attacks"],
      explicitMods: [],
    }))[0]!.item;
    const decodedRune = await decodeEquipment(
      {
        catalog: null,
        build: createBlankBuild(),
        decodeItemText: ctx.decodeItemText,
      },
      "ring1",
      runeItem,
      ring,
      "en",
    );
    expect(decodedRune.omitted).toBe(0);
    const reloadedRune = parseEquipmentText("vault2", decodedRune.rawText);
    expect(reloadedRune.implicits).toEqual([
      "+10 to Strength",
      "+20 to maximum Life",
      "Adds 1 to 4 Physical Damage to Attacks",
    ]);
    expect(reloadedRune.explicits).toEqual([]);
    expect(equipmentEntries(reloadedRune, true).map((e) => e.text)).toEqual([
      "+10 to Strength",
      "+20 to maximum Life",
    ]);

    // Standard base implicit + explicit ring with automatic base implicits reports zero omitted lines.
    const stdRing = parseTradeItems(JSON.stringify({
      ...source,
      runeMods: [],
      implicitMods: ["Adds 1 to 4 Physical Damage to Attacks"],
      explicitMods: ["+10 to Strength"],
    }))[0]!.item;
    const decodedStd = await decodeEquipment(
      { catalog: null, build: createBlankBuild(), decodeItemText: ctx.decodeItemText },
      "ring1",
      stdRing,
      ring,
      "en",
    );
    expect(decodedStd.automaticImplicits).toBe(true);
    expect(decodedStd.omitted).toBe(0);
    expect(decodedStd.slots.map((s) => [s.stat_id, s.value])).toEqual([["str", 10]]);
    expect(
      resolveEquipmentLines(stdRing, decodedStd.lines, undefined, decodedStd.splitDelta, decodedStd.automaticImplicits)
        .omitted,
    ).toBe(0);

    // Mutated, corrupted, and unique implicits remain omitted under automatic base implicits so comparisons stay honest.
    const mutatedRing = parseTradeItems(JSON.stringify(source))[0]!.item;
    const mutatedCtx = {
      ...engine(),
      catalog: { baseById: new Map([[ring, ironRing]]) },
      decodeItemText: async (text: string) =>
        text.split("\n").map(() => ({ status: "resolved" as const, slots })),
      evalBatch: async () => ({
        metric_ids: ["max_life"] as const,
        values: [100, 120],
        complete: [true, true],
      }),
    };
    const decodedMutated = await decodeEquipment(mutatedCtx, "ring1", mutatedRing, ring, "zh-CN");
    expect(decodedMutated.automaticImplicits).toBe(true);
    expect(decodedMutated.omitted).toBe(1);
    const [mutatedImpact] = await evaluateEquipment(mutatedCtx, [{ slot: "ring1", item: decodedMutated }]);
    expect(mutatedImpact!.after.complete).toBe(false);

    const corruptedRing = parseTradeItems(
      JSON.stringify({
        ...source,
        corrupted: true,
        implicitMods: ["Adds 1 to 4 Physical Damage to Attacks"],
        explicitMods: ["+10 to Strength"],
      }),
    )[0]!.item;
    const decodedCorrupted = await decodeEquipment(mutatedCtx, "ring1", corruptedRing, ring, "en");
    expect(decodedCorrupted.omitted).toBe(1);

    const uniqueImplicit = uniqueDrafts(50).find((i) => i.title === "Duskblight")!;
    const decodedUnique = await decodeEquipment(mutatedCtx, "boots", uniqueImplicit, "boots", "en");
    expect(decodedUnique.omitted).toBe(1);

    // Raw clipboard pastes with an unmodeled skill grant keep it in omitted coverage diagnostics.
    const pasted = parseEquipmentText(
      "paste",
      "Rarity: Unique\nThe Fallen Formation\nIron Ring\n--------\nGrants Skill: Level 20 Enduring Legacy\n+10 to Strength",
    );
    expect(pasted.grantedSkills).toBeUndefined();
    const decodedPaste = await decodeEquipment(ctx, "ring1", pasted, ring, "en");
    expect(decodedPaste.slots.map((s) => [s.stat_id, s.value])).toEqual([["str", 10]]);
    expect(decodedPaste.omitted).toBe(1);

    // A 2-line wrapped modifier before a joined API line preserves index alignment and omission count.
    const combined = parseTradeItems(JSON.stringify({
      ...source,
      runeMods: [],
      implicitMods: [],
      explicitMods: ["Wrapped A", "Wrapped B", "+10 to Strength\n+20 to maximum Life", "Grants Skill: Foo"],
    }))[0]!.item;
    const decodedCombined = await decodeEquipment(
      {
        catalog: null,
        build: { ...createBlankBuild(), skip_base_implicits: true },
        decodeItemText: async (text: string) => {
          const rows = text.split("\n");
          if (rows[0] === "Wrapped A" && rows[1] === "Wrapped B") {
            return [
              { status: "resolved" as const, source_lines: 2, slots: [{ stat_id: "wrapped", value: 1, is_local: false }] },
              { status: "unmatched" as const, raw_line: rows[2] },
            ];
          }
          return ctx.decodeItemText(text);
        },
      },
      "ring1",
      combined,
      ring,
      "en",
    );
    expect(decodedCombined.slots.map((s) => s.stat_id)).toEqual(["wrapped", "str", "life"]);
    expect(decodedCombined.omitted).toBe(1);
    expect(decodedCombined.splitDelta).toBe(1);
  });
});
