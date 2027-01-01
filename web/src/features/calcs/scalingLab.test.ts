import { describe, expect, mock, test } from "bun:test";
import { createBlankBuild } from "../../engine/presets";
import type { BatchEvalResult, BuildSpec, EvalReport, MetricId, SimulationPatch } from "../../engine/types";
import {
  applyProbeToSpec,
  availableScalingSortMetrics,
  buildScalingProbes,
  inspectSustainedDps,
  unavailableBadgeKey,
  runScalingLab,
  sortScalingRows,
  VERIFIED_PROBE_STATS,
} from "./scalingLab";

function makeReport(overrides: Partial<EvalReport> = {}): EvalReport {
  return {
    complete: true,
    metrics: {
      combined_dps: 10_000,
      hit_dps: 10_000,
      main_hand_avg_hit: 5_000,
      combined_aps: 2,
      crit_chance: 0.4,
      ignite_dps: 1_500,
      ehp: 40_000,
      max_life: 2_500,
      max_es: 500,
      worst_max_hit: 8_000,
      armour: 4_000,
      evasion: 3_000,
      fire_res: 75,
      cold_res: 75,
      lightning_res: 75,
    },
    coverage_gate: {
      modeled_slots: 12,
      no_combat_slots: 0,
      unsupported: [],
      ambiguous: [],
    },
    active_skill_stats: {},
    trigger_rates: {},
    ...overrides,
  };
}

function makeActiveBuild(overrides: Partial<BuildSpec> = {}): BuildSpec {
  return {
    ...createBlankBuild("Witch"),
    level: 85,
    skill_level: ["ArcPlayer", 20],
    skill_quality: 10,
    skill_set_index: 1,
    linked_supports: ["SupportControlledDestructionPlayer", "SupportLightningPenetrationPlayer"],
    linked_support_levels: [["SupportControlledDestructionPlayer", 2]],
    ...overrides,
  };
}

describe("scalingLab probe construction", () => {
  test("constructs skill, attribute, offence, and defence probes with verified canonical stat_ids", () => {
    const build = makeActiveBuild();
    const report = makeReport({ linked_supports: build.linked_supports });
    const probes = buildScalingProbes(build, report);

    const ids = probes.map((p) => p.id);
    expect(ids).toContain("skill_level_plus_1");
    expect(ids).toContain("skill_level_plus_2");
    expect(ids).toContain("skill_quality_20");
    expect(ids).toContain("supports_level_plus_1");
    expect(ids).toContain("char_level_plus_1");

    const lv1 = probes.find((p) => p.id === "skill_level_plus_1")!;
    expect(lv1.patches).toEqual([
      expect.objectContaining({
        op: "set_skill_group",
        skill_level: ["ArcPlayer", 21],
        skill_quality: 10,
        skill_set_index: 1,
        edit_active_group: true,
      }),
    ]);

    const q20 = probes.find((p) => p.id === "skill_quality_20")!;
    expect(q20.patches[0]).toMatchObject({ op: "set_skill_group", skill_quality: 20 });

    const sups = probes.find((p) => p.id === "supports_level_plus_1")!;
    expect(sups.patches[0]).toMatchObject({
      op: "set_skill_group",
      linked_supports: ["SupportControlledDestructionPlayer", "SupportLightningPenetrationPlayer"],
      linked_support_levels: [
        ["SupportControlledDestructionPlayer", 3],
        ["SupportLightningPenetrationPlayer", 2],
      ],
    });

    const verifiedValues = new Set<string>(Object.values(VERIFIED_PROBE_STATS));
    const packetProbes = probes.filter((p) => p.patches[0]?.op === "add_packet");
    expect(packetProbes).toHaveLength(13);
    for (const probe of packetProbes) {
      const patch = probe.patches[0];
      expect(patch?.op).toBe("add_packet");
      if (patch?.op === "add_packet") {
        expect(patch.packet.domain).toEqual({ kind: "passive" });
        expect(patch.packet.slots).toHaveLength(1);
        expect(patch.packet.slots[0]!.is_local).toBe(false);
        expect(verifiedValues.has(patch.packet.slots[0]!.stat_id)).toBe(true);
      }
    }
  });

  test("omits inapplicable boundary probes cleanly", () => {
    const maxed = makeActiveBuild({
      level: 100,
      skill_level: ["ArcPlayer", 39],
      skill_quality: 20,
      linked_supports: [],
    });
    const probes = buildScalingProbes(maxed, makeReport({ linked_supports: [] }));
    const ids = probes.map((p) => p.id);
    expect(ids).toContain("skill_level_plus_1");
    expect(ids).not.toContain("skill_level_plus_2");
    expect(ids).not.toContain("skill_quality_20");
    expect(ids).not.toContain("supports_level_plus_1");
    expect(ids).not.toContain("char_level_plus_1");

    const noSkill = buildScalingProbes(createBlankBuild("Warrior"), makeReport());
    expect(noSkill.filter((p) => p.category === "skill")).toEqual([]);
  });

  test("preserves active_minion and linked_group_active_gems host level when incrementing active skill level", () => {
    const build = makeActiveBuild({
      skill_level: ["WolfPackPlayer", 18],
      skill_parent: "HostSkillPlayer",
      active_minion: ["Wolf", 18, 1],
      linked_group_active_gems: [
        ["HostSkillPlayer", 18, false],
        ["OtherSkillPlayer", 15, true],
      ],
    });
    const lv2 = buildScalingProbes(build, makeReport()).find((p) => p.id === "skill_level_plus_2")!;
    expect(lv2.patches[0]).toMatchObject({
      op: "set_skill_group",
      skill_level: ["WolfPackPlayer", 20],
      active_minion: ["Wolf", 20, 1],
      linked_group_active_gems: [
        ["HostSkillPlayer", 20, false],
        ["OtherSkillPlayer", 15, true],
      ],
    });
  });
});

