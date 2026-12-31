import { describe, expect, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement as h, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { RealmSelector } from "../components/shared/RealmSelector";
import { Dialog } from "../components/ui/Dialog";
import { Candidates } from "../features/items/Candidates";
import { TradeWorkbench } from "../features/items/TradeWorkbench";
import ThemeSettingsPanel from "../features/settings/ThemeSettingsPanel";
import { I18nProvider, useI18n } from "../i18n";
import { LOCALE_STORAGE_KEY, type Locale } from "../i18n/types";
import { ThemeProvider } from "../theme/ThemeProvider";
import { BuildProvider, useBuild } from "./BuildProvider";
import { importStage, preserveStageRealm } from "./importBuild";
import { createBlankBuild } from "./presets";
import {
  DEFAULT_REALM_BY_LOCALE,
  DEFAULT_REALM_STORAGE_KEY,
  defaultRealmForLocale,
  isRealmId,
  isRealmPreference,
  isValidLeagueName,
  loadDefaultRealm,
  loadRealmLeagues,
  REALM_IDS,
  REALM_LEAGUES_STORAGE_KEY,
  REALMS,
  rememberRealmLeague,
  resolveActiveMarket,
  saveDefaultRealm,
  saveRealmLeagues,
  type RealmId,
} from "./realm";
import type { EngineAdapter, EvalReport, ImportedBuild } from "./types";
import {
  createBlankStage,
  createBlankWorkspace,
  createSavedBuild,
  WORKSPACE_STORAGE_KEY,
  type WorkspaceState,
} from "./workspaceStore";

function memoryStorage(initial: Record<string, string> = {}): Storage {
  const map = new Map(Object.entries(initial));
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(key: string) {
      return map.get(key) ?? null;
    },
    key(index: number) {
      return [...map.keys()][index] ?? null;
    },
    removeItem(key: string) {
      map.delete(key);
    },
    setItem(key: string, value: string) {
      map.set(key, String(value));
    },
  };
}

function emptyReport(maxLife = 1200): EvalReport {
  return {
    complete: true,
    metrics: { combined_dps: 5000, max_life: maxLife, ehp: 3000, fire_res: 75, cold_res: 75, lightning_res: 75, chaos_res: 0 },
    coverage_gate: { unsupported: [], ambiguous: [], modeled_slots: 1, no_combat_slots: 0 },
    active_skill_stats: {},
    trigger_rates: {},
  };
}

function importedSample(name: string): ImportedBuild {
  return {
    build: createBlankBuild("Warrior"),
    summary: {
      class_name: "Warrior",
      ascendancy_name: "",
      level: 80,
      main_skill: "",
      allocated_passives: 0,
      equipped_items: 0,
    },
    meta: {
      name,
      notes: "",
      skillGroups: [],
      mainSocketGroup: 1,
      activeWeaponSet: 1,
      weaponSetNodes: [[], [], []],
      itemsXml: [],
      slotsXml: {},
      hasNativeInputs: false,
    },
  };
}

