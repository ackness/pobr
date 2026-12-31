import { expect, test } from "bun:test";
import { once } from "node:events";
import { isMainThread, Worker, workerData } from "node:worker_threads";
import { Window } from "happy-dom";
import { act, createElement } from "react";
import { ENEMY_TIER_SCENARIOS, WORKBENCH_ROUTES } from "./engine/BuildProvider";
import { API_BASE_STORAGE_KEY } from "./engine/httpAdapter";
import { parseRawItemText } from "./engine/pobXmlMeta";
import { createBlankBuild } from "./engine/presets";
import { createBlankStage, DEVELOPER_MODE_STORAGE_KEY, WORKSPACE_STORAGE_KEY } from "./engine/workspaceStore";
import { MESSAGES, formatMessage } from "./i18n";
import { LOCALE_STORAGE_KEY } from "./i18n/types";

const missing = (field: string) => `missing_scenario_input:${field}`;
const find = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const notice = () => document.querySelector('[role="alert"]');
const click = (element: HTMLElement) => act(async () => element.click());
const focused = () => document.activeElement!;
const loadCalcs = () => act(async () => { await import("./features/calcs/CalcsPanel"); });

// The SDK binds shortcuts to the document at import, and the catalog caches its first request.
if (isMainThread) {
  const scenarios = ["navigation and focus", "live stats and retry", "scenario links", "storage recovery", "tree jewels"];
  test.each(scenarios)("workbench: %s", async (scenario: string) => {
    const worker = new Worker(new URL(import.meta.url), { workerData: scenario });
    expect(await once(worker, "exit")).toEqual([0]);
  });
} else {
  const mobile = { width: 390, height: 844 };
  const dom = new Window({ ...mobile, url: "https://app.test/" });
  const { localStorage, happyDOM } = dom;
  const en = MESSAGES.en;
  const recovery = workerData === "storage recovery";
  const tree = workerData === "tree jewels";
  const withBuild = workerData === "live stats and retry";
  const links = workerData === "scenario links" ? [
    "missing_mana_pct", "missing_life_pct", "conflux_element", "nearby_enemies",
  ] as const : null;
  const invalid = ["", "unknown", "stolen_mods", "projectile.arrow", "missing_mana_pct&value=1", 'missing_life_pct"]'].map(missing);
  const unsupported = links
    ? [...links.map(missing), ...invalid].map((reason) => ({
        instance_id: "scenario", stat_id: "stat", value: 1, reason,
      }))
    : [];
  const excluded = links
    ? ["in_game_random_effect", "complex_mechanic", "unmodeled_alternate_tree", "future_deferred_category"].map(
        (reason) => ({ instance_id: "scenario", stat_id: "stat", value: 1, reason }),
      )
    : [];
  let failure = false;
  localStorage.setItem(API_BASE_STORAGE_KEY, "/engine");
  if (withBuild || recovery || links || tree) {
    const stage = createBlankStage({ ...createBlankBuild(), skill_level: ["Test", 20] });
    if (tree) {
      stage.build.allocated_passives = [1, 2, 3];
      stage.build.radius_jewel_grants = [[3, 840, true, "additional_strength", 10]];
      stage.vaultItems = [
        parseRawItemText("a", "Rarity: RARE\nStone Heart\nRuby\nImplicits: 0\n+10 to Strength"),
        parseRawItemText("b", "Rarity: UNIQUE\nTest Jewel\nDiamond\nImplicits: 0\nGrants Test Affinity"),
      ];
      stage.jewelSocketItemIds = { 1: "a", 2: "b" };
    }
    const build = { id: "a", name: "A", activeStageId: stage.id, stages: recovery ? [null, stage] : [stage] };
    localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify({ activeId: build.id, builds: [build] }));
  }
  const { getItem, setItem } = localStorage;
  const stored = () => getItem(WORKSPACE_STORAGE_KEY)!;
  const savedStage = (index = 0) => JSON.parse(stored()).builds[0].stages[index];
  const scenario = () => savedStage().build.scenario;
  const original = stored();
  Object.assign(dom.HTMLElement.prototype, {
    showPopover() {}, hidePopover() {}, checkVisibility: () => true,
    getClientRects: () => [new dom.DOMRect(0, 0, 20, 20)],
  });
  Object.assign(globalThis, {
    window: dom, document: dom.document, IS_REACT_ACT_ENVIRONMENT: true,
    fetch: async (url: string) => {
      if (withBuild && url === "/engine/health") {
        return Response.json({ status: "ok", runtime: "worker", core_version: "0.3.0-rc.1", pack: "1.0.2" });
      }
      if (tree && url === "/data/ui-catalog.json") return Response.json({
        skills: [], classes: [], bases: [], minions: [],
        passives: [1, 2, 3].map((id) => ({
          id, key: String(id), name: "Socket", kind: "jewel_socket", x: (id - 2) * 1000, y: 0,
        })),
      });
      if (tree && url === "/data/locale-en.json") return Response.json({
        keywords: { AffinityModifier: { term: "Affinity", definition: "Test rule" } },
        affinity_bonuses: [{ labels: ["Grants Test Affinity"], tag: "life", bonuses: ["+10 Life"] }],
      });
      if (tree && url === "/engine/api/plan") return Response.json({ mode: "paths", paths: { 2: [2] }, bridges: [] });
      if (url !== "/engine/api/eval") return new Response(null, { status: 404 });
      if (failure) return new Response("stopped", { status: 503 });
      return Response.json({
        complete: false,
        metrics: {
          combined_dps: 1234, max_life: 987, melee_range: 17, chaos_res: -25,
          flask_duration_mult: 100, charm_utility_mult: 0, charm_mana_recovery: 0,
        },
        coverage_gate: {
          unsupported, excluded,
          inactive: links ? [{ instance_id: "ring", stat_id: "shade_duration_+%", value: 10, reason: "no_active_shade" }] : [],
          ambiguous: ["unknown"], modeled_slots: 0, no_combat_slots: 0 },
        active_skill_stats: {}, trigger_rates: {},
      });
    },
    ...Object.fromEntries([
      "Node", "NodeFilter", "Element", "DOMRect", "ShadowRoot", "MutationObserver", "ResizeObserver", "KeyboardEvent", "MouseEvent", "Event",
      "getComputedStyle", "requestAnimationFrame", "cancelAnimationFrame", "setTimeout", "clearTimeout",
      ...Object.keys(dom).filter((key) => /^HTML\w*Element$/.test(key)),
    ].map((key) => [key, Reflect.get(dom, key)])),
  });
  const { createRoot } = await import("react-dom/client");
  const { createAgent } = await import("@ui-sdk/react/agent");
  const { App, AppErrorBoundary } = await import("./App");
  const agent = createAgent();
  const root = createRoot(document.body.appendChild(document.createElement("div")));
  await using app = {
    render: (key?: string) => act(async () => root.render(createElement(App, { key }))),
    async [Symbol.asyncDispose]() {
      await act(async () => root.unmount());
      await happyDOM.close();
    },
  };
  await app.render();
  const queryAll = document.querySelectorAll.bind(document);
  const clickMain = (label: string) => click([...queryAll<HTMLButtonElement>("main button")]
    .find((button) => button.textContent.trim() === label)!);
  const settle = (hash?: string) => act(async () => {
    if (hash !== undefined) window.location.hash = hash;
    await happyDOM.waitUntilComplete();
  });
  const resize = (viewport = { width: 1280, height: 800 }) => act(async () => happyDOM.setViewport(viewport));
  const trigger = find('[data-slot="dialog-trigger"][aria-keyshortcuts]');
  const modifier = trigger.getAttribute("aria-keyshortcuts")!.includes("Meta") ? "metaKey" : "ctrlKey";
  const key = (name: string, mod = false, isComposing = false) => act(async () => {
    focused().dispatchEvent(new window.KeyboardEvent("keydown", {
      key: name, [modifier]: mod, isComposing, bubbles: true, cancelable: true, composed: true,
    }));
  });
  const setValue = async (ref: string, value: string) => {
    // Let React flush the input before waiting for the agent.
    const { task } = await act(async () => ({
      task: agent.act({ steps: [{ ref, action: "setValue", args: [value] }] }),
    }));
    expect((await task).error).toBeUndefined();
  };
  const searchStats = (query: string) => setValue(en["calcs.searchStats"], query);
  const enemyTier = () => find<HTMLSelectElement>("aside select");
  const selectMapping = () => act(async () => {
    const tier = enemyTier();
    tier.value = "mapping";
    tier.dispatchEvent(new window.Event("change", { bubbles: true }));
    return tier;
  });

  const expectRail = () => expect(find("aside").textContent);
  const toggle = () => find('aside > [data-slot="collapsible-trigger"]');
  const expectExpanded = (expanded: boolean) => expect(toggle().getAttribute("aria-expanded")).toBe(String(expanded));
  expectExpanded(false);
  if (links || withBuild) await settle();
  if (tree) {
    await settle("#/tree");
    await act(async () => { await import("./features/tree/TreePanel"); });
    await settle();
    const canvas = find<HTMLCanvasElement>("main canvas");
    const pointer = (kind: string) => act(async () => {
      const event = new window.PointerEvent(kind, { bubbles: true, isPrimary: true, button: 0, pointerId: 1 });
      // The middle socket is at the center of the unmeasured canvas.
      Object.defineProperties(event, { offsetX: { value: 480 }, offsetY: { value: 340 } });
      canvas.dispatchEvent(event);
    });
    await pointer("pointermove");
    expect(find(".poe2-item-card")?.textContent).toContain("Test Jewel");
    expect(find(".poe2-item-card")?.textContent).toContain("Grants Test Affinity");
    await pointer("pointerdown");
    await pointer("pointerup");
    await settle();
    const card = () => find("main aside .poe2-item-card");
    expect(card().textContent).toContain("Test Jewel");
    expect(card().querySelector("button")?.textContent).toBe("Test Affinity");
    const swap = `${en["tree.swapJewel"]} Stone Heart #1`;
    const controls = agent.snapshot().filter((entry) => !entry.offPage && entry.component !== "closed");
    for (const control of controls) expect(control.label).toBeTruthy();
    const labels = controls.map((entry) => entry.label);
    for (const label of [en["tree.tabJewels"], "Test Jewel", "Test Affinity", swap]) expect(labels).toContain(label);
    const { task } = await act(async () => ({
      task: agent.act({ steps: [{ ref: swap, action: "press" }] }),
    }));
    expect((await task).error).toBeUndefined();
    await settle();
    expect(card().textContent).toContain("Stone Heart");
    expect(savedStage(0).jewelSocketItemIds).toEqual({ 1: "b", 2: "a" });
    expect(savedStage(0).build.allocated_passives).toEqual([1, 2, 3]);
    await clickMain("#3");
    const sidebar = find("main aside");
    expect(sidebar.textContent).toContain(en["tree.jewelMissingText"]);
    await clickMain(en["items.remove"]);
    expect(sidebar.textContent).toContain(en["tree.jewelEmpty"]);
    expect(savedStage(0).build.radius_jewel_grants).toEqual([]);
    const restored = `${en["plan.equip"]} Jewel #3`;
    const equipBtn = [...queryAll<HTMLButtonElement>("main button")].find((b) => b.getAttribute("aria-label") === restored)!;
    await click(equipBtn);
    await settle();
    expect(savedStage(0).build.radius_jewel_grants).toEqual([[3, 840, true, "additional_strength", 10]]);
    // After Clear Tree, clicking an unallocated filled socket with a legal path allocates it.
    await clickMain("Stone Heart");
    await clickMain(en["tree.clearAll"]);
    await settle();
    expect(savedStage(0).build.allocated_passives).toEqual([]);
    await pointer("pointerdown");
    await pointer("pointerup");
    await settle();
    expect(savedStage(0).build.allocated_passives).toEqual([2]);
    // Collapsing and expanding the right tree sidebar persists preference and toggles the edge pill.
    await click(find(`main button[aria-label="${en["layout.collapseRightSidebar"]}"]`));
    expect(getItem("pobr.treeSideCollapsed.v1")).toBe("true");
    expect(document.querySelector("main aside")).toBeNull();
    await click(find(`main button[aria-label="${en["layout.expandRightSidebar"]}"]`));
    expect(getItem("pobr.treeSideCollapsed.v1")).toBe("false");
    expect(document.querySelector("main aside")).not.toBeNull();
  } else if (recovery) {
    function blockStorage(method: "getItem" | "setItem", error: DOMException) {
      let blocked = true;
      Object.defineProperty(localStorage, method, {
        value(id: string, value: string) {
          if (blocked && id === WORKSPACE_STORAGE_KEY) throw error;
          return method === "getItem" ? getItem(id) : setItem(id, value);
        },
      });
      return () => { blocked = false; };
    }
    const retry = () => click(notice()!.querySelector("button")!);
    expect(stored()).toBe(original);
    await click(toggle());
    const tier = await selectMapping();
    window.confirm = () => false;
    await retry();
    expect(stored()).toBe(original);
    const allowWrites = blockStorage("setItem", new DOMException("Full", "QuotaExceededError"));
    window.confirm = () => true;
    await retry();
    expect(stored()).toBe(original);
    await key("z", true);
    expect(tier.value).toBe("boss");
    allowWrites();
    await retry();
    expect(notice()).toBeNull();
    expect(scenario().enemy_level).toBe(ENEMY_TIER_SCENARIOS.boss.enemy_level);
    await key("y", true);
    expect(scenario().enemy_level).toBe(ENEMY_TIER_SCENARIOS.mapping.enemy_level);
    const valid = stored();
    let allowReads: (() => void) | undefined;
    for (const raw of ["", "{", '{"builds":[]}', null]) {
      setItem(WORKSPACE_STORAGE_KEY, raw ?? valid);
      if (raw === null) allowReads = blockStorage("getItem", new DOMException("Blocked", "SecurityError"));
      await app.render(raw ?? "blocked");
      expect(notice()).not.toBeNull();
      expect(stored()).toBe(raw ?? valid);
    }
    allowReads?.();
    setItem(WORKSPACE_STORAGE_KEY, valid);
    const Boom = () => { throw new Error("Simulated startup crash"); };
    const origError = console.error;
    console.error = () => {};
    try {
      await act(async () => root.render(createElement(AppErrorBoundary, null, createElement(Boom))));
    } finally {
      console.error = origError;
    }
    const fallback = notice()!;
    expect(fallback.textContent).toContain("Simulated startup crash");
    const buttons = [...fallback.querySelectorAll<HTMLButtonElement>("button")];
    expect(buttons.map((b) => b.textContent)).toEqual([
      "Reload / 重新加载",
      "Backup raw workspace / 导出本地备份",
      "Reset local data / 清除本地数据",
    ]);
    window.confirm = () => false;
    await click(buttons[2]!);
    expect(stored()).toBe(valid);
    window.confirm = () => true;
    await click(buttons[2]!);
    expect(getItem(WORKSPACE_STORAGE_KEY)).toBeNull();
  } else if (links) {
    const focusedLabel = () => focused().closest("label")?.textContent;
    const link = (field: string) => find(`main a[href="#/config?field=${field}"]`);
    const before = stored();
    for (const [tab, target] of [
      ["calcs.tabCoverage", "conflux_element"], ["calcs.attribution", "missing_life_pct"],
    ] as const) {
      await settle("#/calcs");
      await loadCalcs();
      if (tab === "calcs.tabCoverage") {
        // Clicking the header coverage badge jumps straight to coverage ledger and clears search.
        await searchStats("no_such_stat_xyz");
        await click(find('main button[aria-label*="open coverage ledger"]'));
        expect(find<HTMLInputElement>(`main input[aria-label="${en["calcs.searchStats"]}"]`).value).toBe("");
      } else {
        await clickMain(en[tab]);
      }
      if (tab === "calcs.attribution") await searchStats("missing_scenario_input");
      else {
        const expectedUnsupported = unsupported.length + 1;
        expect(find("main").textContent).toContain(
          formatMessage("en", "results.unsupportedHeading", { count: expectedUnsupported }),
        );
        for (const [filter, count] of [
          ["calcs.filterLive", 1],
          ["calcs.filterComplex", 1],
          ["calcs.filterDeferred", 2],
          ["results.inactiveSlots", 1],
        ] as const) {
          await clickMain(`${en[filter]} (${count})`);
          expect(queryAll("main tbody tr")).toHaveLength(count);
          expect(document.querySelector('main a[href^="#/config"]')).toBeNull();
        }
        await clickMain(`${en["calcs.filterInput"]} (${invalid.length + links.length})`);
      }
      for (const reason of invalid) expect(find("main").textContent).toContain(reason);
      expect(queryAll('main a[href^="#/config"]')).toHaveLength(links.length);
      for (const field of links) expect(link(field).textContent).toContain(en[`var.${field}`]);
      await act(async () => {
        link(target).click();
        await Promise.all([import("./features/scenario/ScenarioPanel"), happyDOM.waitUntilComplete()]);
      });
      expect(window.location.hash).toBe(`#/config?field=${target}`);
      expect(focusedLabel()).toContain(en[`var.${target}`]);
    }
    await settle("#/config?field=nearby_enemies");
    expect(focusedLabel()).toContain(en["var.nearby_enemies"]);
    expect(focused().getAttribute("step")).toBe("1");
    await setValue(en["scenario.searchConfig"], "rage");
    await clickMain(formatMessage("en", "scenario.filterActive", { count: 0 }));
    await clickMain(en["scenario.tabCustom"]);
    await settle("#/config?field=missing_life_pct%5D");
    expect(document.querySelector("main textarea")).toBeTruthy();
    await settle("#/config?field=seconds_since_mana_flask_use");
    expect(focusedLabel()).toContain(en["var.seconds_since_mana_flask_use"]);
    await settle("#/config?field=enemy_level");
    expect(focusedLabel()).toContain(en["scenario.enemyLevel"]);
    expect(stored()).toBe(before);
    for (const [label, read] of [
      [en["var.missing_life_pct"], () => scenario().vars.missing_life_pct],
      [en["var.nearby_enemies"], () => scenario().vars.nearby_enemies],
      [en["scenario.enemyArmour"], () => scenario().enemy_armour],
    ] as const) {
      await setValue(label, "0");
      expect(read()).toBe(0);
      await setValue(label, "");
      expect(read()).toBeUndefined();
    }
    await click(toggle());
    expect(enemyTier().value).toBe("custom");
    await settle("#/config?field=missing_mana_pct");
    expect(focusedLabel()).toContain(en["var.missing_mana_pct"]);
    const saved = stored();
    for (const locale of ["zh-CN", "zh-TW"] as const) {
      localStorage.setItem(LOCALE_STORAGE_KEY, locale);
      await app.render(locale);
      expect(focusedLabel()).toContain(MESSAGES[locale]["var.missing_mana_pct"]);
      expect(stored()).toBe(saved);
    }
  } else if (withBuild) {
    const incomplete = formatMessage("en", "topbar.coverageIncomplete", { count: 1 });
    // Incomplete diagnostics stay hidden until developer mode is enabled.
    expectRail().toContain("1,234");
    expectRail().not.toContain(incomplete);
    localStorage.setItem(DEVELOPER_MODE_STORAGE_KEY, "true");
    await app.render("en-dev");
    await settle();
    for (const text of [incomplete, "1,234"]) expectRail().toContain(text);
    await click(toggle());
    expectExpanded(true);
    expectRail().toContain(formatMessage("en", "topbar.coreVersion", { version: "0.3.0-rc.1" }));
    expectRail().toContain(formatMessage("en", "topbar.packLabel", { pack: "1.0.2" }));
    const pin = find("aside [aria-pressed]");
    await click(pin);
    expect(pin.getAttribute("aria-pressed")).toBe("true");
    expectRail().toContain(en["results.pinnedMetrics"]);
    failure = true;
    const tier = await selectMapping();
    expectRail().toContain(en["results.evaluating"]);
    expectRail().not.toContain("1,234");
    await settle();
    expect(find('aside [role="alert"]').textContent).toContain("stopped");
    expectRail().not.toContain(incomplete);
    failure = false;
    await click(find('aside [role="alert"] button'));
    expectRail().toContain(incomplete);
    const field = document.body.appendChild(document.createElement("textarea"));
    field.focus();
    await key("z", true);
    expect(tier.value).toBe("mapping");
    field.blur();
    for (const [shortcut, expected] of [["z", "boss"], ["y", "mapping"]]) {
      await key(shortcut, true);
      expect(tier.value).toBe(expected);
    }
    await settle();
    await resize();
    // Collapsing and expanding the desktop left stats rail persists and toggles the left-edge tab.
    await click(find(`aside button[aria-label="${en["layout.collapseLeftRail"]}"]`));
    expect(getItem("pobr.leftRailCollapsed.v1")).toBe("true");
    await click(find(`button[aria-label="${en["layout.expandLeftRail"]}"]`));
    expect(getItem("pobr.leftRailCollapsed.v1")).toBe("false");
    const calcs = [...find("aside").querySelectorAll("button")].find((b) => b.textContent.includes(en["nav.calcs"]))!;
    await click(calcs);
    await loadCalcs();
    const main = find("main");
    const visible = ["1.7 m", "-25%", en["metric.charm_utility_mult"]];
    const hidden = [en["metric.charm_mana_recovery"], en["metric.minion_dps"]];
    for (const metric of visible) expect(main.textContent).toContain(metric);
    for (const metric of hidden) expect(main.textContent).not.toContain(metric);
    const label = en["metric.flask_duration_mult"];
    for (const panel of [main, find("aside")]) expect(panel.textContent).not.toContain(label);
    for (const query of ["flask_duration_mult", label]) {
      await searchStats(query);
      expect(main.textContent).toContain("100%");
      expect(main.textContent).not.toContain("1.7 m");
    }
    const name = formatMessage("en", "results.pinMetricAria", { metric: label });
    const star = find(`main button[aria-label="${name}"]`);
    await click(star);
    await searchStats("");
    for (const panel of [main, find("aside")]) expect(panel.textContent).toContain(label);
    await click(star);
    for (const panel of [main, find("aside")]) expect(panel.textContent).not.toContain(label);

    await act(async () => {
      window.location.hash = "#/build";
      window.dispatchEvent(new window.Event("hashchange"));
      await import("./features/build/BuildPage");
    });
    const notes = () => find(`textarea[aria-label="${en["library.notesHeading"]}"]`);
    const previous = notes();
    expect(previous).toBeTruthy();
    const lock = Promise.withResolvers<void>();
    const request = (_: string, commit: () => boolean) => lock.promise.then(commit);
    Object.defineProperty(navigator, "locks", { configurable: true, value: { request } });
    const before = stored();
    await clickMain(en["library.newStage"]);
    expect(previous.isConnected).toBe(false);
    expect(notes()).toBeTruthy();
    await setValue(en["library.notesHeading"], "latest");
    expect(stored()).toBe(before);
    await act(async () => lock.resolve());
    expect(savedStage(1).notes).toBe("latest");
  } else {
    expectRail().toContain(en["topbar.engineOffline"]);
    const entries = agent.snapshot().filter((entry) => !entry.offPage && entry.component !== "closed");
    for (const entry of entries) expect(entry.label).toBeTruthy();
    const languages = entries.find((entry) => entry.label === en["topbar.localeLabel"])!;
    const cn = languages.items!.find((item) => item.value === "zh-CN")!;
    const channels = entries.find((entry) => entry.label === en["cli.channelLabel"])!;
    expect(find("main code").textContent).toBe("curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash");
    await setValue(channels.ref, "beta");
    expect(find("main code").textContent).toContain("--channel beta");
    await setValue(channels.ref, "dev");
    expect(find("main code").textContent).toContain("--channel dev");
    trigger.focus();
    await key("k", true);
    await act(async () => { await import("./features/header/CommandPalette"); });
    const input = find('[role="combobox"]');
    expect(focused() === input).toBe(true);
    const commands = queryAll('[data-slot="command-item"]');
    const labels = Array.from(commands, (row) => row.querySelector('[data-slot="command-item-text"]')?.textContent);
    expect(labels.slice(0, WORKBENCH_ROUTES.length)).toEqual(WORKBENCH_ROUTES.map((id) => en[`nav.${id}`]));
    await key("ArrowDown");
    await key("ArrowUp");
    expect(input.getAttribute("aria-activedescendant")).toBe(commands[0].id);
    await key("ArrowDown");
    await key("Enter", false, true);
    expect(focused() === input).toBe(true);
    await key("Enter");
    expect(window.location.hash).toBe("#/skills");
    expect(focused().tagName).toBe("MAIN");
    const skip = find('a[href="#workspace-main"]');
    skip.focus();
    await click(skip);
    expect(window.location.hash).toBe("#/skills");
    expect(focused().tagName).toBe("MAIN");
    trigger.focus();
    await click(trigger);
    await key("Escape");
    expect(focused() === trigger).toBe(true);
    await key("k", true);
    const search = find('[role="combobox"]');
    await act(async () => {
      Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!.call(search, "#/tree");
      search.dispatchEvent(new window.InputEvent("input", { bubbles: true }));
    });
    expect(find('[data-highlighted]').textContent).toContain(en["nav.tree"]);
    await key("k", true);
    expect(queryAll('[role="dialog"]')).toHaveLength(0);
    await setValue(languages.ref, cn.value);
    expect(document.documentElement.lang).toBe("zh-CN");
    await resize();
    expectExpanded(true);
    await resize(mobile);
    expectExpanded(false);

    expect(find('header a[href="/updates"]').getAttribute("aria-label")).toBe(MESSAGES["zh-CN"]["updates.title"]);
    const { UpdatesPage } = await import("./features/updates/UpdatesPage");
    const data = Bun.spawnSync(["python3", "-I", "scripts/release.py", "updates"], { cwd: `${import.meta.dir}/../..` });
    expect(data.exitCode).toBe(0);
    const { recent, archives } = JSON.parse(data.stdout.toString());
    const older = Object.keys(archives).map((series) => ({ series, url: `/updates-${series}.json` }));
    const requests: string[] = [];
    globalThis.fetch = async (input) => {
      requests.push(String(input));
      const archive = older.find((a) => a.url === String(input));
      if (!archive || requests.length === 1) return new Response(null, { status: 500 });
      if (requests.length === 2) return Response.json([{ ...archives[archive.series][0], highlights: { en: [null] } }]);
      return Response.json(archives[archive.series]);
    };
    const workspace = stored();
    await act(async () => root.render(createElement(UpdatesPage, { releases: { recent, older } })));
    expect(queryAll("main article")).toHaveLength(10);
    expect(requests).toEqual([]);
    const repo = "https://github.com/ackness/pobr/blob/master";
    expect(find<HTMLAnchorElement>("main a").href).toBe(`${repo}/CHANGELOG.md`);
    expect(find<HTMLAnchorElement>("article h2 a").href).toBe(`${repo}/${recent[0].file}#${recent[0].anchor}`);
    const archive = find<HTMLDetailsElement>("details");
    const toggleArchive = () => act(async () => { archive.open = !archive.open; });
    await toggleArchive();
    expect(requests).toEqual([older[0].url]);
    await click(find("details button"));
    expect(queryAll("details article")).toHaveLength(0);
    await click(find("details button"));
    const first = archives[older[0].series][0];
    expect(queryAll("details article")).toHaveLength(archives[older[0].series].length);
    expect(find<HTMLAnchorElement>("details article h2 a").href).toBe(`${repo}/${first.file}#${first.anchor}`);
    await toggleArchive();
    await toggleArchive();
    const selector = agent.snapshot().find((entry) => entry.label === MESSAGES["zh-CN"]["topbar.localeLabel"])!;
    await setValue(selector.ref, "zh-TW");
    expect(document.documentElement.lang).toBe("zh-TW");
    expect(find("article ul").lang).toBe(recent[0].highlights["zh-TW"] ? "zh-TW" : "en");
    expect(find("details article ul").lang).toBe(first.highlights["zh-TW"] ? "zh-TW" : "en");
    expect(requests).toEqual([older[0].url, older[0].url, older[0].url]);
    expect(stored()).toBe(workspace);
  }
}
