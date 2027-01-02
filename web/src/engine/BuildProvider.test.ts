import { expect, mock, spyOn, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement as h, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { BuildPage } from "../features/build/BuildPage";
import { OverviewPanel } from "../features/overview/OverviewPanel";
import { ResultsRail } from "../features/results/ResultsRail";
import { ComparePanel } from "../features/compare/ComparePanel";
import { CalcsPanel } from "../features/calcs/CalcsPanel";
import { BasePicker } from "../features/items/BasePicker";
import { SkillsPanel } from "../features/skills/SkillsPanel";
import { SkillPicker } from "../features/skills/SkillControls";
import { formatSkillTypeRpn } from "../features/skills/skillTags";
import { formatOtherCost } from "../features/skills/GemDetailCard";
import { ScenarioPanel } from "../features/scenario/ScenarioPanel";
import { NotesPanel } from "../features/notes/NotesPanel";
import { formatMessage, I18nProvider, MESSAGES, type TranslationKey } from "../i18n";
import { BuildProvider, useBuild } from "./BuildProvider";
import { coverageTone, formatCoverageLabel } from "./coverage";
import { parseRawItemText, type ParsedSkillGroup } from "./pobXmlMeta";
import { createBlankBuild, hasBuildContent } from "./presets";
import {
  applySkillGroupToBuild,
  enabledActiveGem,
  groupFields,
  isGroupBuffSuppressed,
  suppressionKey,
  syncSkillGroups,
} from "./skillGroups";
import { switchWeapons } from "./weaponSets";
import { buildCatalogIndex } from "./catalog";
import { createBlankStage, createBlankWorkspace, workspaceBackup, WORKSPACE_STORAGE_KEY } from "./workspaceStore";
import type {
  BuildSpec,
  CandidatePlanReport,
  EngineAdapter,
  EvalReport,
  LineDecode,
  PlanRequest,
  WhatIfReport,
} from "./types";

// Only independent edits get their own act. Batched changes share an explicit callback.
function edit<Args extends unknown[], Result>(change: (...args: Args) => Result, ...args: Args) {
  return act(async () => change(...args));
}

function pendingRequest<T>() {
  const { promise, resolve, reject } = Promise.withResolvers<T>();
  const wait = mock((_signal?: AbortSignal) => promise);
  return {
    wait,
    get aborted() { return wait.mock.lastCall?.[0]?.aborted; },
    resolve: (value: T) => edit(resolve, value),
    reject: (message: string) => edit(reject, new Error(message)),
  };
}

const coverageGate = (ambiguous: string[]) => ({
  unsupported: [], ambiguous, modeled_slots: 0, no_combat_slots: 0,
});
const evaluation = (combined_dps: number, ambiguous: string[] = []): EvalReport => ({
  complete: ambiguous.length === 0,
  metrics: { combined_dps },
  coverage_gate: coverageGate(ambiguous),
  active_skill_stats: {},
  trigger_rates: {},
});
const partialReport = evaluation(1, ["unknown"]);

const en = MESSAGES.en;

function createWorkbench(overrides: Partial<EngineAdapter> = {}) {
  const adapter = { health: async () => ({ status: "ok" }), ...overrides } as EngineAdapter;
  const dom = new Window();
  Object.assign(dom.HTMLElement.prototype, {
    showPopover() {},
    hidePopover() {},
    checkVisibility: () => true,
    getClientRects: () => [new dom.DOMRect(0, 0, 20, 20)],
  });
  const globals: Record<string, unknown> = {
    window: dom,
    document: dom.document,
    DOMParser: dom.DOMParser,
    ...Object.fromEntries(
      [
        "Node", "NodeFilter", "Element", "DOMRect", "ShadowRoot", "MutationObserver",
        "ResizeObserver", "KeyboardEvent", "MouseEvent", "Event",
        ...Object.keys(dom).filter((key) => /^HTML\w*Element$/.test(key)),
      ].map((key) => [key, Reflect.get(dom, key)]),
    ),
    getComputedStyle: dom.getComputedStyle.bind(dom),
    requestAnimationFrame: dom.requestAnimationFrame.bind(dom),
    cancelAnimationFrame: dom.cancelAnimationFrame.bind(dom),
    IS_REACT_ACT_ENVIRONMENT: true,
    fetch: async (url: string) => url === "/data/ui-catalog.json"
      ? Response.json({
          skills: [
            { id: "Multi", name: "Multi", stat_sets: [
              { index: 0, set_id: "Base" }, { index: 2, set_id: "Cold", label: "Cold-Infused" },
              { index: 7, set_id: "LastHit" },
            ] },
            { id: "Single", name: "Single", stat_sets: [{ index: 0, set_id: "Only" }] },
            { id: "Captured", name: "Captured", types: ["CreatesMinion", "MultipleReservation"] },
            { id: "Ordinary", name: "Ordinary", types: ["CreatesMinion"] },
            { id: "ArcPlayer", name: "Arc", stat_sets: [{ index: 0, set_id: "Arc" }] },
            { id: "EnfeeblePlayer", name: "Enfeeble", is_curse: true, types: ["AppliesCurse", "Spell"] },
            { id: "TemporalChainsPlayer", name: "Temporal Chains", is_curse: true, types: ["AppliesCurse", "Spell"] },
            { id: "HeraldOfIcePlayer", name: "Herald of Ice", is_buff: true, types: ["Buff", "Herald"] },
            { id: "BlasphemyPlayer", name: "Blasphemy", types: ["Aura", "Buff", "IsBlasphemy", "Meta", "Persistent"] },
            { id: "SupportTest", name: "SupportTest", is_support: true, reserves_life: true, base_id: "Test" },
            { id: "OtherSupport", name: "Other", is_support: true, base_id: "Other" },
          ],
          classes: [
            { name: "Warrior", ascendancies: [{ id: "Warrior1", name: "Titan" }] },
            { name: "Witch", ascendancies: [
              { id: "Witch3", name: "Lich" },
              { id: "Witch3b", name: "Abyssal Lich", variant: {
                base: "Witch3", overrides: { 2: [12, { key: "alternate", name: "Life", stats: ["+10 Life"] }] },
              } },
            ] },
          ],
          passives: [
            { id: 1, kind: "ascendancy_start", asc: "Witch3", x: 10, y: 1, out: [2] },
            { id: 2, key: "base", name: "Mana", icon: "base", kind: "normal", asc: "Witch3", x: 3, y: 2, out: [1] },
          ],
          minions: [],
          bases: ["Helmet", "Boots"].map((id) => ({
            id, name: id, slot_group: id.toLowerCase(), drop_level: 1,
          })),
        })
      : url === "/data/locale-en.json"
        ? Response.json({
            csd: [
              {
                ids: ["additional_all_attributes"],
                branches: [{ conditions: ["#"], template: "{0:+d} to all [Attributes|Attributes]" }],
              },
              {
                ids: ["local_socketed_items_effect_+%"],
                branches: [{ conditions: ["1|#"], template: "{0}% increased effect of Socketed Items" }],
              },
            ],
          })
        : new Response(null, { status: 404 }),
  };
  const saved = Object.getOwnPropertyDescriptors(globalThis);
  Object.assign(globalThis, globals);
  const container = document.createElement("div");
  document.body.appendChild(container);
  const root = createRoot(container);
  const tabs: Record<string, ReturnType<typeof useBuild>> = {};
  function Probe({ id, panel }: { id: string; panel: ReactNode }) {
    tabs[id] = useBuild();
    return id === "a" ? panel : null;
  }
  const render = (panel: ReactNode, { ids = ["a"], adapterOverride = adapter } = {}) => edit(() => {
    const providers = ids.map((id) => h(BuildProvider, {
      key: id,
      adapterOverride,
      children: h(Probe, { id, panel }),
    }));
    root.render(h(I18nProvider, null, providers));
    return tabs;
  });
  const query = container.querySelector.bind(container);
  const queryAll = container.querySelectorAll.bind(container);
  const button = (key: TranslationKey) =>
    [...queryAll("button")].find((b) => b.textContent?.trim() === en[key])!;
  const click = (key: TranslationKey) => edit(() => button(key).click());
  const alert = () => query('[role="alert"]');
  const select = (option: number | string) => edit(() => {
    const target = query("select")!;
    target.value = typeof option === "number" ? target.options[option]!.value : option;
    target.dispatchEvent(new window.Event("change", { bubbles: true }));
  });
  async function close() {
    await edit(() => root.unmount());
    container.remove();
    await dom.happyDOM.close();
    for (const key of Object.keys(globals)) {
      if (saved[key]) Object.defineProperty(globalThis, key, saved[key]);
      else Reflect.deleteProperty(globalThis, key);
    }
  }
  return { adapter, container, render, query, queryAll, button, click, alert, select, [Symbol.asyncDispose]: close };
}

const stored = () => window.localStorage.getItem(WORKSPACE_STORAGE_KEY)!;
const storedNotes = (build: number, stage: number) => JSON.parse(stored()).builds[build].stages[stage].notes;

function workspaceTabs() {
  const app = createWorkbench();
  const open = (ids?: string[]) => app.render(h(BuildPage), { ids });
  const storage = window.localStorage;
  const setItem = mock(storage.setItem.bind(storage));
  Object.defineProperty(storage, "setItem", { configurable: true, value: setItem });
  const failNextSave = () => setItem.mockImplementationOnce(() => {
    throw new DOMException("Full", "QuotaExceededError");
  });
  const restore = (file: Blob) => edit(() => {
    const picker = app.query<HTMLInputElement>('input[accept=".json,application/json"]')!;
    Object.defineProperty(picker, "files", { configurable: true, value: [file] });
    picker.dispatchEvent(new window.Event("change", { bubbles: true }));
  });
  return { ...app, open, restore, failNextSave };
}

test("ascendancy variants share positions and use the selected effects for previews, exports and undo", async () => {
  await using app = createWorkbench({
    exportBuildCode: async (doc) => JSON.stringify(doc.build.passive_variant_overrides),
  });
  const tabs = await app.render(null);
  const reward: [number, number] = [22820, 59392];
  await edit(tabs.a.replaceBuild, { ...createBlankBuild("Witch"), passive_variant_overrides: [reward] });
  await edit(tabs.a.setAscendancyName, "Witch3b");
  const nodes = tabs.a.catalog!.passiveById;
  expect(nodes.get(1)).toMatchObject({ asc: "Witch3b", out: [2] });
  expect(tabs.a.localizePassive(1)).toBe("Abyssal Lich");
  expect(nodes.get(2)).toMatchObject({ asc: "Witch3b", key: "alternate", icon: "", stats: ["+10 Life"], x: 3, y: 2 });
  expect(tabs.a.build.passive_variant_overrides).toEqual([reward, [2, 12]]);
  await edit(tabs.a.setPassiveNodes, [2]);
  expect(JSON.parse(await tabs.a.exportBuildCode())).toEqual([reward, [2, 12]]);
  // Reimporting native effects must not apply a second copy.
  await edit(tabs.a.replaceBuild, tabs.a.build);
  expect(tabs.a.build.passive_variant_overrides).toEqual([reward, [2, 12]]);
  await edit(tabs.a.setAscendancyName, "Lich");
  expect(tabs.a.catalog!.passiveById.get(2)).toMatchObject({ asc: "Witch3", key: "base", icon: "base" });
  expect(tabs.a.build.passive_variant_overrides).toEqual([reward]);
  await edit(tabs.a.undo);
  expect(tabs.a.build.passive_variant_overrides).toEqual([reward, [2, 12]]);
  await edit(tabs.a.setClassName, "Warrior");
  expect(tabs.a.build.passive_variant_overrides).toEqual([reward]);
});

test("swapping imported jewels moves socket effects together in a single undo step", async () => {
  await using app = createWorkbench();
  const tabs = await app.render(null);
  const packet = { instance_id: "one", domain: { kind: "item", slot: "jewel" }, slots: [] } as const;
  await edit(tabs.a.setJewelSocket, 1, parseRawItemText("ruby", "Ruby"), { ...packet, slots: [] });
  await edit(tabs.a.setJewelSocket, 2, parseRawItemText("diamond", "Diamond"), { ...packet, instance_id: "two", slots: [] });
  await edit(tabs.a.replaceBuild, {
    ...tabs.a.build,
    allocated_passives: [1, 2, 3],
    radius_jewel_grants: [[1, 840, true, "damage_+%", 5]],
    unique_radius_jewel_sockets: [1],
    socketed_jewel_anoints: [[2, [11]]],
  });
  const original = tabs.a.build;
  await edit(tabs.a.swapJewelSockets, 1, 2);
  expect(tabs.a.jewelSocketItemIds).toEqual({ 1: "diamond", 2: "ruby" });
  expect(tabs.a.build.socketed_jewels?.map(([id, [p]]) => [id, p.instance_id])).toEqual([[2, "one"], [1, "two"]]);
  expect(tabs.a.build.radius_jewel_grants).toEqual([[2, 840, true, "damage_+%", 5]]);
  expect(tabs.a.build.unique_radius_jewel_sockets).toEqual([2]);
  expect(tabs.a.build.socketed_jewel_anoints).toEqual([[1, [11]]]);
  expect(tabs.a.build.allocated_passives).toEqual([1, 2, 3]);
  await edit(tabs.a.undo);
  expect(tabs.a.build).toEqual(original);
  expect(tabs.a.jewelSocketItemIds).toEqual({ 1: "ruby", 2: "diamond" });
  await edit(tabs.a.swapJewelSockets, 1, 3);
  expect(tabs.a.jewelSocketItemIds).toEqual({ 2: "diamond", 3: "ruby" });
  expect(tabs.a.build.radius_jewel_grants?.[0][0]).toBe(3);
  expect(tabs.a.build.unique_radius_jewel_sockets).toEqual([3]);
  await edit(tabs.a.setJewelSocket, 3);
  expect(tabs.a.build.radius_jewel_grants).toEqual([]);
  expect(tabs.a.build.unique_radius_jewel_sockets).toEqual([]);
  const detached = tabs.a.vaultItems.find((v) => v.id === "ruby")!;
  await edit(tabs.a.setJewelSocket, 2, detached);
  expect(tabs.a.build.radius_jewel_grants).toEqual([[2, 840, true, "damage_+%", 5]]);
  expect(tabs.a.build.unique_radius_jewel_sockets).toEqual([2]);
  expect(tabs.a.build.socketed_jewel_anoints).toEqual([]);
  await edit(tabs.a.setJewelSocket, 3, tabs.a.vaultItems.find((v) => v.id === "diamond"));
  expect(tabs.a.build.socketed_jewel_anoints).toEqual([[3, [11]]]);

  // Removing an unbound radius-only jewel preserves its grants in a new vault entry.
  await edit(tabs.a.replaceBuild, {
    ...tabs.a.build,
    radius_jewel_grants: [...(tabs.a.build.radius_jewel_grants ?? []), [4, 840, false, "max_life", 15]],
  });
  await edit(tabs.a.setJewelSocket, 4);
  expect(tabs.a.build.radius_jewel_grants).toEqual([[2, 840, true, "damage_+%", 5]]);
  const unbound = tabs.a.vaultItems.find((v) => v.title === "Jewel #4")!;
  expect(unbound.rawText).toBe("");
  expect(unbound.storedJewel?.grants).toEqual([[840, false, "max_life", 15]]);
  await edit(tabs.a.setJewelSocket, 4, unbound);
  expect(tabs.a.build.radius_jewel_grants).toContainEqual([4, 840, false, "max_life", 15]);

  // Allocating a path to an unallocated socket and placing/swapping a jewel commits in a single undo step.
  const beforeAtomic = tabs.a.build;
  await edit(tabs.a.swapJewelSockets, 2, 5, [5, 6]);
  expect(tabs.a.jewelSocketItemIds[5]).toBe("ruby");
  expect(tabs.a.jewelSocketItemIds[2]).toBeUndefined();
  expect(tabs.a.build.allocated_passives).toEqual([1, 2, 3, 5, 6]);
  await edit(tabs.a.undo);
  expect(tabs.a.build).toEqual(beforeAtomic);
  expect(tabs.a.jewelSocketItemIds[2]).toBe("ruby");
  expect(tabs.a.jewelSocketItemIds[5]).toBeUndefined();
});

test("unresolved jewel lines affect coverage only while the jewel is equipped", async () => {
  await using app = createWorkbench();
  const tabs = await app.render(null);
  const other = { instance_id: "other", stat_id: "test", reason: "unknown", value: 1 };
  await edit(tabs.a.replaceBuild, { ...tabs.a.build, import_unsupported: [other] });
  const ruby = parseRawItemText("ruby", "Ruby");
  await edit(tabs.a.setJewelSocket, 1, ruby, {
    instance_id: "ui_jewel:ruby", domain: { kind: "clipboard", slot: "jewel", locale: "en" },
    provenance: { entity_id: "Ruby", origin: "authored" }, slots: [],
  }, 2);
  const issues = tabs.a.build.import_unsupported;
  expect(issues?.[1]).toMatchObject({ instance_id: "ui_jewel:ruby", value: 2 });
  await edit(tabs.a.setJewelSocket, 1);
  expect(tabs.a.build.import_unsupported).toEqual([other]);
  await edit(tabs.a.setJewelSocket, 2, tabs.a.vaultItems[0]);
  expect(tabs.a.build.import_unsupported).toEqual(issues);

  // WeGame jewels use socket-prefixed diagnostic IDs distinct from packet IDs and vault IDs.
  const wgUnm1 = { instance_id: "wg_tree_jewel:10:unm:1", stat_id: "bad1", reason: "unmatched_item_line", value: 0 };
  const wgUnm2 = { instance_id: "wg_tree_jewel:20:unm:2", stat_id: "bad2", reason: "unmatched_item_line", value: 0 };
  const wg1 = { ...parseRawItemText("wg_jewel_1", "Rarity: RARE\nWgOne\nRuby"), diagnosticPrefix: "wg_tree_jewel:10:" };
  const wg2 = { ...parseRawItemText("wg_jewel_2", "Rarity: RARE\nWgTwo\nEmerald"), diagnosticPrefix: "wg_tree_jewel:20:" };
  await edit(tabs.a.setJewelSocket, 10, wg1, {
    instance_id: "wg_tree_jewel:10:global", domain: { kind: "item", slot: "jewel" }, slots: [],
  });
  await edit(tabs.a.setJewelSocket, 20, wg2, {
    instance_id: "wg_tree_jewel:20:global", domain: { kind: "item", slot: "jewel" }, slots: [],
  });
  // Make wg2 packetless while keeping its diagnostic to verify packetless WeGame removal.
  await edit(tabs.a.replaceBuild, {
    ...tabs.a.build,
    socketed_jewels: (tabs.a.build.socketed_jewels ?? []).filter(([id]) => id !== 20),
    import_unsupported: [other, wgUnm1, wgUnm2],
  });
  await edit(tabs.a.setJewelSocket, 10);
  expect(tabs.a.build.import_unsupported).toEqual([other, wgUnm2]);
  await edit(tabs.a.setJewelSocket, 10, tabs.a.vaultItems.find((v) => v.id === "wg_jewel_1"));
  expect(tabs.a.build.import_unsupported).toEqual([other, wgUnm2, wgUnm1]);
  // Swap both WeGame jewels and verify diagnostics still follow each jewel on detach/re-equip.
  await edit(tabs.a.swapJewelSockets, 10, 20);
  await edit(tabs.a.setJewelSocket, 20);
  expect(tabs.a.build.import_unsupported).toEqual([other, wgUnm2]);
  await edit(tabs.a.setJewelSocket, 10);
  expect(tabs.a.build.import_unsupported).toEqual([other]);
  await edit(tabs.a.setJewelSocket, 10, tabs.a.vaultItems.find((v) => v.id === "wg_jewel_2"));
  expect(tabs.a.build.import_unsupported).toEqual([other, wgUnm2]);
});

test("jewel placement verification rejects invalid Sinister socket moves in either direction", async () => {
  const sinisterId = 2;
  const evalMock = mock(async (spec: BuildSpec) => {
    const unsupported = [];
    const active = new Set<number>();
    for (const [gid, pkts] of spec.socketed_jewels ?? []) {
      if (gid === sinisterId && pkts.some((p) => p.provenance?.unique !== false)) {
        unsupported.push({ instance_id: `socket_jewel:${gid}`, stat_id: "jewel", value: 0, reason: "invalid_sinister_jewel" });
      } else if (pkts.length) {
        active.add(gid);
      }
    }
    for (const [gid] of spec.radius_jewel_grants ?? []) {
      if (gid === sinisterId && !active.has(gid)) {
        unsupported.push({ instance_id: `radius_jewel:${gid}`, stat_id: "jewel", value: 0, reason: "invalid_sinister_jewel" });
      }
    }
    return { ...evaluation(1), coverage_gate: { unsupported, ambiguous: [], modeled_slots: 0, no_combat_slots: 0 } };
  });
  await using app = createWorkbench({ eval: evalMock });
  const tabs = await app.render(null);
  const rare = parseRawItemText("rare", "Rarity: RARE\nRare Ruby\nRuby");
  const unique = parseRawItemText("uniq", "Rarity: UNIQUE\nUnique Jewel\nDiamond");
  const rarePkt = { instance_id: "r", domain: { kind: "item" as const, slot: "jewel" as const }, provenance: { entity_id: "Rare", origin: "authored" as const, unique: false }, slots: [] };
  const uniquePkt = { instance_id: "u", domain: { kind: "item" as const, slot: "jewel" as const }, provenance: { entity_id: "Unique", origin: "authored" as const, unique: true }, slots: [] };
  const vaultUnique = parseRawItemText("uniq2", "Rarity: UNIQUE\nVault Unique\nDiamond");
  const vaultUniquePkt = { ...uniquePkt, instance_id: "u2" };
  await edit(tabs.a.setJewelSocket, 1, unique, uniquePkt);
  await edit(tabs.a.setJewelSocket, sinisterId, rare, rarePkt);
  expect(await tabs.a.verifyJewelSwap(1, sinisterId)).toBe(false);
  expect(await tabs.a.verifyJewelSwap(sinisterId, 1)).toBe(false);
  expect(await tabs.a.verifyJewelEquip(sinisterId, vaultUnique, vaultUniquePkt)).toBe(false);
  expect(await tabs.a.verifyJewelEquip(3, vaultUnique, vaultUniquePkt)).toBe(true);

  // Recovered radius-only jewel is rejected in a Sinister socket and accepted in an ordinary socket.
  await edit(tabs.a.replaceBuild, {
    ...tabs.a.build,
    radius_jewel_grants: [[4, 840, true, "additional_strength", 10]],
  });
  await edit(tabs.a.setJewelSocket, 4);
  const radiusOnly = tabs.a.vaultItems.find((v) => v.title === "Jewel #4")!;
  expect(await tabs.a.verifyJewelEquip(sinisterId, radiusOnly)).toBe(false);
  expect(await tabs.a.verifyJewelEquip(3, radiusOnly)).toBe(true);
});

test("workspace changes keep undo and redo with the active build and stage", async () => {
  await using app = workspaceTabs();
  const deleteButtons = () =>
    app.queryAll<HTMLButtonElement>(`button[aria-label="${en["library.delete"]}"]`);
  const confirmDialog = (accept: boolean) =>
    edit(() => {
      const label = accept ? en["library.confirmAction"] : en["library.confirmCancel"];
      const btn = [...document.querySelectorAll<HTMLButtonElement>("button")]
        .find((b) => b.textContent?.trim() === label);
      expect(btn).toBeDefined();
      btn!.click();
    });
  const tabs = await app.open();
  const first = tabs.a.activeStageId;
  await edit(tabs.a.createStage, "B");
  await edit(() => {
    tabs.a.setLevel(20);
    tabs.a.setLevel(30);
    tabs.a.undo();
  });
  expect(tabs.a.build.level).toBe(20);
  // Build card delete is index 0; stages follow below (index 1 = Stage 1, index 2 = B).
  await edit(() => deleteButtons()[2].click());
  await confirmDialog(false);
  expect(tabs.a.canUndo && tabs.a.canRedo).toBe(true);
  await edit(() => deleteButtons()[2].click());
  await confirmDialog(true);
  await edit(() => tabs.a.redo());
  expect(tabs.a.canUndo || tabs.a.canRedo).toBe(false);
  expect(tabs.a.activeStageId).toBe(first);
  expect(tabs.a.stages.map((s) => s.id)).toEqual([first]);
  expect(tabs.a.build.level).toBe(1);
  await edit(tabs.a.setLevel, 42);
  await edit(() => { tabs.a.duplicateBuild(tabs.a.activeBuildId); tabs.a.undo(); });
  expect(tabs.a.build.level).toBe(42);
  expect(tabs.a.canUndo || tabs.a.canRedo).toBe(false);
  await edit(tabs.a.deleteBuild, tabs.a.activeBuildId);
  await edit(() => deleteButtons()[0].click());
  await confirmDialog(false);
  expect(tabs.a.build.level).toBe(42);
});

test("undo and redo keep later notes and vault edits and ignore no-op changes", async () => {
  await using app = workspaceTabs();
  const tabs = await app.open();
  const item = parseRawItemText("item", "Rarity: NORMAL\nAxe");
  await edit(() => {
    tabs.a.setLevel(20);
    tabs.a.setNotes("keep");
    tabs.a.upsertVaultItem(item);
    tabs.a.undo();
  });
  expect(tabs.a.build.level).toBe(1);
  expect(tabs.a.notes).toBe("keep");
  expect(tabs.a.vaultItems).toEqual([item]);
  await edit(() => {
    tabs.a.setNotes("new");
    tabs.a.deleteVaultItem(item.id);
    tabs.a.selectSkillGroup("missing");
    tabs.a.redo();
  });
  expect(tabs.a.build.level).toBe(20);
  expect(tabs.a.notes).toBe("new");
  expect(tabs.a.vaultItems).toEqual([]);
  await edit(() => {
    tabs.a.replaceBuild(createBlankBuild(), "Imported");
    tabs.a.setNotes("import notes");
    tabs.a.undo();
  });
  expect(tabs.a.notes).toBe("new");
  await edit(tabs.a.redo);
  expect(tabs.a.notes).toBe("import notes");
  await edit(() => {
    tabs.a.setAscendancyName("Titan");
    tabs.a.setClassName("Witch");
    tabs.a.setAscendancyName("");
    tabs.a.undo();
  });
  expect(tabs.a.ascendancyName).toBe("Titan");
});

test("malformed edits, partial recovery and failed replacements leave storage intact", async () => {
  await using app = workspaceTabs();
  const tabs = await app.open();
  const saved = stored();
  const remote = JSON.parse(saved);
  const [good] = remote.builds[0].stages;
  const broken = { ...good.build, scenario: { conditions: [null] } };
  await edit(tabs.a.replaceBuild, broken);
  expect(tabs.a.saveError).toBe("write");
  expect(stored()).toBe(saved);
  await edit(tabs.a.undo);
  // A corrupt duplicate must not hide the healthy stage that follows it.
  remote.builds[0].stages.unshift({ ...good, build: broken });
  const raw = JSON.stringify(remote);
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, raw);
  await edit(tabs.a.setNotes, "local");
  expect(tabs.a.saveError).toBe("read");
  expect(tabs.a.notes).toBe("local");
  expect(stored()).toBe(raw);
  await app.open(["b"]);
  expect(tabs.b.stages).toEqual([good]);
  expect(tabs.b.activeStageId).toBe(good.id);
  expect(tabs.b.saveError).toBe("read");
  app.failNextSave();
  await edit(() => { expect(tabs.b.retrySave()).toBe(false); });
  await edit(tabs.b.setNotes, "unsaved");
  expect(stored()).toBe(raw);
  expect(tabs.b.saveError).toBe("read");
  await edit(tabs.b.retrySave);
  expect(storedNotes(0, 0)).toBe("unsaved");
});

