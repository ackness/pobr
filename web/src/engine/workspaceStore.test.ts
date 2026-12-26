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

test("workspace backups round-trip all stages and reject partial or oversized input", async () => {
  const ws = createBlankWorkspace("A");
  const build = ws.builds[0], stage = build.stages[0];
  const other = createBlankStage(createBlankBuild(), "B");
  other.vaultItems = [parseRawItemText("item", "Rarity: NORMAL\nAxe")];
  build.stages.push(other);
  const json = workspaceBackup(ws);
  const read = (text: string) => readWorkspaceBackup(new Blob([text]));
  expect(await read(json)).toEqual(ws);
  expect(await read(JSON.stringify(stage.build))).toBeNull();
  expect(await read(JSON.stringify({ ...JSON.parse(json), version: 2 }))).toBeNull();
  expect(await readWorkspaceBackup({ size: MAX_WORKSPACE_BYTES + 1, text: async () => json } as Blob)).toBeNull();
  for (const invalid of [stage, null, { ...other, build: {} }, { ...other, vaultItems: [null] }]) {
    build.stages[1] = invalid as typeof stage;
    expect(await read(workspaceBackup(ws))).toBeNull();
  }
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
    base.packets = [
      {
        instance_id: "import_item_17_1_1",
        domain: { kind: "item", slot: "weapon_main" },
        slots: [{ stat_id: "spell_damage_+%", value: 50, is_local: false }],
        provenance: { entity_id: "import_item_17", origin: "authored" },
      },
      {
        instance_id: "import_item_17_2_2",
        domain: { kind: "item", slot: "weapon_main" },
        slots: [{ stat_id: "cast_speed_+%", value: 20, is_local: false }],
        provenance: { entity_id: "import_item_17", origin: "authored" },
      },
      {
        instance_id: "import_item_5_1_1",
        domain: { kind: "item", slot: "armour" },
        slots: [{ stat_id: "base_maximum_life", value: 100, is_local: false }],
        provenance: { entity_id: "import_item_5", origin: "authored" },
      },
    ];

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