describe("scalingLab batched evaluation, capped detection, and trade-offs", () => {
  test("executes all patch probes in ONE evalBatch call, detects capped stats and trade-offs, and never sums deltas", async () => {
    const build = makeActiveBuild();
    const baseline = makeReport({ linked_supports: build.linked_supports });
    const signal = new AbortController().signal;

    const evalBatch = mock(
      async (patches: SimulationPatch[][], metrics: MetricId[]): Promise<BatchEvalResult> => {
        // Reverse metric order to verify index alignment by metric_id.
        const reversed = [...metrics].reverse();
        const values: number[] = [];
        const complete: boolean[] = [];
        const addedUnsupported: number[] = [];

        patches.forEach((patchSet) => {
          const patch = patchSet[0]!;
          const rowVals = { ...baseline.metrics };
          let rowComplete = true;
          let added = 0;

          if (patch.op === "set_skill_group" && patch.skill_level[1] === 21) {
            rowVals.combined_dps = 11_200;
            rowVals.main_hand_avg_hit = 5_600;
            rowVals.ignite_dps = 1_680;
            // Simulate a trade-off (e.g. higher mana cost or condition flip dropping EHP).
            rowVals.ehp = 39_000;
          } else if (patch.op === "add_packet") {
            const statId = patch.packet.slots[0]!.stat_id;
            if (statId === VERIFIED_PROBE_STATS.damage_inc) {
              rowVals.combined_dps = 10_600;
              rowVals.main_hand_avg_hit = 5_300;
            } else if (statId === VERIFIED_PROBE_STATS.max_life) {
              rowVals.max_life = 2_600;
              rowVals.ehp = 41_600;
              rowVals.worst_max_hit = 8_320;
            } else if (statId === VERIFIED_PROBE_STATS.all_ele_res) {
              // Already at 75% cap: all resists and EHP remain identical.
              rowComplete = false;
              added = 1;
            } else if (statId === VERIFIED_PROBE_STATS.cast_speed) {
              // Unchanged on an attack skill -> noEffect, NOT capped.
            }
          }

          for (const m of reversed) values.push(rowVals[m] ?? 0);
          complete.push(rowComplete);
          addedUnsupported.push(added);
        });

        return {
          metric_ids: reversed,
          values,
          complete,
          unsupported_counts: addedUnsupported,
          added_unsupported_counts: addedUnsupported,
        };
      },
    );

    const evalSpec = mock(async (spec: BuildSpec): Promise<EvalReport> => {
      expect(spec.level).toBe(86);
      return makeReport({
        metrics: { ...baseline.metrics, max_life: 2_512, ehp: 40_200 },
      });
    });

    const result = await runScalingLab(build, baseline, evalBatch, evalSpec, signal);
    expect(result).not.toBeNull();
    expect(evalBatch).toHaveBeenCalledTimes(1);
    expect(evalSpec).toHaveBeenCalledTimes(1);
    expect(build.level).toBe(85);

    const lv1 = result!.rows.find((r) => r.probe.id === "skill_level_plus_1")!;
    expect(lv1.deltas.combined_dps?.delta).toBeCloseTo(1_200, 6);
    expect(lv1.deltas.combined_dps?.pctChange).toBeCloseTo(12, 6);
    expect(lv1.deltas.ignite_dps?.delta).toBeCloseTo(180, 6);
    expect(lv1.losses).toEqual([
      expect.objectContaining({ metric: "ehp", delta: -1_000 }),
    ]);
    expect(lv1.capped).toBe(false);

    const allRes = result!.rows.find((r) => r.probe.id === "all_ele_res_25")!;
    expect(allRes.capped).toBe(true);
    expect(allRes.complete).toBe(false);
    expect(allRes.addedUnsupported).toBe(1);
    expect(allRes.deltas.ehp?.delta).toBe(0);

    const castSpd = result!.rows.find((r) => r.probe.id === "cast_speed_15")!;
    expect(castSpd.capped).toBe(false);
    expect(castSpd.noEffect).toBe(true);

    const charLv = result!.rows.find((r) => r.probe.id === "char_level_plus_1")!;
    expect(charLv.deltas.max_life?.delta).toBe(12);

    const sorted = sortScalingRows(result!.rows, "combined_dps");
    expect(sorted[0]!.probe.id).toBe("skill_level_plus_1");
    expect(sorted[1]!.probe.id).toBe("damage_inc_30");
  });

  test("falls back to evalSpec when evalBatch returns null", async () => {
    const build = makeActiveBuild({ level: 100, skill_level: null, linked_supports: [] });
    const baseline = makeReport({ metrics: { max_life: 2_000, ehp: 30_000 } });
    const signal = new AbortController().signal;

    const evalBatch = mock(async () => null);
    const evalSpec = mock(async (spec: BuildSpec): Promise<EvalReport> => {
      const addedLife = (spec.packets ?? []).some((p) =>
        p.slots.some((s) => s.stat_id === VERIFIED_PROBE_STATS.max_life),
      );
      return makeReport({
        metrics: {
          max_life: addedLife ? 2_100 : 2_000,
          ehp: addedLife ? 31_500 : 30_000,
        },
      });
    });

    const result = await runScalingLab(build, baseline, evalBatch, evalSpec, signal);
    expect(result).not.toBeNull();
    expect(evalBatch).toHaveBeenCalledTimes(1);
    expect(evalSpec).toHaveBeenCalledTimes(13);

    const lifeRow = result!.rows.find((r) => r.probe.id === "max_life_100")!;
    expect(lifeRow.deltas.max_life?.delta).toBe(100);
    expect(lifeRow.deltas.ehp?.pctChange).toBeCloseTo(5, 6);
    expect(lifeRow.capped).toBe(false);
  });

  test("never fabricates deltas when baseline metrics or batch cells are unavailable, and honors AbortSignal", async () => {
    const build = makeActiveBuild({ level: 100, skill_level: null, linked_supports: [] });
    const baseline = makeReport({
      complete: false,
      metrics: { main_hand_avg_hit: 4_000, ehp: 20_000 },
      unavailable_metrics: { combined_dps: "missing_scenario_input:trigger_rate" },
      trigger_status: "missing",
    });

    const signal = new AbortController().signal;
    const evalBatch = mock(async (patches: SimulationPatch[][], metrics: MetricId[]) => {
      expect(metrics).not.toContain("combined_dps");
      expect(metrics).toContain("main_hand_avg_hit");
      return {
        metric_ids: metrics,
        values: patches.flatMap(() => metrics.map(() => 4_500)),
        unavailable_indices: [0], // first probe's first metric is unavailable
        complete: patches.map(() => true),
        unsupported_counts: patches.map(() => 0),
        added_unsupported_counts: patches.map(() => 0),
      };
    });

    const res = await runScalingLab(build, baseline, evalBatch, undefined, signal);
    expect(res).not.toBeNull();
    expect(res!.baselineComplete).toBe(false);
    expect(res!.rows[0]!.complete).toBe(false);
    expect(res!.rows[0]!.deltas.combined_dps).toBeUndefined();
    expect(res!.rows[0]!.deltas[res!.metrics[0]!]).toBeUndefined();

    const controller = new AbortController();
    controller.abort();
    await expect(
      runScalingLab(build, baseline, evalBatch, undefined, controller.signal),
    ).rejects.toThrow();
  });

  test("applyProbeToSpec clones build without mutating the original", () => {
    const build = makeActiveBuild();
    const probe = buildScalingProbes(build, makeReport()).find((p) => p.id === "damage_inc_30")!;
    const mutated = applyProbeToSpec(build, probe);
    expect(mutated.packets?.length).toBe((build.packets?.length ?? 0) + 1);
    expect(build.packets ?? []).toHaveLength(0);
  });
});

