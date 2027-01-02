import { describe, expect, test } from "bun:test";
import { METRIC_IDS } from "../../../web/src/engine/types.ts";
import { syncMetricIds } from "../../../scripts/sync-metric-ids.ts";
import { createWasmClient, scenarioRequirements, type PobrWasmBindings } from "./index";

function createFakeBindings(): { bindings: PobrWasmBindings; calls: string[] } {
  const calls: string[] = [];
  const bindings: PobrWasmBindings = {
    loadPack: (bytes) => {
      calls.push(`loadPack:${bytes.byteLength}`);
      return JSON.stringify({ schema_version: 2, patch: "0.4.0" });
    },
    loadLocalePack: (bytes) => {
      calls.push(`loadLocalePack:${bytes.byteLength}`);
      return JSON.stringify({ locale: "zh-CN", patch: "0.4.0" });
    },
    openSession: (buildJson) => {
      calls.push(`openSession:${buildJson}`);
      return 7;
    },
    applyPatch: (id, patchJson) => {
      calls.push(`applyPatch:${id}:${patchJson}`);
    },
    evalSession: (id, metricsJson) => {
      calls.push(`evalSession:${id}:${metricsJson}`);
      return JSON.stringify({
        complete: true,
        metrics: { combined_dps: 123.4 },
        coverage_gate: { unsupported: [] },
      });
    },
    evalBatch: (id, patchesJson, metricsJson) => {
      calls.push(`evalBatch:${id}:${patchesJson}:${metricsJson}`);
      return JSON.stringify({
        metric_ids: ["combined_dps"],
        values: [150],
        complete: [true],
        unsupported_counts: [0],
        added_unsupported_counts: [0],
      });
    },
    whatIf: (id, patchesJson, metricsJson) => {
      calls.push(`whatIf:${id}:${patchesJson}:${metricsJson}`);
      return JSON.stringify({
        complete: true,
        deltas: [{ metric: "combined_dps", before: 100, after: 150, delta: 50, pct_change: 50 }],
      });
    },
    inspectSession: (id, metaJson, locale) => {
      calls.push(`inspectSession:${id}:${metaJson}:${locale}`);
      return JSON.stringify({
        complete: true,
        character: { class_name: "Witch", level: 20, active_weapon_set: 1, meta_present: false },
        skills: { main_skill_quality: 0, linked_supports: [], active_buffs: [] },
        gear: [],
        passives: { total_allocated: 0, ascendancy_allocated: 0, jewel_sockets: [], keystones: [], notables: [] },
        metrics: { combined_dps: 123.4 },
        coverage: { modeled_slots: 0, no_combat_slots: 0, unsupported_count: 0, ambiguous_count: 0, missing_scenario_inputs: [], by_category: {} },
        coverage_gate: { modeled_slots: 0, no_combat_slots: 0, unsupported: [], ambiguous: [] },
      });
    },
    diagnoseSession: (id, metaJson, locale, deep) => {
      calls.push(`diagnoseSession:${id}:${metaJson}:${locale}:${deep}`);
      return JSON.stringify({
        complete: true,
        primary_damage_metric: "combined_dps",
        findings: [],
        coverage_gate: { modeled_slots: 0, no_combat_slots: 0, unsupported: [], ambiguous: [] },
      });
    },
    diffSessions: (baseId, targetId, metricsJson) => {
      calls.push(`diffSessions:${baseId}:${targetId}:${metricsJson}`);
      return JSON.stringify({
        base_complete: true,
        target_complete: true,
        base_unsupported_count: 0,
        target_unsupported_count: 0,
        deltas: [],
        passives_added: [],
        passives_removed: [],
        bases_added: [],
        bases_removed: [],
        supports_added: [],
        supports_removed: [],
        buffs_added: [],
        buffs_removed: [],
      });
    },
    applyPatches: (id, patchesJson, metricsJson) => {
      calls.push(`applyPatches:${id}:${patchesJson}:${metricsJson}`);
      return JSON.stringify({
        complete: true,
        what_if: { complete: true, deltas: [], coverage_gate: { modeled_slots: 0, no_combat_slots: 0, unsupported: [], ambiguous: [] } },
        build: { level: 20 },
      });
    },
    searchCatalog: (kindJson, queryJson, locale) => {
      calls.push(`searchCatalog:${kindJson}:${queryJson}:${locale}`);
      return JSON.stringify({ kind: "skills", total: 1, items: [{ id: "ArcPlayer", name: "Arc", kind: "skills", detail: { kind: "skill" } }] });
    },
    skillDetail: (effectId, setIndex, levelsJson, locale) => {
      calls.push(`skillDetail:${effectId}:${setIndex}:${levelsJson}:${locale}`);
      return JSON.stringify({
        effect_id: effectId,
        set_index: setIndex,
        available_sets: [0],
        name: "Arc",
        is_support: false,
        support_colour: 3,
        levels: [{ level: 20, base_mana_cost: 81, cost_multiplier: 100, reservation_multiplier: 100, spirit_reservation: 0, cast_time_ms: 1100, attack_time_ms: 0, attack_speed_multiplier_pct: 100, cooldown_ms: 0, stored_uses: 0 }],
      });
    },
    planSupports: (id, c, m, k) => {
      calls.push(`planSupports:${id}:${c}:${m}:${k}`);
      return JSON.stringify({
        metric: "combined_dps",
        baseline: 100,
        baseline_complete: true,
        ranked: [],
        incomplete: [],
      });
    },
    planTree: (id, request) => {
      calls.push(`planTree:${id}:${request}`);
      return JSON.stringify({ mode: "paths", paths: { 12: [10, 12] }, bridges: [10] });
    },
    planPassives: (id, c, m, k) => {
      calls.push(`planPassives:${id}:${c}:${m}:${k}`);
      return JSON.stringify({
        metric: "combined_dps",
        baseline: 100,
        baseline_complete: true,
        ranked: [{ id: "102", before: 100, after: 130, delta: 30, pct_change: 30, complete: true, unsupported_count: 0 }],
        incomplete: [],
      });
    },
    planBaseItems: (id, slot, c, m, k) => {
      calls.push(`planBaseItems:${id}:${slot}:${c}:${m}:${k}`);
      return JSON.stringify({
        metric: "combined_dps",
        baseline: 100,
        baseline_complete: true,
        ranked: [{ id: "base_sword_t2", before: 100, after: 200, delta: 100, pct_change: 100, complete: true, unsupported_count: 0 }],
        incomplete: [],
      });
    },
    decodeItemText: (text, locale, slot) => {
      calls.push(`decodeItemText:${text}:${locale}:${slot}`);
      return JSON.stringify({ ok: true });
    },
    decodeBuildCode: (code) => {
      calls.push(`decodeBuildCode:${code}`);
      return JSON.stringify({ ok: true });
    },
    exportBuildCode: (doc) => "code:" + doc,
    exportPlannerFile: (doc) => JSON.stringify({ json: doc, warnings: [] }),
    importPlannerFile: (json) => json,
    importWeGameJson: (json) => json,
    importBuildCode: (code) => {
      calls.push(`importBuildCode:${code}`);
      return JSON.stringify({
        build: { level: 89 },
        meta: { name: "", notes: "", mainSocketGroup: 1, activeWeaponSet: 2, skillGroups: [], hasNativeInputs: false, weaponSetNodes: [[], [], []] },
        summary: {
          level: 89,
          class_name: "Warrior",
          ascendancy_name: "Smith of Kitava",
          main_skill: "Infernal Step",
          passive_count: 142,
          equipped_bases_count: 10,
          decoded_item_packets: 10,
          unmatched_item_lines: 12,
        },
      });
    },
    closeSession: (id) => {
      calls.push(`closeSession:${id}`);
      return true;
    },
  };
  return { bindings, calls };
}

