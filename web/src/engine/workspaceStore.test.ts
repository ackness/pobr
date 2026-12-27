import { describe, expect, test } from "bun:test";
import {
  createBlankStage,
  createBlankWorkspace,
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
  selectEvalMetrics,
  setPaperSlotBase,
  setPaperSlotPacket,
} from "./presets";
import { cleanPoeMarkup, formatDelta, formatMetricValue } from "./format";
import { parseRawItemText } from "./pobXmlMeta";
import { messages } from "../i18n/locales/messages";

const read = (text: string) => readWorkspaceBackup(new Blob([text]));

test("workspace backups round-trip all stages and reject partial or oversized input", async () => {
  const ws = createBlankWorkspace("A");
  const build = ws.builds[0], stage = build.stages[0];
  stage.build.socketed_skills = ["First", "Second"];
  const other = createBlankStage(createBlankBuild(), "B");
  const item = parseRawItemText("item", "Rarity: NORMAL\nAxe\nImplicits: 0\n+10 to Strength");
  other.vaultItems = [item];
  build.stages.push(other);
  const json = workspaceBackup(ws);
  expect(await read(json)).toEqual(ws);
  expect(await read(JSON.stringify(stage.build))).toBeNull();
  expect(await read(JSON.stringify({ ...JSON.parse(json), version: 2 }))).toBeNull();
  expect(await readWorkspaceBackup({ size: MAX_WORKSPACE_BYTES + 1, text: async () => json } as Blob)).toBeNull();
  const packet = { instance_id: "p", domain: { kind: "passive" }, slots: [{ stat_id: "s", value: 1 }] };
  const gem = { skillId: "s", nameSpec: "", level: 1, quality: 0, statSetIndex: 0, enabled: true, isSupport: false };
  const group = { id: "g", label: "", enabled: true, mainActiveSkill: 1, gems: [gem], sets: null };
  const withStage = (candidate: unknown) => {
    const data = JSON.parse(json);
    data.workspace.builds[0].stages[1] = candidate;
    return read(JSON.stringify(data));
  };
  const older = {
    id: other.id, name: "B", skillGroups: [group],
    build: {
      ...other.build, packets: [packet],
      scenario: { vars: { rage: 0 }, conditions: [], stolen_mods: [["Rare", 0]], enemy_hit_damage: null },
    },
  };
  expect((await withStage(older))?.builds[0].stages[1]).toEqual(older);
  const withBuild = (fields: object) => ({ ...other, build: { ...other.build, ...fields } });
  const withGem = (fields: object) => ({ ...other, skillGroups: [{ ...group, gems: [{ ...gem, ...fields }] }] });
  const withItem = (fields: object) => ({ ...other, vaultItems: [{ ...item, ...fields }] });
  const badPacket = { ...packet, slots: [null] };
  const malformed = [
    stage, null, { ...other, build: {} }, { ...other, vaultItems: [null] },
    ...[{ vars: [] }, { vars: { rage: {} } }, { conditions: {} }, { conditions: [null] },
      { stolen_mods: [null] }, { stolen_mods: [[1, 0]] }, { stolen_mods: [["Rare", "0"]] },
      { projectile: { pierced: -1 } }, { projectile: { arrow: "all" } }, { projectile: { forked: 1 } },
      { enemy_resists: {} }].map((scenario) => withBuild({ scenario })),
    ...[
      { packets: [badPacket] }, { packets: [{ ...packet, slots: [{ stat_id: "s", value: {} }] }] },
      { packets: [{ ...packet, domain: null }] }, { import_unsupported: [null] },
      { packets: [{ ...packet, provenance: { entity_id: "p", reflection: [1, 2] } }] },
      { packets: [{ ...packet, provenance: { entity_id: "p", ring: 4 } }] },
      { packets: [{ ...packet, provenance: { entity_id: "p", rolls: ["roll"] } }] },
      { socketed_jewels: [[1, [badPacket]]] }, { supports: [{ id: "s", packet: badPacket }] },
      { socketed_skills: null }, { socketed_skills: "First" }, { socketed_skills: ["First", 1] },
      { active_buffs: [null] }, { linked_support_levels: [false] }, { passive_attribute_choices: [null] },
      { life_reserved_groups: [["Buff", 1, {}]] }, { socketed_jewel_anoints: [[1, [null]]] },
    ].map(withBuild),
    { ...other, weaponSetSlotIds: [{}, { w1Packets: [badPacket] }, {}] },
    { ...other, skillGroups: [{ ...group, sets: [true, false] }] },
    ...[{ level: {} }, { nameSpec: [] }, { enabled: "false" }, { corrupted: null }].map(withGem),
    ...[{ properties: [null] }, { runes: {} }, { sockets: [] }, { quality: {} },
      { modLines: [{ ...item.modLines![0], sources: null }] }].map(withItem),
  ];
  for (const result of await Promise.all(malformed.map(withStage))) expect(result).toBeNull();
});

