import { expect, spyOn, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement as h, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { BuildPage } from "../features/build/BuildPage";
import { ComparePanel } from "../features/compare/ComparePanel";
import { CalcsPanel } from "../features/calcs/CalcsPanel";
import { BasePicker } from "../features/items/BasePicker";
import { SkillsPanel } from "../features/skills/SkillsPanel";
import { ScenarioPanel } from "../features/scenario/ScenarioPanel";
import { formatMessage, I18nProvider, MESSAGES, type TranslationKey } from "../i18n";
import { BuildProvider, useBuild } from "./BuildProvider";
import { parseRawItemText } from "./pobXmlMeta";
import { createBlankBuild } from "./presets";
import { createBlankWorkspace, workspaceBackup, WORKSPACE_STORAGE_KEY } from "./workspaceStore";
import type {
  BuildSpec,
  CandidatePlanReport,
  EngineAdapter,
  EvalReport,
  LineDecode,
  PlanRequest,
  WhatIfReport,
} from "./types";

function fakeAdapter(overrides: Partial<EngineAdapter> = {}) {
  return {
    async health() { return { status: "ok" }; },
    ...overrides,
  } as EngineAdapter;
}

const coverageGate = (ambiguous: string[] = []) => ({
  unsupported: [],
  ambiguous,
  modeled_slots: 0,
  no_combat_slots: 0,
});

type Panel = (id: string) => ReactNode;

function createWorkbench() {
  const dom = new Window();
  const globals = {
    window: dom,
    document: dom.document,
    DOMParser: dom.DOMParser,
    HTMLFieldSetElement: dom.HTMLFieldSetElement,
    MutationObserver: dom.MutationObserver,
    IS_REACT_ACT_ENVIRONMENT: true,
    fetch: async (url: string) => url === "/data/ui-catalog.json"
      ? Response.json({
          skills: [
            { id: "SupportTest", name: "SupportTest", is_support: true, reserves_life: true, base_id: "Test" },
            { id: "OtherSupport", name: "Other", is_support: true, base_id: "Other" },
          ],
          passives: [], minions: [],
          bases: [
            { id: "Helmet", name: "Helmet", slot_group: "helmet", drop_level: 1 },
            { id: "Boots", name: "Boots", slot_group: "boots", drop_level: 1 },
          ],
        })
      : new Response(null, { status: 404 }),
  };
  const saved = Object.getOwnPropertyDescriptors(globalThis);
  Object.assign(globalThis, globals);
  const container = document.createElement("div");
  const root = createRoot(container);
  const tabs: Record<string, ReturnType<typeof useBuild>> = {};
  function Probe({ id, panel }: { id: string; panel: Panel }) {
    tabs[id] = useBuild();
    return panel(id);
  }
  const render = (adapter: EngineAdapter, panel: Panel, ids = ["a"]) => act(async () => {
    const providers = ids.map((id) => h(BuildProvider, {
      key: id,
      adapterOverride: adapter,
      children: h(Probe, { id, panel }),
    }));
    root.render(h(I18nProvider, null, providers));
  });
  const button = (key: TranslationKey) =>
    [...container.querySelectorAll("button")].find((b) => b.textContent?.trim() === MESSAGES.en[key])!;
  const click = (key: TranslationKey) => act(async () => button(key).click());
  const alert = () => container.querySelector('[role="alert"]');
  const select = (option: number | string) => act(async () => {
    const target = container.querySelector("select")!;
    target.value = typeof option === "number" ? target.options[option]!.value : option;
    target.dispatchEvent(new window.Event("change", { bubbles: true }));
  });
  async function close() {
    await act(async () => root.unmount());
    await dom.happyDOM.close();
    for (const key of Object.keys(globals)) {
      if (saved[key]) Object.defineProperty(globalThis, key, saved[key]);
      else Reflect.deleteProperty(globalThis, key);
    }
  }
  return { container, tabs, render, button, click, alert, select, [Symbol.asyncDispose]: close };
}

const stored = () => window.localStorage.getItem(WORKSPACE_STORAGE_KEY)!;
const storedNotes = (build: number, stage: number) => JSON.parse(stored()).builds[build].stages[stage].notes;

function workspaceTabs() {
  const app = createWorkbench();
  const adapter = fakeAdapter();
  const open = (...ids: string[]) => app.render(adapter, (id) => id === "a" ? h(BuildPage) : null, ids);
  const { setItem } = window.localStorage;
  const quotaFull = (full: boolean) => Object.defineProperty(window.localStorage, "setItem", {
    configurable: true,
    value: full ? () => { throw new DOMException("Full", "QuotaExceededError"); } : setItem,
  });
  const restore = (file: Blob) => act(async () => {
    const picker = app.container.querySelector<HTMLInputElement>('input[accept=".json,application/json"]')!;
    Object.defineProperty(picker, "files", { configurable: true, value: [file] });
    picker.dispatchEvent(new window.Event("change", { bubbles: true }));
  });
  return { ...app, open, restore, quotaFull };
}

test("workspace changes keep undo and redo with the active build and stage", async () => {
  await using app = workspaceTabs();
  const { open, tabs, container } = app;
  const remove = (index: number) => container.querySelectorAll<HTMLButtonElement>(
    `button[aria-label="${MESSAGES.en["library.delete"]}"]`,
  )[index].click();
  await open("a");
  const first = tabs.a.activeStageId;
  await act(async () => tabs.a.createStage("B"));
  await act(async () => {
    tabs.a.updatePoolStats({ level: 20 });
    tabs.a.updatePoolStats({ level: 30 });
    tabs.a.undo();
  });
  expect(tabs.a.build.level).toBe(20);
  window.confirm = () => false;
  await act(async () => remove(1));
  expect(tabs.a.canUndo && tabs.a.canRedo).toBe(true);
  window.confirm = () => true;
  await act(async () => { remove(1); tabs.a.redo(); });
  expect(tabs.a.canUndo || tabs.a.canRedo).toBe(false);
  expect(tabs.a.activeStageId).toBe(first);
  expect(tabs.a.stages.map((s) => s.id)).toEqual([first]);
  expect(tabs.a.build.level).toBe(1);
  await act(async () => tabs.a.updatePoolStats({ level: 42 }));
  await act(async () => { tabs.a.duplicateBuild(tabs.a.activeBuildId); tabs.a.undo(); });
  expect(tabs.a.build.level).toBe(42);
  expect(tabs.a.canUndo || tabs.a.canRedo).toBe(false);
  await act(async () => tabs.a.deleteBuild(tabs.a.activeBuildId));
  window.confirm = () => false;
  await act(async () => remove(0));
  expect(tabs.a.build.level).toBe(42);
});

test("undo and redo keep later notes and vault edits and ignore no-op changes", async () => {
  await using app = workspaceTabs();
  const { open, tabs } = app;
  await open("a");
  const item = parseRawItemText("item", "Rarity: NORMAL\nAxe");
  await act(async () => {
    tabs.a.updatePoolStats({ level: 20 });
    tabs.a.setNotes("keep");
    tabs.a.upsertVaultItem(item);
    tabs.a.undo();
  });
  expect(tabs.a.build.level).toBe(1);
  expect(tabs.a.notes).toBe("keep");
  expect(tabs.a.vaultItems).toEqual([item]);
  await act(async () => {
    tabs.a.setNotes("new");
    tabs.a.deleteVaultItem(item.id);
    tabs.a.selectSkillGroup("missing");
    tabs.a.redo();
  });
  expect(tabs.a.build.level).toBe(20);
  expect(tabs.a.notes).toBe("new");
  expect(tabs.a.vaultItems).toEqual([]);
  await act(async () => {
    tabs.a.replaceBuild(createBlankBuild(), "Imported");
    tabs.a.setNotes("import notes");
    tabs.a.undo();
  });
  expect(tabs.a.notes).toBe("new");
  await act(async () => tabs.a.redo());
  expect(tabs.a.notes).toBe("import notes");
  await act(async () => {
    tabs.a.setAscendancyName("Titan");
    tabs.a.setClassName("Witch");
    tabs.a.setAscendancyName("");
    tabs.a.undo();
  });
  expect(tabs.a.ascendancyName).toBe("Titan");
});

test("malformed edits, partial recovery and failed replacements leave storage intact", async () => {
  await using app = workspaceTabs();
  const { open, tabs, quotaFull } = app;
  await open("a");
  const saved = stored();
  const remote = JSON.parse(saved);
  const [good] = remote.builds[0].stages;
  const broken = { ...good.build, scenario: { conditions: [null] } };
  await act(async () => tabs.a.replaceBuild(broken));
  expect(tabs.a.saveError).toBe("write");
  expect(stored()).toBe(saved);
  await act(async () => tabs.a.undo());
  // A corrupt duplicate must not hide the healthy stage that follows it.
  remote.builds[0].stages.unshift({ ...good, build: broken });
  const raw = JSON.stringify(remote);
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, raw);
  await act(async () => tabs.a.setNotes("local"));
  expect(tabs.a.saveError).toBe("read");
  expect(tabs.a.notes).toBe("local");
  expect(stored()).toBe(raw);
  await open("b");
  expect(tabs.b.stages).toEqual([good]);
  expect(tabs.b.activeStageId).toBe(good.id);
  expect(tabs.b.saveError).toBe("read");
  quotaFull(true);
  await act(async () => { expect(tabs.b.retrySave()).toBe(false); });
  quotaFull(false);
  await act(async () => tabs.b.setNotes("unsaved"));
  expect(stored()).toBe(raw);
  expect(tabs.b.saveError).toBe("read");
  await act(async () => { tabs.b.retrySave(); });
  expect(storedNotes(0, 0)).toBe("unsaved");
});