describe("@pobr/sdk", () => {
  test("SDK and standalone web metric types match core", () => {
    expect([...METRIC_IDS].sort()).toEqual(syncMetricIds().sort());
  });

  test("forwards pack, session, planner, and close calls cleanly", () => {
    const { bindings, calls } = createFakeBindings();
    const client = createWasmClient(bindings);

    expect(client.loadPack(new Uint8Array([1, 2, 3]))).toEqual({
      schema_version: 2,
      patch: "0.4.0",
    });
    expect(client.loadLocalePack(new Uint8Array([4, 5]))).toEqual({
      locale: "zh-CN",
      patch: "0.4.0",
    });

    const session = client.openSession({ skill_id: "ice_strike" });
    expect(session.id).toBe(7);
    expect(session.eval(["combined_dps"]).metrics.combined_dps).toBe(123.4);
    const request = { mode: "paths" as const, scope: { class_starts: [1], start_node: 1 } };
    expect(session.planTree(request)).toEqual({ mode: "paths", paths: { 12: [10, 12] }, bridges: [10] });
    expect(calls.at(-1)).toBe(`planTree:7:${JSON.stringify(request)}`);
    expect(session.planPassives([101, 102], "combined_dps", 5).ranked[0]?.id).toBe("102");
    expect(
      session.planBaseItems("weapon_main", ["base_sword_t2"], "combined_dps", 5).ranked[0]?.id,
    ).toBe("base_sword_t2");
    const imported = client.importBuildCode("eJxtest");
    expect(client.exportBuildCode(imported)).toBe("code:" + JSON.stringify(imported));
    expect(client.exportPlannerFile(imported)).toEqual({ json: JSON.stringify(imported), warnings: [] });
    expect(imported.summary.class_name).toBe("Warrior");
    expect(imported.summary.main_skill).toBe("Infernal Step");
    expect(imported.meta.activeWeaponSet).toBe(2);
    for (const load of ["importPlannerFile", "importWeGameJson"] as const) {
      expect(client[load](JSON.stringify(imported))).toEqual(imported);
    }
    expect(session.evalBatch([[]], ["combined_dps"]).added_unsupported_counts).toEqual([0]);
    expect(session.inspect(undefined, "en").character.class_name).toBe("Witch");
    expect(session.diagnose(undefined, "en", false).primary_damage_metric).toBe("combined_dps");
    expect(client.searchCatalog("skills", { query: "arc" }, "en").total).toBe(1);
    expect(client.skillDetail("ArcPlayer", 0, [20], "en").levels[0]?.base_mana_cost).toBe(81);
    expect(session.close()).toBe(true);
    expect(calls.length).toBe(14);
  });
});

test("scenario requirements group sources and list only explicitly unavailable metrics", () => {
  const source = { instance_id: "one", stat_id: "stat", value: 1, reason: "missing_scenario_input:trigger_rate" };
  const second = { ...source, instance_id: "two" };
  const shot = { ...source, reason: "missing_scenario_input:projectile" };
  expect(scenarioRequirements({
    coverage_gate: {
      unsupported: [source, { ...source, reason: "invalid_gem" }, second, shot],
      modeled_slots: 0, no_combat_slots: 0, ambiguous: [],
    },
    unavailable_metrics: { combined_dps: source.reason, minion_dps: "unresolved_minion" },
  })).toEqual([
    { field: "trigger_rate", sources: [source, second], blocked: ["combined_dps"] },
    { field: "projectile", sources: [shot], blocked: [] },
  ]);
});
