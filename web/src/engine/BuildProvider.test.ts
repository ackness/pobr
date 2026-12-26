import { deflateSync } from "node:zlib";
import { expect, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement as h } from "react";
import { createRoot } from "react-dom/client";
import { CalcsPanel } from "../features/calcs/CalcsPanel";
import { I18nProvider, MESSAGES } from "../i18n";
import { BuildProvider, useBuild } from "./BuildProvider";
import { createBlankBuild } from "./presets";
import type { BuildSpec, EvalReport } from "./types";

const xml = `<PathOfBuilding2>
  <Build level="80" mainSocketGroup="1" className="Warrior"/>
  <Skills><SkillSet id="1">
    <Skill includeInFullDPS="true"><Gem skillId="First" statSetIndex="nil">
      <StatSetIndex grantedEffect="Unrelated" index="4"/>
      <StatSetIndex grantedEffect="First" index="2"/>
    </Gem></Skill>
    <Skill><Gem skillId="Second" level="20" quality="17" statSetIndex="2"/><Gem skillId="SupportTest" level="3"/></Skill>
  </SkillSet></Skills>
  <Items><Item id="1">Rarity: NORMAL
Axe</Item><Item id="2">Rarity: NORMAL
Bow
Implicits: 0
Unrecognized modifier</Item>
    <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 1 Swap" itemId="2"/></ItemSet>
  </Items>
</PathOfBuilding2>`;
const bundle = {
  format: "wegame",
  version: 1,
  role: { level: 80, class_name: "Warrior" },
  equipments: [
    { inventoryId: "Weapon", baseType: "Axe" },
    { inventoryId: "Weapon2", baseType: "Bow" },
  ],
  talent_tree: {},
  jewel_data: [],
  skills: [
    { baseType: "First" },
    { baseType: "Second", socketedItems: [{ baseType: "SupportTest", support: true }] },
  ],
};