test.each(["local", "remote", "batched"])("a late restore preserves newer %s edits", async (kind: string) => {
  await using app = workspaceTabs();
  const tabs = await app.open();
  await edit(tabs.a.setLevel, 42);
  await app.open(["a", "b"]);
  const read = Promise.withResolvers<string>();
  await app.restore({ size: 1, text: () => read.promise } as Blob);
  const id = kind === "remote" ? "b" : "a";
  if (kind === "local") app.failNextSave();
  if (kind !== "batched") await edit(tabs[id].setNotes, id);
  const saved = stored();
  await edit(() => {
    if (kind === "batched") tabs.a.setNotes(id);
    read.resolve(workspaceBackup(createBlankWorkspace("late")));
  });
  await edit(() => {
    const btn = [...document.querySelectorAll<HTMLButtonElement>("button")]
      .find((b) => b.textContent?.trim() === en["library.confirmAction"]);
    expect(btn).toBeDefined();
    btn!.click();
  });
  if (kind === "batched") expect(storedNotes(0, 0)).toBe(id);
  else expect(stored()).toBe(saved);
  expect(tabs.a.build.level).toBe(42);
  expect(tabs.a.canUndo).toBe(true);
  expect(tabs[id].notes).toBe(id);
});

test("tabs merge independent edits and can back up unsaved changes after a conflict", async () => {
  await using app = workspaceTabs();
  using download = spyOn(URL, "createObjectURL");
  const tabs = await app.open();
  const first = tabs.a.activeStageId;
  await edit(tabs.a.createStage, "B");
  await app.open(["a", "b"]);
  await edit(tabs.a.selectStage, first);
  await edit(tabs.a.setNotes, "first");
  await edit(tabs.b.setNotes, "second");
  expect(tabs.b.stages.map((s) => s.notes)).toEqual(["first", "second"]);
  await edit(tabs.a.createBuild, "new");
  expect(storedNotes(1, 1)).toBe("second");
  app.failNextSave();
  await edit(tabs.b.setLevel, 20);
  expect(tabs.b.saveError).toBe("write");
  await edit(() => {
    tabs.b.setNotes("changed");
    tabs.b.retrySave();
  });
  expect(storedNotes(0, 1)).toBe("changed");
  expect(tabs.b.build.level).toBe(20);
  expect(tabs.b.canUndo).toBe(true);
  expect(tabs.b.builds).toHaveLength(2);
  const original = stored();
  await edit(() => {
    tabs.a.selectBuild(tabs.b.activeBuildId);
    tabs.a.selectStage(tabs.b.activeStageId);
    tabs.a.setNotes("conflict");
  });
  expect(tabs.a.saveError).toBe("conflict");
  await edit(tabs.a.setNotes, "unsaved");
  expect(stored()).toBe(original);
  window.HTMLAnchorElement.prototype.click = () => {};
  await app.click("workspace.backup");
  await edit(tabs.a.setLevel, 42);
  for (const action of ["cancel", "full", "restore"]) {
    if (action === "full") app.failNextSave();
    await app.restore(download.mock.calls[0][0] as Blob);
    await edit(() => {
      const label = action === "cancel" ? en["library.confirmCancel"] : en["library.confirmAction"];
      const btn = [...document.querySelectorAll<HTMLButtonElement>("button")]
        .find((b) => b.textContent?.trim() === label);
      expect(btn).toBeDefined();
      btn!.click();
    });
    expect(tabs.a.canUndo).toBe(action !== "restore");
    expect(tabs.a.saveError).toBe(action === "restore" ? null : "conflict");
    if (action !== "restore") expect(stored()).toBe(original);
  }
  await edit(tabs.b.createBuild, "stale");
  expect(tabs.b.saveError).toBe("conflict");
  expect(storedNotes(1, 1)).toBe("unsaved");
});

const gem = (skillId: string, level: number, quality = 0, isSupport = false) => ({
  skillId, nameSpec: skillId, level, quality, isSupport, enabled: true, statSetIndex: 1,
});
const pobCode = "opaque-pob-code";
const groupDefaults = { label: "", enabled: true, mainActiveSkill: 1 };
const pobGroups: ParsedSkillGroup[] = [
  { id: "grp_1", ...groupDefaults, includeInFullDps: true, gems: [gem("First", 1)] },
  { id: "grp_2", ...groupDefaults,
    gems: [{ ...gem("Second", 20, 17), corrupted: true }, gem("SupportTest", 3, 0, true)] },
];
test("weapon swaps retire off-set actions and remember each set's last enabled main", async () => {
  await using app = createWorkbench();
  const ws = createBlankWorkspace("Sets");
  const groups: ParsedSkillGroup[] = [
    { ...pobGroups[0], sets: [true, false, false] },
    { ...pobGroups[1], sets: [false, true, false] },
    { ...pobGroups[0], id: "another", sets: [false, true, false], gems: [gem("Single", 19)] },
  ];
  const initial = applySkillGroupToBuild(createBlankBuild(), groups[0], null);
  initial.reservation_sets = { saved: 2, effective: 1 };
  initial.reservation_groups = [groups[0]];
  Object.assign(ws.builds[0].stages[0], { build: initial, skillGroups: groups, activeSkillGroupId: groups[0].id });
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(ws));
  const tabs = await app.render(null);
  await edit(tabs.a.selectSkillGroup, groups[1].id);
  expect(tabs.a.activeSkillGroupId).toBe(groups[0].id);
  await edit(tabs.a.switchWeaponSet, 2);
  expect(tabs.a.build.skill_level).toEqual(["Second", 20]);
  expect(tabs.a.build.linked_supports).toEqual(["SupportTest"]);
  await edit(tabs.a.selectSkillGroup, "another");
  await edit(tabs.a.switchWeaponSet, 3);
  expect(tabs.a.activeSkillGroupId).toBeNull();
  expect(tabs.a.build.skill_level).toBeNull();
  expect(tabs.a.build.linked_supports).toEqual([]);
  expect(tabs.a.build.reservation_groups).toEqual([]);
  expect(tabs.a.build.reservation_sets).toEqual({ saved: 2, effective: 3 });
  await edit(tabs.a.switchWeaponSet, 1);
  expect(tabs.a.build.skill_level).toEqual(["First", 1]);
  await edit(tabs.a.switchWeaponSet, 2);
  expect(tabs.a.build.skill_level).toEqual(["Single", 19]);
  await edit(tabs.a.undo);
  expect(tabs.a.build.reservation_sets).toEqual({ saved: 2, effective: 1 });
  expect(tabs.a.build.skill_level).toEqual(["First", 1]);
});

test("leaving an empty set selects an eligible action without inventing a reservation inventory", async () => {
  const group: ParsedSkillGroup = { ...pobGroups[0], sets: [true, false, false] };
  for (const projected of [true, false]) {
    const build: BuildSpec = projected ? { reservation_groups: [], reservation_sets: { saved: 3, effective: 3 } } : {};
    let stage = createBlankStage(build);
    stage.activeWeaponSet = 3;
    stage.skillGroups = [group];
    await switchWeapons(stage, 1, null, String, "en", async () => [], (apply) => { stage = apply(stage); });
    expect(stage.activeSkillGroupId).toBe(group.id);
    expect(stage.build.skill_level).toEqual(["First", 1]);
    expect(stage.build.reservation_groups).toEqual(projected ? [group] : undefined);
  }
});

test("disabling a buff in an older stage changes only its effective set", async () => {
  await using app = createWorkbench();
  const ws = createBlankWorkspace("Sets");
  const buff = "HeraldOfIcePlayer";
  const groups: ParsedSkillGroup[] = [
    { ...pobGroups[0], sets: [true, false, false], gems: [gem(buff, 20)] },
    { ...pobGroups[1], sets: [false, true, false], gems: [gem(buff, 19)] },
  ];
  Object.assign(ws.builds[0].stages[0], {
    activeWeaponSet: 2, skillGroups: groups,
    build: { ...createBlankBuild(), active_buffs: [[buff, 19]], reservation_groups: groups },
  });
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(ws));
  const tabs = await app.render(null);
  await edit(tabs.a.toggleActiveBuff, buff);
  expect(tabs.a.build.active_buffs).toEqual([]);
  expect(tabs.a.build.reservation_groups?.map((g) => g.gems[0].enabled)).toEqual([true, false]);
});

test("a third set cannot replace the original choice on the two sets that share it", async () => {
  const groups: ParsedSkillGroup[] = [
    { ...pobGroups[0], sets: [true, true, true] },
    { ...pobGroups[1], sets: [true, true, false] },
  ];
  let stage = createBlankStage(applySkillGroupToBuild(createBlankBuild(), groups[1], null));
  stage.skillGroups = groups;
  stage.activeSkillGroupId = groups[1].id;
  for (const set of [2, 3, 1, 3, 2, 1] as const) {
    await switchWeapons(stage, set, null, String, "en", async () => [], (apply) => { stage = apply(stage); });
    expect(stage.activeSkillGroupId).toBe(groups[set === 3 ? 0 : 1].id);
  }
  expect(stage.build.linked_supports).toEqual(["SupportTest"]);
});

test("cross-set groups stay in the budget without granting off-set skills or supports", () => {
  const index = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [], bases: [], passives: [], minions: [], skills: [
      { id: "Cross", name: "Cross", color: 3, is_buff: true, types: ["ReserveInAllSets"] },
      { id: "Single", name: "Single", color: 2, is_buff: true },
    ],
  });
  const cross: ParsedSkillGroup = { ...groupDefaults, id: "cross", sets: [true, false, false],
    gems: [gem("Cross", 19), gem("Linked", 1, 0, true)] };
  const groups: ParsedSkillGroup[] = [
    cross, { ...cross, id: "off", enabled: false }, { ...cross, id: "none", sets: [false, false, false] },
    { ...cross, id: "two", sets: [false, true, false], gems: [gem("Single", 20)] },
    { ...cross, id: "item", source: "Item:1" },
  ];
  let b: BuildSpec = { reservation_sets: { saved: 3, effective: 1 } };
  for (const set of [1, 2, 3, 1]) {
    b = syncSkillGroups(b, groups, groups, index, set);
    expect(b.reservation_sets).toEqual({ saved: 3, effective: set });
    expect(b.reservation_groups?.map((g) => g.id)).toEqual(
      set === 1 ? ["cross", "item"] : set === 2 ? ["cross", "two"] : ["cross"]);
    expect(b.active_buffs).toEqual(set === 1 ? [["Cross", 19]] : set === 2 ? [["Single", 20]] : []);
    if (set === 3) {
      expect(hasBuildContent(b)).toBe(true);
      expect(hasBuildContent({ ...b, reservation_groups: [] })).toBe(false);
    }
    if (set !== 1) {
      expect(b.socketed_skills).not.toContain("Cross");
      expect(b.socketed_supports).not.toContain("Linked");
    }
  }
});

test("a socketed curse keeps its own links until the aura leaves the weapon set", async () => {
  const curse = gem("Curse", 20);
  const hand = { ...pobGroups[0], gems: [curse, gem("Direct", 1, 0, true)] };
  const host: ParsedSkillGroup = { ...pobGroups[1], sets: [true, false, false],
    gems: [gem("Aura", 19), curse, gem("Linked", 1, 0, true)] };
  const index = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [], bases: [], passives: [], minions: [], skills: [
      { id: "Curse", name: "Curse", color: 3, is_curse: true },
      { id: "Aura", name: "Aura", color: 3, types: ["IsBlasphemy"] },
      {
        id: "EnduringLegacyReservationPlayer",
        name: "Enduring Legacy",
        color: 4,
        types: ["Meta", "Persistent"],
        additional_granted_effects: ["SupportEnduringLegacyReservationPlayer"],
      },
      {
        id: "MetaCastWhenStunnedPlayer",
        name: "Cast when Stunned",
        color: 4,
        types: ["Buff", "HasReservation", "Meta", "OngoingSkill", "Persistent"],
        additional_granted_effects: ["SupportMetaCastWhenStunnedPlayer"],
      },
      {
        id: "MetaCastWhileChannellingPlayer",
        name: "Cast while Channelling",
        color: 4,
        types: ["Buff", "HasReservation", "Meta", "OngoingSkill", "Persistent"],
        additional_granted_effects: ["SupportMetaCastWhileChannellingPlayer"],
      },
      { id: "WarBannerReservationPlayer", name: "War Banner", color: 4, is_buff: true, types: ["Banner"] },
      { id: "MountedChargePlayer", name: "Mounted Charge", color: 1, types: ["Attack", "Banner"] },
      { id: "Herald", name: "Herald", color: 1, is_buff: true, types: ["Herald"] },
      { id: "Cast", name: "Cast", color: 3, types: ["Meta", "TriggersOtherSkill"],
        additional_granted_effects: ["SupportMetaCastOnCritPlayer"] },
      { id: "AncestralCryPlayer", name: "Cry", color: 1, types: ["TriggersOtherSkill"] },
      { id: "MetaFeralInvocationPlayer", name: "Feral Invocation", color: 2, types: ["Meta", "TriggersOtherSkill"],
        additional_granted_effects: ["SupportFeralInvocationPlayer"] },
      { id: "Pounce", name: "Pounce", color: 2, secondary_effect: "Predator" },
    ],
  });
  const groups = [hand, host];
  const b = syncSkillGroups(createBlankBuild(), groups, groups, index);
  expect(b.meta_links).toEqual({ Curse: ["Aura", 19] });
  expect(b.active_buff_supports).toEqual([["Curse", "Linked"]]);
  const next = syncSkillGroups(b, groups, [host], index, 2);
  expect(next.meta_links).toEqual({});
  expect(next.active_buff_supports).toEqual([["Curse", "Direct"]]);
  const cast = { ...host, mainActiveSkill: 3, gems: [gem("Cast", 19, 10), gem("First", 12), curse] };
  const enabled = applySkillGroupToBuild(next, cast, index);
  expect(enabled.trigger_group).toEqual({ owner: ["Cast", 19], quality: 10, others: [["First", 12]] });
  expect(applySkillGroupToBuild(enabled, hand, index).trigger_group).toBeUndefined();
  const child = (owner: string) => applySkillGroupToBuild(enabled, {
    ...host, mainActiveSkill: 2, gems: [gem(owner, 20), gem("CometPlayer", 20)],
  }, index);
  expect(child("AncestralCryPlayer").trigger_group).toBeUndefined();
  const candidate = child("MetaFeralInvocationPlayer");
  expect(candidate.trigger_group?.owner).toEqual(["MetaFeralInvocationPlayer", 20]);
  expect(candidate.linked_group_actives).toEqual(["MetaFeralInvocationPlayer", "CometPlayer"]);
  const wolf = { ...host, gems: [gem("Pounce", 18, 20)] };
  const buff = (group: ParsedSkillGroup, set = 1) => syncSkillGroups({}, [group], [wolf, group], index, set);
  expect(buff(wolf).active_buff_qualities).toEqual([["Pounce", 20]]);
  expect(buff(wolf, 2).active_buffs).toEqual([]);
  expect(buff({ ...wolf, gems: [...wolf.gems, curse] }).active_buffs).toEqual([["Curse", 20]]);
  const legacyGroup: ParsedSkillGroup = {
    ...pobGroups[1],
    gems: [
      gem("EnduringLegacyReservationPlayer", 20),
      gem("WarBannerReservationPlayer", 20),
      gem("MountedChargePlayer", 20),
      gem("Herald", 20),
    ],
  };
  const legacyBuild = syncSkillGroups(createBlankBuild(), [legacyGroup], [legacyGroup], index);
  expect(legacyBuild.meta_links).toEqual({
    WarBannerReservationPlayer: ["EnduringLegacyReservationPlayer", 20],
  });
  expect(legacyBuild.standalone_banners).toBeUndefined();
  expect(legacyBuild.active_buffs).toEqual([["WarBannerReservationPlayer", 20], ["Herald", 20]]);

  const standaloneWar: ParsedSkillGroup = {
    ...pobGroups[1],
    id: "standalone-war",
    gems: [gem("WarBannerReservationPlayer", 20)],
  };
  const dualBannerBuild = syncSkillGroups(
    legacyBuild,
    [legacyGroup, standaloneWar],
    [standaloneWar],
    index,
  );
  expect(dualBannerBuild.standalone_banners).toEqual({
    WarBannerReservationPlayer: { level: 20 },
  });
  expect(
    syncSkillGroups(dualBannerBuild, [legacyGroup], [standaloneWar], index).standalone_banners,
  ).toBeUndefined();

  // Standalone banner preserves full gem level, quality, corruption, supports, and multi-active
  // sibling IDs without polluting Enduring Legacy's hosted buff fields; duplicate standalone copies
  // fail closed, and standalone life reservations stay isolated from host quality/corruption.
  const bannerCatalog = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [], bases: [], passives: [], minions: [], skills: [
      {
        id: "EnduringLegacyReservationPlayer",
        name: "Enduring Legacy",
        color: 1,
        types: ["Meta", "Persistent", "Buff"],
        additional_granted_effects: ["SupportEnduringLegacyReservationPlayer"],
      },
      { id: "WarBannerReservationPlayer", name: "War Banner", color: 1, is_buff: true, types: ["Banner", "Buff", "Persistent"] },
      { id: "SparkPlayer", name: "Spark", color: 3, types: ["Hit", "Spell"] },
      { id: "SupportRefractionPlayerTwo", name: "Refraction II", color: 1, is_support: true },
      { id: "SupportRefractionPlayer", name: "Refraction I", color: 1, is_support: true },
      { id: "SupportArcaneSurgePlayer", name: "Arcane Surge", color: 3, is_support: true },
      { id: "SupportAtzirisCommunionPlayer", name: "Atziri's Communion", color: 3, is_support: true, reserves_life: true },
    ],
  });
  const hostWarGroup: ParsedSkillGroup = {
    ...pobGroups[1],
    id: "host-war",
    gems: [
      gem("EnduringLegacyReservationPlayer", 20),
      gem("WarBannerReservationPlayer", 18, 10),
      gem("SupportRefractionPlayerTwo", 1, 0, true),
    ],
  };
  const richStandaloneWar: ParsedSkillGroup = {
    ...pobGroups[1],
    id: "rich-standalone-war",
    gems: [
      { ...gem("WarBannerReservationPlayer", 21, 20), corrupted: true },
      gem("SparkPlayer", 20),
      gem("SupportRefractionPlayer", 1, 0, true),
      gem("SupportArcaneSurgePlayer", 1, 0, true),
      gem("SupportAtzirisCommunionPlayer", 1, 0, true),
    ],
  };
  const richDual = syncSkillGroups(
    createBlankBuild(),
    [hostWarGroup, richStandaloneWar],
    [hostWarGroup, richStandaloneWar],
    bannerCatalog,
  );
  expect(richDual.active_buffs).toEqual([["WarBannerReservationPlayer", 18]]);
  expect(richDual.active_buff_qualities).toEqual([["WarBannerReservationPlayer", 10]]);
  expect(richDual.corrupted_buffs).toBeUndefined();
  expect(richDual.active_buff_supports).toEqual([["WarBannerReservationPlayer", "SupportRefractionPlayerTwo"]]);
  expect(richDual.standalone_banners).toEqual({
    WarBannerReservationPlayer: {
      level: 21,
      quality: 20,
      corrupted: true,
      supports: ["SupportRefractionPlayer", "SupportArcaneSurgePlayer", "SupportAtzirisCommunionPlayer"],
      group_actives: ["WarBannerReservationPlayer", "SparkPlayer"],
    },
  });
  expect(richDual.life_reserved_groups).toEqual([[
    "WarBannerReservationPlayer",
    21,
    ["SupportRefractionPlayer", "SupportArcaneSurgePlayer", "SupportAtzirisCommunionPlayer", "SparkPlayer"],
  ]]);
  // Removing the meta host promotes the standalone copy and clears stale `standalone_banners`.
  const promotedStandalone = syncSkillGroups(richDual, [richStandaloneWar], [hostWarGroup], bannerCatalog);
  expect(promotedStandalone.standalone_banners).toBeUndefined();
  expect(promotedStandalone.meta_links).toEqual({});
  expect(promotedStandalone.active_buffs).toEqual([["WarBannerReservationPlayer", 21]]);
  expect(promotedStandalone.active_buff_qualities).toEqual([["WarBannerReservationPlayer", 20]]);
  expect(promotedStandalone.corrupted_buffs).toEqual(["WarBannerReservationPlayer"]);
  // Conflicting duplicate standalone banners record a fail-closed conflict without conflicting against host.
  const secondStandalone: ParsedSkillGroup = {
    ...pobGroups[1],
    id: "second-standalone-war",
    gems: [gem("WarBannerReservationPlayer", 19)],
  };
  const dupStandalone = syncSkillGroups(
    createBlankBuild(),
    [hostWarGroup, standaloneWar, secondStandalone],
    [hostWarGroup, standaloneWar, secondStandalone],
    bannerCatalog,
  );
  expect(dupStandalone.import_unsupported).toEqual([
    expect.objectContaining({ stat_id: "WarBannerReservationPlayer", reason: "conflicting_duplicate_buff" }),
  ]);

  for (const hostId of ["MetaCastWhenStunnedPlayer", "MetaCastWhileChannellingPlayer"]) {
    const triggerGroup: ParsedSkillGroup = {
      ...pobGroups[1],
      gems: [gem(hostId, 20), gem("WarBannerReservationPlayer", 20)],
    };
    const triggerBuild = syncSkillGroups(createBlankBuild(), [triggerGroup], [triggerGroup], index);
    expect(triggerBuild.meta_links).toEqual({});
  }
});

test("multi-active skill groups forward full supports and active IDs for Core GroupRpn", () => {
  // Web forwards full group supports plus `linked_group_actives` / `buff_group_actives`
  // for multi-active groups so Core `GroupRpn` is the sole authority (zero Web RPN guessing).
  const groupCatalog = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [], bases: [], passives: [], minions: [], skills: [
      { id: "ArcPlayer", name: "Arc", color: 3, types: ["Hit", "Lightning", "Spell"] },
      { id: "SparkPlayer", name: "Spark", color: 3, types: ["Duration", "Hit", "Lightning", "Spell"] },
      { id: "RaiseZombiePlayer", name: "Raise Zombie", color: 3, is_minion: true, types: ["CreatesMinion", "Minion"] },
      { id: "WerewolfPackPlayer", name: "Werewolf Pack", color: 2, is_buff: true, is_minion: true, types: ["CreatesMinion", "Persistent"] },
      { id: "ElementalWeaknessPlayer", name: "Elemental Weakness", color: 3, is_curse: true, types: ["AppliesCurse", "Spell"] },
      { id: "SupportArcaneSurgePlayer", name: "Arcane Surge", color: 3, is_support: true },
      { id: "ProlongedDurationSupportPlayer", name: "Prolonged Duration", color: 3, is_support: true },
      { id: "SupportAncestralAidPlayer", name: "Ancestral Aid", color: 1, is_support: true },
      { id: "SupportMeatShieldPlayerTwo", name: "Meat Shield II", color: 3, is_support: true },
      { id: "SupportHexBloomPlayer", name: "Hex Bloom", color: 3, is_support: true },
    ],
  });

  // 1. Arc + Spark + Arcane Surge + Prolonged Duration keeps BOTH supports and sends `linked_group_actives`.
  const arcSparkGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    gems: [
      gem("ArcPlayer", 20),
      gem("SparkPlayer", 20),
      gem("SupportArcaneSurgePlayer", 1, 0, true),
      gem("ProlongedDurationSupportPlayer", 1, 0, true),
    ],
  };
  const arcSparkBuild = applySkillGroupToBuild(createBlankBuild(), arcSparkGroup, groupCatalog);
  expect(arcSparkBuild.linked_supports).toEqual([
    "SupportArcaneSurgePlayer",
    "ProlongedDurationSupportPlayer",
  ]);
  expect(arcSparkBuild.linked_group_actives).toEqual(["ArcPlayer", "SparkPlayer"]);

  // 2. Arc + Raise Zombie + SupportAncestralAidPlayer keeps Ancestral Aid so Core fails closed.
  const arcZombieGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    gems: [
      gem("ArcPlayer", 20),
      gem("RaiseZombiePlayer", 20),
      gem("SupportAncestralAidPlayer", 1, 0, true),
    ],
  };
  const arcZombieBuild = applySkillGroupToBuild(createBlankBuild(), arcZombieGroup, groupCatalog);
  expect(arcZombieBuild.linked_supports).toEqual(["SupportAncestralAidPlayer"]);
  expect(arcZombieBuild.linked_group_actives).toEqual(["ArcPlayer", "RaiseZombiePlayer"]);

  // 3. Switching to a single-active group or empty selection clears `linked_group_actives` and `linked_group_supports`.
  const soloArcGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    gems: [gem("ArcPlayer", 20), gem("SupportArcaneSurgePlayer", 1, 0, true)],
  };
  const importedArcSpark: BuildSpec = {
    ...arcSparkBuild,
    linked_group_supports: [["SupportArcaneSurgePlayer", 1], ["ProlongedDurationSupportPlayer", 1]],
  };
  const soloArcBuild = applySkillGroupToBuild(importedArcSpark, soloArcGroup, groupCatalog);
  expect(soloArcBuild.linked_supports).toEqual(["SupportArcaneSurgePlayer"]);
  expect(soloArcBuild.linked_group_actives).toBeUndefined();
  expect(soloArcBuild.linked_group_supports).toBeUndefined();
  const clearedBuild = applySkillGroupToBuild(importedArcSpark, undefined, groupCatalog);
  expect(clearedBuild.linked_group_actives).toBeUndefined();
  expect(clearedBuild.linked_group_supports).toBeUndefined();

  // 4. `syncSkillGroups` writes all group supports + `buff_group_actives` for multi-active groups,
  //    and omits/clears `buff_group_actives` for single-active groups.
  const wolfCurseGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    gems: [
      gem("WerewolfPackPlayer", 20),
      gem("ElementalWeaknessPlayer", 20),
      gem("SupportMeatShieldPlayerTwo", 1, 0, true),
      gem("SupportHexBloomPlayer", 1, 0, true),
    ],
  };
  const wolfSynced = syncSkillGroups(createBlankBuild(), [wolfCurseGroup], [wolfCurseGroup], groupCatalog);
  expect(wolfSynced.active_buff_supports).toEqual([
    ["WerewolfPackPlayer", "SupportMeatShieldPlayerTwo"],
    ["WerewolfPackPlayer", "SupportHexBloomPlayer"],
    ["ElementalWeaknessPlayer", "SupportMeatShieldPlayerTwo"],
    ["ElementalWeaknessPlayer", "SupportHexBloomPlayer"],
  ]);
  expect(wolfSynced.buff_group_actives).toEqual({
    WerewolfPackPlayer: ["WerewolfPackPlayer", "ElementalWeaknessPlayer"],
    ElementalWeaknessPlayer: ["WerewolfPackPlayer", "ElementalWeaknessPlayer"],
  });
  const soloCurseGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    gems: [gem("ElementalWeaknessPlayer", 20), gem("SupportHexBloomPlayer", 1, 0, true)],
  };
  const repeated = syncSkillGroups(wolfSynced, [wolfCurseGroup, soloCurseGroup], [soloCurseGroup], groupCatalog);
  expect(repeated.import_unsupported ?? []).toEqual([]);
  expect(repeated.duplicate_buff_groups).toEqual({
    ElementalWeaknessPlayer: [[0, wolfCurseGroup], [1, soloCurseGroup]],
  });
  const soloCurseSynced = syncSkillGroups(repeated, [soloCurseGroup], [wolfCurseGroup, soloCurseGroup], groupCatalog);
  expect(soloCurseSynced.duplicate_buff_groups).toBeUndefined();
  expect(soloCurseSynced.active_buff_supports).toEqual([
    ["ElementalWeaknessPlayer", "SupportHexBloomPlayer"],
  ]);
  expect(soloCurseSynced.buff_group_actives).toBeUndefined();
});