describe("realm registry, resolution, and storage", () => {
  test("maps default realms by locale and validates realm/league identifiers", () => {
    expect(REALM_IDS).toEqual(["intl", "cn"]);
    expect(REALMS.intl.tradeHost).toBe("https://www.pathofexile.com");
    expect(REALMS.cn.tradeHost).toBe("https://poe.game.qq.com");
    expect(DEFAULT_REALM_BY_LOCALE).toEqual({
      en: "intl",
      "zh-CN": "cn",
      "zh-TW": "intl",
    });
    expect(defaultRealmForLocale("zh-CN")).toBe("cn");
    expect(defaultRealmForLocale("en")).toBe("intl");
    expect(defaultRealmForLocale("zh-TW")).toBe("intl");

    expect(isRealmId("cn")).toBe(true);
    expect(isRealmId("intl")).toBe(true);
    for (const bad of ["auto", "jp", "constructor", "toString", "", null, undefined, 1]) {
      expect(isRealmId(bad)).toBe(false);
    }
    expect(isRealmPreference("auto")).toBe(true);
    expect(isRealmPreference("cn")).toBe(true);
    expect(isRealmPreference("jp")).toBe(false);

    expect(isValidLeagueName("Dawn of the Hunt")).toBe(true);
    expect(isValidLeagueName("标准区")).toBe(true);
    for (const bad of ["", "   ", "..", "a/b", "x?y", "a\u0000b", "x".repeat(129), null, 42]) {
      expect(isValidLeagueName(bad)).toBe(false);
    }
  });

  test("resolves active market in strict precedence: override > character > setting > locale", () => {
    // (a) Per-stage manual override beats sourceRealm, setting, and locale, while keeping sourceRealm intact.
    expect(
      resolveActiveMarket({
        sourceRealm: "cn",
        verifiedLeague: "CN Verified",
        marketOverride: "intl",
        defaultRealm: "cn",
        locale: "zh-CN",
        lastLeagues: { cn: "CN Last", intl: "Intl Last" },
      }),
    ).toEqual({
      realm: "intl",
      league: "Intl Last",
      reason: "override",
      sourceRealm: "cn",
      isOverride: true,
    });

    // (b) Verified character sourceRealm beats setting and locale, and prefers verifiedLeague on that realm.
    expect(
      resolveActiveMarket({
        sourceRealm: "cn",
        verifiedLeague: "CN Verified",
        defaultRealm: "intl",
        locale: "en",
        lastLeagues: { cn: "CN Last", intl: "Intl Last" },
      }),
    ).toEqual({
      realm: "cn",
      league: "CN Verified",
      reason: "character",
      sourceRealm: "cn",
      isOverride: false,
    });

    // (c) Explicit Settings default realm beats UI locale when character has no verified sourceRealm.
    expect(
      resolveActiveMarket({
        defaultRealm: "cn",
        locale: "en",
        lastLeagues: { cn: "Standard", intl: "Standard" },
      }),
    ).toEqual({
      realm: "cn",
      league: "Standard",
      reason: "setting",
      sourceRealm: undefined,
      isOverride: false,
    });

    // (d) Settings "auto" follows DEFAULT_REALM_BY_LOCALE.
    expect(
      resolveActiveMarket({
        defaultRealm: "auto",
        locale: "zh-CN",
        lastLeagues: { intl: "Standard" },
      }),
    ).toEqual({
      realm: "cn",
      league: "",
      reason: "locale",
      sourceRealm: undefined,
      isOverride: false,
    });
    expect(
      resolveActiveMarket({
        defaultRealm: "auto",
        locale: "zh-TW",
        lastLeagues: { intl: "Dawn", cn: "Dawn" },
      }),
    ).toEqual({
      realm: "intl",
      league: "Dawn",
      reason: "locale",
      sourceRealm: undefined,
      isOverride: false,
    });
  });

  test("persists default realm and per-realm leagues independently with safe fallback", () => {
    const store = memoryStorage();
    expect(loadDefaultRealm(store)).toBe("auto");
    saveDefaultRealm("cn", store);
    expect(store.getItem(DEFAULT_REALM_STORAGE_KEY)).toBe("cn");
    expect(loadDefaultRealm(store)).toBe("cn");

    // Corrupt values fall back safely.
    store.setItem(DEFAULT_REALM_STORAGE_KEY, "invalid");
    expect(loadDefaultRealm(store)).toBe("auto");

    let leagues = loadRealmLeagues(store);
    expect(leagues).toEqual({});
    leagues = rememberRealmLeague(leagues, "cn", "Standard", store);
    leagues = rememberRealmLeague(leagues, "intl", "Standard", store);
    leagues = rememberRealmLeague(leagues, "cn", "Dawn CN", store);
    expect(leagues).toEqual({ cn: "Dawn CN", intl: "Standard" });
    expect(loadRealmLeagues(store)).toEqual({ cn: "Dawn CN", intl: "Standard" });

    // Invalid league names never clobber stored values.
    expect(rememberRealmLeague(leagues, "cn", "bad/league", store)).toBe(leagues);
    saveRealmLeagues({ cn: "OK", intl: ".." }, store);
    expect(JSON.parse(store.getItem(REALM_LEAGUES_STORAGE_KEY)!)).toEqual({ cn: "OK" });

    // Throwing storage degrades safely.
    const broken = {
      getItem() {
        throw new Error("denied");
      },
      setItem() {
        throw new Error("quota");
      },
    };
    expect(loadDefaultRealm(broken)).toBe("auto");
    expect(loadRealmLeagues(broken)).toEqual({});
    expect(() => saveDefaultRealm("intl", broken)).not.toThrow();
    expect(() => saveRealmLeagues({ intl: "Standard" }, broken)).not.toThrow();
  });
});

