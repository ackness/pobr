import { describe, expect, test } from "bun:test";
import {
  createBlankStage,
  createBlankWorkspace,
  describeStageDelta,
  jumpHistory,
  MAX_HISTORY,
  MAX_WORKSPACE_BYTES,
  pushHistory,
  readWorkspaceBackup,
  stepRedo,
  stepUndo,
  workspaceBackup,
  type HistoryStack,
} from "./workspaceStore";
import {
  assignBasesToPaperSlots,
  clearPaperSlotBase,
  createBlankBuild,
  hasBuildContent,
  replaceSlotItem,
  selectEvalMetrics,
  setPaperSlotBase,
  setPaperSlotPacket,
} from "./presets";
import { decodeEquipment, equipmentProbe } from "./equipment";
import { cleanPoeMarkup, formatDelta, formatMetricValue } from "./format";
import { replaceJewel, swapJewels, swapPlacementProbes } from "./jewels";
import { parseRawItemText } from "./pobXmlMeta";
import type { BuildSpec } from "./types";
import { messages } from "../i18n/locales/messages";

const read = (text: string) => readWorkspaceBackup(new Blob([text]));

test("workspace backups round-trip all stages and reject partial or oversized input", async () => {
  const ws = createBlankWorkspace("A");
  const stages = ws.builds[0].stages;
  const [stage] = stages;
  const other = createBlankStage(stage.build, "B");
  stage.build.socketed_skills = ["First", "Second"];
  stage.build.reservation_sets = { saved: 3, effective: 1 };
  stage.weaponSetSlotIds = [{}, { mainSkillGroupId: "g1" }, { mainSkillGroupId: null }];
  stage.build.reservation_groups = [{
    id: "g1", label: "", enabled: true, mainActiveSkill: 1,
    gems: [{ skillId: "First", nameSpec: "", level: 20, quality: 0,
      enabled: true, statSetIndex: 0, isSupport: false, count: 3 }],
  }];
  stage.build.standalone_banners = {
    WarBannerReservationPlayer: {
      level: 21,
      quality: 20,
      corrupted: true,
      supports: ["SupportRefractionPlayerTwo"],
      group_actives: ["WarBannerReservationPlayer", "SparkPlayer"],
    },
  };
  stage.build.skill_detached_from_meta = true;
  stage.build.linked_group_actives = ["First", "Second"];
  stage.build.linked_group_active_gems = [["First", 0, false], ["Second", 255, true]];
  stage.build.linked_group_supports = [["SupportArcaneSurgePlayer", 1]];
  stage.build.buff_group_actives = { Second: ["First", "Second"] };
  stage.build.flask_unique = { Flask: false };
  stage.build.rune_slots = [["Helmet Rune #1", "Perfect Body Rune"]];
  stage.build.unique_radius_jewel_sockets = [32763];
  stage.build.scenario = { enemy_distance: 15, vars: { defiler_stacks: 3 } };
  stage.buffOrder = ["TemporalChainsPlayer", "EnfeeblePlayer"];
  stage.suppressedBuffs = ["g1:TemporalChainsPlayer", "EnfeeblePlayer"];
  stage.sourceRealm = "cn";
  stage.verifiedLeague = "Dawn CN";
  stage.marketOverride = "intl";
  stage.annotations = { "passive:42": "Core keystone", "slot:weapon1": "Craft phys%" };
  ws.builds[0].overviewNotes = "League starter overview";
  const item = parseRawItemText("item", "Rarity: NORMAL\nAxe\n获得技能: 等级 20 不灭传承\nImplicits: 0\n+10 to Strength");
  item.modLines![0]!.wrappedLines = ["+10 to Strength"];
  item.storedJewel = {
    packets: [],
    anoints: [],
    grants: [[840, true, "damage_+%", 5]],
    unsupported: [],
    uniqueRadius: true,
  };
  other.vaultItems = [item];
  stages.push(other);
  const json = workspaceBackup(ws);
  const data = JSON.parse(json);
  expect(await read(json)).toEqual(ws);
  expect(await read(JSON.stringify(stage.build))).toBeNull();
  expect(await read(JSON.stringify({ ...data, version: 2 }))).toBeNull();
  expect(await readWorkspaceBackup({ size: MAX_WORKSPACE_BYTES + 1, text: async () => json } as Blob)).toBeNull();
  const packet = { instance_id: "p", domain: { kind: "passive" }, slots: [{ stat_id: "s", value: 1 }] };
  const gem = { skillId: "s", nameSpec: "", level: 1, quality: 0, statSetIndex: 0, enabled: true, isSupport: false };
  const group = { id: "g", label: "", enabled: true, mainActiveSkill: 1, gems: [gem], sets: null };
  const withStage = (candidate: unknown) => {
    data.workspace.builds[0].stages[1] = candidate;
    return read(JSON.stringify(data));
  };
  const older = {
    id: other.id, name: "B", skillGroups: [group],
    build: {
      ...other.build, packets: [packet],
      standalone_banners: ["WarBannerReservationPlayer"],
      scenario: { vars: { rage: 0 }, conditions: [], stolen_mods: [["Rare", 0]], enemy_hit_damage: null },
    },
  };
  expect((await withStage(older))?.builds[0].stages[1]).toEqual(older);
  const withAugments = {
    ...other,
    build: {
      ...other.build,
      packets: [{
        ...packet,
        provenance: {
          entity_id: "p",
          augments: { names: ["Fox Idol"], soul_core_as_well: "gloves", idol_bonded: true },
        },
      }],
    },
  };
  expect((await withStage(withAugments))?.builds[0].stages[1]).toEqual(withAugments);
  const withBuild = (fields: object) => ({ ...other, build: { ...other.build, ...fields } });
  const withGem = (fields: object) => ({ ...other, skillGroups: [{ ...group, gems: [{ ...gem, ...fields }] }] });
  const withItem = (fields: object) => ({ ...other, vaultItems: [{ ...item, ...fields }] });
  const badPacket = { ...packet, slots: [null] };
  const withProvenance = (fields: object) => ({ packets: [{ ...packet, provenance: { entity_id: "p", ...fields } }] });
  const malformed = [
    stage, null, { ...other, build: {} }, { ...other, vaultItems: [null] },
    ...[{ vars: [] }, { vars: { rage: {} } }, { conditions: {} }, { conditions: [null] },
      { stolen_mods: [null] }, { stolen_mods: [[1, 0]] }, { stolen_mods: [["Rare", "0"]] },
      { projectile: { pierced: -1 } }, { projectile: { arrow: "all" } }, { projectile: { forked: 1 } },
      { enemy_distance: "15" }, { enemy_resists: {} }].map((scenario) => withBuild({ scenario })),
    ...[
      { level: 0 }, { base_pool_level: 101 }, { skill_nodes: { First: 1.5 } }, { meta_links: { First: [] } },
      { rune_slots: [null] }, { rune_slots: [["Helmet Rune #1", 1]] },
      { flask_unique: { Flask: 0 } }, { flask_unique: { Flask: "false" } },
      { packets: [badPacket] }, { packets: [{ ...packet, slots: [{ stat_id: "s", value: {} }] }] },
      { packets: [{ ...packet, domain: null }] }, { import_unsupported: [null] },
      ...[
        { reflection: [1, 2] }, { ring: 4 }, { rolls: ["roll"] },
        { augments: { names: [1] } },
        { augments: { names: ["Fox Idol"], soul_core_as_well: 1 } },
        { augments: { names: ["Fox Idol"], idol_bonded: "true" } },
        { augments: { names: ["Fox Idol"], idol_bonded: null } },
      ].map(withProvenance),
      { socketed_jewels: [[1, [badPacket]]] }, { supports: [{ id: "s", packet: badPacket }] },
      { socketed_skills: null }, { socketed_skills: "First" }, { socketed_skills: ["First", 1] },
      { standalone_banners: null }, { standalone_banners: "War" }, { standalone_banners: ["War", 1] },
      { standalone_banners: { War: null } }, { standalone_banners: { War: {} } },
      { standalone_banners: { War: { level: 0 } } }, { standalone_banners: { War: { level: 20.5 } } },
      { standalone_banners: { War: { level: "20" } } },
      { standalone_banners: { War: { level: 20, quality: -1 } } },
      { standalone_banners: { War: { level: 20, quality: 1.5 } } },
      { standalone_banners: { War: { level: 20, corrupted: "true" } } },
      { standalone_banners: { War: { level: 20, supports: "Sup" } } },
      { standalone_banners: { War: { level: 20, supports: [1] } } },
      { standalone_banners: { War: { level: 20, group_actives: [1] } } },
      { linked_group_actives: null }, { linked_group_actives: "First" }, { linked_group_actives: ["First", 1] },
      { linked_group_active_gems: null }, { linked_group_active_gems: "First" },
      { linked_group_active_gems: [["First", 10]] }, { linked_group_active_gems: [["First", "10", false]] },
      { linked_group_active_gems: [["First", 10.5, false]] }, { linked_group_active_gems: [["First", -1, false]] },
      { linked_group_active_gems: [["First", 256, false]] },
      { linked_group_active_gems: [["First", 10, "false"]] }, { linked_group_active_gems: [[1, 10, false]] },
      { linked_group_supports: null }, { linked_group_supports: "Support" }, { linked_group_supports: [["Support", "1"]] },
      { skill_detached_from_meta: "true" }, { skill_detached_from_meta: 1 },
      { buff_group_actives: null }, { buff_group_actives: [] },
      { duplicate_buff_groups: { Buff: [[0, group], [1, null]] } },
      { duplicate_buff_groups: { Buff: [[0, group], [-1, group]] } },
      { buff_group_actives: { Buff: "First" } }, { buff_group_actives: { Buff: ["First", 1] } },
      { active_buffs: [null] }, { linked_support_levels: [false] }, { passive_attribute_choices: [null] },
      { reservation_sets: null }, { reservation_sets: { saved: 1 } },
      { reservation_sets: { saved: 0, effective: 1 } }, { reservation_sets: { saved: 3, effective: 4 } },
      { reservation_groups: [{}] },
      { reservation_groups: [{ ...stage.build.reservation_groups[0], mainActiveSkill: -1 }] },
      { reservation_groups: [{ ...stage.build.reservation_groups[0],
        gems: [{ ...stage.build.reservation_groups[0].gems[0], skillMinionSkill: 256 }] }] },
      { reservation_groups: [{ id: "g", label: "", enabled: true, mainActiveSkill: 1,
        gems: [{ skillId: "Buff", nameSpec: "", level: 1, quality: 0, statSetIndex: 0,
          enabled: true, isSupport: false, count: -1 }] }] },
      { life_reserved_groups: [["Buff", 1, {}]] }, { socketed_jewel_anoints: [[1, [null]]] },
      { unique_radius_jewel_sockets: null }, { unique_radius_jewel_sockets: "32763" },
      { unique_radius_jewel_sockets: [-1] }, { unique_radius_jewel_sockets: [32763.5] },
      { unique_radius_jewel_sockets: [0x1_0000_0000] }, { unique_radius_jewel_sockets: ["32763"] },
    ].map(withBuild),
    { ...other, weaponSetSlotIds: [{}, { w1Packets: [badPacket] }, {}] },
    { ...other, weaponSetSlotIds: [{}, { mainSkillGroupId: 123 }, {}] },
    { ...other, buffOrder: null }, { ...other, buffOrder: [1] },
    { ...other, suppressedBuffs: "EnfeeblePlayer" }, { ...other, suppressedBuffs: [false] },
    { ...other, sourceRealm: "jp" }, { ...other, sourceRealm: "constructor" }, { ...other, sourceRealm: null },
    { ...other, marketOverride: "auto" }, { ...other, marketOverride: "jp" }, { ...other, marketOverride: 1 },
    { ...other, verifiedLeague: "" }, { ...other, verifiedLeague: "a/b" }, { ...other, verifiedLeague: 123 },
    { ...other, annotations: null }, { ...other, annotations: [] },
    { ...other, annotations: { "bad:1": "nope" } }, { ...other, annotations: { "passive:10": 123 } },
    { ...other, annotations: { "slot:weapon1": "x".repeat(4001) } },
    { ...other, skillGroups: [{ ...group, sets: [true, false] }] },
    ...[{ level: {} }, { nameSpec: [] }, { enabled: "false" }, { corrupted: null }].map(withGem),
    ...[{ properties: [null] }, { runes: {} }, { grantedSkills: [1] }, { grantedSkills: "Grants Skill: X" },
      { sockets: [] }, { quality: {} },
      { storedJewel: { ...item.storedJewel, uniqueRadius: "true" } },
      { storedJewel: { ...item.storedJewel, uniqueRadius: 1 } },
      { storedJewel: { ...item.storedJewel, uniqueRadius: null } },
      { modLines: [{ ...item.modLines![0], sources: null }] },
      { modLines: [{ ...item.modLines![0], wrappedLines: [1] }] }].map(withItem),
  ];
  for (const candidate of malformed) expect(await withStage(candidate)).toBeNull();
  const badOverview = structuredClone(data);
  badOverview.workspace.builds[0].overviewNotes = 123;
  expect(await read(JSON.stringify(badOverview))).toBeNull();
});