test("standalone curse alongside Blasphemy syncs skill_detached_from_meta across selection and weapon swaps", async () => {
  const blasphemyCatalog = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [], bases: [], passives: [], minions: [], skills: [
      { id: "BlasphemyPlayer", name: "Blasphemy", color: 3, types: ["Aura", "Buff", "IsBlasphemy", "Meta", "Persistent"] },
      { id: "TemporalChainsPlayer", name: "Temporal Chains", color: 3, is_curse: true, types: ["AppliesCurse", "Spell"] },
      { id: "SupportRitualisticCursePlayer", name: "Ritualistic Curse", color: 3, is_support: true },
    ],
  });
  const blaspGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    id: "blasp",
    mainActiveSkill: 2,
    gems: [gem("BlasphemyPlayer", 19), gem("TemporalChainsPlayer", 15)],
  };
  const standaloneCurseGroup: ParsedSkillGroup = {
    ...pobGroups[1],
    id: "standalone-curse",
    mainActiveSkill: 1,
    gems: [gem("TemporalChainsPlayer", 20, 20), gem("SupportRitualisticCursePlayer", 1, 0, true)],
  };
  const dualSynced = syncSkillGroups(
    createBlankBuild(),
    [blaspGroup, standaloneCurseGroup],
    [blaspGroup, standaloneCurseGroup],
    blasphemyCatalog,
  );
  expect(dualSynced.meta_links).toEqual({ TemporalChainsPlayer: ["BlasphemyPlayer", 19] });
  const detachedBuild = applySkillGroupToBuild(dualSynced, standaloneCurseGroup, blasphemyCatalog);
  expect(detachedBuild.skill_detached_from_meta).toBe(true);
  const childBuild = applySkillGroupToBuild(detachedBuild, blaspGroup, blasphemyCatalog);
  expect(childBuild.skill_detached_from_meta).toBeUndefined();
  expect(applySkillGroupToBuild(detachedBuild, undefined, blasphemyCatalog).skill_detached_from_meta).toBeUndefined();

  // 6. `switchWeapons` syncs `skill_detached_from_meta` with `meta_links` across Set 1 <-> Set 2 round-trips.
  const swapRoundTrip = async (blaspSets: [boolean, boolean, boolean], expectSet1: boolean, expectSet2: boolean) => {
    const groups: ParsedSkillGroup[] = [{ ...blaspGroup, sets: blaspSets }, standaloneCurseGroup];
    const initial = applySkillGroupToBuild(
      syncSkillGroups(createBlankBuild(), groups, groups, blasphemyCatalog, 1),
      standaloneCurseGroup,
      blasphemyCatalog,
    );
    let stage = { ...createBlankStage(initial), skillGroups: groups, activeSkillGroupId: standaloneCurseGroup.id };
    const swap = (set: 1 | 2) => switchWeapons(stage, set, blasphemyCatalog, String, "en", async () => [], (apply) => {
      stage = apply(stage);
    });
    expect(stage.build.skill_detached_from_meta).toBe(expectSet1 ? true : undefined);
    await swap(2);
    expect(stage.build.meta_links).toEqual(expectSet2 ? { TemporalChainsPlayer: ["BlasphemyPlayer", 19] } : {});
    expect(stage.build.skill_detached_from_meta).toBe(expectSet2 ? true : undefined);
    await swap(1);
    expect(stage.build.meta_links).toEqual(expectSet1 ? { TemporalChainsPlayer: ["BlasphemyPlayer", 19] } : {});
    expect(stage.build.skill_detached_from_meta).toBe(expectSet1 ? true : undefined);
  };
  await swapRoundTrip([true, false, false], true, false);
  await swapRoundTrip([false, true, false], false, true);
});

function buffOrderFixture() {
  const orderCatalog = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [], bases: [], passives: [], minions: [], skills: [
      { id: "EnfeeblePlayer", name: "Enfeeble", color: 3, is_curse: true, types: ["AppliesCurse", "Spell"] },
      { id: "TemporalChainsPlayer", name: "Temporal Chains", color: 3, is_curse: true, types: ["AppliesCurse", "Spell"] },
      { id: "HeraldOfIcePlayer", name: "Herald of Ice", color: 2, is_buff: true, types: ["Buff", "Herald"] },
      { id: "SupportMagnifiedAreaPlayerTwo", name: "Magnified Area II", color: 3, is_support: true },
    ],
  });
  const enfeeble20: ParsedSkillGroup = {
    id: "grp_enf", ...groupDefaults,
    gems: [{ ...gem("EnfeeblePlayer", 20, 12), corrupted: true }, gem("SupportMagnifiedAreaPlayerTwo", 1, 0, true)],
  };
  const enfeeble19: ParsedSkillGroup = {
    ...enfeeble20,
    gems: [{ ...gem("EnfeeblePlayer", 19, 12), corrupted: true }, gem("SupportMagnifiedAreaPlayerTwo", 1, 0, true)],
  };
  const enfeebleDisabled: ParsedSkillGroup = { ...enfeeble19, enabled: false };
  const enfeebleSet1: ParsedSkillGroup = { ...enfeeble19, sets: [true, false, false] };
  const tc20: ParsedSkillGroup = {
    id: "grp_tc", ...groupDefaults,
    gems: [gem("TemporalChainsPlayer", 20, 5)],
  };
  const soloBase: BuildSpec = {
    ...syncSkillGroups(createBlankBuild(), [enfeeble19], [enfeeble19], orderCatalog),
    active_buffs: [["EnfeeblePlayer", 19], ["TemporalChainsPlayer", 20]],
    active_buff_qualities: [["EnfeeblePlayer", 12], ["TemporalChainsPlayer", 5]],
    active_buff_supports: [
      ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
      ["TemporalChainsPlayer", "SupportMagnifiedAreaPlayerTwo"],
    ],
  };
  return { orderCatalog, enfeeble20, enfeeble19, enfeebleDisabled, enfeebleSet1, tc20, soloBase };
}

test("editing, disabling, re-enabling, and weapon-swapping skill groups preserve buff priority order", () => {
  const { orderCatalog, enfeeble20, enfeeble19, enfeebleDisabled, enfeebleSet1, tc20, soloBase } =
    buffOrderFixture();
  const baseWithManualAfter: BuildSpec = {
    ...syncSkillGroups(createBlankBuild(), [enfeeble20, tc20], [enfeeble20, tc20], orderCatalog),
    active_buffs: [["EnfeeblePlayer", 20], ["TemporalChainsPlayer", 20], ["HeraldOfIcePlayer", 20]],
    active_buff_qualities: [["EnfeeblePlayer", 12], ["TemporalChainsPlayer", 5], ["HeraldOfIcePlayer", 10]],
    active_buff_supports: [
      ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
      ["HeraldOfIcePlayer", "SupportMagnifiedAreaPlayerTwo"],
    ],
    corrupted_buffs: ["EnfeeblePlayer", "HeraldOfIcePlayer"],
  };
  const editedEnf = syncSkillGroups(baseWithManualAfter, [enfeeble19, tc20], [enfeeble20, enfeeble19], orderCatalog);
  expect(editedEnf.active_buffs).toEqual([
    ["EnfeeblePlayer", 19],
    ["TemporalChainsPlayer", 20],
    ["HeraldOfIcePlayer", 20],
  ]);
  expect(editedEnf.active_buff_qualities).toEqual([
    ["EnfeeblePlayer", 12],
    ["TemporalChainsPlayer", 5],
    ["HeraldOfIcePlayer", 10],
  ]);
  expect(editedEnf.active_buff_supports).toEqual([
    ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
    ["HeraldOfIcePlayer", "SupportMagnifiedAreaPlayerTwo"],
  ]);
  expect(editedEnf.corrupted_buffs).toEqual(["HeraldOfIcePlayer", "EnfeeblePlayer"]);

  const disabledEnf = syncSkillGroups(editedEnf, [enfeebleDisabled, tc20], [enfeeble19, enfeebleDisabled], orderCatalog);
  expect(disabledEnf.active_buffs).toEqual([
    ["TemporalChainsPlayer", 20],
    ["HeraldOfIcePlayer", 20],
  ]);

  const reenabledEnf = syncSkillGroups(disabledEnf, [enfeeble19, tc20], [enfeebleDisabled, enfeeble19], orderCatalog);
  const freshImport = syncSkillGroups(createBlankBuild(), [enfeeble19, tc20], [enfeeble19, tc20], orderCatalog);
  expect(reenabledEnf.active_buffs).toEqual([...freshImport.active_buffs!, ["HeraldOfIcePlayer", 20]]);
  expect(reenabledEnf.active_buff_qualities).toEqual([...freshImport.active_buff_qualities!, ["HeraldOfIcePlayer", 10]]);
  expect(reenabledEnf.active_buff_supports).toEqual([
    ...freshImport.active_buff_supports!,
    ["HeraldOfIcePlayer", "SupportMagnifiedAreaPlayerTwo"],
  ]);

  // Also verify manual buff placed BEFORE group buffs keeps its leading position across edits.
  const baseWithManualBefore: BuildSpec = {
    ...editedEnf,
    active_buffs: [["HeraldOfIcePlayer", 20], ["EnfeeblePlayer", 20], ["TemporalChainsPlayer", 20]],
  };
  const editedManualBefore = syncSkillGroups(
    baseWithManualBefore,
    [enfeeble19, tc20],
    [enfeeble20, enfeeble19],
    orderCatalog,
  );
  expect(editedManualBefore.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["EnfeeblePlayer", 19],
    ["TemporalChainsPlayer", 20],
  ]);

  // Single skill group + trailing manual buff: re-enabling after disabling all group buffs, or
  // swapping Weapon Set 1 -> 2 -> 1 through an empty set, restores group buffs before manual buffs.
  const soloDisabled = syncSkillGroups(soloBase, [enfeebleDisabled], [enfeeble19, enfeebleDisabled], orderCatalog);
  expect(soloDisabled.active_buffs).toEqual([["TemporalChainsPlayer", 20]]);
  const soloReenabled = syncSkillGroups(soloDisabled, [enfeeble19], [enfeebleDisabled, enfeeble19], orderCatalog);
  expect(soloReenabled.active_buffs).toEqual([["EnfeeblePlayer", 19], ["TemporalChainsPlayer", 20]]);
  expect(soloReenabled.active_buff_qualities).toEqual([["EnfeeblePlayer", 12], ["TemporalChainsPlayer", 5]]);
  expect(soloReenabled.active_buff_supports).toEqual([
    ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
    ["TemporalChainsPlayer", "SupportMagnifiedAreaPlayerTwo"],
  ]);

  const soloSet2 = syncSkillGroups(soloBase, [enfeebleSet1], [enfeebleSet1], orderCatalog, 2);
  expect(soloSet2.active_buffs).toEqual([["TemporalChainsPlayer", 20]]);
  const soloSet1 = syncSkillGroups(soloSet2, [enfeebleSet1], [enfeebleSet1], orderCatalog, 1);
  expect(soloSet1.active_buffs).toEqual([["EnfeeblePlayer", 19], ["TemporalChainsPlayer", 20]]);
  expect(soloSet1.active_buff_qualities).toEqual([["EnfeeblePlayer", 12], ["TemporalChainsPlayer", 5]]);
  expect(soloSet1.active_buff_supports).toEqual([
    ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
    ["TemporalChainsPlayer", "SupportMagnifiedAreaPlayerTwo"],
  ]);
});

test("weapon swaps and unrelated edits preserve leading and interleaved manual curses without resurrecting removed buffs", async () => {
  const { orderCatalog, enfeeble20, enfeeble19, enfeebleSet1, soloBase } = buffOrderFixture();

  // Manual Temporal Chains placed BEFORE group Enfeeble keeps its leading curse
  // priority across a weapon-set 1 -> 2 -> 1 swap via `switchWeapons`.
  const manualFirstBase: BuildSpec = {
    ...createBlankBuild(),
    active_buffs: [["TemporalChainsPlayer", 20], ["EnfeeblePlayer", 19]],
    active_buff_qualities: [["TemporalChainsPlayer", 5], ["EnfeeblePlayer", 12]],
    active_buff_supports: [
      ["TemporalChainsPlayer", "SupportMagnifiedAreaPlayerTwo"],
      ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
    ],
  };
  let manualFirstStage = {
    ...createBlankStage(manualFirstBase),
    skillGroups: [enfeebleSet1],
    activeSkillGroupId: null,
  };
  const swapManualFirst = (set: 1 | 2) =>
    switchWeapons(manualFirstStage, set, orderCatalog, String, "en", async () => [], (apply) => {
      manualFirstStage = apply(manualFirstStage);
    });
  await swapManualFirst(2);
  expect(manualFirstStage.build.active_buffs).toEqual([["TemporalChainsPlayer", 20]]);
  await swapManualFirst(1);
  expect(manualFirstStage.build.active_buffs).toEqual([
    ["TemporalChainsPlayer", 20],
    ["EnfeeblePlayer", 19],
  ]);
  expect(manualFirstStage.build.active_buff_qualities).toEqual([
    ["TemporalChainsPlayer", 5],
    ["EnfeeblePlayer", 12],
  ]);
  expect(manualFirstStage.build.active_buff_supports).toEqual([
    ["TemporalChainsPlayer", "SupportMagnifiedAreaPlayerTwo"],
    ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
  ]);

  // Also verify group Enfeeble placed BEFORE manual Temporal Chains still restores in original order.
  let groupFirstStage = {
    ...createBlankStage(soloBase),
    skillGroups: [enfeebleSet1],
    activeSkillGroupId: null,
  };
  const swapGroupFirst = (set: 1 | 2) =>
    switchWeapons(groupFirstStage, set, orderCatalog, String, "en", async () => [], (apply) => {
      groupFirstStage = apply(groupFirstStage);
    });
  await swapGroupFirst(2);
  expect(groupFirstStage.build.active_buffs).toEqual([["TemporalChainsPlayer", 20]]);
  await swapGroupFirst(1);
  expect(groupFirstStage.build.active_buffs).toEqual([
    ["EnfeeblePlayer", 19],
    ["TemporalChainsPlayer", 20],
  ]);

  // GPT R3 #3b: Manual Temporal Chains interleaved BETWEEN Herald of Ice group and Enfeeble group
  // stays at index 1 across unrelated Arc edits AND in-place Herald/Enfeeble edits.
  const orderWithArc = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [], bases: [], passives: [], minions: [], skills: [
      { id: "ArcPlayer", name: "Arc", color: 3, types: ["Hit", "Lightning", "Spell"] },
      { id: "EnfeeblePlayer", name: "Enfeeble", color: 3, is_curse: true, types: ["AppliesCurse", "Spell"] },
      { id: "TemporalChainsPlayer", name: "Temporal Chains", color: 3, is_curse: true, types: ["AppliesCurse", "Spell"] },
      { id: "HeraldOfIcePlayer", name: "Herald of Ice", color: 2, is_buff: true, types: ["Buff", "Herald"] },
      { id: "SupportMagnifiedAreaPlayerTwo", name: "Magnified Area II", color: 3, is_support: true },
    ],
  });
  const arc20: ParsedSkillGroup = { id: "grp_arc", ...groupDefaults, gems: [gem("ArcPlayer", 20)] };
  const arc19: ParsedSkillGroup = { id: "grp_arc", ...groupDefaults, gems: [gem("ArcPlayer", 19)] };
  const heraldGrp: ParsedSkillGroup = { id: "grp_hoi", ...groupDefaults, gems: [gem("HeraldOfIcePlayer", 20)] };
  const herald19: ParsedSkillGroup = { id: "grp_hoi", ...groupDefaults, gems: [gem("HeraldOfIcePlayer", 19)] };
  const interleavedBase: BuildSpec = {
    ...createBlankBuild(),
    active_buffs: [
      ["HeraldOfIcePlayer", 20],
      ["TemporalChainsPlayer", 20],
      ["EnfeeblePlayer", 20],
    ],
    active_buff_qualities: [
      ["TemporalChainsPlayer", 5],
      ["EnfeeblePlayer", 12],
    ],
    active_buff_supports: [["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"]],
  };
  const afterArcEdit = syncSkillGroups(
    interleavedBase,
    [arc19, heraldGrp, enfeeble20],
    [arc20, arc19],
    orderWithArc,
  );
  expect(afterArcEdit.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
    ["EnfeeblePlayer", 20],
  ]);
  const afterHeraldEdit = syncSkillGroups(
    afterArcEdit,
    [arc19, herald19, enfeeble20],
    [heraldGrp, herald19],
    orderWithArc,
  );
  expect(afterHeraldEdit.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 19],
    ["TemporalChainsPlayer", 20],
    ["EnfeeblePlayer", 20],
  ]);
  const afterEnfEdit = syncSkillGroups(
    afterHeraldEdit,
    [arc19, herald19, enfeeble19],
    [enfeeble20, enfeeble19],
    orderWithArc,
  );
  expect(afterEnfEdit.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 19],
    ["TemporalChainsPlayer", 20],
    ["EnfeeblePlayer", 19],
  ]);

  // GPT R3 #3c: Direct `syncSkillGroups` with Enfeeble already removed from `active_buffs` must
  // NOT resurrect Enfeeble when editing unrelated Arc group.
  const withoutEnf: BuildSpec = {
    ...createBlankBuild(),
    active_buffs: [["HeraldOfIcePlayer", 20], ["TemporalChainsPlayer", 20]],
  };
  const afterArcWithoutEnf = syncSkillGroups(
    withoutEnf,
    [arc19, heraldGrp, enfeeble20],
    [arc20, arc19],
    orderWithArc,
  );
  expect(afterArcWithoutEnf.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
  ]);
});

test("buff panel removal, interleaved manual curses, and weapon swaps stay consistent in BuildProvider", async () => {
  const arcGroup: ParsedSkillGroup = {
    id: "grp_arc", ...groupDefaults,
    gems: [gem("ArcPlayer", 20)],
  };
  const heraldGroup: ParsedSkillGroup = {
    id: "grp_hoi", ...groupDefaults,
    gems: [gem("HeraldOfIcePlayer", 20)],
  };
  const enfGroup: ParsedSkillGroup = {
    id: "grp_enf", ...groupDefaults,
    sets: [true, false, false],
    gems: [{ ...gem("EnfeeblePlayer", 20, 10), corrupted: true }],
  };
  const blaspGroup: ParsedSkillGroup = {
    id: "grp_blasp", ...groupDefaults,
    gems: [gem("BlasphemyPlayer", 20), gem("EnfeeblePlayer", 20)],
  };
  const imported = importedBuild("ArcPlayer", [arcGroup, heraldGroup, enfGroup], {
    active_buffs: [
      ["HeraldOfIcePlayer", 20],
      ["TemporalChainsPlayer", 20],
      ["EnfeeblePlayer", 20],
    ],
    active_buff_qualities: [["EnfeeblePlayer", 10]],
    corrupted_buffs: ["EnfeeblePlayer"],
  });
  await using app = createWorkbench({
    importBuildCode: async () => imported,
  });
  const tabs = await app.render(null);
  await edit(tabs.a.importBuildCode, pobCode);

  // 1. Interleaved manual Temporal Chains survives unrelated Arc edit AND weapon-set 1 -> 2 -> 1.
  await edit(tabs.a.updateSkillGroup, "grp_arc", (g) => ({
    ...g,
    gems: g.gems.map((x) => ({ ...x, level: 19 })),
  }));
  expect(tabs.a.build.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
    ["EnfeeblePlayer", 20],
  ]);
  await edit(tabs.a.switchWeaponSet, 2);
  expect(tabs.a.build.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
  ]);
  await edit(tabs.a.switchWeaponSet, 1);
  expect(tabs.a.build.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
    ["EnfeeblePlayer", 20],
  ]);

  // 2. Explicitly removing Enfeeble via `toggleActiveBuff` prevents unrelated Arc edits AND
  //    weapon-set 1 -> 2 -> 1 swaps from resurrecting Enfeeble; editing Enfeeble's own group restores it.
  await edit(tabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(tabs.a.build.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
  ]);
  expect(tabs.a.build.corrupted_buffs).toBeUndefined();
  await edit(tabs.a.updateSkillGroup, "grp_arc", (g) => ({
    ...g,
    gems: g.gems.map((x) => ({ ...x, level: 18 })),
  }));
  expect(tabs.a.build.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
  ]);
  await edit(tabs.a.switchWeaponSet, 2);
  await edit(tabs.a.switchWeaponSet, 1);
  expect(tabs.a.build.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
  ]);
  await edit(tabs.a.updateSkillGroup, "grp_enf", (g) => ({
    ...g,
    gems: g.gems.map((x) => ({ ...x, level: 19 })),
  }));
  expect(tabs.a.build.active_buffs).toEqual([
    ["HeraldOfIcePlayer", 20],
    ["TemporalChainsPlayer", 20],
    ["EnfeeblePlayer", 19],
  ]);

  // 3. Removing a Blasphemy-linked curse via `toggleActiveBuff` also clears `meta_links` so
  //    subsequent unrelated Arc edits never emit an orphan `meta_links` entry.
  const blaspImport = importedBuild("ArcPlayer", [arcGroup, blaspGroup], {
    active_buffs: [["EnfeeblePlayer", 20]],
    meta_links: { EnfeeblePlayer: ["BlasphemyPlayer", 20] },
  });
  await using app2 = createWorkbench({
    importBuildCode: async () => blaspImport,
  });
  const tabs2 = await app2.render(null);
  await edit(tabs2.a.importBuildCode, pobCode);
  await edit(tabs2.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(tabs2.a.build.active_buffs).toEqual([]);
  expect(tabs2.a.build.meta_links).toEqual({});
  await edit(tabs2.a.updateSkillGroup, "grp_arc", (g) => ({
    ...g,
    gems: g.gems.map((x) => ({ ...x, level: 19 })),
  }));
  expect(tabs2.a.build.active_buffs).toEqual([]);
  expect(tabs2.a.build.meta_links).toEqual({});
});

const importedBuild = <T extends object>(main_skill: string, skillGroups: ParsedSkillGroup[], fields: T) => ({
  meta: {
    mainSocketGroup: 1,
    activeWeaponSet: 1,
    weaponSetNodes: [[], [], []],
    hasNativeInputs: false,
    notes: "",
    skillGroups,
    vaultItems: {
      "1": "Rarity: NORMAL\nAxe",
      "2": "Rarity: NORMAL\nBow\nImplicits: 0\nUnrecognized modifier",
    },
    slotItemIds: { "Weapon 1": "1", "Weapon 1 Swap": "2" },
  },
  build: { ...createBlankBuild(), skill_level: [main_skill, 20] satisfies [string, number], ...fields },
  summary: { class_name: "Warrior", main_skill, level: 80 },
});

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
    { baseType: "中文名称", properties: [{ type: 5, values: [["21", 0]] }], socketedItems: [{ baseType: "SupportTest", support: true }] },
  ],
};

