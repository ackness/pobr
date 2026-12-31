import { describe, expect, test } from "bun:test";
import {
  buildHash,
  metricCalcTarget,
  parseHash,
  slotKindToPaperSlot,
  sourceToRoute,
  targetRefToRoute,
} from "./routes";

describe("typed workbench routes", () => {
  test("parses valid deep-link hashes and strips invalid parameters", () => {
    expect(parseHash("#/items?slot=ring2&tab=edit&node=123")).toEqual({
      route: "items",
      params: { slot: "ring2", tab: "edit" },
    });
    expect(parseHash("#/items?slot=not_a_slot&tab=bogus")).toEqual({
      route: "items",
      params: {},
    });
    expect(parseHash("#/tree?socket=4567&node=-5")).toEqual({
      route: "tree",
      params: { socket: 4567 },
    });
    expect(parseHash("#/calcs?tab=coverage&filter=combat&q=arc")).toEqual({
      route: "calcs",
      params: { tab: "coverage", filter: "combat", q: "arc" },
    });
    expect(parseHash("#/calcs?tab=scaling&q=life")).toEqual({
      route: "calcs",
      params: { tab: "scaling", q: "life" },
    });
    expect(parseHash("#/compare?target=bd_1:stg_2")).toEqual({
      route: "compare",
      params: { target: "bd_1:stg_2" },
    });
    expect(parseHash("#/config?field=enemy_level")).toEqual({
      route: "config",
      params: { field: "enemy_level" },
    });
    expect(parseHash("#/notes?slot=weapon1")).toEqual({
      route: "notes",
      params: {},
    });
    expect(parseHash("#/trade?slot=ring1&returnRoute=items&tab=search")).toEqual({
      route: "trade",
      params: { slot: "ring1", returnRoute: "items", tab: "search" },
    });
    expect(parseHash("#/trade?socket=4567&returnRoute=tree")).toEqual({
      route: "trade",
      params: { socket: 4567, returnRoute: "tree" },
    });
    expect(parseHash("#/trade?slot=bogus&socket=-3&returnRoute=trade&tab=nope")).toEqual({
      route: "trade",
      params: {},
    });
    expect(parseHash("#/trade?returnRoute=bogus&tab=saved")).toEqual({
      route: "trade",
      params: { tab: "saved" },
    });
    expect(parseHash("#/unknown?foo=bar")).toEqual({
      route: "overview",
      params: {},
    });
  });

  test("round-trips buildHash and parseHash cleanly", () => {
    const hash = buildHash("skills", { group: "grp_1", gem: "ArcPlayer" });
    expect(hash).toBe("#/skills?group=grp_1&gem=ArcPlayer");
    expect(parseHash(hash)).toEqual({
      route: "skills",
      params: { group: "grp_1", gem: "ArcPlayer" },
    });
    expect(buildHash("overview", { slot: "weapon1" })).toBe("#/overview");
    expect(buildHash("notes", { slot: "weapon1" })).toBe("#/notes");
    expect(parseHash(buildHash("notes"))).toEqual({ route: "notes", params: {} });
    const tradeHash = buildHash("trade", { slot: "ring2", returnRoute: "items" });
    expect(tradeHash).toBe("#/trade?slot=ring2&returnRoute=items");
    expect(parseHash(tradeHash)).toEqual({
      route: "trade",
      params: { slot: "ring2", returnRoute: "items" },
    });
    expect(buildHash("trade", { socket: 9001, returnRoute: "tree" })).toBe(
      "#/trade?socket=9001&returnRoute=tree",
    );
    expect(buildHash("trade", { returnRoute: "trade" })).toBe("#/trade");
    const scalingHash = buildHash("calcs", { tab: "scaling" });
    expect(scalingHash).toBe("#/calcs?tab=scaling");
    expect(parseHash(scalingHash)).toEqual({
      route: "calcs",
      params: { tab: "scaling" },
    });
  });

  test("maps headline and detailed metrics to navigable Calculations targets", () => {
    expect(metricCalcTarget("combined_dps", "rail")).toEqual({
      route: "calcs",
      params: { tab: "attribution" },
    });
    expect(metricCalcTarget("ehp", "rail")).toEqual({
      route: "calcs",
      params: { tab: "attribution" },
    });
    expect(metricCalcTarget("max_life", "rail")).toEqual({
      route: "calcs",
      params: { tab: "attribution", q: "life" },
    });
    expect(metricCalcTarget("fire_res", "rail")).toEqual({
      route: "calcs",
      params: { tab: "attribution", q: "resist" },
    });
    expect(metricCalcTarget("worst_max_hit", "rail")).toEqual({
      route: "calcs",
      params: { tab: "metrics", q: "max_hit" },
    });
    expect(metricCalcTarget("worst_max_hit", "metrics")).toEqual({
      route: "calcs",
      params: { tab: "attribution" },
    });
    expect(metricCalcTarget("ignite_dps", "rail")).toEqual({
      route: "calcs",
      params: { tab: "attribution", q: "ignite" },
    });
    expect(metricCalcTarget("flask_recovery_mult", "rail")).toEqual({
      route: "calcs",
      params: { tab: "metrics", q: "flask_recovery_mult" },
    });
  });

  test("maps inspectSources entries and Rust TargetRefs to validated routes", () => {
    expect(sourceToRoute({ category: "gear", id: "ring2" })).toEqual({
      route: "items",
      params: { slot: "ring2", tab: "details" },
    });
    expect(sourceToRoute({ category: "jewels", id: "512" })).toEqual({
      route: "tree",
      params: { socket: 512 },
    });
    expect(sourceToRoute({ category: "tree", id: "tree" }, "passive:999")).toEqual({
      route: "tree",
      params: { node: 999 },
    });
    expect(sourceToRoute({ category: "supports", id: "SupportChainPlayer" })).toEqual({
      route: "skills",
      params: { gem: "SupportChainPlayer" },
    });
    expect(slotKindToPaperSlot("weapon_off")).toBe("weapon2");

    expect(targetRefToRoute({ kind: "slot", slot: "jewellery" })).toEqual({
      route: "items",
      params: { slot: "amulet", tab: "details" },
    });
    expect(targetRefToRoute({ kind: "slot", slot: "ring2" })).toEqual({
      route: "items",
      params: { slot: "ring2", tab: "details" },
    });
    expect(targetRefToRoute({ kind: "slot", slot: "Weapon 1" })).toEqual({
      route: "items",
      params: { slot: "weapon1", tab: "details" },
    });
    expect(targetRefToRoute({ kind: "slot", slot: "Body Armour" })).toEqual({
      route: "items",
      params: { slot: "bodyarmour", tab: "details" },
    });
    expect(targetRefToRoute({ kind: "slot", slot: "Jewel 512" })).toEqual({
      route: "tree",
      params: { socket: 512 },
    });
    expect(targetRefToRoute({ kind: "passive", graph_id: 42 })).toEqual({
      route: "tree",
      params: { node: 42 },
    });
    expect(targetRefToRoute({ kind: "jewel_socket", graph_id: 88 })).toEqual({
      route: "tree",
      params: { socket: 88 },
    });
    expect(targetRefToRoute({ kind: "skill", skill_id: "ArcPlayer", group_id: "g1" })).toEqual({
      route: "skills",
      params: { group: "g1", gem: "ArcPlayer" },
    });
    expect(targetRefToRoute({ kind: "scenario_field", field: "enemy_level" })).toEqual({
      route: "config",
      params: { field: "enemy_level" },
    });
    expect(targetRefToRoute({ kind: "coverage", category: "combat" })).toEqual({
      route: "calcs",
      params: { tab: "coverage", filter: "combat" },
    });
    expect(targetRefToRoute({ kind: "coverage", category: "missing_scenario_input" })).toEqual({
      route: "calcs",
      params: { tab: "coverage", filter: "input" },
    });
    expect(targetRefToRoute({ kind: "coverage", category: "in_game_random_effect" })).toEqual({
      route: "calcs",
      params: { tab: "coverage", filter: "live" },
    });
  });
});