const historyOf = (edits: number[]) =>
  edits.reduce<HistoryStack<number>>(pushHistory, { past: [], future: [] });

describe("workspaceStore history stack", () => {
  test("supports undo/redo and truncates future on new edit", () => {
    const previous = stepUndo(historyOf([1, 2]), 3)!;
    expect(previous.next).toBe(2);
    const start = stepUndo(previous.stack, previous.next)!;
    expect(start.next).toBe(1);
    expect(stepUndo(start.stack, start.next)).toBeNull();
    const redone = stepRedo(start.stack, start.next)!;
    expect(redone).toStrictEqual(previous);
    expect(pushHistory(redone.stack, redone.next).future).toEqual([]);

    const jumped = jumpHistory(start.stack, start.next, 2)!;
    expect(jumped.next).toBe(3);
    expect(jumped.stack).toEqual({ past: [1, 2], future: [] });
    expect(jumpHistory(jumped.stack, jumped.next, 2)).toBeNull();
    expect(jumpHistory(jumped.stack, jumped.next, 9)).toBeNull();
    const mid = jumpHistory(jumped.stack, jumped.next, 1)!;
    expect(mid.next).toBe(2);
    expect(mid.stack).toEqual({ past: [1], future: [3] });
  });

  test("describes stage deltas across passives, jewels, equipment, and character edits", () => {
    const base = createBlankStage(createBlankBuild("Witch"), "Stage 1");
    const withPassives = { ...base, build: { ...base.build, allocated_passives: [10, 20] } };
    expect(describeStageDelta(base, withPassives)).toEqual({ kind: "passivesAdded", count: 2 });
    expect(describeStageDelta(withPassives, base)).toEqual({ kind: "passivesRemoved", count: 2 });
    const withJewel = { ...base, jewelSocketItemIds: { 5: "itm_1" } };
    expect(describeStageDelta(base, withJewel)).toEqual({ kind: "jewelsChanged" });
    const withAsc = { ...base, ascendancyName: "Lich" };
    expect(describeStageDelta(base, withAsc)).toEqual({ kind: "characterChanged" });
    const automatic = structuredClone(base);
    automatic.build.use_max_charges = [false, true, false];
    expect(describeStageDelta(base, automatic)).toEqual({ kind: "scenarioChanged" });
    expect(describeStageDelta(automatic, base)).toEqual({ kind: "scenarioChanged" });
  });

  test("caps history length at MAX_HISTORY", () => {
    const stack = historyOf(Array.from({ length: MAX_HISTORY + 10 }, (_, i) => i));
    expect(stack.past.length).toBe(MAX_HISTORY);
    expect(stack.past[0]).toBe(10);
  });
});