function toggleBuffFixture() {
  const arcGroup: ParsedSkillGroup = {
    id: "grp_arc", ...groupDefaults,
    gems: [gem("ArcPlayer", 20)],
  };
  const enfGroup: ParsedSkillGroup = {
    id: "grp_enf", ...groupDefaults,
    gems: [
      { ...gem("EnfeeblePlayer", 19, 10), corrupted: true },
      gem("SupportMagnifiedAreaPlayerTwo", 1, 0, true),
      gem("SupportTest", 1, 0, true),
    ],
  };
  const blaspGroup: ParsedSkillGroup = {
    id: "grp_blasp", ...groupDefaults,
    sets: [true, false, false],
    gems: [
      gem("BlasphemyPlayer", 20),
      { ...gem("EnfeeblePlayer", 19, 10), corrupted: true },
      gem("SupportMagnifiedAreaPlayerTwo", 1, 0, true),
    ],
  };
  const expectedBlasp = {
    active_buffs: [["EnfeeblePlayer", 19]],
    active_buff_qualities: [["EnfeeblePlayer", 10]],
    active_buff_supports: [["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"]],
    corrupted_buffs: ["EnfeeblePlayer"],
    buff_group_actives: { EnfeeblePlayer: ["BlasphemyPlayer", "EnfeeblePlayer"] },
    meta_links: { EnfeeblePlayer: ["BlasphemyPlayer", 20] },
  };
  return { arcGroup, enfGroup, blaspGroup, expectedBlasp };
}

