import { expect, spyOn, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement as h } from "react";
import { createRoot } from "react-dom/client";
import { BuildPage } from "../features/build/BuildPage";
import { ComparePanel } from "../features/compare/ComparePanel";
import { CalcsPanel } from "../features/calcs/CalcsPanel";
import { BasePicker } from "../features/items/BasePicker";
import { SkillsPanel } from "../features/skills/SkillsPanel";
import { ScenarioPanel } from "../features/scenario/ScenarioPanel";
import { formatMessage, I18nProvider, MESSAGES } from "../i18n";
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
  SimulationPatch,
  WhatIfReport,
} from "./types";

function createWorkbench() {
  const window = new Window();
  const globals = {
    window,
    document: window.document,
    DOMParser: window.DOMParser,
    HTMLFieldSetElement: window.HTMLFieldSetElement,
    MutationObserver: window.MutationObserver,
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
  const button = (key: keyof typeof MESSAGES.en) =>
    [...container.querySelectorAll("button")].find((b) => b.textContent?.trim() === MESSAGES.en[key])!;
  async function close() {
    await act(async () => root.unmount());
    await window.happyDOM.close();
    for (const key of Object.keys(globals)) {
      if (saved[key]) Object.defineProperty(globalThis, key, saved[key]);
      else Reflect.deleteProperty(globalThis, key);
    }
  }
  return { container, root, button, close };
}

const stored = () => window.localStorage.getItem(WORKSPACE_STORAGE_KEY)!;

function workspaceTabs() {
  const app = createWorkbench();
  const tabs: Record<string, ReturnType<typeof useBuild>> = {};
  const adapterOverride = { async health() { return { status: "ok" }; } };
  function Probe({ id }: { id: string }) {
    tabs[id] = useBuild();
    return id === "a" ? h(BuildPage) : null;
  }
  const open = (...ids: string[]) => act(async () => app.root.render(h(I18nProvider, null,
    ids.map((id) => h(BuildProvider, { key: id, adapterOverride }, h(Probe, { id }))),
  )));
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
  return { ...app, tabs, open, restore, quotaFull };
}

test("workspace changes keep undo and redo with the active build and stage", async () => {
  const { open, tabs, container, close } = workspaceTabs();
  const remove = (index: number) => container.querySelectorAll<HTMLButtonElement>(
    `button[aria-label="${MESSAGES.en["library.delete"]}"]`,
  )[index].click();
  try {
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
  } finally {
    await close();
  }
});

test("undo and redo keep later notes and vault edits and ignore no-op changes", async () => {
  const { open, tabs, close } = workspaceTabs();
  try {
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
  } finally { await close(); }
});

test("malformed edits, partial recovery and failed replacements leave storage intact", async () => {
  const { open, tabs, quotaFull, close } = workspaceTabs();
  try {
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
    expect(JSON.parse(stored()).builds[0].stages[0].notes).toBe("unsaved");
  } finally { await close(); }
});

test.each(["local", "remote", "batched"])("a late restore preserves newer %s edits", async (kind) => {
  const { open, tabs, restore, quotaFull, close } = workspaceTabs();
  try {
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
    if (kind === "batched") expect(JSON.parse(stored()).builds[0].stages[0].notes).toBe(id);
    else expect(stored()).toBe(saved);
    expect(tabs.a.build.level).toBe(42);
    expect(tabs.a.canUndo).toBe(true);
    expect(tabs[id].notes).toBe(id);
  } finally { await close(); }
});

test("tabs merge independent edits and can back up unsaved changes after a conflict", async () => {
  const { open, tabs, button, restore, quotaFull, close } = workspaceTabs();
  const download = spyOn(URL, "createObjectURL");
  try {
    await open("a");
    const first = tabs.a.activeStageId;
    await act(async () => tabs.a.createStage("B"));
    await open("a", "b");
    await act(async () => tabs.a.selectStage(first));
    await act(async () => tabs.a.setNotes("first"));
    await act(async () => tabs.b.setNotes("second"));
    expect(tabs.b.stages.map((s) => s.notes)).toEqual(["first", "second"]);
    await act(async () => tabs.a.createBuild("new"));
    expect(JSON.parse(stored()).builds[1].stages[1].notes).toBe("second");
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
    await act(async () => button("workspace.backup").click());
    await act(async () => tabs.a.updatePoolStats({ level: 42 }));
    const attempt = async (action: "cancel" | "full" | "restore") => {
      window.confirm = () => action !== "cancel";
      quotaFull(action === "full");
      await restore(download.mock.calls[0][0] as Blob);
      expect(tabs.a.canUndo).toBe(action !== "restore");
      expect(tabs.a.saveError).toBe(action === "restore" ? null : "conflict");
      if (action !== "restore") expect(stored()).toBe(original);
    };
    await attempt("cancel");
    await attempt("full");
    await attempt("restore");
    await act(async () => tabs.b.createBuild("stale"));
    expect(tabs.b.saveError).toBe("conflict");
    expect(JSON.parse(stored()).builds[1].stages[1].notes).toBe("unsaved");
  } finally {
    download.mockRestore();
    await close();
  }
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
    const { container, root, button, close } = createWorkbench();
    let ctx!: ReturnType<typeof useBuild>;
    function Probe() {
      ctx = useBuild();
      return h(CalcsPanel);
    }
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
    const adapter = {
      async health() {
        return { status: "ok" };
      },
      async [format === "WeGame" ? "importWeGameJson" : "importBuildCode"](input: string) {
        expect(input).toBe(code);
        return imported;
      },
      async evalBatch(_build: BuildSpec, patches: SimulationPatch[][], metric_ids: string[]) {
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
      async eval(build: BuildSpec): Promise<EvalReport> {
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
      expect(ctx.saveError).toBeNull();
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
      expect(container.textContent).toContain("7.21");
      expect(container.textContent).toContain("145%");
      expect(container.textContent).toContain("120%");
      expect(container.textContent).toContain("58%");
      expect(container.textContent).toContain("31%");
      expect(container.textContent).toContain(MESSAGES.en["charm.freeze"]);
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
      const before = ctx.build;
      await act(async () => button("calcs.fullDps").click());
      const checks = container.querySelectorAll<HTMLInputElement>("input[type=checkbox]");
      expect(checks).toHaveLength(2);
      expect(checks[0].checked).toBe(format === "PoB2");
      await act(async () => {
        for (const check of checks) if (!check.checked) check.click();
      });
      expect(ctx.build).toBe(before);
      expect(ctx.skillGroups.every((g) => g.includeInFullDps)).toBe(true);
      expect(container.querySelector("tfoot td")?.textContent).toBe("200.0");
      await act(async () => ctx.undo());
      expect(ctx.skillGroups[1].includeInFullDps).toBeFalsy();
      await act(async () => ctx.redo());
      await act(async () => ctx.runEval());
      await act(async () => button("calcs.attribution").click());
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
      const elapsed = "seconds_since_enemy_hit_you";
      await act(async () => ctx.setScenarioVar(elapsed, 0));
      expect(ctx.build.scenario?.vars?.[elapsed]).toBe(0);
      await act(async () => ctx.setScenarioVar(elapsed));
      expect(ctx.build.scenario?.vars?.[elapsed]).toBeUndefined();
      if (format === "PoB2") {
        const secondGroup = ctx.skillGroups[1].id;
        await act(async () => ctx.toggleSkillGroupEnabled(secondGroup));
        await act(async () => ctx.toggleSkillGroupEnabled(secondGroup));
        expect(ctx.build.life_reserved_groups).toEqual([["Second", 20, ["SupportTest"]]]);
        expect(ctx.build.active_buff_qualities).toContainEqual(["Second", 17]);
        await act(async () => ctx.removeSkillGroup(secondGroup));
        expect(ctx.build.active_buff_qualities).not.toContainEqual(["Second", 17]);
        expect(ctx.build.life_reserved_groups).toEqual([]);

        await act(async () => ctx.undo());
        await act(async () => ctx.toggleSkillGroupEnabled(secondGroup));
        const firstGroup = ctx.activeSkillGroupId!;
        await act(async () => ctx.removeSkillGroup(firstGroup));
        expect(ctx.activeSkillGroupId).toBeNull();
        expect(ctx.build.skill_level).toBeNull();
        await act(async () => ctx.toggleSkillGroupEnabled(secondGroup));
        expect(ctx.build.skill_level).toEqual(["Second", 20]);
        await act(async () => ctx.removeSkillGroup(secondGroup));
        expect(ctx.build).toMatchObject({
          skill_level: null, skill_quality: 0, skill_set_index: 0, active_minion: null,
          linked_supports: [], linked_support_levels: [], life_reserved_groups: [],
        });
        await act(async () => ctx.undo());
        expect(ctx.build.linked_supports).toEqual(["SupportTest"]);

        await act(async () => { await ctx.importBuildCode(new File(["  ", code, "\n"], "PoB.txt")); });
        expect(ctx.skillGroups).toHaveLength(2);
        expect(ctx.build.skill_level).toEqual(imported.build.skill_level);
        const native = JSON.stringify({ ...createBlankBuild(), level: 58 });
        const previousId = ctx.activeBuildId;
        await act(async () => { await ctx.importBuildCode(new File([native], "Saved.json"), "new"); });
        expect(ctx.activeBuildId).not.toBe(previousId);
        expect(ctx.activeBuildName).toBe("Saved");
        expect(ctx.build.level).toBe(58);
        const delayed = Promise.withResolvers<string>();
        const pending = ctx.importBuildCode({ name: "Late.json", size: 5, text: () => delayed.promise } as File);
        await act(async () => ctx.selectBuild(previousId));
        delayed.resolve(native);
        await expect(pending).rejects.toThrow();
        expect(ctx.activeBuildId).toBe(previousId);
        expect(ctx.build.level).not.toBe(58);
      }
    } finally {
      await close();
    }
  });
}

test("custom modifiers report skipped lines, protect earlier edits and follow the active stage", async () => {
  const { container, root, button, close } = createWorkbench();
  let ctx!: ReturnType<typeof useBuild>;
  function Probe() {
    ctx = useBuild();
    return h(ScenarioPanel);
  }
  const slots = ["one", "two"].map((stat_id) => ({ stat_id, value: 3, is_local: false }));
  const resolved: LineDecode = { status: "resolved", slots, stat_ids: ["one", "two"], template: "", any_local: false };
  const unmatched: LineDecode = { status: "unmatched", raw_line: "unknown" };
  let request: PromiseWithResolvers<LineDecode[]>;
  let signal: AbortSignal | undefined;
  const adapter = {
    async health() { return { status: "ok" }; },
    decodeItemText(...args: Parameters<NonNullable<EngineAdapter["decodeItemText"]>>) {
      signal = args[3];
      return request.promise;
    },
  };
  const draft = () => container.querySelector("textarea")!;
  const submit = async (text: string) => {
    request = Promise.withResolvers<LineDecode[]>();
    await act(async () => {
      Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, "value")!.set!.call(draft(), text);
      draft().dispatchEvent(new window.InputEvent("input", { bubbles: true }));
    });
    await act(async () => button("scenario.customModsApply").click());
    return request;
  };
  try {
    await act(async () =>
      root.render(h(I18nProvider, null, h(BuildProvider, { adapterOverride: adapter }, h(Probe)))),
    );
    await act(async () => button("scenario.tabCustom").click());
    await act(async () => ctx.applyDecodedSlotItem("ring1", null, "other", slots, "en"));
    const other = ctx.build.packets;
    const text = "both\n\nunknown\nambiguous";
    await submit(text);
    await act(async () => request.resolve([
      resolved, unmatched, { status: "ambiguous", raw_line: "ambiguous", candidates: [] },
    ]));
    expect(ctx.build.packets?.at(-1)).toMatchObject({ instance_id: "ui_custom_mods", slots });
    expect(ctx.toast).toMatchObject({
      tone: "warning", message: formatMessage("en", "scenario.customModsPartial", { count: 1, skipped: 2 }),
    });
    expect(ctx.build.import_unsupported?.[0]).toMatchObject({ instance_id: "ui_custom_mods", value: 2 });
    const applied = ctx.build;
    const preservesDraft = async (result: LineDecode[] | null) => {
      await submit("unknown");
      await act(async () => result ? request.resolve(result) : request.reject(new Error("offline")));
      expect(ctx.build).toBe(applied);
      expect(ctx.customModsText).toBe(text);
      expect(draft().value).toBe("unknown");
      if (result) expect(ctx.toast?.tone).toBe("negative");
      else expect(container.querySelector('[role="alert"]')).not.toBeNull();
    };
    await preservesDraft([]);
    await preservesDraft([unmatched]);
    await preservesDraft([{ ...resolved, slots: [] }]);
    await preservesDraft(null);
    await submit("  ");
    expect(ctx.toast?.tone).toBe("positive");
    expect(ctx.customModsText).toBe("");
    expect(ctx.build.packets).toEqual(other);
    expect(ctx.build.import_unsupported).toEqual([]);
    await act(async () => ctx.undo());
    expect(ctx.build).toEqual(applied);
    expect(draft().value).toBe(text);

    const late = await submit("old draft");
    await act(async () => ctx.duplicateBuild(ctx.activeBuildId));
    expect(signal?.aborted).toBe(true);
    expect(draft().value).toBe(text);
    await submit("new draft");
    await act(async () => late.resolve([resolved]));
    expect(ctx.canUndo).toBe(false);
    expect(button("scenario.customModsApply").disabled).toBe(true);
    await act(async () => request.resolve([resolved]));
    expect(ctx.toast?.tone).toBe("positive");
    expect(ctx.customModsText).toBe("new draft");
    expect(ctx.build.import_unsupported).toEqual([]);

    await submit("late");
    await act(async () => ctx.createStage());
    await act(async () => request.reject(new Error("late error")));
    expect(ctx.canUndo).toBe(false);
    expect(draft().value).toBe("");
    expect(container.querySelector('[role="alert"]')).toBeNull();
    await submit("before edit");
    await act(async () => ctx.setNotes("keep this edit"));
    await act(async () => request.resolve([resolved]));
    expect(ctx.toast?.tone).toBe("warning");
    expect(ctx.notes).toBe("keep this edit");
    expect(ctx.customModsText).toBe("");
    expect(ctx.canUndo).toBe(false);
    Reflect.deleteProperty(adapter, "decodeItemText");
    await submit("missing decoder");
    expect(container.querySelector('[role="alert"]')).not.toBeNull();
    await submit("");
    expect(container.querySelector('[role="alert"]')).toBeNull();
    expect(ctx.canUndo).toBe(false);
  } finally {
    await close();
  }
});

test("What-If only displays results for the current patches, build and adapter", async () => {
  const { container, root, button, close } = createWorkbench();
  let ctx!: ReturnType<typeof useBuild>;
  function Probe() {
    ctx = useBuild();
    return h(ScenarioPanel);
  }
  const report: WhatIfReport = {
    complete: false,
    deltas: [{ metric: "armour", before: 1, after: 2, delta: 1, pct_change: 100 }],
    coverage_gate: { unsupported: [], ambiguous: ["unknown"], modeled_slots: 0, no_combat_slots: 0 },
  };
  let request = Promise.withResolvers<WhatIfReport>();
  let signal: AbortSignal | undefined;
  const render = () => {
    const adapter = {
      async health() { return { status: "ok" }; },
      whatIf(...args: Parameters<EngineAdapter["whatIf"]>) {
        signal = args[3];
        return request.promise;
      },
    };
    return act(async () =>
      root.render(h(I18nProvider, null, h(BuildProvider, { adapterOverride: adapter }, h(Probe)))),
    );
  };
  const patch = { op: "allocate_passive", graph_id: 1 } as const;
  const start = async () => {
    request = Promise.withResolvers<WhatIfReport>();
    await act(async () => { void ctx.runWhatIf(); });
    expect(ctx.whatIfLoading).toBe(true);
  };
  try {
    await render();
    await act(async () => {
      button("scenario.tabWhatIf").click();
      ctx.addWhatIfPatch(patch);
    });
    await start();
    await act(async () => request.resolve(report));
    expect(container.querySelector("caption")?.textContent).toBe(MESSAGES.en["plan.incomplete"]);
    expect(container.querySelector("tbody")).not.toBeNull();
    await act(async () => ctx.addWhatIfPatch(patch));
    expect(ctx.whatIfReport).toBeNull();
    expect(container.querySelector("tbody")).toBeNull();

    await start();
    await act(async () => ctx.removeWhatIfPatch(0));
    expect(signal?.aborted).toBe(true);
    expect(ctx.whatIfLoading).toBe(false);
    const stale = request;
    await start();
    await act(async () => stale.reject(new Error("stale error")));
    expect(ctx.whatIfError).toBeNull();
    expect(ctx.whatIfLoading).toBe(true);
    await act(async () => ctx.clearWhatIfPatches());
    await act(async () => request.resolve(report));
    expect(ctx.whatIfReport).toBeNull();
    expect(ctx.whatIfLoading).toBe(false);

    await act(async () => ctx.addWhatIfPatch(patch));
    await start();
    await act(async () => ctx.setScenarioVar("rage", 10));
    await act(async () => request.resolve(report));
    expect(ctx.whatIfReport).toBeNull();
    await start();
    await render();
    await act(async () => request.resolve(report));
    expect(ctx.whatIfReport).toBeNull();
    expect(ctx.whatIfLoading).toBe(false);
    const original = ctx.build;
    await act(async () => {
      ctx.addWhatIfPatch({ op: "allocate_passive", graph_id: 1 });
      ctx.addWhatIfPatch({ op: "set_condition", condition: "while_moving", active: true });
      ctx.addWhatIfPatch({ op: "set_scenario_var", var: "rage", value: 12 });
    });
    await act(async () => ctx.applyWhatIfToBaseline());
    expect(ctx.build.scenario?.vars?.rage).toBe(12);
    expect(ctx.build.scenario?.conditions).toContain("while_moving");
    expect(ctx.build.allocated_passives?.filter((n) => n === 1)).toEqual([1]);
    expect(ctx.whatIfPatches).toEqual([]);
    await act(async () => ctx.undo());
    expect(ctx.build).toEqual(original);
  } finally {
    await close();
  }
});

const partialReport: EvalReport = {
  complete: false,
  metrics: { combined_dps: 1 },
  coverage_gate: { unsupported: [], ambiguous: ["unknown"], modeled_slots: 0, no_combat_slots: 0 },
  active_skill_stats: {},
  trigger_rates: {},
};

test("comparison keeps pinned coverage and hides stale or failed target results", async () => {
  const { root, container, close } = createWorkbench();
  let ctx!: ReturnType<typeof useBuild>;
  function Probe() { ctx = useBuild(); return h(ComparePanel); }
  const delayed = Promise.withResolvers<EvalReport>();
  let compare = false;
  const adapter = {
    async health() { return { status: "ok" }; },
    async eval() { return compare ? delayed.promise : partialReport; },
  };
  const select = (i: number) => act(async () => {
    const target = container.querySelector("select")!;
    target.value = target.options[i]!.value;
    target.dispatchEvent(new window.Event("change", { bubbles: true }));
  });
  const firstMetric = () => container.querySelector("tbody td:nth-child(2)")?.textContent;
  try {
    await act(async () => root.render(h(I18nProvider, null, h(BuildProvider, { adapterOverride: adapter }, h(Probe)))));
    await act(async () => ctx.setMainSkill("First"));
    await act(async () => { await ctx.runEval(); });
    await act(async () => ctx.pinBaseline());
    await act(async () => ctx.duplicateStage());
    await act(async () => { await ctx.runEval(); });
    const pinned = firstMetric();
    expect(pinned).toContain("1");
    expect(container.querySelector("thead th:nth-child(2) span")).not.toBeNull();
    compare = true;
    await select(1);
    expect(firstMetric()).not.toBe(pinned);
    await act(async () => delayed.reject(new Error("comparison failed")));
    expect(container.querySelector('[role="alert"]')?.textContent).toContain("comparison failed");
    expect(firstMetric()).not.toBe(pinned);
    await select(0);
    expect(firstMetric()).toBe(pinned);
    expect(container.querySelector('[role="alert"]')).toBeNull();
  } finally { await close(); }
});

test("base rankings follow the paper slot, metric and build and keep incomplete rows separate", async () => {
  const { container, root, close } = createWorkbench();
  let ctx!: ReturnType<typeof useBuild>;
  const plans: PlanRequest[] = [];
  let request = Promise.withResolvers<CandidatePlanReport>();
  let signal: AbortSignal | undefined;
  const adapter = {
    async health() { return { status: "ok" }; },
    async eval() { return partialReport; },
    plan(req: PlanRequest, abort?: AbortSignal) {
      plans.push(req);
      signal = abort;
      return request.promise;
    },
  };
  function Probe({ slot }: { slot: "helmet" | "boots" }) {
    ctx = useBuild();
    return h(BasePicker, { planner: true, selectedSlot: slot });
  }
  const render = (slot: "helmet" | "boots") => act(async () =>
    root.render(h(I18nProvider, null, h(BuildProvider, { adapterOverride: adapter }, h(Probe, { slot })))),
  );
  const rank = () => act(async () => container.querySelector("button")!.click());
  const row = {
    id: "Boots", before: 1, after: 2, delta: 1, pct_change: 100, complete: true, unsupported_count: 0, added_unsupported_count: 0,
  };
  const report: CandidatePlanReport = {
    metric: "combined_dps", baseline: 1, baseline_complete: false, baseline_unsupported_count: 1, ranked: [],
    incomplete: [row, { ...row, id: "Unmodeled", complete: false }],
  };
  try {
    await render("helmet");
    await act(async () => ctx.setMainSkill("First"));
    await act(async () => ctx.runEval());
    expect(ctx.evalReport?.complete).toBe(false);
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

    const select = container.querySelector("select")!;
    await act(async () => {
      select.value = "armour";
      select.dispatchEvent(new window.Event("change", { bubbles: true }));
    });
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
    await act(async () => ctx.setScenarioVar("rage", 10));
    expect(statuses()).toEqual([]);
  } finally {
    await close();
  }
});

test("skill ranking sends all native links in one planner request without editing the build", async () => {
  const { root, button, close } = createWorkbench();
  const plans: PlanRequest[] = [];
  let ctx!: ReturnType<typeof useBuild>;
  function Probe() {
    ctx = useBuild();
    return h(SkillsPanel);
  }
  const adapter = {
    async health() { return { status: "ok" }; },
    async plan(req: PlanRequest): Promise<CandidatePlanReport> {
      plans.push(req);
      return {
        metric: req.metric, baseline: 1, baseline_complete: true, baseline_unsupported_count: 0,
        ranked: [], incomplete: [],
      };
    },
  };
  try {
    await act(async () =>
      root.render(h(I18nProvider, null, h(BuildProvider, { adapterOverride: adapter }, h(Probe)))),
    );
    await act(async () => ctx.setMainSkill("First"));
    const before = ctx.build;
    await act(async () => button("skills.rankAction").click());
    expect(plans).toHaveLength(1);
    expect(plans[0].kind).toBe("supports");
    const gems = plans[0].candidates.map((c) => (c as { gem: string }).gem);
    expect(gems.toSorted()).toEqual(["OtherSupport", "SupportTest"]);
    expect(ctx.build).toBe(before);
  } finally {
    await close();
  }
});
