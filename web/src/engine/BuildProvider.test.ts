import { deflateSync } from "node:zlib";
import { expect, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement as h } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../i18n";
import { BuildProvider, useBuild } from "./BuildProvider";
import { createBlankBuild } from "./presets";
import type { BuildSpec, EvalReport } from "./types";

const xml = `<PathOfBuilding2>
  <Build level="80" mainSocketGroup="1" className="Warrior"/>
  <Skills><SkillSet id="1">
    <Skill includeInFullDPS="true"><Gem skillId="First"/></Skill>
    <Skill><Gem skillId="Second" quality="17" statSetIndex="2"/><Gem skillId="SupportTest" level="3"/></Skill>
  </SkillSet></Skills>
  <Items><Item id="1">Rarity: NORMAL
Axe</Item><Item id="2">Rarity: NORMAL
Bow</Item>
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
      fetch: async () => new Response(null, { status: 404 }),
    };
    const saved = Object.getOwnPropertyDescriptors(globalThis);
    Object.assign(globalThis, globals);
    const root = createRoot(document.createElement("div"));
    let ctx!: ReturnType<typeof useBuild>;
    function Probe() {
      ctx = useBuild();
      return null;
    }
    const evaluated: BuildSpec[] = [];
    const imported = {
      build: {
        ...createBlankBuild(),
        skill_level: ["First", 20],
        weapon_quality: [15, 0],
        equipped_bases: [["weapon_main", "Axe"]],
        packets: [{ instance_id: packet, slots: [] }],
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
      async eval(build: BuildSpec): Promise<EvalReport> {
        evaluated.push(build);
        return {
          metrics: { combined_dps: 123.75 },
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
      expect(ctx.build.weapon_quality).toEqual([15, 0]);
      expect(ctx.build.equipped_bases).toEqual(imported.build.equipped_bases);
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