test("toggleActiveBuff resyncs a standalone group-owned buff unless its owning group is disabled", async () => {
  const { arcGroup, enfGroup } = toggleBuffFixture();
  const enfImport = importedBuild("ArcPlayer", [arcGroup, enfGroup], {
    active_buffs: [["EnfeeblePlayer", 19]],
    active_buff_qualities: [["EnfeeblePlayer", 10]],
    active_buff_supports: [
      ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
      ["EnfeeblePlayer", "SupportTest"],
    ],
    corrupted_buffs: ["EnfeeblePlayer"],
    life_reserved_groups: [["EnfeeblePlayer", 19, ["SupportMagnifiedAreaPlayerTwo", "SupportTest"]]],
  });
  await using enfApp = createWorkbench({ importBuildCode: async () => enfImport });
  const enfTabs = await enfApp.render(null);
  await edit(enfTabs.a.importBuildCode, pobCode);

  await edit(enfTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(enfTabs.a.build.active_buffs).toEqual([]);
  expect(enfTabs.a.build.active_buff_qualities).toEqual([]);
  expect(enfTabs.a.build.active_buff_supports).toEqual([]);
  expect(enfTabs.a.build.corrupted_buffs).toBeUndefined();
  expect(enfTabs.a.build.life_reserved_groups).toEqual([]);

  await edit(enfTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  const expectedEnf = {
    active_buffs: [["EnfeeblePlayer", 19]],
    active_buff_qualities: [["EnfeeblePlayer", 10]],
    active_buff_supports: [
      ["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"],
      ["EnfeeblePlayer", "SupportTest"],
    ],
    corrupted_buffs: ["EnfeeblePlayer"],
    life_reserved_groups: [["EnfeeblePlayer", 19, ["SupportMagnifiedAreaPlayerTwo", "SupportTest"]]],
    meta_links: {},
  };
  expect(enfTabs.a.build).toMatchObject(expectedEnf);

  await edit(enfTabs.a.updateSkillGroup, "grp_arc", (g) => ({
    ...g,
    gems: g.gems.map((x) => ({ ...x, level: 19 })),
  }));
  expect(enfTabs.a.build).toMatchObject(expectedEnf);

  // Disabled owning group stays manual-only when added, and removing it does not suppress the group.
  await edit(enfTabs.a.toggleSkillGroupEnabled, "grp_enf");
  await edit(enfTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(enfTabs.a.build.active_buffs).toEqual([["EnfeeblePlayer", 20]]);
  expect(enfTabs.a.build.active_buff_qualities).toEqual([]);
  expect(enfTabs.a.build.active_buff_supports).toEqual([]);
  expect(enfTabs.a.build.corrupted_buffs).toBeUndefined();
  expect(enfTabs.a.build.life_reserved_groups).toEqual([]);
  await edit(enfTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(enfTabs.a.build.active_buffs).toEqual([]);
  expect(enfTabs.a.stages.find((s) => s.id === enfTabs.a.activeStageId)?.suppressedBuffs).toBeUndefined();
});

test("toggleActiveBuff on a Blasphemy-owned curse resyncs meta_links without leaking across weapon sets", async () => {
  const { arcGroup, blaspGroup, expectedBlasp } = toggleBuffFixture();
  const blaspImport = importedBuild("ArcPlayer", [arcGroup, blaspGroup], {
    active_buffs: [["EnfeeblePlayer", 19]],
    active_buff_qualities: [["EnfeeblePlayer", 10]],
    active_buff_supports: [["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"]],
    corrupted_buffs: ["EnfeeblePlayer"],
    buff_group_actives: { EnfeeblePlayer: ["BlasphemyPlayer", "EnfeeblePlayer"] },
    meta_links: { EnfeeblePlayer: ["BlasphemyPlayer", 20] },
  });
  await using blaspApp = createWorkbench({ importBuildCode: async () => blaspImport });
  const blaspTabs = await blaspApp.render(null);
  await edit(blaspTabs.a.importBuildCode, pobCode);

  await edit(blaspTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(blaspTabs.a.build.active_buffs).toEqual([]);
  expect(blaspTabs.a.build.meta_links).toEqual({});
  expect(blaspTabs.a.build.buff_group_actives).toBeUndefined();

  await edit(blaspTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(blaspTabs.a.build).toMatchObject(expectedBlasp);

  await edit(blaspTabs.a.updateSkillGroup, "grp_arc", (g) => ({
    ...g,
    gems: g.gems.map((x) => ({ ...x, level: 19 })),
  }));
  expect(blaspTabs.a.build).toMatchObject(expectedBlasp);

  // Set 1 active -> Set 2 manual Enfeeble ON then OFF -> Set 1 restores full Blasphemy projection
  // without suppressing Enfeeble, while retaining its buffOrder anchor slot.
  const activeBlaspStage = () =>
    blaspTabs.a.stages.find((s) => s.id === blaspTabs.a.activeStageId);
  await edit(blaspTabs.a.switchWeaponSet, 2);
  expect(blaspTabs.a.build.active_buffs).toEqual([]);
  expect(activeBlaspStage()?.suppressedBuffs).toBeUndefined();

  await edit(blaspTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(blaspTabs.a.build.active_buffs).toEqual([["EnfeeblePlayer", 20]]);
  expect(blaspTabs.a.build.meta_links).toEqual({});

  await edit(blaspTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(blaspTabs.a.build.active_buffs).toEqual([]);
  expect(activeBlaspStage()?.suppressedBuffs).toBeUndefined();
  expect(activeBlaspStage()?.buffOrder).toEqual(["EnfeeblePlayer"]);

  await edit(blaspTabs.a.switchWeaponSet, 1);
  expect(blaspTabs.a.build).toMatchObject(expectedBlasp);
  expect(activeBlaspStage()?.suppressedBuffs).toBeUndefined();

  // Set 1 removal -> Set 2 manual Enfeeble -> unrelated Arc edit must stay manual with no set-1 meta_links.
  await edit(blaspTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  await edit(blaspTabs.a.switchWeaponSet, 2);
  await edit(blaspTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(blaspTabs.a.build.active_buffs).toEqual([["EnfeeblePlayer", 20]]);
  expect(blaspTabs.a.build.active_buff_qualities).toEqual([]);
  expect(blaspTabs.a.build.active_buff_supports).toEqual([]);
  expect(blaspTabs.a.build.corrupted_buffs).toBeUndefined();
  expect(blaspTabs.a.build.buff_group_actives).toBeUndefined();
  expect(blaspTabs.a.build.meta_links).toEqual({});

  await edit(blaspTabs.a.updateSkillGroup, "grp_arc", (g) => ({
    ...g,
    gems: g.gems.map((x) => ({ ...x, level: 18 })),
  }));
  expect(blaspTabs.a.build.active_buffs).toEqual([["EnfeeblePlayer", 20]]);
  expect(blaspTabs.a.build.active_buff_qualities).toEqual([]);
  expect(blaspTabs.a.build.active_buff_supports).toEqual([]);
  expect(blaspTabs.a.build.corrupted_buffs).toBeUndefined();
  expect(blaspTabs.a.build.buff_group_actives).toBeUndefined();
  expect(blaspTabs.a.build.meta_links).toEqual({});
});

test("toggleActiveBuff on a Blasphemy-owned curse restores skill_detached_from_meta for a standalone main curse", async () => {
  const { blaspGroup, expectedBlasp } = toggleBuffFixture();
  const standaloneMain: ParsedSkillGroup = {
    id: "grp_enf_main", ...groupDefaults,
    gems: [gem("EnfeeblePlayer", 20)],
  };
  const detachedImport = importedBuild("EnfeeblePlayer", [standaloneMain, blaspGroup], {
    active_buffs: [["EnfeeblePlayer", 19]],
    active_buff_qualities: [["EnfeeblePlayer", 10]],
    active_buff_supports: [["EnfeeblePlayer", "SupportMagnifiedAreaPlayerTwo"]],
    corrupted_buffs: ["EnfeeblePlayer"],
    buff_group_actives: { EnfeeblePlayer: ["BlasphemyPlayer", "EnfeeblePlayer"] },
    meta_links: { EnfeeblePlayer: ["BlasphemyPlayer", 20] },
    skill_detached_from_meta: true,
  });
  await using detachedApp = createWorkbench({ importBuildCode: async () => detachedImport });
  const detachedTabs = await detachedApp.render(null);
  await edit(detachedTabs.a.importBuildCode, pobCode);

  await edit(detachedTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(detachedTabs.a.build.meta_links).toEqual({});
  expect(detachedTabs.a.build.skill_detached_from_meta).toBeUndefined();

  await edit(detachedTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(detachedTabs.a.build).toMatchObject({ ...expectedBlasp, skill_detached_from_meta: true });

  // Removing a buff clears both rich-object and legacy-array `standalone_banners` side fields.
  await edit(detachedTabs.a.replaceBuild, {
    ...detachedTabs.a.build,
    active_buffs: [["WarBannerReservationPlayer", 18]],
    meta_links: { WarBannerReservationPlayer: ["EnduringLegacyReservationPlayer", 20] },
    standalone_banners: { WarBannerReservationPlayer: { level: 21, quality: 20, corrupted: true } },
  });
  await edit(detachedTabs.a.toggleActiveBuff, "WarBannerReservationPlayer");
  expect(detachedTabs.a.build.standalone_banners).toBeUndefined();

  await edit(detachedTabs.a.replaceBuild, {
    ...detachedTabs.a.build,
    active_buffs: [["WarBannerReservationPlayer", 18]],
    meta_links: { WarBannerReservationPlayer: ["EnduringLegacyReservationPlayer", 20] },
    standalone_banners: ["WarBannerReservationPlayer"],
  });
  await edit(detachedTabs.a.toggleActiveBuff, "WarBannerReservationPlayer");
  expect(detachedTabs.a.build.standalone_banners).toBeUndefined();
});

test("suppressedBuffs scopes per group across weapon sets and inactive group edits keep manual buffs", async () => {
  // Helper compatibility: scoped keys and legacy bare IDs both match, without cross-group leakage.
  expect(suppressionKey("g1", "EnfeeblePlayer")).toBe("g1:EnfeeblePlayer");
  const scopedSet = new Set(["g1:EnfeeblePlayer"]);
  expect(isGroupBuffSuppressed(scopedSet, "g1", "EnfeeblePlayer")).toBe(true);
  expect(isGroupBuffSuppressed(scopedSet, "g2", "EnfeeblePlayer")).toBe(false);
  const legacySet = new Set(["EnfeeblePlayer"]);
  expect(isGroupBuffSuppressed(legacySet, "g1", "EnfeeblePlayer")).toBe(true);
  expect(isGroupBuffSuppressed(legacySet, "g2", "EnfeeblePlayer")).toBe(true);

  const arcGroup: ParsedSkillGroup = {
    id: "grp_arc", ...groupDefaults,
    gems: [gem("ArcPlayer", 20)],
  };
  const set1Enf: ParsedSkillGroup = {
    id: "g1", ...groupDefaults,
    sets: [true, false, false],
    gems: [gem("EnfeeblePlayer", 19)],
  };
  const set2Enf: ParsedSkillGroup = {
    id: "g2", ...groupDefaults,
    sets: [false, true, false],
    gems: [gem("EnfeeblePlayer", 20)],
  };

  // Counterexample 1: Suppressing Group 1's Enfeeble on Set 1 must NOT suppress Group 2's Enfeeble on Set 2.
  const dualImport = importedBuild("ArcPlayer", [arcGroup, set1Enf, set2Enf], {
    active_buffs: [["EnfeeblePlayer", 19]],
  });
  await using dualApp = createWorkbench({ importBuildCode: async () => dualImport });
  const dualTabs = await dualApp.render(null);
  await edit(dualTabs.a.importBuildCode, pobCode);
  const activeDualStage = () =>
    dualTabs.a.stages.find((s) => s.id === dualTabs.a.activeStageId);

  await edit(dualTabs.a.toggleActiveBuff, "EnfeeblePlayer");
  expect(dualTabs.a.build.active_buffs).toEqual([]);
  expect(activeDualStage()?.suppressedBuffs).toEqual(["g1:EnfeeblePlayer"]);

  await edit(dualTabs.a.switchWeaponSet, 2);
  expect(dualTabs.a.build.active_buffs).toEqual([["EnfeeblePlayer", 20]]);
  expect(activeDualStage()?.suppressedBuffs).toEqual(["g1:EnfeeblePlayer"]);

  // Editing g2 on Set 2 never drops g1's suppression on Set 1.
  await edit(dualTabs.a.updateSkillGroup, "g2", (g) => ({ ...g, label: "Set 2 Curse" }));
  expect(dualTabs.a.build.active_buffs).toEqual([["EnfeeblePlayer", 20]]);
  expect(activeDualStage()?.suppressedBuffs).toEqual(["g1:EnfeeblePlayer"]);

  await edit(dualTabs.a.switchWeaponSet, 1);
  expect(dualTabs.a.build.active_buffs).toEqual([]);
  expect(activeDualStage()?.suppressedBuffs).toEqual(["g1:EnfeeblePlayer"]);

  // Editing g1's gem level on Set 1 clears g1:EnfeeblePlayer and restores its projection.
  await edit(dualTabs.a.updateSkillGroup, "g1", (g) => ({
    ...g,
    gems: g.gems.map((x) => ({ ...x, level: 18 })),
  }));
  expect(dualTabs.a.build.active_buffs).toEqual([["EnfeeblePlayer", 18]]);
  expect(activeDualStage()?.suppressedBuffs).toBeUndefined();

  // Counterexample 2: Editing an inactive Set 1 group while on Set 2 must NOT delete manual Enfeeble Lv15.
  const disabledSet1: ParsedSkillGroup = {
    id: "g_disabled", ...groupDefaults,
    enabled: false,
    sets: [true, false, false],
    gems: [gem("TemporalChainsPlayer", 19)],
  };
  const soloImport = importedBuild("ArcPlayer", [arcGroup, set1Enf, disabledSet1], {
    active_buffs: [["EnfeeblePlayer", 19]],
  });
  await using soloApp = createWorkbench({ importBuildCode: async () => soloImport });
  const soloTabs = await soloApp.render(null);
  await edit(soloTabs.a.importBuildCode, pobCode);

  await edit(soloTabs.a.switchWeaponSet, 2);
  expect(soloTabs.a.build.active_buffs).toEqual([]);
  await edit(soloTabs.a.toggleActiveBuff, "EnfeeblePlayer", 15);
  await edit(soloTabs.a.toggleActiveBuff, "TemporalChainsPlayer", 12);
  expect(soloTabs.a.build.active_buffs).toEqual([
    ["EnfeeblePlayer", 15],
    ["TemporalChainsPlayer", 12],
  ]);

  await edit(soloTabs.a.updateSkillGroup, "g1", (g) => ({ ...g, label: "Set 1 Only" }));
  expect(soloTabs.a.build.active_buffs).toEqual([
    ["EnfeeblePlayer", 15],
    ["TemporalChainsPlayer", 12],
  ]);

  // Disabled per-set group also never clobbers manual Temporal Chains across weapon swaps.
  await edit(soloTabs.a.switchWeaponSet, 1);
  expect(soloTabs.a.build.active_buffs).toEqual([
    ["EnfeeblePlayer", 19],
    ["TemporalChainsPlayer", 12],
  ]);
});

test.each(["PoB2", "WeGame"])("%s import → weapon swap → skill → evaluation → undo and redo", async (format: string) => {
  const isPob = format === "PoB2";
  const [code, first, second, packet] = isPob
    ? [pobCode, "1", "2", "import_item_1_0"]
    : [JSON.stringify(bundle), "wg_eq_1", "wg_eq_2", "wg_item:0:Weapon:global"];
  const groups = isPob ? pobGroups : pobGroups.map((g) => ({ ...g, includeInFullDps: false }));
  const imported = importedBuild("First", groups, {
    weapon_quality: [15, 0],
    equipped_bases: [["weapon_main", "Axe"]],
    packets: [{ instance_id: packet, domain: { kind: "item", slot: "weapon_main" }, slots: [] }],
    import_unsupported: [{ instance_id: packet, stat_id: "unknown", value: 1, reason: "unmatched_item_line" }],
    use_max_charges: [true, true, true],
    radius_jewel_grants: [[42, 840, true, "damage_+%", 5]],
    socketed_jewel_anoints: [[42, [11]]],
    active_buffs: [["Buff", 10]],
    life_reserved_groups: [["Buff", 10, ["Support"]]],
  });
  const evaluate = mock(async (_build: BuildSpec): Promise<EvalReport> => ({
    ...evaluation(123.75),
    self_effects: { chill: { duration_mult: 58, avoidance_pct: 31 } },
    buff_stats: { Buff: { interval_seconds: 7.2142857, area_mult: 145 } },
    flasks: [{
      base_index: 1, base_id: "Charm", trigger: "freeze", triggered: true,
      max_charges: 40, charges_used: 40, uses_from_full: 1, charges_per_minute: 0,
      charge_gain_mult: 120, duration_seconds: 3, life: 0, mana: 0, instant_pct: 0,
      kill_charges: { Buff: [6.25, 12.5] },
    }],
    source_stats: {
      "linked_support:0:SupportTest": [
        { stat_id: "support_stat", value: 25, is_local: false },
      ],
    },
  }));
  await using app = createWorkbench({
    async [isPob ? "importBuildCode" : "importWeGameJson"](input: string) {
      expect(input).toBe(code);
      return imported;
    },
    async evalBatch(_build, patches, metric_ids) {
      return {
        metric_ids,
        values: patches.flatMap((row) => {
          const dps = row.some((p) => p?.op === "remove_linked_support") ? 123.75 - 12.25 : 100;
          return metric_ids.map((metric) => metric === "combined_dps" ? dps : 7);
        }),
        complete: patches.map(() => true),
        unsupported_counts: patches.map(() => 0),
        added_unsupported_counts: patches.map(() => 0),
      };
    },
    eval: evaluate,
  });
  const tabs = await app.render(h(CalcsPanel));
  await edit(tabs.a.importBuildCode, code);
  expect(tabs.a.skillGroups).toHaveLength(2);
  expect(tabs.a.slotItemIds.weapon1).toBe(first);
  if (isPob) expect(tabs.a.skillGroups[0].includeInFullDps).toBe(true);
  await edit(tabs.a.switchWeaponSet, 2);
  const swapped = tabs.a.build;
  expect(tabs.a.activeWeaponSet).toBe(2);
  expect(tabs.a.slotItemIds.weapon1).toBe(second);
  expect(swapped.scenario?.conditions).toContain("weapon_set_two");
  expect(swapped.packets).toEqual([]);
  expect(tabs.a.saveError).toBeNull();
  expect(swapped.import_unsupported).toEqual(isPob
    ? [{ instance_id: "ui_slot:weapon1", stat_id: "item_lines", value: 1, reason: "unresolved_item_lines" }]
    : []);
  await edit(tabs.a.selectSkillGroup, tabs.a.skillGroups[1].id);
  const selected = tabs.a.build;
  await edit(tabs.a.runEval);
  expect(evaluate.mock.lastCall?.[0]).toMatchObject({
    skill_level: ["Second", 20],
    linked_supports: ["SupportTest"],
    scenario: { conditions: ["weapon_set_two"] },
  });
  expect(selected).toMatchObject({
    skill_quality: 17,
    skill_corrupted: true,
    skill_set_index: 1,
    linked_support_levels: [["SupportTest", 3]],
  });
  expect(tabs.a.evalReport?.metrics.combined_dps).toBe(123.75);
  for (const text of ["7.21", "145%", "120%", "58%", "31%", "6.25", "12.5", en["charm.freeze"]]) {
    expect(app.container.textContent).toContain(text);
  }
  await edit(tabs.a.undo);
  expect(tabs.a.build).toEqual(swapped);
  expect(tabs.a.activeSkillGroupId).toBe(tabs.a.skillGroups[0].id);
  await edit(tabs.a.undo);
  expect(tabs.a.slotItemIds.weapon1).toBe(first);
  expect(tabs.a.build.packets).toEqual(imported.build.packets);
  await edit(tabs.a.redo);
  await edit(tabs.a.redo);
  expect(tabs.a.build).toEqual(selected);
  expect(tabs.a.canRedo).toBe(false);
  await edit(tabs.a.switchWeaponSet, 1);
  const restored = tabs.a.build;
  expect(restored.packets).toEqual(imported.build.packets);
  expect(restored.import_unsupported).toEqual(imported.build.import_unsupported);
  expect(restored.weapon_quality).toEqual([15, 0]);
  expect(restored.equipped_bases).toEqual(imported.build.equipped_bases);
  await app.click("calcs.fullDps");
  const checks = app.queryAll<HTMLInputElement>("input[type=checkbox]");
  expect(checks).toHaveLength(2);
  expect(checks[0].checked).toBe(isPob);
  await edit(() => {
    for (const check of checks) if (!check.checked) check.click();
  });
  expect(tabs.a.build).toBe(restored);
  expect(tabs.a.skillGroups.every((g) => g.includeInFullDps)).toBe(true);
  expect(app.query("tfoot th")?.textContent).toContain(en["calcs.independentSum"]);
  expect(app.query("tfoot td")?.textContent).toBe("200.0");
  await edit(tabs.a.undo);
  expect(tabs.a.skillGroups[1].includeInFullDps).toBeFalsy();
  await edit(tabs.a.redo);
  await edit(tabs.a.runEval);
  await app.click("calcs.attribution");
  expect(app.query("details code")?.textContent).toBe("support_stat");
  expect(app.container.textContent).toContain("-12.3");
  await edit(tabs.a.selectSkillGroup, tabs.a.skillGroups[0].id);
  if (isPob) expect(tabs.a.build.skill_set_index).toBe(1);
  for (const set of [2, 1] as const) await edit(tabs.a.switchWeaponSet, set);
  expect(tabs.a.build.import_unsupported).toEqual(imported.build.import_unsupported);
  await edit(tabs.a.setJewelSocket, 42);
  expect(tabs.a.build.radius_jewel_grants).toEqual([]);
  expect(tabs.a.build.socketed_jewel_anoints).toEqual([]);
  await edit(tabs.a.toggleActiveBuff, "Buff");
  expect(tabs.a.build.life_reserved_groups).toEqual([]);
  await edit(tabs.a.setScenarioVar, "frenzy_charges", 0);
  expect(tabs.a.build.use_max_charges).toEqual([true, false, true]);
  expect(tabs.a.build.scenario?.vars?.frenzy_charges).toBe(0);
});

test("toggling and removing skill groups updates socketed projections, reservations, and main skill selection", async () => {
  const imported = importedBuild("First", pobGroups, {});
  await using app = createWorkbench({
    importBuildCode: async () => imported,
  });
  const tabs = await app.render(null);
  await edit(tabs.a.importBuildCode, pobCode);

  const secondGroup = tabs.a.skillGroups[1].id;
  for (const skills of [["First"], ["First", "Second"]]) {
    await edit(tabs.a.toggleSkillGroupEnabled, secondGroup);
    expect(tabs.a.build.socketed_skills).toEqual(skills);
    expect(tabs.a.build.socketed_supports).toEqual(skills.includes("Second") ? ["SupportTest"] : []);
  }
  expect(tabs.a.build.life_reserved_groups).toEqual([["Second", 20, ["SupportTest"]]]);
  expect(tabs.a.build.active_buff_qualities).toContainEqual(["Second", 17]);
  await edit(tabs.a.removeSkillGroup, secondGroup);
  expect(tabs.a.build.active_buff_qualities).not.toContainEqual(["Second", 17]);
  expect(tabs.a.build.life_reserved_groups).toEqual([]);

  await edit(tabs.a.undo);
  await edit(tabs.a.toggleSkillGroupEnabled, secondGroup);
  const firstGroup = tabs.a.activeSkillGroupId!;
  await edit(tabs.a.removeSkillGroup, firstGroup);
  expect(tabs.a.activeSkillGroupId).toBeNull();
  expect(tabs.a.build.skill_level).toBeNull();
  await edit(tabs.a.toggleSkillGroupEnabled, secondGroup);
  expect(tabs.a.build.skill_level).toEqual(["Second", 20]);
  await edit(tabs.a.removeSkillGroup, secondGroup);
  expect(tabs.a.build).toMatchObject({
    skill_level: null, skill_quality: 0, skill_set_index: 0, active_minion: null,
    linked_supports: [], linked_support_levels: [], life_reserved_groups: [],
  });
  await edit(tabs.a.undo);
  expect(tabs.a.build.linked_supports).toEqual(["SupportTest"]);
});

test("file imports trim build codes, create named builds, and discard superseded async imports", async () => {
  const imported = importedBuild("First", pobGroups, {});
  await using app = createWorkbench({
    eval: async () => evaluation(1),
    async importBuildCode(input: string) {
      expect(input).toBe(pobCode);
      return imported;
    },
  });
  const tabs = await app.render(null);

  await edit(tabs.a.importBuildCode, new File(["  ", pobCode, "\n"], "PoB.txt"));
  expect(tabs.a.skillGroups).toHaveLength(2);
  expect(tabs.a.build.skill_level).toEqual(imported.build.skill_level);
  const native = JSON.stringify({ ...createBlankBuild(), level: 58 });
  const previousId = tabs.a.activeBuildId;
  await edit(tabs.a.importBuildCode, new File([native], "Saved.json"), "new");
  expect(tabs.a.activeBuildId).not.toBe(previousId);
  expect(tabs.a.activeBuildName).toBe("Saved");
  expect(tabs.a.build.level).toBe(58);
  const delayed = Promise.withResolvers<string>();
  const pending = tabs.a.importBuildCode({ name: "Late.json", size: 5, text: () => delayed.promise } as File);
  await edit(tabs.a.selectBuild, previousId);
  delayed.resolve(native);
  await expect(pending).rejects.toThrow();
  expect(tabs.a.activeBuildId).toBe(previousId);
  expect(tabs.a.build.level).not.toBe(58);
  await edit(async () => {
    const importing = tabs.a.importBuildCode(native);
    tabs.a.setNotes("keep");
    await expect(importing).rejects.toThrow(en["library.importSuperseded"]);
  });
  expect(tabs.a.notes).toBe("keep");
});

test("charge selections show the resolved limit and a manual zero disables only that limit", async () => {
  await using app = createWorkbench({
    eval: async () => ({
      ...evaluation(1),
      metrics: { max_frenzy_charges: 5 },
      relevant_vars: ["frenzy_charges"],
      scenario_sources: { frenzy_charges: "derived" },
    }),
  });
  const tabs = await app.render(h(ScenarioPanel));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.replaceBuild, {
    ...tabs.a.build, use_max_charges: [true, true, false],
    scenario: { vars: { frenzy_charges: 3 } },
  });
  await edit(tabs.a.runEval);
  const input = () => app.query<HTMLInputElement>(`input[aria-label="${en["var.frenzy_charges"]}"]`)!;
  expect(input().value).toBe("5");
  expect(input().closest("label")?.textContent).toContain(en["scenario.source.derived"]);
  await edit(() => {
    Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!.call(input(), "0");
    input().dispatchEvent(new window.InputEvent("input", { bubbles: true }));
  });
  expect(tabs.a.build.use_max_charges).toEqual([true, false, false]);
  expect(tabs.a.build.scenario?.vars?.frenzy_charges).toBe(0);
  const label = formatMessage("en", "scenario.chargeMaximum", { charge: en["var.frenzy_charges"] });
  await edit(() => app.query<HTMLElement>(`[aria-label="${label}"]`)!.click());
  expect(tabs.a.build.use_max_charges).toEqual([true, true, false]);
  expect(tabs.a.build.scenario?.vars?.frenzy_charges).toBeUndefined();
  await edit(tabs.a.undo);
  expect(tabs.a.build.scenario?.vars?.frenzy_charges).toBe(0);
});

test("optional scenario values keep an explicit zero until cleared", async () => {
  await using app = createWorkbench();
  const tabs = await app.render(null);
  const keys = [
    "seconds_since_enemy_hit_you", "seconds_since_supported_crit",
    "seconds_since_freezing_mark_activated", "seconds_since_purple_flame_pickup",
    "missing_mana_pct", "missing_energy_shield_pct", "reserved_nightguard", "purple_flames", "trigger_rate",
    "persistent_minion_types_in_presence", "nearby_secondary_enemies", "nearby_enemies", "rage",
  ];
  for (const value of [0, undefined]) {
    await edit(() => { for (const key of keys) tabs.a.setScenarioVar(key, value); });
    for (const key of keys) expect(tabs.a.build.scenario?.vars?.[key]).toBe(value);
  }
  const vars = () => tabs.a.build.scenario?.vars;
  await edit(tabs.a.setScenarioVar, "missing_mana_pct", 80);
  await edit(tabs.a.setScenarioVar, "current_mana", 0);
  expect(vars()?.current_mana).toBe(0);
  expect(vars()?.missing_mana_pct).toBeUndefined();
  await edit(tabs.a.setScenarioVar, "missing_mana_pct", undefined);
  expect(vars()?.current_mana).toBe(0);
  await edit(tabs.a.setScenarioVar, "missing_mana_pct", 0);
  expect(vars()?.current_mana).toBeUndefined();
  expect(vars()?.missing_mana_pct).toBe(0);
});

test("mana comparisons are opt-in, preserve the saved scenario and mask unavailable trigger DPS", async () => {
  const batch = mock(async (_build: BuildSpec, patches: unknown[][]) => ({
    metric_ids: ["combined_dps", "hit_dps", "main_hand_avg_hit"] as const,
    values: patches.flatMap(() => [0, 0, 150]),
    unavailable_indices: patches.flatMap((_, i) => [3 * i, 3 * i + 1]),
    complete: patches.map(() => false),
    unsupported_counts: patches.map(() => 1),
    added_unsupported_counts: patches.map(() => 0),
  }));
  await using app = createWorkbench({
    eval: async () => ({ ...evaluation(0), scenario_sources: { current_mana: "missing" } }),
    evalBatch: async (build, patches) => {
      const report = await batch(build, patches);
      return { ...report, metric_ids: [...report.metric_ids] };
    },
  });
  const tabs = await app.render(h(ScenarioPanel));
  await edit(tabs.a.setMainSkill, "ArcPlayer");
  await edit(tabs.a.runEval);
  const saved = tabs.a.build;
  expect(batch).not.toHaveBeenCalled();
  await app.click("scenario.compareMana");
  expect(batch).toHaveBeenCalledTimes(1);
  expect(batch.mock.calls[0][1]).toEqual([100, 65, 50, 36, 35, 0].map((value) =>
    [{ op: "set_scenario_var", var: "missing_mana_pct", value }]));
  expect(tabs.a.build).toBe(saved);
  expect(app.queryAll("tbody tr")).toHaveLength(6);
  expect([...app.queryAll("tbody tr:first-child td")].map((td) => td.textContent)).toEqual(["150.0", "—", "—"]);
  await edit(tabs.a.setScenarioVar, "current_mana", 200);
  expect(app.query("tbody")).toBeNull();
});

test("buff comparisons respect delivery time and average only the three elemental outcomes", async () => {
  const batch = mock(async (patches: unknown[][]) => ({
    metric_ids: ["combined_dps", "hit_dps", "main_hand_avg_hit"] as const,
    values: patches.flatMap((_, i) => [100 * i, 50 * i, 10 * i]),
    unavailable_indices: [3 * 10],
    complete: patches.map((_, i) => i !== 10),
    unsupported_counts: patches.map((_, i) => Number(i === 10)),
    added_unsupported_counts: patches.map(() => 0),
  }));
  await using app = createWorkbench({
    eval: async () => ({ ...evaluation(0), buff_stats: {
      FreezingMarkPlayer: { mark_buff_seconds: 13.5, mark_activations: 2 },
      IntoTheBreachPlayer: { purple_flame_delay_seconds: 5 },
      ElementalConfluxPlayer: { conflux_more_pct: 69 },
    } }),
    evalBatch: async (_, patches) => {
      const report = await batch(patches);
      return { ...report, metric_ids: [...report.metric_ids] };
    },
  });
  const tabs = await app.render(h(ScenarioPanel));
  await edit(tabs.a.setMainSkill, "ArcPlayer");
  await edit(tabs.a.runEval);
  const saved = tabs.a.build;
  expect(batch).not.toHaveBeenCalled();
  await app.click("scenario.compareBuffs");
  expect(batch).toHaveBeenCalledTimes(1);
  const patch = (key: string, value: number) => ({ op: "set_scenario_var", var: key, value });
  const activation = (age: number) => patch("seconds_since_freezing_mark_activated", age);
  const flames = (n: number) => [patch("purple_flames", n), patch("seconds_since_purple_flame_pickup", 5)];
  expect(batch.mock.calls[0][0]).toEqual([
    [], [activation(0)], [activation(4)], [activation(13.5)],
    [patch("purple_flames", 0)], flames(1), flames(5), flames(10), [activation(0), ...flames(10)],
    ...[1, 2, 3, 4].map((n) => [patch("conflux_element", n)]),
  ]);
  expect(tabs.a.build).toBe(saved);
  expect(app.queryAll("tbody tr")).toHaveLength(14);
  expect([...app.queryAll("tbody tr:last-child td")].map((td) => td.textContent)).toEqual(["110.0", "550.0", "—"]);
  expect(app.query("tbody tr:last-child th")?.textContent).not.toContain(en["plan.incomplete"]);
  await edit(tabs.a.setDeveloperMode, true);
  expect(app.query("tbody tr:last-child th")?.textContent).toContain(en["plan.incomplete"]);
  await edit(tabs.a.setScenarioVar, "purple_flames", 3);
  expect(app.query("tbody")).toBeNull();
});

test("exact enemy rarity switches in one edit and leaves the broader condition independent", async () => {
  await using app = createWorkbench();
  const tabs = await app.render(h(ScenarioPanel));
  const toggle = (key: TranslationKey) => edit(() => [...app.queryAll("label")]
    .find((label) => label.textContent?.trim() === en[key])!.querySelector<HTMLElement>('[role="switch"]')!.click());
  const conditions = () => tabs.a.build.scenario?.conditions;
  await toggle("cond.enemy_rare_or_unique");
  for (const rarity of ["enemy_magic", "enemy_rare", "enemy_unique"] as const) {
    await toggle(`cond.${rarity}`);
    expect(conditions()).toEqual(["enemy_rare_or_unique", rarity]);
  }
  await edit(tabs.a.undo);
  expect(conditions()).toEqual(["enemy_rare_or_unique", "enemy_rare"]);
  await toggle("cond.enemy_rare");
  expect(conditions()).toEqual(["enemy_rare_or_unique"]);
});

test("ScenarioPanel opens enemy details by default and displays auto-derived conditions", async () => {
  await using app = createWorkbench({
    eval: async () => ({
      ...evaluation(500),
      derived_conditions: ["banner_planted", "enemy_cursed"],
    }),
  });
  const tabs = await app.render(h(ScenarioPanel));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  const enemyToggle = [...app.queryAll("button")].find((btn) =>
    btn.textContent?.includes("Inspect Enemy Stats"),
  );
  expect(enemyToggle?.getAttribute("aria-expanded")).toBe("true");
  const bannerLabel = [...app.queryAll("label")].find(
    (label) => label.textContent?.trim() === en["cond.banner_planted"],
  );
  const bannerSwitch = bannerLabel?.querySelector<HTMLElement>('[role="switch"]');
  expect(bannerSwitch?.getAttribute("aria-checked")).toBe("true");
  expect(bannerSwitch?.hasAttribute("disabled") || bannerSwitch?.getAttribute("aria-disabled") === "true").toBe(true);
  const moreBtn = () =>
    [...app.queryAll("button")].find((btn) =>
      btn.textContent?.includes("More Counters & Situational Conditions"),
    );
  expect(moreBtn()?.getAttribute("aria-expanded")).toBe("false");
  const searchInput = app.query<HTMLInputElement>(`input[aria-label="${en["scenario.searchConfig"]}"]`)!;
  const setSearch = (text: string) => edit(() => {
    Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!.call(searchInput, text);
    searchInput.dispatchEvent(new window.InputEvent("input", { bubbles: true }));
  });
  await setSearch("Surrounded");
  expect(moreBtn()).toBeUndefined();
  expect([...app.queryAll("label")].some((l) => l.textContent?.trim() === en["cond.while_surrounded"])).toBe(true);
  await setSearch("");
  expect(moreBtn()?.getAttribute("aria-expanded")).toBe("false");
  // Typing a multi-digit value into a situational counter keeps the same input DOM node until blur.
  await edit(() => moreBtn()!.click());
  const trinityInput = () =>
    [...app.queryAll("label")]
      .find((l) => l.textContent?.includes(en["var.trinity_resonance"]))
      ?.querySelector<HTMLInputElement>("input");
  const initialInput = trinityInput()!;
  await edit(() => {
    initialInput.dispatchEvent(new window.FocusEvent("focusin", { bubbles: true }));
  });
  for (const val of ["3", "30", "300"]) {
    await edit(() => {
      Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!.call(initialInput, val);
      initialInput.dispatchEvent(new window.InputEvent("input", { bubbles: true }));
    });
    expect(trinityInput()).toBe(initialInput);
  }
  expect(tabs.a.build.scenario?.vars?.trinity_resonance).toBe(300);
  await edit(() => {
    initialInput.dispatchEvent(new window.FocusEvent("focusout", { bubbles: true }));
  });
  expect(tabs.a.build.scenario?.vars?.trinity_resonance).toBe(300);
  expect(trinityInput()).not.toBe(initialInput);
});

test("projectile path notices follow core diagnostics and distinguish the first impact", async () => {
  await using app = createWorkbench({
    eval: async (build) => {
      const path = build.scenario?.projectile;
      const reason = !path ? "missing_scenario_input:projectile" : path.forked ? "impossible_projectile_path" : "";
      const report = evaluation(100);
      if (reason) {
        report.complete = false;
        report.coverage_gate.unsupported.push({ instance_id: "scenario", stat_id: "projectile", value: 0, reason });
      }
      return report;
    },
  });
  const tabs = await app.render(h("div", null, h(ResultsRail), h(ScenarioPanel)));
  await edit(tabs.a.setMainSkill, "First");
  const notice = () => app.container.querySelector('a[href="#/config?field=projectile"]');
  await edit(tabs.a.runEval);
  expect(notice()?.textContent).toBe(en["shot.missing"]);
  await edit(tabs.a.updateScenario, { projectile: {} });
  await edit(tabs.a.runEval);
  expect(notice()).toBeNull();
  expect(app.container.textContent).toContain(en["shot.first"]);
  await edit(tabs.a.updateScenario, { projectile: { forked: true } });
  await edit(tabs.a.runEval);
  expect(notice()?.textContent).toBe(en["shot.invalid"]);
  expect(app.container.textContent).not.toContain(en["shot.first"]);
});

test("Calcs distinguishes Barrage recharge, attack damage and each skill's cost", async () => {
  const attack = { empowered: true, first_hit: 120, expected_repeats: 0, damage_per_use: 120, uses_per_second: 2 };
  await using app = createWorkbench({
    eval: async () => ({
      ...evaluation(480),
      skill_use: { mana_cost: 40 },
      buff_stats: { BarragePlayer: { life_cost: 51, cast_time_seconds: 0.7 } },
      barrage_comparison: {
        buff_id: "BarragePlayer",
        without_barrage: attack,
        with_barrage: { ...attack, expected_repeats: 2, damage_per_use: 240 },
        stored_uses: 3, cooldown_seconds: 5, recharge_per_second: 0.199,
      },
    }),
  });
  const tabs = await app.render(h(CalcsPanel));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  const section = app.query(`section[aria-label="${en["calcs.attackComparison"]}"]`)!;
  const rows = [...section.querySelectorAll("tbody tr")];
  expect(rows.map((row) => row.querySelector("th")?.textContent)).toEqual([
    expect.stringContaining(en["calcs.empowered"]), expect.stringContaining(en["calcs.empowered"]),
  ]);
  expect(rows.map((row) => row.querySelectorAll("td")[2].textContent)).toEqual(["120", "240"]);
  const details = section.querySelectorAll("dl");
  expect(details[0].textContent).toContain(en["local.mana_cost"]);
  expect(details[0].textContent).not.toContain(en["local.life_cost"]);
  expect(details[1].textContent).toContain(en["local.life_cost"]);
  expect(details[1].textContent).toContain("0.199");
  expect(section.textContent).toContain(en["calcs.barrageHint"]);
});

test("Calcs identifies the executor without prompting for a trigger rate", async () => {
  await using app = createWorkbench({
    eval: async () => ({
      ...evaluation(0), complete: false,
      skill_executor: "clone", reservation_owner: "Multi",
      coverage_gate: {
        ...coverageGate([]), unsupported: ["first", "second"].map((id) => ({
          instance_id: id, stat_id: "effect", value: 1, reason: "missing_scenario_input:missing_life_pct",
        })),
      },
      unavailable_metrics: { combined_dps: "unmodeled_proxy_damage" },
    }),
  });
  const tabs = await app.render(h(CalcsPanel));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  expect([...app.queryAll("p")].some((p) => p.textContent?.includes(en["calcs.cloneAction"]))).toBe(true);
  expect(app.container.textContent).toContain(formatMessage("en", "calcs.reservationOwner", { name: "Multi" }));
  expect(app.queryAll('a[href="#/config?field=missing_life_pct"]')).toHaveLength(1);
  expect(app.query('a[href="#/config?field=trigger_rate"]')).toBeNull();
});

test("unrelated unavailable metrics keep their own badge during a missing trigger", async () => {
  await using app = createWorkbench({
    eval: async () => ({
      ...evaluation(0), complete: false,
      metrics: { combined_dps: 0, main_hand_avg_hit: 500, minion_dps: 0, armour: 0 },
      unavailable_metrics: {
        combined_dps: "missing_scenario_input:trigger_rate", minion_dps: "unresolved_minion",
        armour: "non_finite_metric",
      },
      trigger_status: "missing",
    }),
  });
  const tabs = await app.render(h("div", null, h(ResultsRail), h(CalcsPanel)));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  const rows = [...app.queryAll("button")].filter((b) => b.textContent?.includes(en["metric.armour"]));
  expect(rows.length).toBeGreaterThan(0);
  for (const row of rows) {
    expect(row.closest(".group")?.textContent).toContain(en["calcs.metricUnavailable"]);
  }
  const minion = [...app.queryAll("button")].find((b) => b.textContent?.includes(en["metric.minion_dps"]));
  expect(minion?.textContent).toContain(en["calcs.metricUnavailable"]);
  expect(minion?.textContent).not.toContain(en["metric.main_hand_avg_hit"]);
});

test("missing trigger DPS is distinct from an observed zero and keeps per-hit damage", async () => {
  await using app = createWorkbench({
    eval: async (build) => build.scenario?.vars?.trigger_rate === 0 ? {
      ...evaluation(0), trigger_status: "observed", trigger_rates: { First: 0 },
      scenario_sources: { trigger_rate: "explicit" },
    } : {
      ...evaluation(0), complete: false,
      metrics: { combined_dps: 0, main_hand_avg_hit: 500 },
      unavailable_metrics: { combined_dps: "missing_scenario_input:trigger_rate" },
      trigger_status: "missing", relevant_vars: ["trigger_rate"], scenario_sources: { trigger_rate: "missing" },
    },
  });
  const tabs = await app.render(h("div", null, h(ResultsRail), h(ScenarioPanel)));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  expect(tabs.a.evalReport?.metrics).toEqual({ main_hand_avg_hit: 500 });
  expect(app.container.querySelector('a[href="#/config?field=trigger_rate"]')).toBeTruthy();
  expect(app.container.textContent).toContain(en["scenario.source.missing"]);
  await edit(tabs.a.setScenarioVar, "trigger_rate", 0);
  await edit(tabs.a.runEval);
  expect(tabs.a.evalReport?.metrics.combined_dps).toBe(0);
  const rate = app.container.querySelector('a[href="#/config?field=trigger_rate"]');
  expect(rate?.textContent).toContain(en["results.trigger.observed"]);
  expect(rate?.textContent).toContain("0.00/s");
  expect(app.container.textContent).not.toContain(en["results.missingTrigger"]);
});

test("scenario trials explain missing sources, compare observed zero and apply only the current result", async () => {
  const reason = "missing_scenario_input:trigger_rate";
  await using app = createWorkbench({
    eval: async (build) => {
      const rate = build.scenario?.vars?.trigger_rate;
      const report = evaluation(100);
      report.metrics = { combined_dps: (rate ?? 0) * 100, main_hand_avg_hit: 100 };
      if (rate === 0) report.buff_stats = { Multi: { mana_cost: 20 } };
      const fixed = rate === 2 ? 218 : 198;
      report.spirit_budget = {
        status: "within_budget", total: 60, reserved: 0, remaining: 60, groups: [], unknown_groups: [],
        breakdown: [{
          group_id: "g1", skill_id: "Converted", resource: "life", level: 20, quality: 0,
          count: 1, paid_count: 1, base_spirit: 30, added_spirit: 0, base_percent: 0,
          support_multiplier: 1, amount_multiplier: 1, efficiency_multiplier: 1,
          life_percent_per_spirit: 0.66, unrounded_per_paid: fixed, unrounded_per_free: 0,
          fixed, unrounded_percent: 0, percent: 0, all_weapon_sets: false, links: [],
        }],
      };
      report.relevant_vars = ["trigger_rate"];
      report.scenario_sources = { trigger_rate: rate == null ? "missing" : "explicit" };
      if (rate == null) {
        report.complete = false;
        report.unavailable_metrics = { combined_dps: reason };
        report.coverage_gate.unsupported.push({ reason, instance_id: "rate_source", stat_id: "rate_stat", value: 1 });
      }
      return report;
    },
  });
  const tabs = await app.render(h(ScenarioPanel));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  const section = () => app.query(`section[aria-label="${en["scenario.trialTitle"]}"]`)!;
  expect(section().textContent).toContain("rate_source");
  expect(section().textContent).toContain(en["metric.combined_dps"]);
  expect(section().textContent).not.toContain(en["metric.main_hand_avg_hit"]);
  const typeRate = (value: string) => edit(() => {
    const input = app.query<HTMLInputElement>(`input[aria-label="${en["var.trigger_rate"]}"]`)!;
    Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!.call(input, value);
    input.dispatchEvent(new window.Event("input", { bubbles: true }));
  });
  await app.click("scenario.trialStart");
  expect(app.button("scenario.trialCompare").disabled).toBe(true);
  await typeRate("0");
  await app.click("scenario.trialCompare");
  expect(tabs.a.build.scenario?.vars?.trigger_rate).toBeUndefined();
  const cells = [...section().querySelectorAll("tbody td")].map((c) => c.textContent);
  expect(cells[0]).toBe("—");
  expect(Number(cells[1])).toBe(0);
  expect(cells[2]).toBe("—");
  expect(section().querySelector("tbody")?.textContent).toContain(en["local.mana_cost"]);
  expect(cells[4]).toBe("20");
  await typeRate("2");
  expect(section().querySelector("table")).toBeNull();
  expect(app.button("scenario.trialApply").disabled).toBe(true);
  await app.click("scenario.trialCompare");
  const converted = [...section().querySelectorAll("tbody tr")].find((r) =>
    r.querySelector("th")?.textContent?.includes("Converted"));
  expect([...converted!.querySelectorAll("td")].map((c) => c.textContent)).toEqual(["198", "218", "+20"]);
  await app.click("scenario.trialApply");
  expect(tabs.a.build.scenario?.vars?.trigger_rate).toBe(2);
  await edit(tabs.a.undo);
  await edit(tabs.a.runEval);
  expect(tabs.a.build.scenario?.vars?.trigger_rate).toBeUndefined();
  await app.click("scenario.trialStart");
  await typeRate("1");
  await app.click("scenario.trialDiscard");
  expect(tabs.a.build.scenario?.vars?.trigger_rate).toBeUndefined();
});

test("projectile trials keep invalid paths out of the build and clear a preview on a stage edit", async () => {
  await using app = createWorkbench({
    eval: async (build) => {
      const r = evaluation(100);
      const path = build.scenario?.projectile;
      if (!path || path.forked) {
        r.complete = false;
        r.coverage_gate.unsupported.push({
          reason: path ? "impossible_projectile_path" : "missing_scenario_input:projectile",
          instance_id: "shot", stat_id: "pierce", value: 1,
        });
      }
      return r;
    },
  });
  const tabs = await app.render(h(ScenarioPanel));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  await app.click("scenario.trialStart");
  const path = app.query<HTMLOptionElement>('option[value="set"]')!.parentElement as HTMLSelectElement;
  await edit(() => {
    path.value = "set";
    path.dispatchEvent(new window.Event("change", { bubbles: true }));
  });
  await app.click("scenario.trialCompare");
  expect(app.button("scenario.trialApply").disabled).toBe(false);
  const fork = [...app.queryAll("label")].find((label) => label.textContent?.includes(en["shot.forked"]))!;
  await edit(() => fork.querySelector<HTMLElement>('[role="switch"]')!.click());
  await app.click("scenario.trialCompare");
  expect(app.button("scenario.trialApply").disabled).toBe(true);
  expect(tabs.a.build.scenario?.projectile).toBeUndefined();
  await edit(tabs.a.setLevel, 90);
  await edit(tabs.a.runEval);
  expect(app.button("scenario.trialApply")).toBeUndefined();
  expect(tabs.a.build.scenario?.projectile).toBeUndefined();
});

test("ScenarioPanel surfaces build-referenced conditions and vars at the top without auto-enabling them", async () => {
  await using app = createWorkbench({
    eval: async () => ({
      ...evaluation(500),
      relevant_conditions: ["enemy_shocked", "while_surrounded", "archon_active"],
      relevant_vars: ["trinity_resonance"],
    }),
  });
  const tabs = await app.render(h(ScenarioPanel));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  const heading = [...app.queryAll("h2")].find((h2) =>
    h2.textContent?.includes("Relevant to Your Build (4)"),
  );
  expect(heading).toBeTruthy();
  // Each surfaced condition renders exactly once and stays unchecked/enabled by default.
  for (const key of ["cond.enemy_shocked", "cond.while_surrounded", "cond.archon_active"] as const) {
    const labels = [...app.queryAll("label")].filter((l) => l.textContent?.trim() === en[key]);
    expect(labels).toHaveLength(1);
    const sw = labels[0]!.querySelector<HTMLElement>('[role="switch"]')!;
    expect(sw.getAttribute("aria-checked")).toBe("false");
    expect(sw.hasAttribute("disabled")).toBe(false);
  }
  const trinityLabels = [...app.queryAll("label")].filter((l) =>
    l.textContent?.includes(en["var.trinity_resonance"]),
  );
  expect(trinityLabels).toHaveLength(1);
  // Toggling surfaced conditions (including archon_active) updates scenario.conditions cleanly.
  for (const [key, expected] of [
    ["cond.enemy_shocked", ["enemy_shocked"]],
    ["cond.archon_active", ["enemy_shocked", "archon_active"]],
  ] as const) {
    const sw = [...app.queryAll("label")]
      .find((l) => l.textContent?.trim() === en[key])!
      .querySelector<HTMLElement>('[role="switch"]')!;
    await edit(() => sw.click());
    expect(tabs.a.build.scenario?.conditions).toEqual([...expected]);
    await edit(tabs.a.runEval);
  }
});

test("wrapped modifiers stay in source order across language boundaries", async () => {
  await using app = createWorkbench({
    async decodeItemText(text, language) {
      if (language === "en") expect(text).toBe("First\nSecond\n\nLast");
      return text.split("\n\n").map((raw) => ({
        status: "resolved" as const, source_lines: raw.split("\n").length,
        slots: [{ stat_id: raw, value: 1, is_local: false }],
        stat_ids: [raw], template: raw, any_local: false,
      }));
    },
  });
  const tabs = await app.render(null);
  await edit(tabs.a.applyCustomMods, "First\nSecond\n力量\nLast", "en");
  expect(tabs.a.build.packets?.at(-1)?.slots.map((s) => s.stat_id)).toEqual(["First\nSecond", "力量", "Last"]);
  expect(tabs.a.build.import_unsupported ?? []).toEqual([]);
});

test("custom modifiers report skipped lines, protect earlier edits and follow the active stage", async () => {
  const slots = ["one", "two"].map((stat_id) => ({ stat_id, value: 3, is_local: false }));
  const resolved: LineDecode = { status: "resolved", slots, stat_ids: ["one", "two"], template: "", any_local: false };
  const unmatched: LineDecode = { status: "unmatched", raw_line: "unknown" };
  let request: ReturnType<typeof pendingRequest<LineDecode[]>>;
  await using app = createWorkbench({
    decodeItemText: (_text, _locale, _slot, signal) => request.wait(signal),
  });
  const draft = () => app.query("textarea")!;
  const submit = async (text: string) => {
    request = pendingRequest<LineDecode[]>();
    await edit(() => {
      Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, "value")!.set!.call(draft(), text);
      draft().dispatchEvent(new window.InputEvent("input", { bubbles: true }));
    });
    await app.click("scenario.customModsApply");
    return request;
  };
  const tabs = await app.render(h(ScenarioPanel));
  await app.click("scenario.tabCustom");
  await edit(tabs.a.applyDecodedSlotItem, "ring1", null, "other", slots, "en");
  const other = tabs.a.build.packets;
  const text = "both\n\nunknown\nambiguous";
  const initial = await submit(text);
  await initial.resolve([resolved, unmatched, { status: "ambiguous", raw_line: "ambiguous", candidates: [] }]);
  expect(tabs.a.build.packets?.at(-1)).toMatchObject({ instance_id: "ui_custom_mods", slots });
  expect(tabs.a.toast).toMatchObject({
    tone: "warning", message: formatMessage("en", "scenario.customModsPartial", { count: 1, skipped: 2 }),
  });
  expect(tabs.a.build.import_unsupported?.[0]).toMatchObject({ instance_id: "ui_custom_mods", value: 2 });
  const applied = tabs.a.build;
  for (const result of [[], [unmatched], [{ ...resolved, slots: [] }], null]) {
    const invalid = await submit("unknown");
    if (result) await invalid.resolve(result);
    else await invalid.reject("offline");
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
  await edit(tabs.a.undo);
  expect(tabs.a.build).toEqual(applied);
  expect(draft().value).toBe(text);

  const late = await submit("old draft");
  await edit(tabs.a.duplicateBuild, tabs.a.activeBuildId);
  expect(late.aborted).toBe(true);
  expect(draft().value).toBe(text);
  const current = await submit("new draft");
  await late.resolve([resolved]);
  expect(tabs.a.canUndo).toBe(false);
  expect(app.button("scenario.customModsApply").disabled).toBe(true);
  await current.resolve([resolved]);
  expect(tabs.a.toast?.tone).toBe("positive");
  expect(tabs.a.customModsText).toBe("new draft");
  expect(tabs.a.build.import_unsupported).toEqual([]);

  const oldStage = await submit("late");
  await edit(tabs.a.createStage);
  await oldStage.reject("late error");
  expect(tabs.a.canUndo).toBe(false);
  expect(draft().value).toBe("");
  expect(app.alert()).toBeNull();
  const beforeEdit = await submit("before edit");
  await edit(tabs.a.setNotes, "keep this edit");
  await beforeEdit.resolve([resolved]);
  expect(tabs.a.toast?.tone).toBe("warning");
  expect(tabs.a.notes).toBe("keep this edit");
  expect(tabs.a.customModsText).toBe("");
  expect(tabs.a.canUndo).toBe(false);
  Reflect.deleteProperty(app.adapter, "decodeItemText");
  await submit("missing decoder");
  expect(app.alert()).not.toBeNull();
  await submit("");
  expect(app.alert()).toBeNull();
  expect(tabs.a.canUndo).toBe(false);
});

test("What-If only displays results for the current patches, build and adapter", async () => {
  const report: WhatIfReport = {
    complete: false,
    deltas: [{ metric: "armour", before: 1, after: 2, delta: 1, pct_change: 100 }],
    coverage_gate: coverageGate(["unknown"]),
  };
  let request = pendingRequest<WhatIfReport>();
  await using app = createWorkbench({
    whatIf: (_build, _patches, _metrics, signal) => request.wait(signal),
  });
  const tabs = await app.render(h(ScenarioPanel));
  const patch = { op: "allocate_passive", graph_id: 1 } as const;
  const start = async () => {
    request = pendingRequest<WhatIfReport>();
    await edit(() => { void tabs.a.runWhatIf(); });
    expect(tabs.a.whatIfLoading).toBe(true);
    return request;
  };
  // What-If raw patch builder is gated behind Developer Mode by default.
  expect(
    [...app.queryAll("button")].some((b) => b.textContent?.trim() === en["scenario.tabWhatIf"]),
  ).toBe(false);
  await edit(tabs.a.setDeveloperMode, true);
  await edit(() => {
    app.button("scenario.tabWhatIf").click();
    tabs.a.addWhatIfPatch(patch);
  });
  const initial = await start();
  await initial.resolve(report);
  expect(app.query("caption")?.textContent).toBe(en["plan.incomplete"]);
  expect(app.query("tbody")).not.toBeNull();
  await edit(tabs.a.setDeveloperMode, false);
  expect(app.query("caption")).toBeNull();
  await edit(tabs.a.setDeveloperMode, true);
  await edit(tabs.a.addWhatIfPatch, patch);
  expect(tabs.a.whatIfReport).toBeNull();
  expect(app.query("tbody")).toBeNull();

  const stale = await start();
  await edit(tabs.a.removeWhatIfPatch, 0);
  expect(stale.aborted).toBe(true);
  expect(tabs.a.whatIfLoading).toBe(false);
  const pending = await start();
  await stale.reject("stale error");
  expect(tabs.a.whatIfError).toBeNull();
  expect(tabs.a.whatIfLoading).toBe(true);
  await edit(tabs.a.clearWhatIfPatches);
  await pending.resolve(report);
  expect(tabs.a.whatIfReport).toBeNull();
  expect(tabs.a.whatIfLoading).toBe(false);

  await edit(tabs.a.addWhatIfPatch, patch);
  for (const change of ["build", "adapter"]) {
    const previous = await start();
    if (change === "build") await edit(tabs.a.setScenarioVar, "rage", 10);
    else await app.render(h(ScenarioPanel), { adapterOverride: { ...app.adapter } });
    await previous.resolve(report);
    expect(tabs.a.whatIfReport).toBeNull();
  }
  expect(tabs.a.whatIfLoading).toBe(false);
  const original = tabs.a.build;
  await edit(() => {
    tabs.a.addWhatIfPatch({ ...patch });
    tabs.a.addWhatIfPatch({ op: "set_condition", condition: "while_moving", active: true });
    tabs.a.addWhatIfPatch({ op: "set_scenario_var", var: "rage", value: 12 });
  });
  await edit(tabs.a.applyWhatIfToBaseline);
  expect(tabs.a.build.scenario?.vars?.rage).toBe(12);
  expect(tabs.a.build.scenario?.conditions).toContain("while_moving");
  expect(tabs.a.build.allocated_passives?.filter((n) => n === 1)).toEqual([1]);
  expect(tabs.a.whatIfPatches).toEqual([]);
  await edit(tabs.a.undo);
  expect(tabs.a.build).toEqual(original);
});

test("comparison keeps pinned coverage and hides stale or failed target results", async () => {
  await using app = createWorkbench({ eval: async () => partialReport });
  const firstMetric = () => app.query("tbody td:nth-child(2)")?.textContent;
  const tabs = await app.render(h(ComparePanel));
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  await edit(tabs.a.pinBaseline);
  await edit(tabs.a.duplicateStage);
  await edit(tabs.a.runEval);
  const pinned = firstMetric();
  expect(pinned).toContain("1");
  expect(app.query("thead th:nth-child(2) span")).toBeNull();
  await edit(tabs.a.setDeveloperMode, true);
  expect(app.query("thead th:nth-child(2) span")).not.toBeNull();
  const delayed = pendingRequest<EvalReport>();
  app.adapter.eval = async () => delayed.wait();
  const pickTarget = async (index: number) => {
    await edit(() => app.query<HTMLButtonElement>(`button[aria-label="${en["compare.targetLabel"]}"]`)!.click());
    const choices = [...document.querySelectorAll<HTMLButtonElement>("button[data-compare-option]")];
    await edit(() => choices[index]!.click());
  };
  await pickTarget(1);
  expect(firstMetric()).not.toBe(pinned);
  await delayed.reject("comparison failed");
  expect(app.alert()?.textContent).toContain("comparison failed");
  expect(firstMetric()).not.toBe(pinned);
  await pickTarget(0);
  expect(firstMetric()).toBe(pinned);
  expect(app.alert()).toBeNull();
});

test("base rankings follow the paper slot, metric and build and keep incomplete rows separate", async () => {
  let request = pendingRequest<CandidatePlanReport>();
  const plan = mock((_req: PlanRequest, signal?: AbortSignal) => request.wait(signal));
  await using app = createWorkbench({ plan, eval: async () => partialReport });
  const render = (selectedSlot: "helmet" | "boots") =>
    app.render(h(BasePicker, { planner: true, selectedSlot }));
  const rank = () => edit(() => app.query("button")!.click());
  const row = {
    id: "Boots", before: 1, after: 2, delta: 1, pct_change: 100,
    complete: true, unsupported_count: 0, added_unsupported_count: 0,
  };
  const unmodeled = { ...row, id: "Unmodeled", complete: false };
  const report: CandidatePlanReport = {
    metric: "combined_dps", baseline: 1, baseline_complete: true, baseline_unsupported_count: 1,
    ranked: [row], incomplete: [unmodeled],
  };
  const tabs = await render("helmet");
  await edit(tabs.a.setMainSkill, "First");
  await edit(tabs.a.runEval);
  expect(tabs.a.evalReport?.complete).toBe(false);
  await rank();
  expect(plan.mock.calls[0][0].candidates).toEqual(["Helmet"]);
  const stale = request;
  await render("boots");
  expect(stale.aborted).toBe(true);
  request = pendingRequest<CandidatePlanReport>();
  await rank();
  expect(plan.mock.calls[1][0].candidates).toEqual(["Boots"]);
  await request.resolve({ ...report, baseline_complete: false, ranked: [], incomplete: [row, unmodeled] });
  await stale.resolve({ ...report, ranked: [{ ...row, id: "Helmet" }], incomplete: [] });
  expect(app.container.textContent).not.toContain("Helmet");
  expect(app.container.textContent).toContain(en["plan.noResults"]);
  const statuses = () =>
    [...app.queryAll("tbody td:nth-child(5)")].map((c) => c.textContent);
  expect(statuses()).toEqual([en["plan.incomplete"], en["plan.incomplete"]]);

  await app.select("armour");
  expect(statuses()).toEqual([]);
  request = pendingRequest<CandidatePlanReport>();
  await rank();
  expect(plan.mock.calls[2][0].metric).toBe("armour");
  await request.resolve({ ...report, metric: "armour" });
  expect(statuses()).toEqual([en["plan.complete"], en["plan.incomplete"]]);
  await edit(tabs.a.setScenarioVar, "rage", 10);
  expect(statuses()).toEqual([]);
});

test("skill sets follow the calculated socket and preserve unlisted imports until edited", async () => {
  const gems = [gem("Multi", 1), gem("SupportTest", 1, 0, true), { ...gem("Multi", 20), statSetIndex: 42 }];
  const group = { ...pobGroups[0], mainActiveSkill: 2, gems };
  await using app = createWorkbench({
    importBuildCode: async () => importedBuild("Multi", [group], { skill_set_index: 42 }),
  });
  const tabs = await app.render(h(SkillsPanel));
  const picker = () => app.query<HTMLSelectElement>(`[aria-label="${en["skills.statSet"]}"]`);
  await edit(tabs.a.setMainSkill, "Multi");
  expect([...picker()!.options].map((o) => [o.value, o.textContent])).toEqual([
    ["0", en["skills.defaultStatSet"]], ["2", "Cold-Infused"], ["7", "LastHit"],
  ]);
  await app.select("7");
  expect(tabs.a.build.skill_set_index).toBe(7);
  await edit(tabs.a.replaceBuild, { ...tabs.a.build, skill_detached_from_meta: true });
  await edit(tabs.a.setMainSkill, "Multi", 14);
  expect(picker()!.value).toBe("7");
  expect(tabs.a.build.skill_detached_from_meta).toBe(true);
  await edit(tabs.a.setMainSkill, "Single");
  expect(tabs.a.build.skill_set_index ?? 0).toBe(0);
  expect(tabs.a.build.skill_detached_from_meta).toBeUndefined();
  await edit(tabs.a.replaceBuild, { ...tabs.a.build, skill_detached_from_meta: true });
  await edit(tabs.a.setMainSkill, null);
  expect(tabs.a.build.skill_detached_from_meta).toBeUndefined();

  await edit(tabs.a.importBuildCode, pobCode);
  expect(picker()!.value).toBe("42");
  expect(picker()!.selectedOptions[0].disabled).toBe(true);
  await edit(tabs.a.addSkillGroup, "Single", "Single");
  await edit(tabs.a.selectSkillGroup, tabs.a.skillGroups[1].id);
  expect(picker()).toBeNull();
  expect(tabs.a.build.skill_set_index).toBe(0);
  await edit(tabs.a.selectSkillGroup, group.id);
  expect(tabs.a.build.skill_set_index).toBe(42);
  await app.select("2");
  expect(tabs.a.skillGroups[0].gems.map((g) => g.statSetIndex)).toEqual([1, 1, 2]);
  expect(tabs.a.build.skill_set_index).toBe(2);
  expect([...picker()!.options].map((o) => o.value)).toEqual(["0", "2", "7"]);
  await edit(tabs.a.undo);
  expect(picker()!.value).toBe("42");
});

test("skill ranking sends all native links in one planner request without editing the build", async () => {
  const plan = mock(async ({ metric }: PlanRequest) => ({
    metric, baseline: 1, baseline_complete: true, baseline_unsupported_count: 0,
    ranked: [], incomplete: [],
  }));
  await using app = createWorkbench({ plan });
  const tabs = await app.render(h(SkillsPanel));
  await edit(tabs.a.setMainSkill, "First");
  const before = tabs.a.build;
  await app.click("skills.rankAction");
  expect(plan.mock.calls).toHaveLength(1);
  const request: PlanRequest = plan.mock.calls[0][0];
  expect(request.kind).toBe("supports");
  const gems = request.candidates.map((c) => (c as { gem: string }).gem);
  expect(gems.toSorted()).toEqual(["OtherSupport", "SupportTest"]);
  expect(tabs.a.build).toBe(before);
});

test("BuildProvider tolerates saved stages with null class_name or ascendancyName", async () => {
  await using app = createWorkbench();
  const ws = createBlankWorkspace("Stage 1");
  const raw = JSON.parse(JSON.stringify(ws));
  raw.builds[0].stages[0].build.class_name = null;
  raw.builds[0].stages[0].ascendancyName = null;
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(raw));

  const tabs = await app.render(h(ComparePanel));
  expect(tabs.a.activeClass).toBeUndefined();
  expect(tabs.a.activeAsc).toBeUndefined();
  expect(tabs.a.ascendancyName).toBe("");
});

test("calcs attribution and coverage render CSD descriptions and separate baseline vs removal incompleteness", async () => {
  const wgInput = JSON.stringify({
    format: "wegame",
    version: 1,
    role: { level: 80, class_name: "Warrior" },
    equipments: [
      { inventoryId: "Amulet", baseType: "Amulet" },
      { inventoryId: "Gloves", baseType: "Gloves" },
    ],
    talent_tree: {},
    jewel_data: [],
    skills: [],
  });
  await using app = createWorkbench({
    async importWeGameJson() {
      return importedBuild("First", pobGroups, {
        packets: [
          {
            instance_id: "wg_item:0:Amulet:global",
            domain: { kind: "item", slot: "amulet" },
            slots: [{ stat_id: "additional_all_attributes", value: 6, is_local: false }],
          },
          {
            instance_id: "wg_item:1:Gloves:local",
            domain: { kind: "item", slot: "gloves" },
            slots: [{ stat_id: "local_socketed_items_effect_+%", value: 60, is_local: true }],
          },
        ],
      });
    },
    async eval() {
      return {
        complete: false,
        metrics: { combined_dps: 100, max_life: 500 },
        coverage_gate: {
          modeled_slots: 1,
          no_combat_slots: 0,
          ambiguous: [],
          unsupported: [
            {
              instance_id: "wg_item:1:Gloves:local",
              stat_id: "local_socketed_items_effect_+%",
              value: 60,
              reason: "unmapped_stat_id",
            },
          ],
        },
        source_stats: {
          "wg_item:0:Amulet:global": [
            { stat_id: "additional_all_attributes", value: 6, is_local: false },
          ],
          "wg_item:1:Gloves:local": [
            { stat_id: "local_socketed_items_effect_+%", value: 60, is_local: true },
          ],
        },
        active_skill_stats: {},
        trigger_rates: {},
      };
    },
    async evalBatch(_build, patches, metric_ids) {
      return {
        metric_ids,
        values: patches.flatMap(() => metric_ids.map((m) => (m === "max_life" ? 450 : 100))),
        complete: patches.map(() => false),
        unsupported_counts: patches.map(() => 1),
        added_unsupported_counts: patches.map((ops) =>
          ops.some((p) => p.op === "remove_packet" && p.instance_id.includes("Gloves")) ? 1 : 0,
        ),
      };
    },
  });
  const tabs = await app.render(h(CalcsPanel));
  await edit(tabs.a.importBuildCode, wgInput);
  await edit(tabs.a.runEval);
  await app.click("calcs.attribution");
  const note = app.query('[role="note"]');
  expect(note?.textContent).toBe(formatMessage("en", "calcs.incompleteBaseline", { count: 1 }));
  expect(app.container.textContent).toContain("+6 to all Attributes");
  expect(app.container.textContent).toContain("60% increased effect of Socketed Items");
  const rows = [...app.queryAll("section > div > div")];
  const amuletRow = rows.find((el) => el.textContent?.includes("+6 to all Attributes"))!;
  const glovesRow = rows.find((el) => el.textContent?.includes("60% increased effect of Socketed Items"))!;
  expect(amuletRow.textContent).not.toContain(en["plan.incomplete"]);
  expect(amuletRow.textContent).not.toContain("+1 unmodeled after removal");
  expect(glovesRow.textContent).toContain(formatMessage("en", "calcs.removalAddedIncomplete", { count: 1 }));
  expect(glovesRow.textContent).not.toContain(en["plan.incomplete"]);

  await app.click("calcs.tabCoverage");
  const cell = app.query("tbody td")!;
  expect(cell.textContent).toContain("60% increased effect of Socketed Items");
  expect(cell.querySelector("code")?.textContent).toBe("local_socketed_items_effect_+%");
});

test("group changes use the resolved actor and never transfer it to an unrelated skill", async () => {
  const skillMinion = "Metadata/Monsters/Wolves/WolfCompanionPlayerSummoned";
  const wolf = { ...pobGroups[0], gems: [{
    ...gem("WolfPackPlayer", 20), skillMinion, pobMinionKey: "WolfMinion", skillMinionSkill: 2,
  }] };
  const selected = applySkillGroupToBuild(createBlankBuild(), wolf, null);
  expect(selected.active_minion).toEqual([skillMinion, 20, 2]);
  const edited = { ...wolf, gems: [{ ...wolf.gems[0], level: 18 }] };
  expect(applySkillGroupToBuild(selected, edited, null).active_minion).toEqual([skillMinion, 18, 2]);
  expect(applySkillGroupToBuild(selected, pobGroups[1], null).active_minion).toBeUndefined();
  const other = { ...wolf, id: "another", gems: [gem("WolfPackPlayer", 20)] };
  expect(applySkillGroupToBuild(selected, other, null).active_minion).toBeUndefined();
  await using app = createWorkbench();
  const ws = createBlankWorkspace("Companions");
  Object.assign(ws.builds[0].stages[0], { build: { ...selected, reservation_groups: [wolf, other] }, skillGroups: [wolf, other], activeSkillGroupId: wolf.id });
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(ws));
  const tabs = await app.render(null);
  await edit(tabs.a.setActiveMinion, [skillMinion, 20, 1]);
  expect(tabs.a.build.reservation_groups?.[0].gems[0].skillMinionSkill).toBe(1);
  expect(tabs.a.build.reservation_groups?.[1].gems[0].skillMinion).toBeUndefined();
  await edit(tabs.a.selectSkillGroup, other.id);
  expect(tabs.a.build.active_minion).toBeUndefined();
  await edit(tabs.a.selectSkillGroup, wolf.id);
  expect(tabs.a.build.active_minion).toEqual([skillMinion, 20, 1]);
  expect(tabs.a.skillGroups[0].gems[0].pobMinionKey).toBe("WolfMinion");
  await edit(tabs.a.setActiveMinion, null);
  expect(tabs.a.skillGroups[0].gems[0].skillMinion).toBeUndefined();
  expect(tabs.a.build.reservation_groups?.[0].gems[0].skillMinion).toBeUndefined();
});

test("multi-active support-granted groups delegate host selection to Core via linked_group_active_gems", () => {
  const grantCatalog = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [], bases: [], passives: [], minions: [], skills: [
      { id: "WolfPackPlayer", name: "Wolf Pack", color: 2, is_buff: true, is_minion: true, types: ["CreatesMinion", "Persistent"] },
      { id: "ArcPlayer", name: "Arc", color: 3, types: ["Hit", "Lightning", "Spell"] },
      {
        id: "SupportBoneShrapnelPlayer",
        name: "Bone Shrapnel",
        color: 1,
        is_support: true,
        additional_granted_effects: ["TriggeredBoneShrapnelPlayer"],
      },
      { id: "TriggeredBoneShrapnelPlayer", name: "Bone Shrapnel", color: 1, types: ["Area", "Hit", "SkillGrantedBySupport"] },
      {
        id: "BlasphemyPlayer",
        name: "Blasphemy",
        color: 3,
        types: ["Aura", "Buff", "IsBlasphemy", "Meta", "Persistent"],
        additional_granted_effects: ["SupportBlasphemyPlayer"],
      },
      { id: "SupportBlasphemyPlayer", name: "Blasphemy Support", color: 3, is_support: true },
      { id: "DespairPlayer", name: "Despair", color: 3, is_curse: true, types: ["AppliesCurse", "Area", "Spell"] },
      {
        id: "SupportDoedresUndoingPlayer",
        name: "Doedre's Undoing",
        color: 3,
        is_support: true,
        allowed: ["AppliesCurse"],
        additional_granted_effects: ["ChaosFrogExplosionPlayer"],
      },
      { id: "ChaosFrogExplosionPlayer", name: "Chaos Frog", color: 3, types: ["Area", "Hit", "SkillGrantedBySupport", "Spell"] },
      { id: "SupportVitalityPlayer", name: "Vitality", color: 1, is_support: true, allowed: ["Persistent", "Buff", "AND"] },
      { id: "UnearthPlayer", name: "Unearth", color: 3, types: ["Area", "Bone", "CreatesMinion", "Spell"] },
      { id: "ShieldWallPlayer", name: "Shield Wall", color: 1, types: ["Area", "Attack", "CanCreateStoneElementals", "Wall"] },
      {
        id: "SupportSkitteringStonePlayer",
        name: "Skittering Stone",
        color: 1,
        is_support: true,
        allowed: ["CanCreateStoneElementals"],
        additional_granted_effects: ["TriggeredSkitteringStonePlayer"],
      },
      { id: "TriggeredSkitteringStonePlayer", name: "Skittering Stone", color: 1, types: ["CreatesMinion", "SkillGrantedBySupport"] },
      {
        id: "ConvalescencePlayer",
        name: "Convalescence",
        color: 3,
        is_buff: true,
        types: ["Buff", "Persistent"],
        additional_granted_effects: ["ConvalescenceActivePlayer"],
      },
      { id: "ConvalescenceActivePlayer", name: "Convalescence", color: 3, types: ["Buff", "Cooldown", "Duration", "Spell"] },
      {
        id: "SupportSoulbreakerPlayer",
        name: "Soulbreaker",
        color: 3,
        is_support: true,
        excluded: ["UsedByProxy", "Triggered", "Persistent"],
        additional_granted_effects: ["TriggeredSoulbreakerPlayer"],
      },
      { id: "TriggeredSoulbreakerPlayer", name: "Soulbreaker", color: 3, types: ["Area", "Chaos", "Hit", "SkillGrantedBySupport"] },
    ],
  });

  // 1. [WolfPackPlayer (Lv10), ArcPlayer (Lv20), SupportBoneShrapnelPlayer] forwards exact active gem tuples.
  const wolfArcGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    mainActiveSkill: 3,
    gems: [
      gem("WolfPackPlayer", 10),
      gem("ArcPlayer", 20),
      gem("SupportBoneShrapnelPlayer", 1, 0, true),
    ],
  };
  const wolfArcGem = enabledActiveGem(wolfArcGroup, grantCatalog)!;
  expect(wolfArcGem).toMatchObject({
    parentId: "WolfPackPlayer",
    skillId: "TriggeredBoneShrapnelPlayer",
    level: 10,
  });
  expect(groupFields(createBlankBuild(), wolfArcGroup, wolfArcGem)).toMatchObject({
    skill_level: ["TriggeredBoneShrapnelPlayer", 10],
    skill_parent: "WolfPackPlayer",
    linked_supports: ["SupportBoneShrapnelPlayer"],
    linked_group_actives: ["WolfPackPlayer", "ArcPlayer"],
    linked_group_active_gems: [["WolfPackPlayer", 10, false], ["ArcPlayer", 20, false]],
  });
  const wolfArcBuild = applySkillGroupToBuild(createBlankBuild(), wolfArcGroup, grantCatalog);
  expect(wolfArcBuild.linked_group_actives).toEqual(["WolfPackPlayer", "ArcPlayer"]);
  expect(wolfArcBuild.linked_group_active_gems).toEqual([
    ["WolfPackPlayer", 10, false],
    ["ArcPlayer", 20, false],
  ]);

  // 2. [BlasphemyPlayer (Lv14), DespairPlayer (Lv20, corrupted), SupportDoedresUndoingPlayer, SupportVitalityPlayer]
  const blaspGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    mainActiveSkill: 3,
    gems: [
      gem("BlasphemyPlayer", 14),
      { ...gem("DespairPlayer", 20), corrupted: true },
      gem("SupportDoedresUndoingPlayer", 1, 0, true),
      gem("SupportVitalityPlayer", 1, 0, true),
    ],
  };
  const blaspSel = enabledActiveGem(blaspGroup, grantCatalog)!;
  expect(blaspSel).toMatchObject({
    parentId: "BlasphemyPlayer",
    skillId: "ChaosFrogExplosionPlayer",
    level: 14,
  });
  const blaspSynced = syncSkillGroups(createBlankBuild(), [blaspGroup], [blaspGroup], grantCatalog);
  expect(groupFields(blaspSynced, blaspGroup, blaspSel).linked_group_active_gems).toEqual([
    ["BlasphemyPlayer", 14, false],
    ["DespairPlayer", 20, true],
  ]);
  const blaspBuild = applySkillGroupToBuild(blaspSynced, blaspGroup, grantCatalog);
  expect(blaspBuild.skill_parent).toBe("BlasphemyPlayer");
  expect(blaspBuild.skill_level).toEqual(["ChaosFrogExplosionPlayer", 14]);
  expect(blaspBuild.linked_group_actives).toEqual(["BlasphemyPlayer", "DespairPlayer"]);
  expect(blaspBuild.linked_group_active_gems).toEqual([
    ["BlasphemyPlayer", 14, false],
    ["DespairPlayer", 20, true],
  ]);
  expect(blaspBuild.meta_links).toEqual({ DespairPlayer: ["BlasphemyPlayer", 14] });

  // 3. [UnearthPlayer (Lv10), ShieldWallPlayer (Lv20), SupportSkitteringStonePlayer]
  const shieldGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    mainActiveSkill: 3,
    gems: [
      gem("UnearthPlayer", 10),
      gem("ShieldWallPlayer", 20),
      { ...gem("SupportSkitteringStonePlayer", 1, 0, true), skillMinion: "Rock", skillMinionSkill: 2 },
    ],
  };
  const shieldGem = enabledActiveGem(shieldGroup, grantCatalog)!;
  expect(groupFields(createBlankBuild(), shieldGroup, shieldGem).linked_group_active_gems).toEqual([
    ["UnearthPlayer", 10, false],
    ["ShieldWallPlayer", 20, false],
  ]);
  const shieldBuild = applySkillGroupToBuild(createBlankBuild(), shieldGroup, grantCatalog);
  expect(shieldBuild.active_minion).toEqual(["Rock", 10, 2]);
  expect(shieldBuild.skill_parent).toBe("UnearthPlayer");
  expect(shieldBuild.skill_level).toEqual(["TriggeredSkitteringStonePlayer", 10]);
  expect(shieldBuild.linked_group_active_gems).toEqual([
    ["UnearthPlayer", 10, false],
    ["ShieldWallPlayer", 20, false],
  ]);

  // 4. Native grant expansion: [BlasphemyPlayer (Lv14), ConvalescencePlayer (Lv20), SupportSoulbreakerPlayer]
  const convGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    mainActiveSkill: 3,
    gems: [
      gem("BlasphemyPlayer", 14),
      gem("ConvalescencePlayer", 20),
      gem("SupportSoulbreakerPlayer", 1, 0, true),
    ],
  };
  const convBuild = applySkillGroupToBuild(createBlankBuild(), convGroup, grantCatalog);
  expect(convBuild.linked_group_active_gems).toEqual([
    ["BlasphemyPlayer", 14, false],
    ["ConvalescencePlayer", 20, false],
  ]);

  // 5. Single-active grant group sets `skill_detached_from_meta` directly and clears stale `linked_group_active_gems`.
  const blaspOnlyGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    id: "g-blasp",
    mainActiveSkill: 1,
    gems: [gem("BlasphemyPlayer", 14), gem("DespairPlayer", 15)],
  };
  const standaloneFrogGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    id: "g-frog",
    mainActiveSkill: 2,
    gems: [
      gem("DespairPlayer", 20),
      gem("SupportDoedresUndoingPlayer", 1, 0, true),
      gem("SupportVitalityPlayer", 1, 0, true),
    ],
  };
  const twoGroupSynced = syncSkillGroups(
    createBlankBuild(),
    [blaspOnlyGroup, standaloneFrogGroup],
    [blaspOnlyGroup, standaloneFrogGroup],
    grantCatalog,
  );
  const detachedFrogBuild = applySkillGroupToBuild(
    { ...twoGroupSynced, linked_group_active_gems: wolfArcBuild.linked_group_active_gems },
    standaloneFrogGroup,
    grantCatalog,
  );
  expect(detachedFrogBuild.skill_parent).toBe("DespairPlayer");
  expect(detachedFrogBuild.skill_level).toEqual(["ChaosFrogExplosionPlayer", 20]);
  expect(detachedFrogBuild.skill_detached_from_meta).toBe(true);
  expect(detachedFrogBuild.linked_group_active_gems).toBeUndefined();

  // 6. Switching to a non-grant multi-active skill, single-active skill, or empty selection clears `linked_group_active_gems`.
  const nonGrantMultiGroup: ParsedSkillGroup = { ...wolfArcGroup, mainActiveSkill: 2 };
  const nonGrantMultiGem = enabledActiveGem(nonGrantMultiGroup, grantCatalog)!;
  expect("linked_group_active_gems" in groupFields(wolfArcBuild, nonGrantMultiGroup, nonGrantMultiGem)).toBe(false);
  const nonGrantMultiBuild = applySkillGroupToBuild(wolfArcBuild, nonGrantMultiGroup, grantCatalog);
  expect(nonGrantMultiBuild.linked_group_actives).toEqual(["WolfPackPlayer", "ArcPlayer"]);
  expect(nonGrantMultiBuild.linked_group_active_gems).toBeUndefined();

  const soloArcGroup: ParsedSkillGroup = { ...pobGroups[0], gems: [gem("ArcPlayer", 20)] };
  expect(applySkillGroupToBuild(wolfArcBuild, soloArcGroup, grantCatalog).linked_group_active_gems).toBeUndefined();
  expect(applySkillGroupToBuild(wolfArcBuild, undefined, grantCatalog).linked_group_active_gems).toBeUndefined();
});

test("ResultsRail omits placeholder grant level before Core normalizes and renders EvalReport skill_level", async () => {
  const pendingEval = pendingRequest<EvalReport>();
  const singleBlaspGroup: ParsedSkillGroup = {
    ...pobGroups[0],
    id: "g-blasp-single",
    mainActiveSkill: 3,
    gems: [
      gem("BlasphemyPlayer", 14),
      gem("DespairPlayer", 20),
      gem("SupportDoedresUndoingPlayer", 1, 0, true),
    ],
  };
  const baseBuild = {
    ...createBlankBuild(),
    skill_level: ["ChaosFrogExplosionPlayer", 14] as [string, number],
    skill_parent: "BlasphemyPlayer",
    linked_supports: ["SupportDoedresUndoingPlayer"],
    linked_group_actives: ["BlasphemyPlayer", "DespairPlayer"],
    linked_group_active_gems: [
      ["BlasphemyPlayer", 14, false],
      ["DespairPlayer", 20, false],
    ] as Array<[string, number, boolean]>,
  };
  const ws = createBlankWorkspace("GrantLevel");
  ws.builds[0].stages[0].build = baseBuild;
  ws.builds[0].stages[0].skillGroups = [singleBlaspGroup];
  ws.builds[0].stages[0].activeSkillGroupId = singleBlaspGroup.id;
  await using app = createWorkbench({
    eval: mock((_build, _metrics, signal) => pendingEval.wait(signal)),
  });
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(ws));
  const tabs = await app.render(h(ResultsRail));
  await edit(() => { void tabs.a.runEval(); });
  const pendingText = app.container.textContent ?? "";
  expect(pendingText).toContain("ChaosFrogExplosionPlayer");
  expect(pendingText).not.toContain("Lv.14");

  await pendingEval.resolve({
    ...evaluation(2886),
    skill_level: ["ChaosFrogExplosionPlayer", 20],
  });
  const settledText = app.container.textContent ?? "";
  expect(settledText).toContain("ChaosFrogExplosionPlayer Lv.20");
  expect(settledText).not.toContain("Lv.14");
});

