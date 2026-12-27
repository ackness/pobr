import { expect, test } from "bun:test";
import { once } from "node:events";
import { isMainThread, Worker, workerData } from "node:worker_threads";
import { Window } from "happy-dom";
import { act, createElement } from "react";
import { ENEMY_TIER_SCENARIOS, WORKBENCH_ROUTES } from "./engine/BuildProvider";
import { API_BASE_STORAGE_KEY } from "./engine/httpAdapter";
import { createBlankBuild } from "./engine/presets";
import { createBlankStage, WORKSPACE_STORAGE_KEY } from "./engine/workspaceStore";
import { MESSAGES, formatMessage } from "./i18n";
import { LOCALE_STORAGE_KEY } from "./i18n/types";

// The SDK binds shortcuts to the document at import, and the catalog caches its first request.
if (isMainThread) {
  const scenarios = ["navigation and focus", "live stats and retry", "scenario links", "storage recovery"];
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
  const withBuild = workerData === "live stats and retry";
  const links = workerData === "scenario links";
  const invalid = ["", "unknown", "stolen_mods&value=1", 'missing_life_pct"]']
    .map((field) => `missing_scenario_input:${field}`);
  const unsupported = links ? [
    "missing_scenario_input:stolen_mods", "missing_scenario_input:missing_life_pct", ...invalid,
    "in_game_random_effect",
  ].map((reason) => ({ instance_id: "scenario", stat_id: "stat", value: 1, reason })) : [];
  let failure = false;
  localStorage.setItem(API_BASE_STORAGE_KEY, "/engine");
  if (withBuild || recovery || links) {
    const stage = createBlankStage({ ...createBlankBuild(), skill_level: ["Test", 20] });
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
      if (url !== "/engine/api/eval") return new Response(null, { status: 404 });
      if (failure) return new Response("stopped", { status: 503 });
      return Response.json({
        complete: false,
        metrics: {
          combined_dps: 1234, max_life: 987, melee_range: 17, chaos_res: -25,
          flask_duration_mult: 100, charm_utility_mult: 0, charm_mana_recovery: 0,
        },
        coverage_gate: { unsupported, ambiguous: ["unknown"], modeled_slots: 0, no_combat_slots: 0 },
        active_skill_stats: {}, trigger_rates: {},
      });
    },
    ...Object.fromEntries([
      "Node", "Element", "ShadowRoot", "MutationObserver", "ResizeObserver", "KeyboardEvent", "MouseEvent", "Event",
      "getComputedStyle", "requestAnimationFrame", "cancelAnimationFrame", "setTimeout", "clearTimeout",
      ...Object.keys(dom).filter((key) => /^HTML\w*Element$/.test(key)),
    ].map((key) => [key, Reflect.get(dom, key)])),
  });
  const { createRoot } = await import("react-dom/client");
  const { createAgent } = await import("@ui-sdk/react/agent");
  const { App } = await import("./App");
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
  const find = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
  const click = (element: HTMLElement) => act(async () => element.click());
  const clickMain = (label: string) => click([...document.querySelectorAll<HTMLButtonElement>("main button")]
    .find((button) => button.textContent.trim() === label)!);
  const settle = () => act(async () => { await happyDOM.waitUntilComplete(); });
  const loadCalcs = () => act(async () => { await import("./features/calcs/CalcsPanel"); });
  const desktop = () => act(async () => happyDOM.setViewport({ width: 1280, height: 800 }));
  const trigger = find('[data-slot="dialog-trigger"][aria-keyshortcuts]');
  const modifier = trigger.getAttribute("aria-keyshortcuts")!.includes("Meta") ? "metaKey" : "ctrlKey";
  const key = (key: string, mod = false, isComposing = false) => act(async () => {
    document.activeElement!.dispatchEvent(new window.KeyboardEvent("keydown", {
      key, [modifier]: mod, isComposing, bubbles: true, cancelable: true, composed: true,
    }));
  });
  const setValue = async (ref: string, value: string) => {
    let task: ReturnType<typeof agent.act>;
    await act(async () => {
      task = agent.act({ steps: [{ ref, action: "setValue", args: [value] }] });
    });
    expect((await task!).error).toBeUndefined();
  };
  const enemyTier = () => find<HTMLSelectElement>("aside select");
  const selectMapping = async () => {
    const tier = enemyTier();
    await act(async () => {
      tier.value = "mapping";
      tier.dispatchEvent(new window.Event("change", { bubbles: true }));
    });
    return tier;
  };

  const rail = find("aside");
  const toggle = find('aside > [data-slot="collapsible-trigger"]');
  const expectExpanded = (expanded: boolean) => expect(toggle.getAttribute("aria-expanded")).toBe(String(expanded));
  expectExpanded(false);
  if (links || withBuild) await settle();
  if (recovery) {
    function blockStorage(method: "getItem" | "setItem", error: DOMException) {
      let blocked = true;
      Object.defineProperty(localStorage, method, {
        value(key: string, value: string) {
          if (blocked && key === WORKSPACE_STORAGE_KEY) throw error;
          return method === "getItem" ? getItem(key) : setItem(key, value);
        },
      });
      return () => { blocked = false; };
    }
    const notice = () => document.querySelector('[role="alert"]');
    const retry = () => click(notice()!.querySelector("button")!);
    expect(stored()).toBe(original);
    await click(toggle);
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
    for (const raw of ["", "{", '{"builds":[]}', null]) {
      setItem(WORKSPACE_STORAGE_KEY, raw ?? valid);
      if (raw === null) blockStorage("getItem", new DOMException("Blocked", "SecurityError"));
      await app.render(raw ?? "blocked");
      expect(notice()).not.toBeNull();
      expect(stored()).toBe(raw ?? valid);
    }
  } else if (links) {
    const navigate = (hash: string) => act(async () => {
      window.location.hash = hash;
      await happyDOM.waitUntilComplete();
    });
    const focusedLabel = () => document.activeElement!.closest("label")?.textContent;
    const before = stored();
    for (const [tab, field] of [["calcs.tabCoverage", "stolen_mods"], ["calcs.attribution", "missing_life_pct"]] as const) {
      await navigate("#/calcs");
      await loadCalcs();
      await clickMain(en[tab]);
      if (tab === "calcs.attribution") await setValue(en["calcs.searchStats"], "missing_scenario_input");
      else {
        await clickMain(`${en["calcs.filterLive"]} (1)`);
        expect(document.querySelectorAll("main tbody tr")).toHaveLength(1);
        expect(document.querySelector('main a[href^="#/config"]')).toBeNull();
        await clickMain(`${en["calcs.filterInput"]} (${invalid.length + 2})`);
      }
      for (const reason of invalid) expect(find("main").textContent).toContain(reason);
      expect(document.querySelectorAll('main a[href^="#/config"]')).toHaveLength(2);
      const link = find(`main a[href="#/config?field=${field}"]`);
      expect(link.textContent).toContain(en[`var.${field}`]);
      await act(async () => {
        link.click();
        await Promise.all([import("./features/scenario/ScenarioPanel"), happyDOM.waitUntilComplete()]);
      });
      expect(window.location.hash).toBe(`#/config?field=${field}`);
      expect(focusedLabel()).toContain(en[`var.${field}`]);
    }
    await setValue(en["scenario.searchConfig"], "rage");
    await clickMain(formatMessage("en", "scenario.filterActive", { count: 0 }));
    await clickMain(en["scenario.tabCustom"]);
    await navigate("#/config?field=missing_life_pct%5D");
    expect(document.querySelector("main textarea")).toBeTruthy();
    await navigate("#/config?field=seconds_since_mana_flask_use");
    expect(focusedLabel()).toContain(en["var.seconds_since_mana_flask_use"]);
    await navigate("#/config?field=enemy_level");
    expect(focusedLabel()).toContain(en["scenario.enemyLevel"]);
    expect(stored()).toBe(before);
    for (const [label, read] of [
      [en["var.missing_life_pct"], () => scenario().vars.missing_life_pct],
      [en["scenario.enemyArmour"], () => scenario().enemy_armour],
    ] as const) {
      await setValue(label, "0");
      expect(read()).toBe(0);
      await setValue(label, "");
      expect(read()).toBeUndefined();
    }
    await click(toggle);
    expect(enemyTier().value).toBe("custom");
    await navigate("#/config?field=stolen_mods");
    const saved = stored();
    for (const locale of ["zh-CN", "zh-TW"] as const) {
      localStorage.setItem(LOCALE_STORAGE_KEY, locale);
      await app.render(locale);
      expect(focusedLabel()).toContain(MESSAGES[locale]["var.stolen_mods"]);
      expect(stored()).toBe(saved);
    }
  } else if (withBuild) {
    const incomplete = formatMessage("en", "topbar.coverageIncomplete", { count: 1 });
    expect(rail.textContent).toContain(incomplete);
    expect(rail.textContent).toContain("1,234");
    await click(toggle);
    expectExpanded(true);
    const pin = find("aside [aria-pressed]");
    await click(pin);
    expect(pin.getAttribute("aria-pressed")).toBe("true");
    expect(rail.textContent).toContain(en["results.pinnedMetrics"]);
    failure = true;
    const tier = await selectMapping();
    expect(rail.textContent).toContain(en["results.evaluating"]);
    expect(rail.textContent).not.toContain("1,234");
    await settle();
    expect(find('aside [role="alert"]').textContent).toContain("stopped");
    expect(rail.textContent).not.toContain(incomplete);
    failure = false;
    await click(find('aside [role="alert"] button'));
    expect(rail.textContent).toContain(incomplete);
    const field = document.body.appendChild(document.createElement("textarea"));
    field.focus();
    await key("z", true);
    expect(tier.value).toBe("mapping");
    field.blur();
    await key("z", true);
    expect(tier.value).toBe("boss");
    await key("y", true);
    expect(tier.value).toBe("mapping");
    await settle();
    await desktop();
    const calcs = [...rail.querySelectorAll("button")].find((b) => b.textContent.includes(en["nav.calcs"]))!;
    await click(calcs);
    await loadCalcs();
    const main = find("main");
    const visible = ["1.7 m", "-25%", en["metric.charm_utility_mult"]];
    const hidden = [en["metric.charm_mana_recovery"], en["metric.minion_dps"]];
    for (const metric of visible) expect(main.textContent).toContain(metric);
    for (const metric of hidden) expect(main.textContent).not.toContain(metric);
    const label = en["metric.flask_duration_mult"];
    for (const panel of [main, rail]) expect(panel.textContent).not.toContain(label);
    for (const query of ["flask_duration_mult", label]) {
      await setValue(en["calcs.searchStats"], query);
      expect(main.textContent).toContain("100%");
      expect(main.textContent).not.toContain("1.7 m");
    }
    const name = formatMessage("en", "results.pinMetricAria", { metric: label });
    const star = find(`main button[aria-label="${name}"]`);
    await click(star);
    await setValue(en["calcs.searchStats"], "");
    for (const panel of [main, rail]) expect(panel.textContent).toContain(label);
    await click(star);
    for (const panel of [main, rail]) expect(panel.textContent).not.toContain(label);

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
    expect(rail.textContent).toContain(en["topbar.engineOffline"]);
    const entries = agent.snapshot().filter((entry) => !entry.offPage && entry.component !== "closed");
    for (const entry of entries) expect(entry.label).toBeTruthy();
    const languages = entries.find((entry) => entry.label === en["topbar.localeLabel"])!;
    const cn = languages.items!.find((item) => item.value === "zh-CN")!;
    trigger.focus();
    await key("k", true);
    await act(async () => { await import("./features/header/CommandPalette"); });
    const input = find('[role="combobox"]');
    expect(document.activeElement === input).toBe(true);
    const commands = document.querySelectorAll('[data-slot="command-item"]');
    const labels = Array.from(commands, (row) => row.querySelector('[data-slot="command-item-text"]')?.textContent);
    expect(labels.slice(0, WORKBENCH_ROUTES.length)).toEqual(WORKBENCH_ROUTES.map((id) => en[`nav.${id}`]));
    await key("ArrowDown");
    await key("ArrowUp");
    expect(input.getAttribute("aria-activedescendant")).toBe(commands[0].id);
    await key("ArrowDown");
    await key("Enter", false, true);
    expect(document.activeElement === input).toBe(true);
    await key("Enter");
    expect(window.location.hash).toBe("#/skills");
    expect(document.activeElement!.tagName).toBe("MAIN");
    const skip = find('a[href="#workspace-main"]');
    skip.focus();
    await click(skip);
    expect(window.location.hash).toBe("#/skills");
    expect(document.activeElement!.tagName).toBe("MAIN");
    trigger.focus();
    await click(trigger);
    await key("Escape");
    expect(document.activeElement === trigger).toBe(true);
    await key("k", true);
    const search = find('[role="combobox"]');
    await act(async () => {
      Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!.call(search, "#/tree");
      search.dispatchEvent(new window.InputEvent("input", { bubbles: true }));
    });
    expect(find('[data-highlighted]').textContent).toContain(en["nav.tree"]);
    await key("k", true);
    expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(0);
    await setValue(languages.ref, cn.value);
    expect(document.documentElement.lang).toBe("zh-CN");
    await desktop();
    expectExpanded(true);
    await act(async () => happyDOM.setViewport(mobile));
    expectExpanded(false);
  }
}