test.each(["local", "remote", "batched"])("a late restore preserves newer %s edits", async (kind: string) => {
  await using app = workspaceTabs();
  const { open, tabs, restore, quotaFull } = app;
  await open("a");
  await act(async () => tabs.a.updatePoolStats({ level: 42 }));
  await open("a", "b");
  window.confirm = () => true;
  const read = Promise.withResolvers<string>();
  await restore({ size: 1, text: () => read.promise } as Blob);
  const id = kind === "remote" ? "b" : "a";
  quotaFull(kind === "local"); // Local edits may not have reached storage.
  if (kind !== "batched") await act(async () => tabs[id].setNotes(id));
  quotaFull(false);
  const saved = stored();
  await act(async () => {
    if (kind === "batched") tabs.a.setNotes(id);
    read.resolve(workspaceBackup(createBlankWorkspace("late")));
  });
  if (kind === "batched") expect(storedNotes(0, 0)).toBe(id);
  else expect(stored()).toBe(saved);
  expect(tabs.a.build.level).toBe(42);
  expect(tabs.a.canUndo).toBe(true);
  expect(tabs[id].notes).toBe(id);
});

test("tabs merge independent edits and can back up unsaved changes after a conflict", async () => {
  await using app = workspaceTabs();
  const { open, tabs, restore, quotaFull } = app;
  using download = spyOn(URL, "createObjectURL");
  await open("a");
  const first = tabs.a.activeStageId;
  await act(async () => tabs.a.createStage("B"));
  await open("a", "b");
  await act(async () => tabs.a.selectStage(first));
  await act(async () => tabs.a.setNotes("first"));
  await act(async () => tabs.b.setNotes("second"));
  expect(tabs.b.stages.map((s) => s.notes)).toEqual(["first", "second"]);
  await act(async () => tabs.a.createBuild("new"));
  expect(storedNotes(1, 1)).toBe("second");
  await act(async () => tabs.b.setNotes("changed"));
  expect(tabs.b.builds).toHaveLength(2);
  const original = stored();
  await act(async () => {
    tabs.a.selectBuild(tabs.b.activeBuildId);
    tabs.a.selectStage(tabs.b.activeStageId);
    tabs.a.setNotes("conflict");
  });
  expect(tabs.a.saveError).toBe("conflict");
  await act(async () => tabs.a.setNotes("unsaved"));
  expect(stored()).toBe(original);
  window.HTMLAnchorElement.prototype.click = () => {};
  await app.click("workspace.backup");
  await act(async () => tabs.a.updatePoolStats({ level: 42 }));
  for (const action of ["cancel", "full", "restore"]) {
    window.confirm = () => action !== "cancel";
    quotaFull(action === "full");
    await restore(download.mock.calls[0][0] as Blob);
    expect(tabs.a.canUndo).toBe(action !== "restore");
    expect(tabs.a.saveError).toBe(action === "restore" ? null : "conflict");
    if (action !== "restore") expect(stored()).toBe(original);
  }
  await act(async () => tabs.b.createBuild("stale"));
  expect(tabs.b.saveError).toBe("conflict");
  expect(storedNotes(1, 1)).toBe("unsaved");
});