test("ResultsRail renders safely with passives and no active skill before and after eval", async () => {
  const pendingEval = pendingRequest<EvalReport>();
  const ws = createBlankWorkspace("NoSkill");
  ws.builds[0].stages[0].build = {
    ...createBlankBuild(),
    skill_level: null,
    allocated_passives: [1],
  };
  await using app = createWorkbench({
    eval: mock((_build, _metrics, signal) => pendingEval.wait(signal)),
  });
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(ws));
  const tabs = await app.render(h(ResultsRail));
  await edit(() => { void tabs.a.runEval(); });
  expect(app.container.textContent ?? "").toContain(en["overview.diagNoSkill"]);

  await pendingEval.resolve(evaluation(0));
  expect(app.container.textContent ?? "").toContain(en["overview.diagNoSkill"]);
});

test("ResultsRail distinguishes excluded-only and mixed coverage statuses without labeling excluded as unsupported", async () => {
  const ws = createBlankWorkspace("ExcludedStatus");
  ws.builds[0].stages[0].build = {
    ...createBlankBuild(),
    skill_level: ["ArcPlayer", 20],
  };
  let nextReport: EvalReport = {
    ...evaluation(500),
    complete: false,
    coverage_gate: {
      modeled_slots: 10,
      no_combat_slots: 0,
      unsupported: [],
      excluded: [
        { instance_id: "belt", stat_id: "gain_rare_monster_mods_on_kill_ms", value: 60000, reason: "in_game_random_effect" },
        { instance_id: "jewel", stat_id: "local_unique_jewel_alternate_tree_seed", value: 42, reason: "unmodeled_alternate_tree" },
      ],
      ambiguous: [],
    },
  };
  await using app = createWorkbench({ eval: async () => nextReport });
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(ws));
  const tabs = await app.render(h(ResultsRail));
  await edit(tabs.a.runEval);
  // Coverage status stays hidden while developer mode is off by default.
  expect(app.container.textContent ?? "").not.toContain(
    formatMessage("en", "topbar.coverageExcluded", { count: 2 }),
  );
  await edit(tabs.a.setDeveloperMode, true);
  const excludedOnlyText = app.container.textContent ?? "";
  expect(excludedOnlyText).toContain(formatMessage("en", "topbar.coverageExcluded", { count: 2 }));
  expect(excludedOnlyText).not.toContain("Incomplete");

  nextReport = {
    ...nextReport,
    coverage_gate: {
      ...nextReport.coverage_gate,
      unsupported: [{ instance_id: "ring", stat_id: "gap", value: 1, reason: "unmapped_stat_id" }],
    },
  };
  await edit(tabs.a.runEval);
  expect(app.container.textContent ?? "").toContain(
    formatMessage("en", "topbar.coverageMixed", { unsupported: 1, excluded: 2 }),
  );

  // Legacy/trimmed remote response (`complete: false`, `unsupported: []`, `excluded` omitted)
  // renders warning "Incomplete", never neutral "Incomplete (0)".
  const t = (key: TranslationKey, vars?: Record<string, string | number>) => formatMessage("en", key, vars);
  expect(formatCoverageLabel(t, false, 0, 0)).toBe(en["plan.incomplete"]);
  expect(coverageTone(false, 0, 0)).toBe("warning");
  nextReport = {
    ...evaluation(500),
    complete: false,
    coverage_gate: { modeled_slots: 10, no_combat_slots: 0, unsupported: [], ambiguous: [] },
  };
  await edit(tabs.a.runEval);
  const legacyText = app.container.textContent ?? "";
  expect(legacyText).toContain(en["plan.incomplete"]);
  expect(legacyText).not.toContain("Incomplete (0)");
  expect(app.query("span.text-warning")?.textContent).toBe(en["plan.incomplete"]);
});