for (const [format, code, first, second, packet] of [
  ["PoB2", Buffer.from(deflateSync(xml)).toString("base64url"), "1", "2", "import_item_1_0"],
  ["WeGame", JSON.stringify(bundle), "wg_eq_1", "wg_eq_2", "wg_item:0:Weapon:global"],
] as const) {
  test(`${format} import → weapon swap → skill → evaluation → undo and redo`, async () => {
    const window = new Window();
    const globals = {
      window,
      document: window.document,
      DOMParser: window.DOMParser,
      IS_REACT_ACT_ENVIRONMENT: true,
      fetch: async (url: string) => url === "/data/ui-catalog.json"
        ? Response.json({
            skills: [{ id: "SupportTest", name: "SupportTest", is_support: true, reserves_life: true }],
            passives: [], bases: [], minions: [],
          })
        : new Response(null, { status: 404 }),
    };
    const saved = Object.getOwnPropertyDescriptors(globalThis);
    Object.assign(globalThis, globals);
    const container = document.createElement("div");
    const root = createRoot(container);
    let ctx!: ReturnType<typeof useBuild>;
    function Probe() {
      ctx = useBuild();
      return h(CalcsPanel);
    }
    const evaluated: BuildSpec[] = [];
    const imported = {
      build: {
        ...createBlankBuild(),
        skill_level: ["First", 20],
        weapon_quality: [15, 0],
        equipped_bases: [["weapon_main", "Axe"]],
        packets: [{ instance_id: packet, slots: [] }],
        import_unsupported: [{ instance_id: packet, stat_id: "unknown", value: 1, reason: "unmatched_item_line" }],
        use_max_charges: [true, true, true],
        radius_jewel_grants: [[42, 840, true, "damage_+%", 5]],
        socketed_jewel_anoints: [[42, [11]]],
        active_buffs: [["Buff", 10]],
        life_reserved_groups: [["Buff", 10, ["Support"]]],
      },
      summary: { class_name: "Warrior", main_skill: "First", level: 80 },
    };
    const adapter = {
      async health() {
        return { status: "ok" };
      },
      async [format === "WeGame" ? "importWeGameJson" : "importBuildCode"](input: string) {
        expect(input).toBe(code);
        return imported;
      },
      async evalBatch(_build: BuildSpec, patches: unknown[][], metric_ids: string[]) {
        return {
          metric_ids,
          values: patches.flatMap(() =>
            metric_ids.map((m) => (m === "combined_dps" ? 100 : 7)),
          ),
          complete: patches.map(() => true),
          unsupported_counts: patches.map(() => 0),
        };
      },
      async whatIf() {
        return { complete: true, deltas: [{ metric: "combined_dps", delta: -12.25 }] };
      },
      async eval(build: BuildSpec): Promise<EvalReport> {
        evaluated.push(build);
        return {
          metrics: { combined_dps: 123.75 },
          source_stats: {
            "linked_support:0:SupportTest": [
              { stat_id: "support_stat", value: 25, is_local: false },
            ],
          },
          complete: true,
          coverage_gate: {
            unsupported: [],
            ambiguous: [],
            modeled_slots: 0,
            no_combat_slots: 0,
          },
          active_skill_stats: {},
          trigger_rates: {},
        };
      },
    };
    try {
      await act(async () =>
        root.render(
          h(I18nProvider, null, h(BuildProvider, { adapterOverride: adapter }, h(Probe))),
        ),
      );
      await act(async () => {
        await ctx.importBuildCode(code);
      });
      expect(ctx.skillGroups).toHaveLength(2);
      expect(ctx.slotItemIds.weapon1).toBe(first);
      if (format === "PoB2") expect(ctx.skillGroups[0].includeInFullDps).toBe(true);
      await act(async () => ctx.switchWeaponSet(2));
      expect(ctx.activeWeaponSet).toBe(2);
      expect(ctx.slotItemIds.weapon1).toBe(second);
      expect(ctx.build.scenario?.conditions).toContain("weapon_set_two");
      expect(ctx.build.packets).toEqual([]);
      expect(ctx.build.import_unsupported).toEqual(format === "PoB2"
        ? [{ instance_id: "ui_slot:weapon1", stat_id: "item_lines", value: 1, reason: "unresolved_item_lines" }]
        : []);
      const swapped = ctx.build;
      await act(async () => ctx.selectSkillGroup(ctx.skillGroups[1].id));
      const selected = ctx.build;
      await act(async () => ctx.runEval());
      expect(evaluated.at(-1)).toMatchObject({
        skill_level: ["Second", 20],
        linked_supports: ["SupportTest"],
        scenario: { conditions: ["weapon_set_two"] },
      });
      if (format === "PoB2")
        expect(selected).toMatchObject({
          skill_quality: 17,
          skill_set_index: 1,
          linked_support_levels: [["SupportTest", 3]],
        });
      expect(ctx.evalReport?.metrics.combined_dps).toBe(123.75);
      await act(async () => ctx.undo());
      expect(ctx.build).toEqual(swapped);
      expect(ctx.activeSkillGroupId).toBe(ctx.skillGroups[0].id);
      await act(async () => ctx.undo());
      expect(ctx.slotItemIds.weapon1).toBe(first);
      expect(ctx.build.packets).toEqual(imported.build.packets);
      await act(async () => ctx.redo());
      await act(async () => ctx.redo());
      expect(ctx.build).toEqual(selected);
      expect(ctx.canRedo).toBe(false);
      await act(async () => ctx.switchWeaponSet(1));
      expect(ctx.build.packets).toEqual(imported.build.packets);
      expect(ctx.build.import_unsupported).toEqual(imported.build.import_unsupported);
      expect(ctx.build.weapon_quality).toEqual([15, 0]);
      expect(ctx.build.equipped_bases).toEqual(imported.build.equipped_bases);
      const tab = (label: string) =>
        [...container.querySelectorAll("button")].find((b) => b.textContent === label)!;
      const before = ctx.build;
      await act(async () => tab(MESSAGES.en["calcs.fullDps"]).click());
      const checks = container.querySelectorAll<HTMLInputElement>("input[type=checkbox]");
      expect(checks).toHaveLength(2);
      expect(checks[0].checked).toBe(format === "PoB2");
      for (const check of checks) if (!check.checked) await act(async () => check.click());
      expect(ctx.build).toBe(before);
      expect(ctx.skillGroups.every((g) => g.includeInFullDps)).toBe(true);
      expect(container.querySelector("tfoot td")?.textContent).toBe("200.0");
      await act(async () => ctx.undo());
      expect(ctx.skillGroups[1].includeInFullDps).toBeFalsy();
      await act(async () => ctx.redo());
      await act(async () => ctx.runEval());
      await act(async () => tab(MESSAGES.en["calcs.attribution"]).click());
      expect(container.querySelector("details code")?.textContent).toBe("support_stat");
      expect(container.textContent).toContain("-12.3");
      await act(async () => ctx.selectSkillGroup(ctx.skillGroups[0].id));
      if (format === "PoB2") expect(ctx.build.skill_set_index).toBe(1);
      await act(async () => ctx.switchWeaponSet(2));
      await act(async () => ctx.switchWeaponSet(1));
      expect(ctx.build.import_unsupported).toEqual(imported.build.import_unsupported);
      await act(async () => ctx.setJewelSocketPackets(42, [], null));
      expect(ctx.build.radius_jewel_grants).toEqual([]);
      expect(ctx.build.socketed_jewel_anoints).toEqual([]);
      await act(async () => ctx.toggleActiveBuff("Buff"));
      expect(ctx.build.life_reserved_groups).toEqual([]);
      await act(async () => ctx.setScenarioVar("frenzy_charges", 0));
      expect(ctx.build.use_max_charges).toEqual([true, false, true]);
      expect(ctx.build.scenario?.vars?.frenzy_charges).toBeUndefined();
      if (format === "PoB2") {
        const secondGroup = ctx.skillGroups[1].id;
        await act(async () => ctx.toggleSkillGroupEnabled(secondGroup));
        await act(async () => ctx.toggleSkillGroupEnabled(secondGroup));
        expect(ctx.build.life_reserved_groups).toEqual([["Second", 20, ["SupportTest"]]]);
        await act(async () => ctx.removeSkillGroup(secondGroup));
        expect(ctx.build.life_reserved_groups).toEqual([]);
      }
    } finally {
      await act(async () => root.unmount());
      await window.happyDOM.close();
      for (const key of Object.keys(globals)) {
        if (saved[key]) Object.defineProperty(globalThis, key, saved[key]);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  });
}