const gem = (skillId: string, level: number, quality = 0, isSupport = false) => ({
  skillId, nameSpec: skillId, level, quality, isSupport, enabled: true, statSetIndex: 1,
});
const pobMeta = {
  mainSocketGroup: 1,
  activeWeaponSet: 1,
  weaponSetNodes: [[], [], []],
  hasNativeInputs: false,
  notes: "",
  skillGroups: [
    { id: "grp_1", label: "", enabled: true, mainActiveSkill: 1, includeInFullDps: true,
      gems: [gem("First", 1)] },
    { id: "grp_2", label: "", enabled: true, mainActiveSkill: 1,
      gems: [gem("Second", 20, 17), gem("SupportTest", 3, 0, true)] },
  ],
  vaultItems: {
    "1": "Rarity: NORMAL\nAxe",
    "2": "Rarity: NORMAL\nBow\nImplicits: 0\nUnrecognized modifier",
  },
  slotItemIds: { "Weapon 1": "1", "Weapon 1 Swap": "2" },
};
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
  ["PoB2", "opaque-pob-code", "1", "2", "import_item_1_0"],
  ["WeGame", JSON.stringify(bundle), "wg_eq_1", "wg_eq_2", "wg_item:0:Weapon:global"],
] as const) {
  test(`${format} import → weapon swap → skill → evaluation → undo and redo`, async () => {
    await using app = createWorkbench();
    const { container, tabs } = app;
    const evaluated: BuildSpec[] = [];
    const imported = {
      meta: format === "PoB2" ? pobMeta : undefined,
      build: {
        ...createBlankBuild(),
        skill_level: ["First", 20],
        weapon_quality: [15, 0],
        equipped_bases: [["weapon_main", "Axe"]],
        packets: [{ instance_id: packet, domain: { kind: "item", slot: "weapon_main" }, slots: [] }],
        import_unsupported: [{ instance_id: packet, stat_id: "unknown", value: 1, reason: "unmatched_item_line" }],
        use_max_charges: [true, true, true],
        radius_jewel_grants: [[42, 840, true, "damage_+%", 5]],
        socketed_jewel_anoints: [[42, [11]]],
        active_buffs: [["Buff", 10]],
        life_reserved_groups: [["Buff", 10, ["Support"]]],
      },
      summary: { class_name: "Warrior", main_skill: "First", level: 80 },
    };
    const adapter = fakeAdapter({
      async [format === "WeGame" ? "importWeGameJson" : "importBuildCode"](input: string) {
        expect(input).toBe(code);
        return imported;
      },
      async evalBatch(_build, patches, metric_ids) {
        return {
          metric_ids,
          values: patches.flatMap((row) =>
            metric_ids.map((m) => {
              if (m !== "combined_dps") return 7;
              return row.some((p) => p?.op === "remove_linked_support") ? 123.75 - 12.25 : 100;
            }),
          ),
          complete: patches.map(() => true),
          unsupported_counts: patches.map(() => 0),
          added_unsupported_counts: patches.map(() => 0),
        };
      },
      async eval(build) {
        evaluated.push(build);
        return {
          metrics: { combined_dps: 123.75 },
          self_effects: { chill: { duration_mult: 58, avoidance_pct: 31 } },
          buff_stats: { Buff: { interval_seconds: 7.2142857, area_mult: 145 } },
          flasks: [{
            base_index: 1, base_id: "Charm", trigger: "freeze", triggered: true,
            max_charges: 40, charges_used: 40, uses_from_full: 1, charges_per_minute: 0,
            charge_gain_mult: 120, duration_seconds: 3, life: 0, mana: 0, instant_pct: 0,
          }],
          source_stats: {
            "linked_support:0:SupportTest": [
              { stat_id: "support_stat", value: 25, is_local: false },
            ],
          },
          complete: true,
          coverage_gate: coverageGate(),
          active_skill_stats: {},
          trigger_rates: {},
        };
      },
    });
    await app.render(adapter, () => h(CalcsPanel));
    await act(async () => {
      await tabs.a.importBuildCode(code);
    });
    expect(tabs.a.skillGroups).toHaveLength(2);
    expect(tabs.a.slotItemIds.weapon1).toBe(first);
    if (format === "PoB2") expect(tabs.a.skillGroups[0].includeInFullDps).toBe(true);
    await act(async () => tabs.a.switchWeaponSet(2));
    expect(tabs.a.activeWeaponSet).toBe(2);
    expect(tabs.a.slotItemIds.weapon1).toBe(second);
    expect(tabs.a.build.scenario?.conditions).toContain("weapon_set_two");
    expect(tabs.a.build.packets).toEqual([]);
    expect(tabs.a.saveError).toBeNull();
    expect(tabs.a.build.import_unsupported).toEqual(format === "PoB2"
      ? [{ instance_id: "ui_slot:weapon1", stat_id: "item_lines", value: 1, reason: "unresolved_item_lines" }]
      : []);
    const swapped = tabs.a.build;
    await act(async () => tabs.a.selectSkillGroup(tabs.a.skillGroups[1].id));
    const selected = tabs.a.build;
    await act(async () => tabs.a.runEval());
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
    expect(tabs.a.evalReport?.metrics.combined_dps).toBe(123.75);
    for (const text of ["7.21", "145%", "120%", "58%", "31%", MESSAGES.en["charm.freeze"]]) {
      expect(container.textContent).toContain(text);
    }
    await act(async () => tabs.a.undo());
    expect(tabs.a.build).toEqual(swapped);
    expect(tabs.a.activeSkillGroupId).toBe(tabs.a.skillGroups[0].id);
    await act(async () => tabs.a.undo());
    expect(tabs.a.slotItemIds.weapon1).toBe(first);
    expect(tabs.a.build.packets).toEqual(imported.build.packets);
    await act(async () => tabs.a.redo());
    await act(async () => tabs.a.redo());
    expect(tabs.a.build).toEqual(selected);
    expect(tabs.a.canRedo).toBe(false);
    await act(async () => tabs.a.switchWeaponSet(1));
    expect(tabs.a.build.packets).toEqual(imported.build.packets);
    expect(tabs.a.build.import_unsupported).toEqual(imported.build.import_unsupported);
    expect(tabs.a.build.weapon_quality).toEqual([15, 0]);
    expect(tabs.a.build.equipped_bases).toEqual(imported.build.equipped_bases);
    const before = tabs.a.build;
    await app.click("calcs.fullDps");
    const checks = container.querySelectorAll<HTMLInputElement>("input[type=checkbox]");
    expect(checks).toHaveLength(2);
    expect(checks[0].checked).toBe(format === "PoB2");
    await act(async () => {
      for (const check of checks) if (!check.checked) check.click();
    });
    expect(tabs.a.build).toBe(before);
    expect(tabs.a.skillGroups.every((g) => g.includeInFullDps)).toBe(true);
    expect(container.querySelector("tfoot td")?.textContent).toBe("200.0");
    await act(async () => tabs.a.undo());
    expect(tabs.a.skillGroups[1].includeInFullDps).toBeFalsy();
    await act(async () => tabs.a.redo());
    await act(async () => tabs.a.runEval());
    await app.click("calcs.attribution");
    expect(container.querySelector("details code")?.textContent).toBe("support_stat");
    expect(container.textContent).toContain("-12.3");
    await act(async () => tabs.a.selectSkillGroup(tabs.a.skillGroups[0].id));
    if (format === "PoB2") expect(tabs.a.build.skill_set_index).toBe(1);
    await act(async () => tabs.a.switchWeaponSet(2));
    await act(async () => tabs.a.switchWeaponSet(1));
    expect(tabs.a.build.import_unsupported).toEqual(imported.build.import_unsupported);
    await act(async () => tabs.a.setJewelSocketPackets(42, [], null));
    expect(tabs.a.build.radius_jewel_grants).toEqual([]);
    expect(tabs.a.build.socketed_jewel_anoints).toEqual([]);
    await act(async () => tabs.a.toggleActiveBuff("Buff"));
    expect(tabs.a.build.life_reserved_groups).toEqual([]);
    await act(async () => tabs.a.setScenarioVar("frenzy_charges", 0));
    expect(tabs.a.build.use_max_charges).toEqual([true, false, true]);
    expect(tabs.a.build.scenario?.vars?.frenzy_charges).toBeUndefined();
    const elapsed = "seconds_since_enemy_hit_you";
    await act(async () => tabs.a.setScenarioVar(elapsed, 0));
    expect(tabs.a.build.scenario?.vars?.[elapsed]).toBe(0);
    await act(async () => tabs.a.setScenarioVar(elapsed));
    expect(tabs.a.build.scenario?.vars?.[elapsed]).toBeUndefined();
    if (format === "PoB2") {
      const secondGroup = tabs.a.skillGroups[1].id;
      await act(async () => tabs.a.toggleSkillGroupEnabled(secondGroup));
      await act(async () => tabs.a.toggleSkillGroupEnabled(secondGroup));
      expect(tabs.a.build.life_reserved_groups).toEqual([["Second", 20, ["SupportTest"]]]);
      expect(tabs.a.build.active_buff_qualities).toContainEqual(["Second", 17]);
      await act(async () => tabs.a.removeSkillGroup(secondGroup));
      expect(tabs.a.build.active_buff_qualities).not.toContainEqual(["Second", 17]);
      expect(tabs.a.build.life_reserved_groups).toEqual([]);

      await act(async () => tabs.a.undo());
      await act(async () => tabs.a.toggleSkillGroupEnabled(secondGroup));
      const firstGroup = tabs.a.activeSkillGroupId!;
      await act(async () => tabs.a.removeSkillGroup(firstGroup));
      expect(tabs.a.activeSkillGroupId).toBeNull();
      expect(tabs.a.build.skill_level).toBeNull();
      await act(async () => tabs.a.toggleSkillGroupEnabled(secondGroup));
      expect(tabs.a.build.skill_level).toEqual(["Second", 20]);
      await act(async () => tabs.a.removeSkillGroup(secondGroup));
      expect(tabs.a.build).toMatchObject({
        skill_level: null, skill_quality: 0, skill_set_index: 0, active_minion: null,
        linked_supports: [], linked_support_levels: [], life_reserved_groups: [],
      });
      await act(async () => tabs.a.undo());
      expect(tabs.a.build.linked_supports).toEqual(["SupportTest"]);

      await act(async () => { await tabs.a.importBuildCode(new File(["  ", code, "\n"], "PoB.txt")); });
      expect(tabs.a.skillGroups).toHaveLength(2);
      expect(tabs.a.build.skill_level).toEqual(imported.build.skill_level);
      const native = JSON.stringify({ ...createBlankBuild(), level: 58 });
      const previousId = tabs.a.activeBuildId;
      await act(async () => { await tabs.a.importBuildCode(new File([native], "Saved.json"), "new"); });
      expect(tabs.a.activeBuildId).not.toBe(previousId);
      expect(tabs.a.activeBuildName).toBe("Saved");
      expect(tabs.a.build.level).toBe(58);
      const delayed = Promise.withResolvers<string>();
      const pending = tabs.a.importBuildCode({ name: "Late.json", size: 5, text: () => delayed.promise } as File);
      await act(async () => tabs.a.selectBuild(previousId));
      delayed.resolve(native);
      await expect(pending).rejects.toThrow();
      expect(tabs.a.activeBuildId).toBe(previousId);
      expect(tabs.a.build.level).not.toBe(58);
    }
  });
}