test("OverviewPanel import banner separates excluded-only coverage from unmodeled stats", async () => {
  const excludedReport: EvalReport = {
    ...evaluation(500),
    complete: false,
    coverage_gate: {
      modeled_slots: 10,
      no_combat_slots: 0,
      unsupported: [],
      excluded: [
        { instance_id: "belt", stat_id: "gain_rare_monster_mods_on_kill_ms", value: 60000, reason: "in_game_random_effect" },
        { instance_id: "jewel", stat_id: "local_unique_jewel_alternate_tree_seed", value: 42, reason: "unmodeled_alternate_tree" },
      ],
      ambiguous: [],
    },
  };
  await using app = createWorkbench({
    importBuildCode: async () => ({
      build: { ...createBlankBuild(), skill_level: ["ArcPlayer", 20] },
      summary: {
        level: 90,
        class_name: "Witch",
        ascendancy_name: "",
        passive_count: 1,
        main_skill: "ArcPlayer",
        equipped_items: 1,
        unmatched_item_lines: 0,
      },
      meta: { skillGroups: [], activeSkillGroupId: null, vaultItems: [], slotItemIds: {}, slotItemTexts: {}, jewelSocketItemIds: {} },
    }),
    eval: async () => excludedReport,
  });
  const tabs = await app.render(h(OverviewPanel));
  await edit(tabs.a.importBuildCode, "dummy-code");
  await edit(tabs.a.runEval);
  expect(app.container.textContent ?? "").not.toContain(
    formatMessage("en", "topbar.coverageExcluded", { count: 2 }),
  );
  await edit(tabs.a.setDeveloperMode, true);
  const text = app.container.textContent ?? "";
  expect(text).toContain(formatMessage("en", "topbar.coverageExcluded", { count: 2 }));
  expect(text).not.toContain("unmodeled stats");
});

test("ComparePanel resolves explicit deep-link target synchronously without spurious eval calls", async () => {
  const evalSpy = mock(async (_spec: BuildSpec) => evaluation(100));
  await using app = createWorkbench({ eval: evalSpy });
  const stageA = createBlankStage({ ...createBlankBuild("Warrior"), level: 11 }, "Stage 1");
  const stageB = createBlankStage({ ...createBlankBuild("Witch"), level: 88 }, "Stage 1");
  const stageC = createBlankStage({ ...createBlankBuild("Ranger"), level: 55 }, "Stage 1");
  window.localStorage.setItem(
    WORKSPACE_STORAGE_KEY,
    JSON.stringify({
      activeId: "bd_a",
      builds: [
        { id: "bd_a", name: "A", updatedAt: 1, activeStageId: stageA.id, stages: [stageA] },
        { id: "bd_b", name: "B", updatedAt: 2, activeStageId: stageB.id, stages: [stageB] },
        { id: "bd_c", name: "C", updatedAt: 3, activeStageId: stageC.id, stages: [stageC] },
      ],
    }),
  );

  // 1. Missing explicit target on initial render must schedule ZERO target eval calls.
  window.location.hash = "#/compare?target=missing:stage";
  const tabs = await app.render(h(ComparePanel));
  expect(app.alert()?.textContent).toContain("missing:stage");
  expect(evalSpy.mock.calls).toHaveLength(0);

  // 2. Explicit second target must evaluate ONLY bd_c (level 55), never options[0] (bd_b, level 88).
  await edit(tabs.a.navigate, "compare", { target: `bd_c:${stageC.id}` });
  expect(app.alert()).toBeNull();
  expect(evalSpy.mock.calls).toHaveLength(1);
  expect(evalSpy.mock.calls[0]![0].level).toBe(55);

  // 3. Dismissing a missing target and remounting must not bring the alert back.
  await edit(tabs.a.navigate, "compare", { target: "missing:stage" });
  expect(app.alert()?.textContent).toContain("missing:stage");
  await app.click("compare.pickAvailable");
  expect(app.alert()).toBeNull();
  await edit(tabs.a.createStage, "Stage 2");
  await app.render(h(ComparePanel, { key: "remount" }));
  expect(app.alert()).toBeNull();
});

test("buff edits survive group projection and manual toggles", async () => {
  await using app = createWorkbench();
  const tabs = await app.render(null);
  await edit(tabs.a.toggleActiveBuff, "GhostDancePlayer", 20);
  expect(tabs.a.build.reservation_groups?.[0].gems[0].skillId).toBe("GhostDancePlayer");
  await edit(tabs.a.addSkillGroup, "Multi", "Multi");
  await edit(tabs.a.setActiveBuffLevel, "Multi", 16);
  await edit(tabs.a.setActiveBuffQuality, "Multi", 8);
  await edit(tabs.a.addSkillGroup, "Single", "Single");
  expect(tabs.a.skillGroups[0].gems[0]).toMatchObject({ level: 16, quality: 8 });
  expect(tabs.a.build.reservation_groups?.[0].gems[0]).toMatchObject({ level: 16, quality: 8 });
  expect(tabs.a.build.reservation_groups).toHaveLength(3);
  await edit(tabs.a.toggleActiveBuff, "GhostDancePlayer");
  expect(tabs.a.build.reservation_groups).toHaveLength(2);
});

test("a standalone reservation projection shows its budget even with no editor or active skill", async () => {
  await using app = createWorkbench({
    eval: async () => ({ ...evaluation(0), spirit_budget: {
      status: "over_budget", total: 0, reserved: 30, remaining: -30,
      groups: [{ group_id: "cross", skill_id: "Cross", count: 1, spirit: 30 }], unknown_groups: [],
    } }),
  });
  const ws = createBlankWorkspace("Projection");
  ws.builds[0].stages[0].build.reservation_groups = [
    { ...pobGroups[0], id: "cross", sets: [false, true, false], gems: [gem("Cross", 20)] },
  ];
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(ws));
  const tabs = await app.render(h(SkillsPanel));
  await edit(tabs.a.runEval);
  expect(app.query(`section[aria-label="${en["skills.spiritTitle"]}"]`)?.textContent).toContain("30 / 0");
});

test("SkillsPanel renders the active set budget from core and preserves unknown costs", async () => {
  let known = true;
  await using app = createWorkbench({
    eval: async (build) => ({
      ...evaluation(1),
      spirit_budget: {
        status: known ? "over_budget" : "unknown", total: 70,
        reserved: known ? 80 : null, remaining: known ? -10 : null,
        groups: [{ group_id: build.reservation_groups![0].id, skill_id: "Multi", count: 1, spirit: 10, percent: 100 }],
        unknown_groups: known ? [] : build.reservation_groups!.slice(1).map((g) => g.id),
      },
    }),
  });
  const tabs = await app.render(h(SkillsPanel));
  await edit(tabs.a.addSkillGroup, "Multi", "Multi");
  await edit(tabs.a.addSkillGroup, "Single", "Single");
  await edit(tabs.a.runEval);
  const section = () => app.query(`section[aria-label="${en["skills.spiritTitle"]}"]`)!;
  expect(section().textContent).toContain("80 / 70");
  expect(section().textContent).toContain("Over by 10");
  expect(section().textContent).toContain("10 + 100%");
  expect(section().querySelector("progress")?.max).toBe(70);
  known = false;
  await edit(tabs.a.runEval);
  expect(section().textContent).toContain(en["skills.spiritUnknown"]);
  expect(section().querySelector("progress")).toBeNull();
  expect(section().querySelectorAll("button")).toHaveLength(2);
  const second = tabs.a.skillGroups[1];
  await edit(tabs.a.toggleSkillGroupEnabled, second.id);
  expect(tabs.a.build.reservation_groups?.map((g) => g.id)).toEqual([tabs.a.skillGroups[0].id]);
});

test("an inactive capture stays editable at zero count without offering monster selection to ordinary summons", async () => {
  await using app = createWorkbench({
    eval: async () => evaluation(1),
    searchCatalog: async (kind, query) => {
      const id = query?.query ?? "";
      return { kind, total: 1, items: [{ id, name: id, kind, detail: {
        kind: "skill", base_skill_effect: id === "Captured" ? "Capture" : undefined,
      } }] };
    },
  });
  const ws = createBlankWorkspace("Inactive");
  const owner = { ...gem("Captured", 20), count: 0, skillMinion: "Original", skillMinionSkill: 2 };
  const group: ParsedSkillGroup = { ...pobGroups[0], enabled: false, gems: [owner] };
  ws.builds[0].stages[0].skillGroups = [group];
  window.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(ws));
  const tabs = await app.render(h(SkillsPanel));
  const picker = () => app.query(`section[aria-label="${en["reservation.bound"]}"]`);
  expect(picker()?.querySelector("[title=Original]")).toBeTruthy();
  await edit(() => picker()!.querySelector("button[aria-label]")!.dispatchEvent(
    new window.MouseEvent("click", { bubbles: true }),
  ));
  expect(tabs.a.skillGroups[0].gems[0].skillMinion).toBeUndefined();
  expect(tabs.a.skillGroups[0].enabled).toBe(false);
  expect(picker()?.querySelector("input")).toBeTruthy();
  await edit(tabs.a.updateSkillGroup, group.id, (g) => ({ ...g, enabled: true }));
  await edit(tabs.a.runEval);
  expect(picker()?.querySelector("input")).toBeTruthy();
  await edit(tabs.a.updateSkillGroup, group.id, (g) => ({
    ...g, gems: [{ ...gem("Ordinary", 20), skillMinion: "BuiltIn" }],
  }));
  expect(picker()).toBeNull();
});

test("resolving a missing monster edits only the inspected socket and keeps the selected action", async () => {
  const match = { id: "Metadata/Monsters/Bound", name: "Bound", kind: "monsters", detail: { kind: "monster" } } as const;
  const search = mock(async () => ({ kind: "monsters" as const, total: 1, items: [match] }));
  await using app = createWorkbench({
    searchCatalog: search,
    eval: async (build) => {
      const row = build.reservation_groups?.[1];
      if (!row) return evaluation(1);
      const monster = row.gems.find((g) => g.enabled && !g.isSupport)?.skillMinion;
      const owner = { group_id: row.id, skill_id: "Single" };
      return { ...evaluation(1), spirit_budget: {
        status: "unknown", total: 335, reserved: null, remaining: null, groups: [],
        known_reserved: 357, minimum_shortfall: 22, weapon_sets: { saved: 1, effective: 2 },
        unknown_groups: monster ? [] : [row.id],
        issues: monster ? [] : [{ ...owner, reason: "missing_monster" }],
        breakdown: monster ? [{
          ...owner, resource: "spirit", level: 20, quality: 0, count: 2, paid_count: 2, base_spirit: 30,
          added_spirit: 0, base_percent: 0, support_multiplier: 1.2, amount_multiplier: 1,
          efficiency_multiplier: 1, life_percent_per_spirit: 0, unrounded_per_paid: 36,
          unrounded_per_free: 0, fixed: 72, unrounded_percent: 0, percent: 0, all_weapon_sets: false,
          monster, monster_name: "Bound", links: [{ kind: "support", skill_id: "SupportTest", added_spirit: 0,
            owner_eligible: false, claims: ["First"], multiplier: 1.2, life_percent_per_spirit: 0 }],
        }] : [],
      } };
    },
  });
  const tabs = await app.render(h(SkillsPanel));
  await edit(tabs.a.addSkillGroup, "Single", "Single");
  await edit(tabs.a.addSkillGroup, "Single", "Single");
  await edit(tabs.a.updateSkillGroup, tabs.a.skillGroups[1].id, (group) => ({
    ...group, gems: [{ ...gem("First", 1), enabled: false }, ...group.gems],
  }));
  await edit(tabs.a.runEval);
  const section = () => app.query(`section[aria-label="${en["skills.spiritTitle"]}"]`)!;
  expect(section().textContent).toContain(formatMessage("en", "reservation.shortfall", { amount: 22 }));
  expect(section().textContent).toContain(en["reservation.issue.missing_monster"]);
  await edit(() => section().querySelector("button")!.click());
  const editor = () => app.query(`section[aria-label="${en["reservation.bound"]}"]`)!;
  const input = editor().querySelector("input")!;
  await edit(() => {
    Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!.call(input, "Bound");
    input.dispatchEvent(new window.Event("input", { bubbles: true }));
  });
  await edit(() => editor().querySelector("form")!.dispatchEvent(new window.Event("submit", { bubbles: true, cancelable: true })));
  expect(search).toHaveBeenCalledTimes(1);
  await edit(() => editor().querySelector("li button")!.dispatchEvent(new window.MouseEvent("click", { bubbles: true })));
  await edit(tabs.a.runEval);
  expect(tabs.a.activeSkillGroupId).toBe(tabs.a.skillGroups[0].id);
  expect(tabs.a.build.active_minion).toBeUndefined();
  expect(tabs.a.skillGroups.flatMap((g) => g.gems.map((gem) => gem.skillMinion))).toEqual([undefined, undefined, match.id]);
  expect(tabs.a.build.reservation_groups?.[1].gems[1]).toMatchObject({ skillMinion: match.id, skillMinionSkill: 1 });
  expect(section().querySelector("details")!.textContent).toContain(en["reservation.childOnly"]);
  await edit(() => editor().querySelector("button[aria-label]")!.dispatchEvent(new window.MouseEvent("click", { bubbles: true })));
  expect(tabs.a.build.reservation_groups?.[1].gems[1].skillMinion).toBeUndefined();
});