const authoredRoll = (entity_id: string, stat_id: string, value: number) => ({
  slots: [{ stat_id, value, is_local: false }],
  provenance: { entity_id, origin: "authored" },
});
const packetIds = (build: BuildSpec) => build.packets?.map((p) => p.instance_id);

describe("blank build, paper-slot mapping, formatters, and PoE2 item parser", () => {
  test("blank build starts empty without hardcoded demo presets", () => {
    const blank = createBlankBuild("Druid");
    expect(hasBuildContent(blank)).toBe(false);
    expect(blank.level).toBe(1);
    expect(blank.base_evasion).toBe(7);
    expect(blank.equipped_bases).toEqual([]);
  });

  test("replaces specific armour sub-slot without clobbering siblings", () => {
    const armours = "Metadata/Items/Armours/";
    const body = setPaperSlotBase(createBlankBuild("Warrior"), "bodyarmour", armours + "BodyArmours/FourBodyStr15");
    const equipped = setPaperSlotBase(body, "helmet", armours + "Helmets/FourHelmetStr2");
    expect(hasBuildContent(equipped)).toBe(true);

    const updated = setPaperSlotBase(equipped, "helmet", armours + "Helmets/FourHelmetInt8Endgame");
    const after = assignBasesToPaperSlots(updated.equipped_bases);
    expect(after.get("helmet")?.baseId).toContain("FourHelmetInt8Endgame");
    expect(after.get("bodyarmour")?.baseId).toContain("FourBodyStr15");

    const cleared = clearPaperSlotBase(updated, "helmet");
    const afterClear = assignBasesToPaperSlots(cleared.equipped_bases);
    expect(afterClear.has("helmet")).toBe(false);
    expect(afterClear.get("bodyarmour")?.baseId).toContain("FourBodyStr15");
  });

  test("selectEvalMetrics guards ehp and evade_chance behind scenario fields", () => {
    const withBoss = createBlankBuild("Warrior");
    const metrics = selectEvalMetrics(withBoss);
    const labels = Object.keys(messages).filter((key) => key.startsWith("metric."));
    expect(metrics).toHaveLength(labels.length);
    expect(new Set(metrics.map((id) => `metric.${id}`))).toEqual(new Set(labels));
    const guarded = ["ehp", "evade_chance"] as const;
    for (const id of guarded) expect(metrics).toContain(id);

    const noEnemy = { ...withBoss, scenario: { enemy_level: 80, enemy_armour: 0 } };
    for (const id of guarded) expect(selectEvalMetrics(noEnemy)).not.toContain(id);
  });

  test("formats block_chance/evade_chance as 0..100% and crit_chance as 0..1 ratio", () => {
    expect(formatMetricValue("block_chance", 25)).toBe("25%");
    expect(formatDelta(-25, "block_chance")).toBe("-25%");
    expect(formatDelta(-12, "evade_chance")).toBe("-12%");
    expect(formatDelta(0.05, "crit_chance")).toBe("+5.0%");
    expect(formatDelta(0.25, "crit_mult")).toBe("+25%");
  });

  test("metric values and signed changes use the same core units", () => {
    for (const [id, value, text] of [
      ["maim_chance", 0.25, "25.0%"],
      ["shock_effect", 0.2, "20.0%"],
      ["flask_charge_on_kill_chance", 1, "1%"],
      ["charge_gen_chance", 0.25, "0.25%"],
      ["fissure_chance", 125, "125%"],
      ["intimidate_chance", 5, "5%"],
      ["enemy_unlucky_damage_chance", 15, "15%"],
      ["blind_effect", 110, "110%"],
      ["flask_duration_mult", 130, "130%"],
      ["skill_duration", 125, "125%"],
      ["skill_duration_sec", 2.5, "2.50s"],
      ["charm_spirit_duration", 7, "7.00s"],
      ["bleed_duration", 4.25, "4.25s"],
      ["melee_range", 17, "1.7 m"],
      ["charm_charges_per_min", 60, "60/min"],
      ["es_regen", 3, "3.0/s"],
    ] as const) {
      expect(formatMetricValue(id, value), id).toBe(text);
      expect(formatDelta(-value, id), id).toBe(`-${text}`);
    }
    expect(formatMetricValue("dodge_roll_distance_bonus", -5)).toBe("-0.5 m");
    expect(formatMetricValue("chaos_res", -0.25)).toBe("-0.25%");
    expect(formatDelta(Infinity, "shock_duration")).toBe("—");
  });

  test("parses PoE2 item rarity, sockets, ilvl, implicits, and explicits", () => {
    const parsed = parseRawItemText("item1", `Rarity: RARE
Oblivion Charm
Duelling Wand
Quality: 20
Sockets: S S
Item Level: 82
Implicits: 1
Grants Skill: Level 19 Spellslinger
{desecrated}+5 to Level of all Lightning Spell Skills
102% increased Spell Damage
Corrupted`);
    expect(parsed.rarity).toBe("RARE");
    expect(parsed.title).toBe("Oblivion Charm");
    expect(parsed.baseName).toBe("Duelling Wand");
    expect(parsed.itemLevel).toBe(82);
    expect(parsed.runeCount).toBe(2);
    expect(parsed.corrupted).toBe(true);
    expect(parsed.desecrated).toBe(true);
    expect(parsed.implicits.length).toBe(1);
    expect(parsed.explicits.length).toBe(2);
  });

  test("replaces imported slot packets cleanly without double-counting and cleans PoE2 markup", () => {
    const base = createBlankBuild("Druid");
    const imported = [
      ["import_item_17_1_1", "import_item_17", "weapon_main", "spell_damage_+%", 50],
      ["import_item_17_2_2", "import_item_17", "weapon_main", "cast_speed_+%", 20],
      ["import_item_5_1_1", "import_item_5", "armour", "base_maximum_life", 100],
    ] as const;
    base.packets = imported.map(([instance_id, entity_id, slot, stat_id, value]) => ({
      instance_id, domain: { kind: "item", slot }, ...authoredRoll(entity_id, stat_id, value),
    }));
    const replaced = setPaperSlotPacket(base, "weapon1", {
      instance_id: "ui_slot:weapon1",
      domain: { kind: "clipboard", slot: "weapon_main", locale: "en" },
      ...authoredRoll("Edited Wand", "spell_damage_+%", 80),
    }, "17");
    expect(packetIds(replaced)).toEqual(["import_item_5_1_1", "ui_slot:weapon1"]);
    expect(packetIds(clearPaperSlotBase(base, "weapon1", undefined, "17"))).toEqual(["import_item_5_1_1"]);

    // Weapon 2 Focus must keep `weapon_off` slot for core Focus ES scaling and prune stale armour overrides on clear.
    const focusBase = "Metadata/Items/Armours/Foci/FourFocusInt5";
    const withFocus = setPaperSlotBase(createBlankBuild("Warrior"), "weapon2", focusBase);
    expect(withFocus.equipped_bases).toEqual([["weapon_off", focusBase]]);
    withFocus.item_armour_overrides = [["weapon_off", focusBase, [0, 0, 186, 0]]];
    const withoutFocus = clearPaperSlotBase(withFocus, "weapon2");
    expect(withoutFocus.equipped_bases).toEqual([]);
    expect(withoutFocus.item_armour_overrides).toEqual([]);

    expect(
      cleanPoeMarkup(
        "Supports [Projectile|Projectile] Skills, making their [Projectile|Projectiles] [Pierce|Pierce]",
      ),
    ).toBe("Supports Projectile Skills, making their Projectiles Pierce");
  });

  test("replaceSlotItem splits rune mods with empty mod_tags and preserves empty corrupted/augmented markers", async () => {
    const chestId = "Metadata/Items/Armours/BodyArmours/FourBodyInt3Endgame";
    const raw = [
      "Rarity: RARE",
      "Fox Robe",
      "Vile Robe",
      "Rune: Fox Idol",
      "Implicits: 2",
      "{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers",
      "{rune}Bonded: +5% to Quality of all Skills",
      "+50 to maximum Energy Shield",
    ].join("\n");
    const parsed = parseRawItemText("1", raw);
    const decoded = await decodeEquipment(
      {
        catalog: null,
        build: createBlankBuild("Witch"),
        decodeItemText: async (text) =>
          text.split("\n").map((line) =>
            line.includes("Other Idols")
              ? {
                  status: "resolved" as const,
                  slots: [{ stat_id: "local_non_fox_idols_gain_additional_socketable_mods", value: 1, is_local: true }],
                  stat_ids: ["local_non_fox_idols_gain_additional_socketable_mods"],
                  template: "",
                  any_local: true,
                }
              : {
                  status: "resolved" as const,
                  slots: [{ stat_id: "base_maximum_energy_shield", value: 50, is_local: false }],
                  stat_ids: ["base_maximum_energy_shield"],
                  template: "",
                  any_local: false,
                },
          ),
      },
      "bodyarmour",
      parsed,
      chestId,
      "en",
    );
    expect(decoded.slots).toEqual([{ stat_id: "base_maximum_energy_shield", value: 50, is_local: false }]);
    expect(decoded.runeSlots).toEqual([
      { stat_id: "local_non_fox_idols_gain_additional_socketable_mods", value: 1, is_local: true },
    ]);
    const equipped = replaceSlotItem(createBlankBuild("Witch"), "bodyarmour", undefined, undefined, decoded);
    expect(packetIds(equipped)).toEqual(["ui_slot:bodyarmour", "ui_slot:bodyarmour_rune"]);
    expect(equipped.packets?.[0]?.provenance.mod_tags).toBeUndefined();
    expect(equipped.packets?.[0]?.provenance.augments?.names).toEqual(["Fox Idol"]);
    expect(equipped.packets?.[1]?.provenance.mod_tags).toBe("");

    // Probing the replacement emits add_packet for both main and rune packets, and clearing removes both.
    const probe = equipmentProbe(
      {
        build: createBlankBuild("Witch"),
        catalog: null,
        slotItemIds: {},
        slotItemTexts: {},
        evalBatch: async () => null,
        evalSpec: async () => {
          throw new Error("unexpected evalSpec");
        },
      },
      { slot: "bodyarmour", item: decoded },
    );
    expect(probe.patches?.filter((p) => p.op === "add_packet").map((p) => p.packet.instance_id)).toEqual([
      "ui_slot:bodyarmour",
      "ui_slot:bodyarmour_rune",
    ]);
    expect(packetIds(clearPaperSlotBase(equipped, "bodyarmour"))).toEqual([]);

    // Empty-slot corrupted or augmented items keep their marker packet with `mod_tags: ""`.
    const corruptedOnly = replaceSlotItem(createBlankBuild("Witch"), "helmet", undefined, undefined, {
      baseId: "Metadata/Items/Armours/Helmets/FourHelmInt1",
      rawText: "Rarity: NORMAL\nCorrupted",
      slots: [],
      locale: "en",
      quality: 0,
      corrupted: true,
    });
    expect(corruptedOnly.packets).toHaveLength(1);
    expect(corruptedOnly.packets?.[0]).toMatchObject({
      instance_id: "ui_slot:helmet",
      slots: [],
      provenance: { counts_corrupted_item: true, mod_tags: "" },
    });

    const augmentOnly = replaceSlotItem(createBlankBuild("Witch"), "bodyarmour", undefined, undefined, {
      baseId: chestId,
      rawText: "Rarity: NORMAL\nRune: Fox Idol",
      slots: [],
      locale: "en",
      quality: 0,
      runes: ["Fox Idol"],
    });
    expect(augmentOnly.packets).toHaveLength(1);
    expect(augmentOnly.packets?.[0]).toMatchObject({
      instance_id: "ui_slot:bodyarmour",
      slots: [],
      provenance: { augments: { names: ["Fox Idol"] }, mod_tags: "" },
    });

    // Unified on-use resource loss labels are present in messages and obsolete loss_on_use keys are removed.
    expect(messages["local.mana_lost_on_use"]).toHaveLength(3);
    expect("local.life_loss_on_use" in messages).toBe(false);
    expect("local.mana_loss_on_use" in messages).toBe(false);
    expect("local.es_loss_on_use" in messages).toBe(false);
  });

  test("jewels.ts migrates, stores, and restores unique_radius_jewel_sockets across swaps and replacements", () => {
    const uniqItem = parseRawItemText(
      "atd",
      "Rarity: UNIQUE\nAgainst the Darkness\nTime-Lost Diamond\nRadius: Small\nImplicits: 0\nNotable Passive Skills in Radius also grant Gain 4% of Damage as Extra Fire Damage",
    );
    const rareItem = parseRawItemText(
      "tlr",
      "Rarity: RARE\nGlyph Spark\nTime-Lost Ruby\nRadius: Small\nImplicits: 0\nNotable Passive Skills in Radius also grant 10% increased Fire Damage",
    );
    const stage = createBlankStage({
      ...createBlankBuild("Sorceress"),
      allocated_passives: [1, 2, 3, 4],
      radius_jewel_grants: [
        [1, 840, true, "gain_fire_pct", 4],
        [2, 840, true, "fire_damage_+%", 10],
      ],
      unique_radius_jewel_sockets: [1],
    }, "Jewels");
    stage.jewelSocketItemIds = { 1: "atd", 2: "tlr" };
    stage.vaultItems = [uniqItem, rareItem];

    // Placement probes carry unique_radius_jewel_sockets in both directions.
    const probes = swapPlacementProbes(stage.build, 1, 2);
    expect(probes).toHaveLength(2);
    expect(probes[0]![0].unique_radius_jewel_sockets).toEqual([1, 2]);
    expect(probes[1]![0].unique_radius_jewel_sockets).toEqual([]);

    // Swapping Against the Darkness (1) with Rare Time-Lost Ruby (2) moves unique marker to 2 only.
    const swapped = swapJewels(stage, 1, 2);
    expect(swapped.build.unique_radius_jewel_sockets).toEqual([2]);
    expect(swapped.build.radius_jewel_grants).toEqual([
      [2, 840, true, "gain_fire_pct", 4],
      [1, 840, true, "fire_damage_+%", 10],
    ]);

    // Detaching Against the Darkness clears socket 2 and preserves storedJewel.uniqueRadius.
    const detachedUniq = replaceJewel(swapped, 2);
    expect(detachedUniq.build.unique_radius_jewel_sockets).toEqual([]);
    const vaultedUniq = detachedUniq.vaultItems!.find((entry) => entry.id === "atd")!;
    expect(vaultedUniq.storedJewel?.uniqueRadius).toBe(true);

    // Re-equipping Against the Darkness into socket 3 restores unique_radius_jewel_sockets on 3.
    const reequippedUniq = replaceJewel(detachedUniq, 3, vaultedUniq);
    expect(reequippedUniq.build.unique_radius_jewel_sockets).toEqual([3]);

    // Detaching & re-equipping Rare Time-Lost Ruby into socket 4 never adds socket 4 to unique list.
    const detachedRare = replaceJewel(reequippedUniq, 1);
    const vaultedRare = detachedRare.vaultItems!.find((entry) => entry.id === "tlr")!;
    expect(vaultedRare.storedJewel?.uniqueRadius).toBeUndefined();
    const reequippedRare = replaceJewel(detachedRare, 4, vaultedRare);
    expect(reequippedRare.build.unique_radius_jewel_sockets).toEqual([3]);

    // Replacing a unique socket with a regular clipboard packet clears its unique marker.
    const normalPkt = {
      instance_id: "ui_jewel:plain",
      domain: { kind: "clipboard" as const, slot: "jewel" as const, locale: "en" },
      slots: [],
    };
    const plainItem = parseRawItemText("plain", "Rarity: RARE\nPlain Ruby\nRuby");
    const replaced = replaceJewel(reequippedRare, 3, plainItem, normalPkt);
    expect(replaced.build.unique_radius_jewel_sockets).toEqual([]);
    expect(replaced.vaultItems!.find((entry) => entry.id === "atd")?.storedJewel?.uniqueRadius).toBe(true);

    // Legacy vaulted unique jewel (missing storedJewel.uniqueRadius) falls back to item.rarity === "UNIQUE".
    const legacyUniq = {
      ...uniqItem,
      id: "atd_legacy",
      storedJewel: { packets: [], anoints: [], grants: [[840, true, "gain_fire_pct", 4]] as [number, boolean, string, number][], unsupported: [] },
    };
    const withLegacy = replaceJewel(replaced, 2, legacyUniq);
    expect(withLegacy.build.unique_radius_jewel_sockets).toEqual([2]);

    // Unbound radius-only unique jewel creates a UNIQUE vault entry and restores its unique marker.
    const unboundStage = createBlankStage({
      ...createBlankBuild("Sorceress"),
      radius_jewel_grants: [[5, 840, true, "gain_fire_pct", 4]],
      unique_radius_jewel_sockets: [5],
    }, "Unbound");
    const detachedUnbound = replaceJewel(unboundStage, 5);
    expect(detachedUnbound.build.unique_radius_jewel_sockets).toEqual([]);
    const unboundVault = detachedUnbound.vaultItems!.find((entry) => entry.title === "Jewel #5")!;
    expect(unboundVault.rarity).toBe("UNIQUE");
    expect(unboundVault.storedJewel?.uniqueRadius).toBe(true);
    const reequippedUnbound = replaceJewel(detachedUnbound, 6, unboundVault);
    expect(reequippedUnbound.build.unique_radius_jewel_sockets).toEqual([6]);

    // Removing a 0-slot WeGame `:meta` jewel marker cleans up matching `wg_tree_jewel:<id>:*` diagnostics.
    const wgMetaStage = createBlankStage({
      ...createBlankBuild("Sorceress"),
      socketed_jewels: [[41263, [{
        instance_id: "wg_tree_jewel:41263:meta",
        domain: { kind: "item", slot: "jewel", is_local_section: false },
        slots: [],
        provenance: {
          entity_id: "Metadata/Items/Jewels/JewelTimeless",
          origin: "wegame",
          unique: true,
          unique_name: "Heroic Tragedy",
        },
      }]]],
      import_unsupported: [
        { instance_id: "wg_tree_jewel:41263:0", stat_id: "item_lines", value: 1, reason: "unmatched_item_line" },
        { instance_id: "wg_tree_jewel:99999:0", stat_id: "item_lines", value: 1, reason: "unmatched_item_line" },
      ],
    }, "WeGameMeta");
    const removedMeta = replaceJewel(wgMetaStage, 41263);
    expect(removedMeta.build.import_unsupported).toEqual([
      { instance_id: "wg_tree_jewel:99999:0", stat_id: "item_lines", value: 1, reason: "unmatched_item_line" },
    ]);
  });
});