test("exact enemy rarity switches in one edit and leaves the broader condition independent", async () => {
  await using app = createWorkbench();
  await app.render(fakeAdapter(), () => h(ScenarioPanel));
  const { tabs, container } = app;
  const toggle = (key: TranslationKey) => act(async () => [...container.querySelectorAll("label")]
    .find((label) => label.textContent?.trim() === MESSAGES.en[key])!.querySelector<HTMLElement>('[role="switch"]')!.click());
  const conditions = () => tabs.a.build.scenario?.conditions;
  await toggle("cond.enemy_rare_or_unique");
  for (const rarity of ["enemy_magic", "enemy_rare", "enemy_unique"] as const) {
    await toggle(`cond.${rarity}`);
    expect(conditions()).toEqual(["enemy_rare_or_unique", rarity]);
  }
  await act(async () => tabs.a.undo());
  expect(conditions()).toEqual(["enemy_rare_or_unique", "enemy_rare"]);
  await toggle("cond.enemy_rare");
  expect(conditions()).toEqual(["enemy_rare_or_unique"]);
});

test("custom modifiers report skipped lines, protect earlier edits and follow the active stage", async () => {
  await using app = createWorkbench();
  const { container, tabs, button } = app;
  const slots = ["one", "two"].map((stat_id) => ({ stat_id, value: 3, is_local: false }));
  const resolved: LineDecode = { status: "resolved", slots, stat_ids: ["one", "two"], template: "", any_local: false };
  const unmatched: LineDecode = { status: "unmatched", raw_line: "unknown" };
  let request: PromiseWithResolvers<LineDecode[]>;
  let signal: AbortSignal | undefined;
  const adapter = fakeAdapter({
    decodeItemText(_text, _locale, _slot, abort) {
      signal = abort;
      return request.promise;
    },
  });
  const draft = () => container.querySelector("textarea")!;
  const submit = async (text: string) => {
    request = Promise.withResolvers<LineDecode[]>();
    await act(async () => {
      Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, "value")!.set!.call(draft(), text);
      draft().dispatchEvent(new window.InputEvent("input", { bubbles: true }));
    });
    await app.click("scenario.customModsApply");
    return request;
  };
  await app.render(adapter, () => h(ScenarioPanel));
  await app.click("scenario.tabCustom");
  await act(async () => tabs.a.applyDecodedSlotItem("ring1", null, "other", slots, "en"));
  const other = tabs.a.build.packets;
  const text = "both\n\nunknown\nambiguous";
  await submit(text);
  await act(async () => request.resolve([
    resolved, unmatched, { status: "ambiguous", raw_line: "ambiguous", candidates: [] },
  ]));
  expect(tabs.a.build.packets?.at(-1)).toMatchObject({ instance_id: "ui_custom_mods", slots });
  expect(tabs.a.toast).toMatchObject({
    tone: "warning", message: formatMessage("en", "scenario.customModsPartial", { count: 1, skipped: 2 }),
  });
  expect(tabs.a.build.import_unsupported?.[0]).toMatchObject({ instance_id: "ui_custom_mods", value: 2 });
  const applied = tabs.a.build;
  for (const result of [[], [unmatched], [{ ...resolved, slots: [] }], null]) {
    await submit("unknown");
    await act(async () => result ? request.resolve(result) : request.reject(new Error("offline")));
    expect(tabs.a.build).toBe(applied);
    expect(tabs.a.customModsText).toBe(text);
    expect(draft().value).toBe("unknown");
    if (result) expect(tabs.a.toast?.tone).toBe("negative");
    else expect(app.alert()).not.toBeNull();
  }
  await submit("  ");
  expect(tabs.a.toast?.tone).toBe("positive");
  expect(tabs.a.customModsText).toBe("");
  expect(tabs.a.build.packets).toEqual(other);
  expect(tabs.a.build.import_unsupported).toEqual([]);
  await act(async () => tabs.a.undo());
  expect(tabs.a.build).toEqual(applied);
  expect(draft().value).toBe(text);

  const late = await submit("old draft");
  await act(async () => tabs.a.duplicateBuild(tabs.a.activeBuildId));
  expect(signal?.aborted).toBe(true);
  expect(draft().value).toBe(text);
  await submit("new draft");
  await act(async () => late.resolve([resolved]));
  expect(tabs.a.canUndo).toBe(false);
  expect(button("scenario.customModsApply").disabled).toBe(true);
  await act(async () => request.resolve([resolved]));
  expect(tabs.a.toast?.tone).toBe("positive");
  expect(tabs.a.customModsText).toBe("new draft");
  expect(tabs.a.build.import_unsupported).toEqual([]);

  await submit("late");
  await act(async () => tabs.a.createStage());
  await act(async () => request.reject(new Error("late error")));
  expect(tabs.a.canUndo).toBe(false);
  expect(draft().value).toBe("");
  expect(app.alert()).toBeNull();
  await submit("before edit");
  await act(async () => tabs.a.setNotes("keep this edit"));
  await act(async () => request.resolve([resolved]));
  expect(tabs.a.toast?.tone).toBe("warning");
  expect(tabs.a.notes).toBe("keep this edit");
  expect(tabs.a.customModsText).toBe("");
  expect(tabs.a.canUndo).toBe(false);
  Reflect.deleteProperty(adapter, "decodeItemText");
  await submit("missing decoder");
  expect(app.alert()).not.toBeNull();
  await submit("");
  expect(app.alert()).toBeNull();
  expect(tabs.a.canUndo).toBe(false);
});