describe("import tagging and destination stage realm preservation", () => {
  test("tags WeGame imports as cn and leaves PoB2 / .build untagged without inferring from names", async () => {
    const adapter = {
      health: async () => ({ status: "ok" }),
      eval: async () => emptyReport(),
      importWeGameJson: async () => importedSample("国服角色"),
      importBuildCode: async () => importedSample("中文构筑名"),
      importPlannerFile: async () => importedSample("Planner Build"),
    } as unknown as EngineAdapter;

    const wegameJson = JSON.stringify({
      format: "wegame",
      version: 1,
      role: { level: 80, class_name: "Warrior" },
      equipments: [],
      talent_tree: {},
      jewel_data: [],
      skills: [],
    });
    const wg = await importStage(wegameJson, adapter, null, (id) => id, "Stage 1");
    expect(wg.nextStage.sourceRealm).toBe("cn");

    // PoB2 code does not infer realm from Chinese title/names.
    const pob = await importStage("opaque-pob-code", adapter, null, (id) => id, "Stage 1");
    expect(pob.nextStage.sourceRealm).toBeUndefined();

    // Planner .build file does not infer realm.
    const planner = await importStage(
      JSON.stringify({ name: "Planner Build", passives: [] }),
      adapter,
      null,
      (id) => id,
      "Stage 1",
    );
    expect(planner.nextStage.sourceRealm).toBeUndefined();

    // Replacing a known-realm stage with PoB2 preserves sourceRealm, verifiedLeague, and marketOverride.
    const destination = {
      ...createBlankStage(createBlankBuild("Warrior"), "Stage 1"),
      sourceRealm: "cn" as const,
      verifiedLeague: "CN League",
      marketOverride: "intl" as const,
    };
    const replacedWithPob = preserveStageRealm(pob.nextStage, destination);
    expect(replacedWithPob.sourceRealm).toBe("cn");
    expect(replacedWithPob.verifiedLeague).toBe("CN League");
    expect(replacedWithPob.marketOverride).toBe("intl");

    // Replacing an intl stage with a verified WeGame import updates sourceRealm to cn and drops stale intl verifiedLeague.
    const intlDest = {
      ...createBlankStage(createBlankBuild("Warrior"), "Stage 1"),
      sourceRealm: "intl" as const,
      verifiedLeague: "Intl League",
    };
    const replacedWithWg = preserveStageRealm(wg.nextStage, intlDest);
    expect(replacedWithWg.sourceRealm).toBe("cn");
    expect(replacedWithWg.verifiedLeague).toBeUndefined();
  });
});

interface TestEnv {
  dom: Window;
  container: HTMLElement;
  state: () => ReturnType<typeof useBuild>;
  i18n: () => ReturnType<typeof useI18n>;
  unmount: () => Promise<void>;
}