describe("workspaceStore history stack", () => {
  test("supports undo/redo and truncates future on new edit", () => {
    let stack: HistoryStack<number> = { past: [], future: [] };
    stack = pushHistory(stack, 1);
    stack = pushHistory(stack, 2);

    const u1 = stepUndo(stack, 3);
    expect(u1?.next).toBe(2);
    const u2 = stepUndo(u1!.stack, 2);
    expect(u2?.next).toBe(1);
    expect(stepUndo(u2!.stack, 1)).toBeNull();

    const r1 = stepRedo(u2!.stack, 1);
    expect(r1?.next).toBe(2);

    const branched = pushHistory(r1!.stack, 2);
    expect(branched.future).toEqual([]);
  });

  test("caps history length at MAX_HISTORY", () => {
    let stack: HistoryStack<number> = { past: [], future: [] };
    for (let i = 0; i < MAX_HISTORY + 10; i++) {
      stack = pushHistory(stack, i);
    }
    expect(stack.past.length).toBe(MAX_HISTORY);
    expect(stack.past[0]).toBe(10);
  });
});

describe("blank build, paper-slot mapping, formatters, and PoE2 item parser", () => {
  test("blank build starts empty without hardcoded demo presets", () => {
    const blank = createBlankBuild("Druid");
    expect(hasBuildContent(blank)).toBe(false);
    expect(blank.level).toBe(1);
    expect(blank.equipped_bases).toEqual([]);
  });

  test("replaces specific armour sub-slot without clobbering siblings", () => {
    let b = createBlankBuild("Warrior");
    b = setPaperSlotBase(b, "bodyarmour", "Metadata/Items/Armours/BodyArmours/FourBodyStr15");
    b = setPaperSlotBase(b, "helmet", "Metadata/Items/Armours/Helmets/FourHelmetStr2");
    expect(hasBuildContent(b)).toBe(true);

    const updated = setPaperSlotBase(
      b,
      "helmet",
      "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame",
    );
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
    expect(metrics).toContain("ehp");
    expect(metrics).toContain("evade_chance");

    const noEnemy = { ...withBoss, scenario: { enemy_level: 80, enemy_armour: 0 } };
    expect(selectEvalMetrics(noEnemy)).not.toContain("ehp");
    expect(selectEvalMetrics(noEnemy)).not.toContain("evade_chance");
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
    const parsed = parseRawItemText(
      "item1",
      [
        "Rarity: RARE",
        "Oblivion Charm",
        "Duelling Wand",
        "Quality: 20",
        "Sockets: S S",
        "Item Level: 82",
        "Implicits: 1",
        "Grants Skill: Level 19 Spellslinger",
        "{desecrated}+5 to Level of all Lightning Spell Skills",
        "102% increased Spell Damage",
        "Corrupted",
      ].join("\n"),
    );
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
      instance_id,
      domain: { kind: "item", slot },
      slots: [{ stat_id, value, is_local: false }],
      provenance: { entity_id, origin: "authored" },
    }));

    const replaced = setPaperSlotPacket(
      base,
      "weapon1",
      {
        instance_id: "ui_slot:weapon1",
        domain: { kind: "clipboard", slot: "weapon_main", locale: "en" },
        slots: [{ stat_id: "spell_damage_+%", value: 80, is_local: false }],
        provenance: { entity_id: "Edited Wand", origin: "authored" },
      },
      "17",
    );
    expect(replaced.packets?.map((p) => p.instance_id)).toEqual([
      "import_item_5_1_1",
      "ui_slot:weapon1",
    ]);

    const cleared = clearPaperSlotBase(base, "weapon1", undefined, "17");
    expect(cleared.packets?.map((p) => p.instance_id)).toEqual([
      "import_item_5_1_1",
    ]);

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
});