test("What-If only displays results for the current patches, build and adapter", async () => {
  await using app = createWorkbench();
  const { container, tabs, button } = app;
  const report: WhatIfReport = {
    complete: false,
    deltas: [{ metric: "armour", before: 1, after: 2, delta: 1, pct_change: 100 }],
    coverage_gate: coverageGate(["unknown"]),
  };
  let request = Promise.withResolvers<WhatIfReport>();
  let signal: AbortSignal | undefined;
  const render = () => {
    const adapter = fakeAdapter({
      whatIf(_build, _patches, _metrics, abort) {
        signal = abort;
        return request.promise;
      },
    });
    return app.render(adapter, () => h(ScenarioPanel));
  };
  const patch = { op: "allocate_passive", graph_id: 1 } as const;
  const start = async () => {
    request = Promise.withResolvers<WhatIfReport>();
    await act(async () => { void tabs.a.runWhatIf(); });
    expect(tabs.a.whatIfLoading).toBe(true);
  };
  await render();
  await act(async () => {
    button("scenario.tabWhatIf").click();
    tabs.a.addWhatIfPatch(patch);
  });
  await start();
  await act(async () => request.resolve(report));
  expect(container.querySelector("caption")?.textContent).toBe(MESSAGES.en["plan.incomplete"]);
  expect(container.querySelector("tbody")).not.toBeNull();
  await act(async () => tabs.a.addWhatIfPatch(patch));
  expect(tabs.a.whatIfReport).toBeNull();
  expect(container.querySelector("tbody")).toBeNull();

  await start();
  await act(async () => tabs.a.removeWhatIfPatch(0));
  expect(signal?.aborted).toBe(true);
  expect(tabs.a.whatIfLoading).toBe(false);
  const stale = request;
  await start();
  await act(async () => stale.reject(new Error("stale error")));
  expect(tabs.a.whatIfError).toBeNull();
  expect(tabs.a.whatIfLoading).toBe(true);
  await act(async () => tabs.a.clearWhatIfPatches());
  await act(async () => request.resolve(report));
  expect(tabs.a.whatIfReport).toBeNull();
  expect(tabs.a.whatIfLoading).toBe(false);

  await act(async () => tabs.a.addWhatIfPatch(patch));
  await start();
  await act(async () => tabs.a.setScenarioVar("rage", 10));
  await act(async () => request.resolve(report));
  expect(tabs.a.whatIfReport).toBeNull();
  await start();
  await render();
  await act(async () => request.resolve(report));
  expect(tabs.a.whatIfReport).toBeNull();
  expect(tabs.a.whatIfLoading).toBe(false);
  const original = tabs.a.build;
  await act(async () => {
    tabs.a.addWhatIfPatch({ op: "allocate_passive", graph_id: 1 });
    tabs.a.addWhatIfPatch({ op: "set_condition", condition: "while_moving", active: true });
    tabs.a.addWhatIfPatch({ op: "set_scenario_var", var: "rage", value: 12 });
  });
  await act(async () => tabs.a.applyWhatIfToBaseline());
  expect(tabs.a.build.scenario?.vars?.rage).toBe(12);
  expect(tabs.a.build.scenario?.conditions).toContain("while_moving");
  expect(tabs.a.build.allocated_passives?.filter((n) => n === 1)).toEqual([1]);
  expect(tabs.a.whatIfPatches).toEqual([]);
  await act(async () => tabs.a.undo());
  expect(tabs.a.build).toEqual(original);
});