async function mountWorkbench(
  renderChild: () => ReactNode,
  opts: {
    adapter?: Partial<EngineAdapter>;
    locale?: Locale;
    workspace?: WorkspaceState;
    defaultRealm?: string;
    realmLeagues?: Partial<Record<RealmId, string>>;
    withCatalog?: boolean;
    fetchOverride?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
  } = {},
): Promise<TestEnv> {
  const dom = new Window();
  Object.assign(dom.HTMLElement.prototype, {
    showPopover() {},
    hidePopover() {},
    checkVisibility: () => true,
    getClientRects: () => [new dom.DOMRect(0, 0, 20, 20)],
  });
  const catalogResponse = {
    skills: [],
    classes: [{ name: "Warrior", ascendancies: [] }, { name: "Ranger", ascendancies: [] }],
    bases: [{ id: "Helmet", name: "Helmet", slot_group: "helmet", drop_level: 1 }],
    passives: [],
    minions: [],
    jewel_slots: [],
    jewel_radii: {},
    affixes: [],
  };
  const globals: Record<string, unknown> = {
    window: dom,
    document: dom.document,
    navigator: dom.navigator,
    localStorage: dom.localStorage,
    DOMParser: dom.DOMParser,
    ...Object.fromEntries(
      [
        "Node",
        "NodeFilter",
        "Element",
        "DOMRect",
        "ShadowRoot",
        "MutationObserver",
        "ResizeObserver",
        "KeyboardEvent",
        "MouseEvent",
        "CustomEvent",
        "Event",
        ...Object.keys(dom).filter((key) => /^HTML\w*Element$/.test(key)),
      ].map((key) => [key, Reflect.get(dom, key)]),
    ),
    getComputedStyle: dom.getComputedStyle.bind(dom),
    requestAnimationFrame: dom.requestAnimationFrame.bind(dom),
    cancelAnimationFrame: dom.cancelAnimationFrame.bind(dom),
    IS_REACT_ACT_ENVIRONMENT: true,
    fetch: async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url === "/data/ui-catalog.json") {
        return opts.withCatalog ? Response.json(catalogResponse) : new Response(null, { status: 404 });
      }
      if (url.startsWith("/data/")) return new Response(null, { status: 404 });
      if (opts.fetchOverride) return opts.fetchOverride(input, init);
      return Response.json({});
    },
  };
  const savedGlobals = new Map<string, unknown>();
  for (const [key, value] of Object.entries(globals)) {
    savedGlobals.set(key, (globalThis as Record<string, unknown>)[key]);
    (globalThis as Record<string, unknown>)[key] = value;
  }

  if (opts.locale) dom.localStorage.setItem(LOCALE_STORAGE_KEY, opts.locale);
  if (opts.workspace) dom.localStorage.setItem(WORKSPACE_STORAGE_KEY, JSON.stringify(opts.workspace));
  if (opts.defaultRealm) dom.localStorage.setItem(DEFAULT_REALM_STORAGE_KEY, opts.defaultRealm);
  if (opts.realmLeagues) dom.localStorage.setItem(REALM_LEAGUES_STORAGE_KEY, JSON.stringify(opts.realmLeagues));

  const adapter: EngineAdapter = {
    health: async () => ({ status: "ok" }),
    eval: async () => emptyReport(),
    evalBatch: async (variants, metricIds) => ({
      metric_ids: metricIds,
      complete: variants.map(() => true),
      values: variants.flatMap((_, idx) => metricIds.map(() => 1000 + idx * 100)),
    }),
    decodeItemText: async (text) =>
      text
        .split("\n")
        .filter(Boolean)
        .map(() => ({
          status: "resolved" as const,
          slots: [{ stat_id: "base_maximum_life", value: 50, is_local: false }],
          stat_ids: ["base_maximum_life"],
          template: "+# to maximum Life",
          any_local: false,
        })),
    ...opts.adapter,
  };

  let latestBuild!: ReturnType<typeof useBuild>;
  let latestI18n!: ReturnType<typeof useI18n>;
  function Harness() {
    latestBuild = useBuild();
    latestI18n = useI18n();
    return h("div", null, renderChild());
  }

  const container = dom.document.createElement("div");
  dom.document.body.appendChild(container);
  const root = createRoot(container as unknown as Element);

  await act(async () => {
    root.render(
      h(
        I18nProvider,
        null,
        h(ThemeProvider, null, h(BuildProvider, { adapterOverride: adapter }, h(Harness))),
      ),
    );
  });

  return {
    dom,
    container: container as unknown as HTMLElement,
    state: () => latestBuild,
    i18n: () => latestI18n,
    async unmount() {
      await act(async () => {
        root.unmount();
      });
      await dom.happyDOM.close();
      for (const [key, value] of savedGlobals) {
        if (value === undefined) delete (globalThis as Record<string, unknown>)[key];
        else (globalThis as Record<string, unknown>)[key] = value;
      }
    },
  };
}