describe("inspectSustainedDps trigger-rate honesty and known hit preservation", () => {
  test("metric badges describe only their own unavailability", () => {
    expect(unavailableBadgeKey("missing_scenario_input:trigger_rate")).toBe("calcs.metricTriggerMissing");
    expect(unavailableBadgeKey("invalid_trigger_group")).toBe("calcs.metricTriggerBlocked");
    expect(unavailableBadgeKey("unresolved_minion")).toBe("calcs.metricUnavailable");
  });

  test("preserves main_hand_avg_hit when combined_dps is unavailable due to missing trigger rate", () => {
    const build = makeActiveBuild();
    const report = makeReport({
      metrics: { main_hand_avg_hit: 6_250, ehp: 30_000 },
      unavailable_metrics: { combined_dps: "missing_scenario_input:trigger_rate" },
      trigger_status: "missing",
      scenario_sources: { trigger_rate: "missing" },
    });

    const state = inspectSustainedDps(report, build);
    expect(state.hero).toBe("combined_dps");
    expect(state.triggerMissing).toBe(true);
    expect(state.triggerBlocked).toBe(false);
    expect(state.dpsUnavailable).toBe(true);
    expect(state.knownHit).toEqual({ metric: "main_hand_avg_hit", value: 6_250 });
  });

  test("preserves known hits when the trigger group or minion is unavailable", () => {
    const build = makeActiveBuild({ active_minion: ["Wolf", 20, 1] });
    const blockedReport = makeReport({
      metrics: { main_hand_avg_hit: 3_100 },
      unavailable_metrics: { combined_dps: "invalid_trigger_group" },
      trigger_status: "invalid_group",
    });
    const blockedState = inspectSustainedDps(blockedReport, build);
    expect(blockedState.triggerBlocked).toBe(true);
    expect(blockedState.dpsUnavailable).toBe(true);
    expect(blockedState.knownHit).toEqual({ metric: "main_hand_avg_hit", value: 3_100 });

    const minionReport = makeReport({
      metrics: { minion_avg_hit: 9_400 },
      unavailable_metrics: { minion_dps: "unknown_minion" },
    });
    const minionState = inspectSustainedDps(minionReport, build);
    expect(minionState.hero).toBe("minion_dps");
    expect(minionState.dpsUnavailable).toBe(true);
    expect(minionState.knownHit).toEqual({ metric: "minion_avg_hit", value: 9_400 });
    expect(availableScalingSortMetrics(minionReport).slice(0, 2)).toEqual([
      "minion_dps",
      "minion_avg_hit",
    ]);
  });

  test("a blocked trigger keeps its measured zero even with a damaging background companion", () => {
    const build = makeActiveBuild({ has_squire: true });
    for (const status of ["inhibited", "insufficient_capacity"] as const) {
      for (const minion_dps of [0, 4000]) {
        const state = inspectSustainedDps(makeReport({
          metrics: { combined_dps: 0, main_hand_avg_hit: 800, minion_dps },
          trigger_status: status, trigger_rates: { ArcPlayer: 0 },
        }), build);
        expect(state.dpsUnavailable).toBe(false);
        expect(state.hero).toBe("combined_dps");
        expect(state.triggerBlocked).toBe(true);
        expect(state.triggerMissing).toBe(false);
        expect(state.activeTriggerRate).toBe(0);
      }
    }
  });

  test("does not substitute another trigger or actor for a missing or idle skill", () => {
    const build = makeActiveBuild();
    const idle = inspectSustainedDps(makeReport({
      metrics: { combined_dps: 0, total_trigger_rate: 7, minion_dps: 900 },
      trigger_status: "observed", trigger_rates: { ArcPlayer: 0, Other: 7 },
    }), build);
    expect(idle.hero).toBe("combined_dps");
    expect(idle.activeTriggerRate).toBe(0);
    expect(idle.dpsUnavailable).toBe(false);
    const missing = inspectSustainedDps(makeReport({
      metrics: { main_hand_avg_hit: 900, total_trigger_rate: 7, minion_avg_hit: 44 },
      unavailable_metrics: { main_hand_avg_hit: "non_finite_metric" },
      trigger_status: "missing", trigger_rates: { Other: 7 },
    }), build);
    expect(missing.activeTriggerRate).toBeUndefined();
    expect(missing.knownHit).toBeUndefined();
    const blocked = inspectSustainedDps(makeReport({
      metrics: {}, trigger_status: "insufficient_capacity", trigger_rates: { ArcPlayer: 0 },
    }), build);
    expect(blocked.triggerMissing).toBe(false);
    expect(blocked.triggerBlocked).toBe(true);
  });

  test("reads active trigger rate from trigger_rates map when present", () => {
    const build = makeActiveBuild();
    const report = makeReport({
      metrics: { combined_dps: 22_000, main_hand_avg_hit: 5_500 },
      trigger_rates: { ArcPlayer: 4.0 },
    });
    const state = inspectSustainedDps(report, build);
    expect(state.dpsUnavailable).toBe(false);
    expect(state.triggerMissing).toBe(false);
    expect(state.activeTriggerRate).toBe(4.0);
  });
});