const partialReport: EvalReport = {
  complete: false,
  metrics: { combined_dps: 1 },
  coverage_gate: coverageGate(["unknown"]),
  active_skill_stats: {},
  trigger_rates: {},
};

test("comparison keeps pinned coverage and hides stale or failed target results", async () => {
  await using app = createWorkbench();
  const { container, tabs } = app;
  const delayed = Promise.withResolvers<EvalReport>();
  let compare = false;
  const adapter = fakeAdapter({
    async eval() { return compare ? delayed.promise : partialReport; },
  });
  const firstMetric = () => container.querySelector("tbody td:nth-child(2)")?.textContent;
  await app.render(adapter, () => h(ComparePanel));
  await act(async () => tabs.a.setMainSkill("First"));
  await act(async () => { await tabs.a.runEval(); });
  await act(async () => tabs.a.pinBaseline());
  await act(async () => tabs.a.duplicateStage());
  await act(async () => { await tabs.a.runEval(); });
  const pinned = firstMetric();
  expect(pinned).toContain("1");
  expect(container.querySelector("thead th:nth-child(2) span")).not.toBeNull();
  compare = true;
  await app.select(1);
  expect(firstMetric()).not.toBe(pinned);
  await act(async () => delayed.reject(new Error("comparison failed")));
  expect(app.alert()?.textContent).toContain("comparison failed");
  expect(firstMetric()).not.toBe(pinned);
  await app.select(0);
  expect(firstMetric()).toBe(pinned);
  expect(app.alert()).toBeNull();
});