describe("realm switching, TradeWorkbench cancellation, Settings, and Candidates integration", () => {
  test("switches between WeGame and international stages during pending search, ignores late responses, and persists manual overrides", async () => {
    const cnStage = {
      ...createBlankStage(createBlankBuild("Warrior"), "WeGame Stage"),
      sourceRealm: "cn" as const,
      verifiedLeague: "Dawn CN",
    };
    const intlStage = {
      ...createBlankStage(createBlankBuild("Ranger"), "Intl Stage"),
      sourceRealm: "intl" as const,
      verifiedLeague: "Dawn Intl",
    };
    const cnBuild = createSavedBuild(cnStage, "CN Build");
    const intlBuild = createSavedBuild(intlStage, "Intl Build");
    const workspace: WorkspaceState = {
      activeId: cnBuild.id,
      builds: [cnBuild, intlBuild],
    };

    const pendingRequests: Array<{
      url: string;
      body?: string;
      signal: AbortSignal;
      resolve: (res: Response) => void;
    }> = [];
    const env = await mountWorkbench(
      () => h(TradeWorkbench, { slot: "ring1", onEquip: () => {} }),
      {
        locale: "zh-CN",
        workspace,
        fetchOverride: (input, init) => {
          const { promise, resolve } = Promise.withResolvers<Response>();
          pendingRequests.push({
            url: String(input),
            body: typeof init?.body === "string" ? init.body : undefined,
            signal: init!.signal!,
            resolve,
          });
          return promise;
        },
      },
    );

    try {
      // Initial WeGame stage resolves to cn with verified league "Dawn CN".
      expect(env.state().activeMarket).toEqual({
        realm: "cn",
        league: "Dawn CN",
        reason: "character",
        sourceRealm: "cn",
        isOverride: false,
      });
      const leagueInput = () =>
        env.container.querySelector('input[placeholder="赛季名称"]') as HTMLInputElement;
      const priceInput = () =>
        env.container.querySelector('input[placeholder="最高价格"]') as HTMLInputElement;
      expect(leagueInput().value).toBe("Dawn CN");

      // Set a portable filter (max price = 2) and start a search on CN.
      await act(async () => {
        const setter = Object.getOwnPropertyDescriptor(
          env.dom.HTMLInputElement.prototype,
          "value",
        )!.set!;
        setter.call(priceInput(), "2");
        priceInput().dispatchEvent(new env.dom.Event("input", { bubbles: true }) as unknown as Event);
      });
      const searchBtn = () =>
        [...env.container.querySelectorAll("button")].find((b) =>
          b.textContent?.includes("搜索前 10 件"),
        ) as HTMLButtonElement;
      await act(async () => {
        searchBtn().click();
      });
      expect(pendingRequests).toHaveLength(1);
      expect(JSON.parse(pendingRequests[0]!.body!).realm).toBe("cn");
      expect(JSON.parse(pendingRequests[0]!.body!).league).toBe("Dawn CN");
      expect(pendingRequests[0]!.signal.aborted).toBe(false);

      // Switch to international build while CN search is pending.
      await act(async () => {
        env.state().selectBuild(intlBuild.id);
      });
      expect(pendingRequests[0]!.signal.aborted).toBe(true);
      expect(env.state().activeMarket).toEqual({
        realm: "intl",
        league: "Dawn Intl",
        reason: "character",
        sourceRealm: "intl",
        isOverride: false,
      });
      expect(leagueInput().value).toBe("Dawn Intl");
      // Portable max-price filter is preserved across stage/realm switches.
      expect(priceInput().value).toBe("2");

      // Late CN response resolves after switch — must be discarded completely (no stale link/listings).
      await act(async () => {
        pendingRequests[0]!.resolve(
          Response.json({
            url: "https://poe.game.qq.com/trade2/search/poe2/Dawn%20CN/late",
            result: [],
          }),
        );
      });
      expect(env.container.querySelector("a[href]")).toBeNull();

      // Switch back to CN build and pin manual override to intl, then return to Auto.
      await act(async () => {
        env.state().selectBuild(cnBuild.id);
      });
      expect(env.state().activeMarket.realm).toBe("cn");
      expect(leagueInput().value).toBe("Dawn CN");

      await act(async () => {
        env.state().setMarketOverride("intl");
      });
      expect(env.state().activeMarket).toEqual({
        realm: "intl",
        league: "",
        reason: "override",
        sourceRealm: "cn",
        isOverride: true,
      });
      // CN verified league must NOT bleed into overridden intl market.
      expect(leagueInput().value).toBe("");

      // Workspace storage persists both sourceRealm and marketOverride.
      const saved = JSON.parse(env.dom.localStorage.getItem(WORKSPACE_STORAGE_KEY)!) as WorkspaceState;
      const savedCnStage = saved.builds.find((b) => b.id === cnBuild.id)!.stages[0]!;
      expect(savedCnStage.sourceRealm).toBe("cn");
      expect(savedCnStage.marketOverride).toBe("intl");

      // Returning to Auto restores character sourceRealm ("cn") and its verified league.
      await act(async () => {
        env.state().setMarketOverride(undefined);
      });
      expect(env.state().activeMarket).toEqual({
        realm: "cn",
        league: "Dawn CN",
        reason: "character",
        sourceRealm: "cn",
        isOverride: false,
      });
    } finally {
      await env.unmount();
    }
  });

  test("stops requests on HTTP 429 without redirecting across realms while keeping paste comparison available", async () => {
    const fetchCalls: string[] = [];
    const env = await mountWorkbench(
      () => h(TradeWorkbench, { slot: "ring1", onEquip: () => {} }),
      {
        locale: "en",
        realmLeagues: { intl: "Standard" },
        fetchOverride: async (input, init) => {
          fetchCalls.push(`${String(input)}:${String(init?.body ?? "")}`);
          return Response.json(
            { error_code: "trade_429" },
            { status: 429, headers: { "retry-after": "30" } },
          );
        },
      },
    );

    try {
      expect(env.state().activeMarket.realm).toBe("intl");
      const searchBtn = [...env.container.querySelectorAll("button")].find((b) =>
        b.textContent?.includes("Search up to 10 listings"),
      ) as HTMLButtonElement;
      await act(async () => {
        searchBtn.click();
      });

      // Exactly one request to intl; never redirected to cn.
      expect(fetchCalls).toHaveLength(1);
      expect(fetchCalls[0]).toContain('"realm":"intl"');
      expect(env.state().activeMarket.realm).toBe("intl");
      expect(env.container.textContent).toContain("Trade rate limit reached");

      // Paste comparison box remains enabled and usable while live search is blocked.
      const textarea = env.container.querySelector("textarea") as HTMLTextAreaElement;
      expect(textarea.disabled).toBe(false);
    } finally {
      await env.unmount();
    }
  });

  test("cancels pending fetch and clears stale link when league changes while preserving filters", async () => {
    const pendingRequests: Array<{ signal: AbortSignal; resolve: (res: Response) => void }> = [];
    const env = await mountWorkbench(
      () => h(TradeWorkbench, { slot: "ring1", onEquip: () => {} }),
      {
        locale: "en",
        realmLeagues: { intl: "Dawn" },
        fetchOverride: (_input, init) => {
          const { promise, resolve } = Promise.withResolvers<Response>();
          pendingRequests.push({ signal: init!.signal!, resolve });
          return promise;
        },
      },
    );

    try {
      const leagueInput = () =>
        env.container.querySelector('input[placeholder="League name"]') as HTMLInputElement;
      const priceInput = () =>
        env.container.querySelector('input[placeholder="Max price"]') as HTMLInputElement;
      const setVal = (el: HTMLInputElement, value: string) => {
        Object.getOwnPropertyDescriptor(env.dom.HTMLInputElement.prototype, "value")!.set!.call(el, value);
        el.dispatchEvent(new env.dom.Event("input", { bubbles: true }) as unknown as Event);
      };

      await act(async () => setVal(priceInput(), "3"));
      const searchBtn = [...env.container.querySelectorAll("button")].find((b) =>
        b.textContent?.includes("Search up to 10 listings"),
      ) as HTMLButtonElement;
      await act(async () => searchBtn.click());
      expect(pendingRequests).toHaveLength(1);

      // Edit league while request is in flight: aborts pending search and preserves price filter.
      await act(async () => setVal(leagueInput(), "Standard"));
      expect(pendingRequests[0]!.signal.aborted).toBe(true);
      expect(priceInput().value).toBe("3");

      // Late response from old league is discarded.
      await act(async () => {
        pendingRequests[0]!.resolve(
          Response.json({
            url: "https://www.pathofexile.com/trade2/search/poe2/Dawn/stale",
            result: [],
          }),
        );
      });
      expect(env.container.querySelector("a[href]")).toBeNull();
    } finally {
      await env.unmount();
    }
  });

  test("ThemeSettingsPanel configures UI language and global default realm without overriding verified characters", async () => {
    const env = await mountWorkbench(
      () => h("div", null, h(Dialog, { open: true }, h(ThemeSettingsPanel)), h(RealmSelector)),
      { locale: "en", workspace: createBlankWorkspace("Stage 1") },
    );

    try {
      expect(env.container.textContent).toContain("Language & Realm");
      expect(env.container.textContent).toContain("Current language defaults to International");
      expect(env.state().activeMarket).toEqual({
        realm: "intl",
        league: "",
        reason: "locale",
        sourceRealm: undefined,
        isOverride: false,
      });

      // Switch UI language to zh-CN: untagged stage with defaultRealm="auto" follows locale registry -> cn.
      await act(async () => {
        env.i18n().setLocale("zh-CN");
      });
      expect(env.state().activeMarket).toEqual({
        realm: "cn",
        league: "",
        reason: "locale",
        sourceRealm: undefined,
        isOverride: false,
      });
      expect(env.container.textContent).toContain("当前界面语言默认对应国服");

      // Switch UI language to zh-TW: follows locale registry -> intl.
      await act(async () => {
        env.i18n().setLocale("zh-TW");
      });
      expect(env.state().activeMarket.realm).toBe("intl");
      expect(env.state().activeMarket.reason).toBe("locale");

      // Set explicit global default realm to "cn": stays "cn" even when UI is English.
      await act(async () => {
        env.state().setDefaultRealm("cn");
        env.i18n().setLocale("en");
      });
      expect(env.state().activeMarket).toEqual({
        realm: "cn",
        league: "",
        reason: "setting",
        sourceRealm: undefined,
        isOverride: false,
      });
      expect(env.dom.localStorage.getItem(DEFAULT_REALM_STORAGE_KEY)).toBe("cn");

      // Settings categories switch cleanly between General, Appearance, CLI / Agent, and Developer.
      const tabs = Array.from(env.container.querySelectorAll<HTMLButtonElement>('[role="tab"]'));
      expect(tabs.map((el) => el.textContent?.trim())).toEqual(["General", "Appearance", "CLI / Agent", "Developer"]);
      expect(env.container.textContent).not.toContain("Theme Preset");

      await act(async () => {
        tabs[1].click();
      });
      expect(env.container.textContent).toContain("Theme Preset");
      expect(env.container.textContent).toContain("Reset appearance");

      await act(async () => {
        tabs[2].click();
      });
      expect(env.container.textContent).toContain("Install PoBR CLI");

      await act(async () => {
        tabs[3].click();
      });
      expect(env.container.textContent).toContain("Developer mode");
      expect(env.container.textContent).not.toContain("Optional Remote API Endpoint");

      await act(async () => {
        env.state().setDeveloperMode(true);
      });
      expect(env.container.textContent).toContain("Optional Remote API Endpoint");
    } finally {
      await env.unmount();
    }
  });

  test("Candidates passes UI locale instead of hardcoded zh-CN and keeps canonical decoded stats invariant", async () => {
    const { parseRawItemText } = await import("./pobXmlMeta");
    const twItem = parseRawItemText(
      "tw_helm",
      "Rarity: RARE\nFlame Crown\nHelmet\nBase Type Id: Helmet\nImplicits: 0\n+45 最大生命",
    );
    const enItem = parseRawItemText(
      "en_helm",
      "Rarity: RARE\nFlame Crown\nHelmet\nBase Type Id: Helmet\nImplicits: 0\n+45 to maximum Life",
    );
    const decodeCalls: Array<{ text: string; locale: Locale }> = [];
    const env = await mountWorkbench(
      () =>
        h(Candidates, {
          slot: "helmet",
          entries: [{ item: twItem }, { item: enItem }],
          onEquip: () => {},
        }),
      {
        locale: "zh-TW",
        withCatalog: true,
        adapter: {
          decodeItemText: async (text, locale) => {
            decodeCalls.push({ text, locale });
            return text
              .split("\n")
              .filter(Boolean)
              .map(() => ({
                status: "resolved" as const,
                slots: [{ stat_id: "base_maximum_life", value: 45, is_local: false }],
                stat_ids: ["base_maximum_life"],
                template: "+# to maximum Life",
                any_local: false,
              }));
          },
        },
      },
    );

    try {
      // Wait for async catalog + Candidates comparison effect to settle.
      await act(async () => {
        await new Promise((r) => setTimeout(r, 20));
      });
      // Traditional Chinese candidate decoded with active zh-TW locale (not hardcoded zh-CN),
      // while English candidate always decodes with "en".
      expect(decodeCalls.some((c) => c.text.includes("最大生命") && c.locale === "zh-TW")).toBe(true);
      expect(decodeCalls.some((c) => c.text.includes("maximum Life") && c.locale === "en")).toBe(true);

      // Switching UI language to zh-CN and pinning realm to cn still decodes English item as "en".
      decodeCalls.length = 0;
      await act(async () => {
        env.i18n().setLocale("zh-CN");
        env.state().setMarketOverride("cn");
      });
      await act(async () => {
        await new Promise((r) => setTimeout(r, 20));
      });
      expect(decodeCalls.some((c) => c.text.includes("maximum Life") && c.locale === "en")).toBe(true);
    } finally {
      await env.unmount();
    }
  });
});