test("SkillsPanel deep-link inspects target group once without reverting later edits", async () => {
  await using app = createWorkbench();
  const tabs = await app.render(h(SkillsPanel));
  await edit(tabs.a.addSkillGroup, "Multi", "Multi");
  await edit(tabs.a.addSkillGroup, "Single", "Single");
  const groups = tabs.a.skillGroups;
  expect(groups).toHaveLength(2);
  await edit(tabs.a.selectSkillGroup, groups[0]!.id);
  expect(tabs.a.activeSkillGroupId).toBe(groups[0]!.id);
  await edit(tabs.a.navigate, "skills", { group: groups[1]!.id });
  expect(tabs.a.activeSkillGroupId).toBe(groups[0]!.id);
  const inspectedRow = () => app.query<HTMLButtonElement>('button[aria-current="true"]')?.textContent ?? "";
  expect(inspectedRow()).toContain("Single");
  // Switching inspection back to group 0 and mutating skillGroups must not bounce back to group 1.
  const multiRow = [...app.queryAll<HTMLButtonElement>("button")].find(
    (b) => b.textContent?.includes("Multi") && !b.hasAttribute("aria-pressed"),
  )!;
  await edit(() => multiRow.click());
  expect(inspectedRow()).toContain("Multi");
  await edit(tabs.a.toggleSkillGroupEnabled, groups[1]!.id);
  expect(inspectedRow()).toContain("Multi");
});

test("formatSkillTypeRpn formats boolean expressions cleanly and never relaxes unknown AND clauses", () => {
  expect(formatSkillTypeRpn(["Spell", "Triggered", "NOT", "AND"], "en")).toBe(
    "Spell & Not Triggered",
  );
  expect(formatSkillTypeRpn(["Spell", "Triggered", "NOT", "AND"], "zh-CN")).toBe(
    "法术 且 非触发",
  );
  expect(
    formatSkillTypeRpn(["Attack", "Hit", "OR", "Plant", "AND"], "en"),
  ).toBe("(Attack / Hit) & Plant");
  expect(
    formatSkillTypeRpn(["CreatesMinion", "Persistent", "AND"], "en"),
  ).toBe("Minion & Persistent");
  expect(
    formatSkillTypeRpn(
      ["Bow", "Attack", "AND", "Spear", "Projectile", "AND", "Attack", "AND", "OR"],
      "en",
    ),
  ).toBe("Bow & Attack / Spear & Projectile & Attack");
  expect(
    formatSkillTypeRpn(["Cooldown", "SupportedByHourglass", "NOT", "AND"], "en"),
  ).toBe("Cooldown");
  // Unknown gameplay token in AND must NOT relax to "Hit".
  expect(formatSkillTypeRpn(["Hit", "UnknownCustomGameplayTag", "AND"], "en")).toBe("");
  expect(formatSkillTypeRpn(["Attack", "Spell", "OR"], "en")).toBe("Attack / Spell");
});

test("SkillPicker support mode renders and filters by positive allowed RPN tags", async () => {
  const picked: string[] = [];
  await using app = createWorkbench();
  await app.render(
    h(SkillPicker, {
      kind: "support",
      items: [
        {
          id: "SupportSpellEcho",
          name: "Spell Echo",
          base_id: "GemSpellEcho",
          allowed: ["Spell", "Hit", "AND"],
        },
        {
          id: "SupportMeleePhys",
          name: "Melee Physical Damage",
          base_id: "GemMeleePhys",
          allowed: ["Melee", "Attack", "AND"],
        },
      ],
      onPick: (id) => picked.push(id),
    }),
  );
  const spellChip = [...app.queryAll<HTMLButtonElement>("button")].find(
    (b) => b.textContent?.trim() === "Spell",
  );
  expect(spellChip).toBeDefined();
  await edit(() => spellChip!.click());
  expect(app.container.textContent).toContain("SupportSpellEcho");
  expect(app.container.textContent).not.toContain("SupportMeleePhys");
});

test("formatOtherCost converts PerMinute rates and Percent suffixes cleanly", () => {
  expect(formatOtherCost("ManaPerMinute", 2997, "en")).toBe("49.95/s Mana");
  expect(formatOtherCost("RagePerMinute", 240, "en")).toBe("4/s Rage");
  expect(formatOtherCost("LifePercent", 5, "en")).toBe("5% Life");
  expect(formatOtherCost("ESPercentPerMinute", 120, "zh-CN")).toBe("2%/s 护盾");
});

test("BuildCardGrid HTTP mode calculates multiple cards independently without getting stuck loading", async () => {
  const reqB = pendingRequest<EvalReport>();
  const reqC = pendingRequest<EvalReport>();
  const evalMock = mock((spec: BuildSpec, _metrics: unknown, signal?: AbortSignal) => {
    if (spec.level === 22) return reqB.wait(signal);
    if (spec.level === 33) return reqC.wait(signal);
    return Promise.resolve(evaluation(50));
  });
  await using app = createWorkbench({ eval: evalMock });
  const stageA = createBlankStage({ ...createBlankBuild("Warrior"), level: 11 }, "Stage 1");
  const stageB = createBlankStage({ ...createBlankBuild("Witch"), level: 22, skill_level: ["Multi", 20] }, "Stage 1");
  const stageC = createBlankStage({ ...createBlankBuild("Ranger"), level: 33, skill_level: ["Single", 20] }, "Stage 1");
  window.localStorage.setItem(
    WORKSPACE_STORAGE_KEY,
    JSON.stringify({
      activeId: "bd_a",
      builds: [
        { id: "bd_a", name: "Active", updatedAt: 1, activeStageId: stageA.id, stages: [stageA] },
        { id: "bd_b", name: "Card B", updatedAt: 2, activeStageId: stageB.id, stages: [stageB] },
        { id: "bd_c", name: "Card C", updatedAt: 3, activeStageId: stageC.id, stages: [stageC] },
      ],
    }),
  );
  await app.render(h(BuildPage));
  const calcButtons = () =>
    [...app.queryAll<HTMLButtonElement>("button")].filter(
      (b) => b.textContent?.trim() === en["library.calcSummary"],
    );
  expect(calcButtons()).toHaveLength(2);
  // Trigger Card C first, then Card B while Card C is still pending.
  await edit(() => calcButtons()[0]!.click());
  await edit(() => calcButtons()[0]!.click());
  expect(app.queryAll('[aria-busy="true"]')).toHaveLength(2);
  await reqC.resolve(evaluation(333));
  await reqB.resolve(evaluation(222));
  expect(app.queryAll('[aria-busy="true"]')).toHaveLength(0);
  expect(app.container.textContent).toContain("333");
  expect(app.container.textContent).toContain("222");
});

test("duplicate buff conflicts stay fail-closed with source evidence across Web edits, weapon swaps, and export roundtrip", async () => {
  const mainGroup: ParsedSkillGroup = {
    id: "g_main", ...groupDefaults,
    gems: [gem("ArcPlayer", 20)],
  };
  const socketHerald: ParsedSkillGroup = {
    id: "g_herald_sock", ...groupDefaults,
    sets: [true, false, false],
    gems: [gem("HeraldOfIcePlayer", 18), { ...gem("SupportTest", 1), isSupport: true, statSetIndex: 0 }],
  };
  const amuletHerald: ParsedSkillGroup = {
    id: "g_herald_item", ...groupDefaults,
    slot: "Amulet",
    source: "Item:18:Oblivion Collar, Lament Amulet",
    sets: [true, false, false],
    gems: [gem("HeraldOfIcePlayer", 20)],
  };
  const set2TreeBuff: ParsedSkillGroup = {
    id: "g_tree_set2", ...groupDefaults,
    source: "Tree:36189",
    sets: [false, true, false],
    gems: [gem("HeraldOfIcePlayer", 20)],
  };
  const expectedConflict = (g1: number, g2: number) => ({
    instance_id: `duplicate_buff:HeraldOfIcePlayer:#${g1}[socket lv=18 q=0 sup=SupportTest] vs #${g2}[Amulet(Item:18:Oblivion Collar, Lament Amulet) lv=20 q=0 sup=none]`,
    stat_id: "HeraldOfIcePlayer",
    value: 20,
    reason: "conflicting_duplicate_buff",
  });

  const initial = importedBuild(
    "ArcPlayer",
    [mainGroup, socketHerald, amuletHerald, set2TreeBuff],
    {
      active_buffs: [["HeraldOfIcePlayer", 18]],
      active_buff_supports: [["HeraldOfIcePlayer", "SupportTest"]],
      life_reserved_groups: [["HeraldOfIcePlayer", 18, ["SupportTest"]]],
      import_unsupported: [expectedConflict(2, 3)],
    },
  );
  let lastExportedDoc: unknown;
  await using app = createWorkbench({
    importBuildCode: async () => initial,
    exportBuildCode: async (doc) => {
      lastExportedDoc = doc;
      return "exported_code";
    },
  });
  const tabs = await app.render(null);
  await edit(tabs.a.importBuildCode, pobCode);
  expect(tabs.a.build.import_unsupported).toEqual([expectedConflict(2, 3)]);
  expect(tabs.a.build.skill_nodes).toBeUndefined();

  // Weapon swap to Set 2 deactivates both Set 1 copies, clears the duplicate-buff conflict while
  // keeping Set 2's own weapon diagnostic intact, and activates Set 2's Tree:36189 node.
  await edit(tabs.a.switchWeaponSet, 2);
  expect(tabs.a.build.import_unsupported).toEqual([
    {
      instance_id: "ui_slot:weapon1",
      reason: "unresolved_item_lines",
      stat_id: "item_lines",
      value: 1,
    },
  ]);
  expect(tabs.a.build.active_buffs).toEqual([["HeraldOfIcePlayer", 20]]);
  expect(tabs.a.build.life_reserved_groups).toEqual([]);
  expect(tabs.a.build.skill_nodes).toEqual({ HeraldOfIcePlayer: 36189 });

  // Swapping back to Set 1 restores the fail-closed conflict with exact source evidence and single life reservation.
  await edit(tabs.a.switchWeaponSet, 1);
  expect(tabs.a.build.import_unsupported).toEqual([expectedConflict(2, 3)]);
  expect(tabs.a.build.life_reserved_groups).toEqual([["HeraldOfIcePlayer", 18, ["SupportTest"]]]);
  expect(tabs.a.build.skill_nodes).toBeUndefined();

  // Removing the leading main group renumbers the surviving conflict indices (#2 vs #3 -> #1 vs #2) for clean roundtrip.
  await edit(tabs.a.removeSkillGroup, "g_main");
  expect(tabs.a.build.import_unsupported).toEqual([expectedConflict(1, 2)]);
  expect(await tabs.a.exportBuildCode()).toBe("exported_code");
  expect((lastExportedDoc as { build: BuildSpec }).build.import_unsupported).toEqual([
    expectedConflict(1, 2),
  ]);

  // Suppressing the active buff via toggleActiveBuff clears the duplicate diagnostic; toggling back restores it.
  await edit(tabs.a.toggleActiveBuff, "HeraldOfIcePlayer");
  expect(tabs.a.build.import_unsupported).toEqual([]);
  await edit(tabs.a.toggleActiveBuff, "HeraldOfIcePlayer", 18);
  expect(tabs.a.build.import_unsupported).toEqual([expectedConflict(1, 2)]);

  // Disabling the conflicting item-grant group resolves the conflict cleanly; matching supports in any order do not conflict.
  await edit(tabs.a.toggleSkillGroupEnabled, "g_herald_item");
  expect(tabs.a.build.import_unsupported).toEqual([]);
  await edit(tabs.a.updateSkillGroup, "g_herald_sock", (g) => ({
    ...g,
    gems: [
      gem("HeraldOfIcePlayer", 18),
      { ...gem("SupportTest", 1), isSupport: true, statSetIndex: 0 },
      { ...gem("OtherSupport", 1), isSupport: true },
    ],
  }));
  await edit(tabs.a.updateSkillGroup, "g_herald_item", (g) => ({
    ...g,
    enabled: true,
    gems: [
      gem("HeraldOfIcePlayer", 18),
      { ...gem("OtherSupport", 1), isSupport: true },
      { ...gem("SupportTest", 1), isSupport: true, statSetIndex: 0 },
    ],
  }));
  expect(tabs.a.build.import_unsupported).toEqual([]);
  expect(tabs.a.build.life_reserved_groups).toEqual([
    ["HeraldOfIcePlayer", 18, ["SupportTest", "OtherSupport"]],
  ]);
  await edit(tabs.a.updateSkillGroup, "g_herald_item", (g) => ({
    ...g,
    gems: g.gems.map((link) => link.skillId === "SupportTest" ? { ...link, level: 2 } : link),
  }));
  expect(tabs.a.build.import_unsupported?.[0]?.reason).toBe("conflicting_duplicate_buff");
  expect(tabs.a.build.import_unsupported?.[0]?.instance_id).toContain("SupportTest(lv=2");

  // Lower-level unlinked Item: stubs are dominated by the configured socketed buff without conflict.
  await edit(tabs.a.updateSkillGroup, "g_herald_item", (g) => ({
    ...g,
    gems: [gem("HeraldOfIcePlayer", 14)],
  }));
  expect(tabs.a.build.import_unsupported).toEqual([]);
  expect(tabs.a.build.active_buffs).toEqual([["HeraldOfIcePlayer", 18]]);
  expect(tabs.a.build.active_buff_supports).toEqual([
    ["HeraldOfIcePlayer", "SupportTest"],
    ["HeraldOfIcePlayer", "OtherSupport"],
  ]);

  // Selected non-projects_buff curse (DespairPlayer lv20) must NOT dominate an unlinked Item: copy
  // (lv14); mirrors Core regression test where the item copy stays active without conflict.
  const curseCatalog = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [],
    bases: [],
    passives: [],
    minions: [],
    skills: [
      { id: "DespairPlayer", name: "Despair", color: 3, is_curse: true, types: ["AppliesCurse", "Spell", "Duration"] },
      { id: "ArcPlayer", name: "Arc", color: 3, types: ["Hit", "Lightning", "Spell"] },
    ],
  });
  const selectedCurse: ParsedSkillGroup = {
    id: "g_despair_main",
    label: "",
    enabled: true,
    mainActiveSkill: 1,
    gems: [gem("DespairPlayer", 20)],
  };
  const itemCurse: ParsedSkillGroup = {
    id: "g_despair_item",
    label: "",
    enabled: true,
    mainActiveSkill: 1,
    source: "Item:1:Ring",
    gems: [gem("DespairPlayer", 14)],
  };
  const syncedCurse = syncSkillGroups(
    createBlankBuild(),
    [selectedCurse, itemCurse],
    [selectedCurse, itemCurse],
    curseCatalog,
    1,
    undefined,
    undefined,
    selectedCurse.id,
  );
  expect(syncedCurse.active_buffs).toEqual([["DespairPlayer", 14]]);
  expect(syncedCurse.import_unsupported ?? []).toEqual([]);

  // Deselecting Despair (switching activeSkillGroupId to an unrelated skill) restores normal
  // domination so socketed lv20 dominates the unlinked lv14 Item: stub.
  const arcGroup: ParsedSkillGroup = {
    id: "g_arc",
    label: "",
    enabled: true,
    mainActiveSkill: 1,
    gems: [gem("ArcPlayer", 20)],
  };
  const deselectedCurse = syncSkillGroups(
    syncedCurse,
    [arcGroup, selectedCurse, itemCurse],
    [arcGroup, selectedCurse, itemCurse],
    curseCatalog,
    1,
    undefined,
    undefined,
    arcGroup.id,
  );
  expect(deselectedCurse.active_buffs).toEqual([["DespairPlayer", 20]]);
  expect(deselectedCurse.import_unsupported ?? []).toEqual([]);
});

test("setAttributeChoices updates multiple travel nodes in one undoable edit while preserving unlisted entries", async () => {
  await using app = createWorkbench();
  const tabs = await app.render(null);

  await edit(tabs.a.setPassiveNodes, [10, 20, 30, 99], [[10, "str"], [20, "str"], [30, "dex"], [99, "int"]]);
  await edit(tabs.a.setAttributeChoices, [[10, "dex"], [20, "int"], [30, "int"]]);

  expect(new Map(tabs.a.build.passive_attribute_choices)).toEqual(
    new Map([[10, "dex"], [20, "int"], [30, "int"], [99, "int"]]),
  );

  await edit(tabs.a.undo);
  expect(new Map(tabs.a.build.passive_attribute_choices)).toEqual(
    new Map([[10, "str"], [20, "str"], [30, "dex"], [99, "int"]]),
  );
});

test("insertBackgroundBuild and importBuildForCompare add to library without switching activeId or wiping undo", async () => {
  await using app = createWorkbench({
    importBuildCode: async () => importedBuild("ArcPlayer", pobGroups),
  });
  const tabs = await app.render(null);
  const originalActiveId = tabs.a.activeBuildId;
  await edit(tabs.a.setLevel, 42);
  expect(tabs.a.canUndo).toBe(true);

  let inserted!: { buildId: string; stageId: string; title: string };
  await edit(() => {
    inserted = tabs.a.insertBackgroundBuild(
      createBlankStage({ ...createBlankBuild("Witch"), level: 95 }, "Stage 1"),
      "Background Ref",
    );
  });
  expect(tabs.a.activeBuildId).toBe(originalActiveId);
  expect(tabs.a.build.level).toBe(42);
  expect(tabs.a.canUndo).toBe(true);
  expect(tabs.a.builds.some((b) => b.id === inserted.buildId && b.name === "Background Ref")).toBe(true);

  let imported!: { buildId: string; stageId: string; title: string };
  await edit(async () => {
    imported = await tabs.a.importBuildForCompare(pobCode);
  });
  expect(tabs.a.activeBuildId).toBe(originalActiveId);
  expect(tabs.a.build.level).toBe(42);
  expect(tabs.a.canUndo).toBe(true);
  expect(tabs.a.builds.some((b) => b.id === imported.buildId && b.activeStageId === imported.stageId)).toBe(true);
});

test("BuildCardGrid gates coverage warnings behind developerMode and deep-links Compare to exact target", async () => {
  await using app = createWorkbench({ eval: async () => partialReport });
  const stageA = createBlankStage({ ...createBlankBuild("Warrior"), level: 11, skill_level: ["Multi", 20] }, "Stage 1");
  const stageB = createBlankStage({ ...createBlankBuild("Witch"), level: 88, skill_level: ["Single", 20] }, "Stage 1");
  window.localStorage.setItem(
    WORKSPACE_STORAGE_KEY,
    JSON.stringify({
      activeId: "bd_a",
      builds: [
        { id: "bd_a", name: "Active Build", updatedAt: 1, activeStageId: stageA.id, stages: [stageA] },
        { id: "bd_b", name: "Ref Build", updatedAt: 2, activeStageId: stageB.id, stages: [stageB] },
      ],
    }),
  );
  const tabs = await app.render(h(BuildPage));
  await edit(tabs.a.runEval);
  const incompleteText = formatMessage("en", "topbar.coverageIncomplete", { count: 1 });
  expect(app.container.textContent).not.toContain(incompleteText);

  await edit(tabs.a.setDeveloperMode, true);
  expect(app.container.textContent).toContain(incompleteText);

  const compareBtn = [...app.queryAll<HTMLButtonElement>("button")].find(
    (b) => b.textContent?.trim() === en["library.compareAction"],
  );
  expect(compareBtn).toBeDefined();
  await edit(() => compareBtn!.click());
  expect(tabs.a.routeIntent.route).toBe("compare");
  expect(tabs.a.routeIntent.params.target).toBe(`bd_b:${stageB.id}`);
  expect(decodeURIComponent(window.location.hash)).toBe(`#/compare?target=bd_b:${stageB.id}`);
});

test("applyImportedStage preserves detached jewels/notes/scenario and reverts in one undo step", async () => {
  await using app = createWorkbench();
  const tabs = await app.render(null);

  await edit(() => {
    tabs.a.renameBuild(tabs.a.activeBuildId, "My Main Build");
    tabs.a.setLevel(82);
    tabs.a.setNotes("Boss swap notes");
    tabs.a.updateScenario({ enemy_level: 84, conditions: ["onslaught"] });
    tabs.a.replaceBuild({
      ...tabs.a.build,
      level: 82,
      scenario: { enemy_level: 84, conditions: ["onslaught"] },
      use_max_charges: [false, true, false],
      radius_jewel_grants: [[4, 840, false, "max_life", 15]],
    });
  });
  // Detach radius-only jewel so it lives in vaultItems with empty rawText + storedJewel.
  await edit(tabs.a.setJewelSocket, 4);
  const detached = tabs.a.vaultItems.find((v) => v.title === "Jewel #4");
  expect(detached?.rawText).toBe("");
  expect(detached?.storedJewel?.grants).toEqual([[840, false, "max_life", 15]]);

  const incoming = createBlankStage(
    {
      ...createBlankBuild("Warrior"),
      level: 95,
      scenario: { enemy_level: 82, conditions: [] },
      use_max_charges: [true, false, false],
    },
    "Stage 1",
  );
  incoming.notes = "Incoming notes";
  incoming.vaultItems = [parseRawItemText("in_1", "Rarity: RARE\nFresh Axe\nHelmet\nImplicits: 0")];

  await edit(tabs.a.applyImportedStage, incoming, {
    mode: "replace",
    preserveNotes: true,
    preserveVault: true,
    preserveScenario: true,
  });

  expect(tabs.a.activeBuildName).toBe("My Main Build");
  expect(tabs.a.build.level).toBe(95);
  expect(tabs.a.notes).toBe("Boss swap notes");
  expect(tabs.a.build.scenario).toEqual({ enemy_level: 84, conditions: ["onslaught"] });
  expect(tabs.a.build.use_max_charges).toEqual([false, true, false]);
  expect(tabs.a.vaultItems.some((v) => v.title === "Jewel #4" && v.storedJewel?.grants?.length === 1)).toBe(true);
  expect(tabs.a.vaultItems.some((v) => v.id === "in_1")).toBe(true);

  // Single undo reverts gear/level/vault/scenario atomically.
  await edit(tabs.a.undo);
  expect(tabs.a.build.level).toBe(82);
  expect(tabs.a.build.scenario).toEqual({ enemy_level: 84, conditions: ["onslaught"] });
  expect(tabs.a.build.use_max_charges).toEqual([false, true, false]);
  expect(tabs.a.vaultItems.some((v) => v.id === "in_1")).toBe(false);

  // Saving as a new stage inserts it atomically with scenario preserved.
  const stageCountBefore = tabs.a.stages.length;
  await edit(tabs.a.applyImportedStage, incoming, {
    mode: "newStage",
    stageName: "Stage 2",
    preserveScenario: true,
  });
  expect(tabs.a.stages).toHaveLength(stageCountBefore + 1);
  expect(tabs.a.activeStageName).toBe("Stage 2");
  expect(tabs.a.build.level).toBe(95);
  expect(tabs.a.build.scenario).toEqual({ enemy_level: 84, conditions: ["onslaught"] });
  expect(tabs.a.build.use_max_charges).toEqual([false, true, false]);
});

test("contextual 3-layer notes stay untracked in combat undo, duplicate cleanly, and navigate from NotesPanel", async () => {
  await using app = workspaceTabs();
  const tabs = await app.render(h(NotesPanel));

  await edit(() => {
    tabs.a.setLevel(40);
    tabs.a.setBuildOverviewNotes("Budget league starter overview");
    tabs.a.setNotes("Act 1-3 notes");
    tabs.a.setElementAnnotation("passive:2", "Take early for mana");
    tabs.a.setElementAnnotation("slot:weapon1", "Upgrade every 10 levels");
    tabs.a.setElementAnnotation("jewel:1", "Slot Time-Lost jewel here");
    tabs.a.undo();
  });

  // Combat level reverts, while overview notes, stage notes, and element annotations persist.
  expect(tabs.a.build.level).toBe(1);
  expect(tabs.a.buildOverviewNotes).toBe("Budget league starter overview");
  expect(tabs.a.notes).toBe("Act 1-3 notes");
  expect(tabs.a.stageAnnotations).toEqual({
    "passive:2": "Take early for mana",
    "slot:weapon1": "Upgrade every 10 levels",
    "jewel:1": "Slot Time-Lost jewel here",
  });

  await edit(() => {
    tabs.a.setElementAnnotation("slot:weapon1", "Updated weapon tip");
    tabs.a.redo();
  });
  expect(tabs.a.build.level).toBe(40);
  expect(tabs.a.stageAnnotations["slot:weapon1"]).toBe("Updated weapon tip");

  // Duplicating stage clones annotations independently.
  const firstStageId = tabs.a.activeStageId;
  await edit(tabs.a.duplicateStage, "Endgame");
  expect(tabs.a.activeStageName).toBe("Endgame");
  expect(tabs.a.stageAnnotations).toEqual({
    "passive:2": "Take early for mana",
    "slot:weapon1": "Updated weapon tip",
    "jewel:1": "Slot Time-Lost jewel here",
  });
  await edit(tabs.a.setElementAnnotation, "slot:weapon1", "Mirror-tier wand");
  expect(tabs.a.stageAnnotations["slot:weapon1"]).toBe("Mirror-tier wand");
  await edit(tabs.a.selectStage, firstStageId);
  expect(tabs.a.stageAnnotations["slot:weapon1"]).toBe("Updated weapon tip");

  // NotesPanel jump button navigates to the corresponding element route.
  const jumpWeaponBtn = [...app.queryAll<HTMLButtonElement>("button")].find(
    (btn) => btn.getAttribute("aria-label") === `${en["notes.jumpToElement"]}: ${en["paper.weapon1"]}`,
  );
  expect(jumpWeaponBtn).toBeDefined();
  await edit(() => jumpWeaponBtn!.click());
  expect(tabs.a.activeRoute).toBe("items");
  expect(tabs.a.routeIntent.params.slot).toBe("weapon1");

  // NotesPanel sidebar 1-click delete removes the note immediately and offers 1-click Undo restore.
  const deleteWeaponBtn = [...app.queryAll<HTMLButtonElement>("button")].find(
    (btn) => btn.getAttribute("aria-label") === `${en["notes.deleteElementNote"]}: ${en["paper.weapon1"]}`,
  );
  expect(deleteWeaponBtn).toBeDefined();
  await edit(() => deleteWeaponBtn!.click());
  expect(tabs.a.stageAnnotations["slot:weapon1"]).toBeUndefined();

  const undoDeleteBtn = [...app.queryAll<HTMLButtonElement>("button")].find(
    (btn) => btn.textContent?.includes(en["notes.undoDelete"]),
  );
  expect(undoDeleteBtn).toBeDefined();
  await edit(() => undoDeleteBtn!.click());
  expect(tabs.a.stageAnnotations["slot:weapon1"]).toBe("Updated weapon tip");

  // Clearing an annotation removes the key cleanly.
  await edit(tabs.a.setElementAnnotation, "passive:2", "   ");
  expect(tabs.a.stageAnnotations["passive:2"]).toBeUndefined();
});