test("base rankings follow the paper slot, metric and build and keep incomplete rows separate", async () => {
  await using app = createWorkbench();
  const { container, tabs } = app;
  const plans: PlanRequest[] = [];
  let request = Promise.withResolvers<CandidatePlanReport>();
  let signal: AbortSignal | undefined;
  const adapter = fakeAdapter({
    async eval() { return partialReport; },
    plan(req, abort) {
      plans.push(req);
      signal = abort;
      return request.promise;
    },
  });
  const render = (selectedSlot: "helmet" | "boots") =>
    app.render(adapter, () => h(BasePicker, { planner: true, selectedSlot }));
  const rank = () => act(async () => container.querySelector("button")!.click());
  const row = {
    id: "Boots", before: 1, after: 2, delta: 1, pct_change: 100, complete: true, unsupported_count: 0, added_unsupported_count: 0,
  };
  const report: CandidatePlanReport = {
    metric: "combined_dps", baseline: 1, baseline_complete: false, baseline_unsupported_count: 1, ranked: [],
    incomplete: [row, { ...row, id: "Unmodeled", complete: false }],
  };
  await render("helmet");
  await act(async () => tabs.a.setMainSkill("First"));
  await act(async () => tabs.a.runEval());
  expect(tabs.a.evalReport?.complete).toBe(false);
  await rank();
  expect(plans[0].candidates).toEqual(["Helmet"]);
  const stale = request;
  await render("boots");
  expect(signal?.aborted).toBe(true);
  request = Promise.withResolvers<CandidatePlanReport>();
  await rank();
  expect(plans[1].candidates).toEqual(["Boots"]);
  await act(async () => request.resolve(report));
  await act(async () => stale.resolve({
    ...report, baseline_complete: true, ranked: [{ ...row, id: "Helmet" }], incomplete: [],
  }));
  expect(container.textContent).not.toContain("Helmet");
  expect(container.textContent).toContain(MESSAGES.en["plan.noResults"]);
  const statuses = () =>
    [...container.querySelectorAll("tbody td:nth-child(5)")].map((c) => c.textContent);
  expect(statuses()).toEqual([MESSAGES.en["plan.incomplete"], MESSAGES.en["plan.incomplete"]]);

  await app.select("armour");
  expect(statuses()).toEqual([]);
  request = Promise.withResolvers<CandidatePlanReport>();
  await rank();
  expect(plans[2].metric).toBe("armour");
  await act(async () => request.resolve({
    ...report,
    metric: "armour",
    baseline_complete: true,
    ranked: [row],
    incomplete: [report.incomplete[1]],
  }));
  expect(statuses()).toEqual([MESSAGES.en["plan.complete"], MESSAGES.en["plan.incomplete"]]);
  await act(async () => tabs.a.setScenarioVar("rage", 10));
  expect(statuses()).toEqual([]);
});

test("skill ranking sends all native links in one planner request without editing the build", async () => {
  await using app = createWorkbench();
  const { tabs } = app;
  const plans: PlanRequest[] = [];
  const adapter = fakeAdapter({
    async plan(req) {
      plans.push(req);
      return {
        metric: req.metric, baseline: 1, baseline_complete: true, baseline_unsupported_count: 0,
        ranked: [], incomplete: [],
      };
    },
  });
  await app.render(adapter, () => h(SkillsPanel));
  await act(async () => tabs.a.setMainSkill("First"));
  const before = tabs.a.build;
  await app.click("skills.rankAction");
  expect(plans).toHaveLength(1);
  expect(plans[0].kind).toBe("supports");
  const gems = plans[0].candidates.map((c) => (c as { gem: string }).gem);
  expect(gems.toSorted()).toEqual(["OtherSupport", "SupportTest"]);
  expect(tabs.a.build).toBe(before);
});
