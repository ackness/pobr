import { expect, mock, test } from "bun:test";
import { buildCatalogIndex } from "../../engine/catalog";
import { applySkillGroupToBuild } from "../../engine/skillGroups";
import { createBlankBuild } from "../../engine/presets";
import type { ParsedSkillGroup } from "../../engine/pobXmlMeta";
import type { BuildSpec, EvalReport, SimulationPatch } from "../../engine/types";
import type { BuildStageEntry } from "../../engine/workspaceStore";
import { ablate, inspectSources } from "./attribution";
import { overviewSupportCount } from "../overview/OverviewPanel";
import { damageGroups, DPS_COLUMNS, evaluateGroups, fullDps } from "./fullDps";
import { REASON_LABELS } from "./sourceLabels";

const gem = {
  skillId: "First",
  nameSpec: "",
  level: 19,
  quality: 17,
  enabled: true,
  statSetIndex: 2,
  isSupport: false,
};
const group: ParsedSkillGroup = {
  id: "A",
  label: "",
  enabled: true,
  mainActiveSkill: 1,
  includeInFullDps: true,
  gems: [gem],
};
const signal = new AbortController().signal;

test("Full DPS only includes skills available on the current weapon set", () => {
  const groups = [
    { ...group, sets: [true, false, false] },
    { ...group, id: "B", sets: [false, true, false] },
    { ...group, id: "C" },
  ] satisfies ParsedSkillGroup[];
  for (const [set, expected] of [[1, ["A", "C"]], [2, ["B", "C"]], [3, ["C"]]] as const) {
    expect(damageGroups(groups, null, set).map((g) => g.group.id), `weapon set ${set}`).toEqual(expected);
  }
});

test("Full DPS batches selected groups once, preserves gem settings and respects engine metric order and coverage", async () => {
  const catalog = { skillById: new Map([["Aura", { types: ["Aura"], is_buff: true }]]) };
  const groups = damageGroups(
    [
      group,
      { ...group, id: "off", enabled: false },
      { ...group, id: "disabled", gems: [{ ...gem, enabled: false }] },
      { ...group, id: "unchecked", includeInFullDps: false },
      {
        ...group,
        id: "B",
        mainActiveSkill: 2,
        gems: [
          gem,
          { ...gem, skillId: "Second", level: 21 },
          { ...gem, skillId: "S", isSupport: true, level: 3 },
          { ...gem, skillId: "T", isSupport: true, enabled: false },
        ],
      },
      { ...group, id: "aura", gems: [{ ...gem, skillId: "Aura" }] },
    ],
    catalog,
  );
  expect(groups.map((g) => g.group.id)).toEqual(["A", "unchecked", "B"]);
  const batch = mock(async () => ({
    metric_ids: DPS_COLUMNS.toReversed(),
    values: [205.5, 4, 3, 2, 100, 91.25, 0, 0, 1, 80],
    complete: [true, false],
    unsupported_counts: [0, 2],
    excluded_counts: [0, 1],
    inactive_counts: [3, 0],
  }));
  const result = await fullDps(createBlankBuild(), groups, batch, signal);
  expect(batch).toHaveBeenCalledTimes(1);
  expect(batch.mock.calls[0][0]).toMatchObject([
    [
      {
        op: "set_skill_group",
        skill_level: ["First", 19],
        skill_quality: 17,
        skill_set_index: 2,
        linked_supports: [],
        edit_active_group: false,
      },
    ],
    [
      {
        op: "set_skill_group",
        skill_level: ["Second", 21],
        linked_supports: ["S"],
        linked_support_levels: [["S", 3]],
        linked_group_actives: ["First", "Second"],
        edit_active_group: false,
      },
    ],
  ]);
  expect("linked_group_actives" in batch.mock.calls[0][0][0][0]).toBe(false);
  expect(result).toEqual({
    rows: [
      { id: "A", values: [100, 2, 3, 4, 205.5], complete: true, unsupported: 0, excluded: 0, inactive: 3 },
      { id: "B", values: [80, 1, 0, 0, 91.25], complete: false, unsupported: 2, excluded: 1, inactive: 0 },
    ],
    total: 296.75,
    complete: false,
  });
});

test("Full DPS and evaluateGroups forward full supports and linked_group_actives for Core RPN", async () => {
  const catalog = buildCatalogIndex({
    meta: { schema_version: 1, game_patch: "", realm: "", facts_sha256: "" },
    classes: [],
    bases: [],
    passives: [],
    minions: [],
    skills: [
      { id: "ArcPlayer", name: "Arc", color: 3, types: ["Hit", "Lightning", "Spell"] },
      { id: "SparkPlayer", name: "Spark", color: 3, types: ["Duration", "Hit", "Lightning", "Spell"] },
      { id: "RaiseZombiePlayer", name: "Raise Zombie", color: 3, is_minion: true, types: ["CreatesMinion", "Minion"] },
      { id: "SupportArcaneSurgePlayer", name: "Arcane Surge", color: 3, is_support: true },
      { id: "ProlongedDurationSupportPlayer", name: "Prolonged Duration", color: 3, is_support: true },
      { id: "SupportAncestralAidPlayer", name: "Ancestral Aid", color: 1, is_support: true },
    ],
  });
  const arcSpark: ParsedSkillGroup = {
    ...group,
    id: "arc-spark",
    gems: [
      { ...gem, skillId: "ArcPlayer" },
      { ...gem, skillId: "SparkPlayer" },
      { ...gem, skillId: "SupportArcaneSurgePlayer", isSupport: true, level: 2 },
      { ...gem, skillId: "ProlongedDurationSupportPlayer", isSupport: true, level: 1 },
    ],
  };
  const arcZombie: ParsedSkillGroup = {
    ...group,
    id: "arc-zombie",
    gems: [
      { ...gem, skillId: "ArcPlayer" },
      { ...gem, skillId: "RaiseZombiePlayer" },
      { ...gem, skillId: "SupportAncestralAidPlayer", isSupport: true, level: 1 },
    ],
  };
  const selected = damageGroups([arcSpark, arcZombie], catalog);
  const fullBatch = mock(async () => ({
    metric_ids: [...DPS_COLUMNS],
    values: [100, 0, 0, 0, 100, 80, 0, 0, 0, 80],
    complete: [true, false],
    unsupported_counts: [0, 1],
  }));
  await fullDps(createBlankBuild(), selected, fullBatch, signal);
  expect(fullBatch).toHaveBeenCalledTimes(1);
  expect(fullBatch.mock.calls[0][0]).toMatchObject([
    [
      {
        op: "set_skill_group",
        skill_level: ["ArcPlayer", 19],
        linked_supports: ["SupportArcaneSurgePlayer", "ProlongedDurationSupportPlayer"],
        linked_support_levels: [["SupportArcaneSurgePlayer", 2]],
        linked_group_actives: ["ArcPlayer", "SparkPlayer"],
      },
    ],
    [
      {
        op: "set_skill_group",
        skill_level: ["ArcPlayer", 19],
        linked_supports: ["SupportAncestralAidPlayer"],
        linked_group_actives: ["ArcPlayer", "RaiseZombiePlayer"],
      },
    ],
  ]);

  const evalBatch = mock(async () => ({
    metric_ids: ["combined_dps", "minion_dps"],
    values: [100, 0, 80, 0],
    complete: [true, false],
    unsupported_counts: [0, 1],
  }));
  const skillMinion = "Metadata/Monsters/Wolves/WolfCompanionPlayerSummoned";
  const wolf = { ...group, id: "wolf", gems: [{ ...gem, skillId: "WolfPackPlayer", skillMinion, pobMinionKey: "WolfMinion" }] };
  const actors = damageGroups([wolf, arcSpark], catalog);
  await evaluateGroups({ ...createBlankBuild(), skill_level: ["WolfPackPlayer", 19], active_minion: [skillMinion, 19, 1] },
    actors, evalBatch, signal, ["combined_dps", "minion_dps"]);
  expect(evalBatch.mock.calls[0][0][0][0].active_minion).toEqual([skillMinion, 19, 1]);
  expect(evalBatch.mock.calls[0][0][1][0].active_minion).toBeUndefined();
  evalBatch.mockClear();
  await evaluateGroups(createBlankBuild(), selected, evalBatch, signal, ["combined_dps", "minion_dps"]);
  expect(evalBatch).toHaveBeenCalledTimes(1);
  expect(evalBatch.mock.calls[0][0]).toMatchObject([
    [
      {
        op: "set_skill_group",
        skill_level: ["ArcPlayer", 19],
        linked_supports: ["SupportArcaneSurgePlayer", "ProlongedDurationSupportPlayer"],
        linked_group_actives: ["ArcPlayer", "SparkPlayer"],
      },
    ],
    [
      {
        op: "set_skill_group",
        skill_level: ["ArcPlayer", 19],
        linked_supports: ["SupportAncestralAidPlayer"],
        linked_group_actives: ["ArcPlayer", "RaiseZombiePlayer"],
      },
    ],
  ]);
});

test("no selection, missing batch API and malformed rows never produce a zero or partial sum", async () => {
  const batch = mock(async () => null);
  const build = createBlankBuild();
  expect(await fullDps(build, [], batch, signal)).toBeNull();
  expect(batch).not.toHaveBeenCalled();
  const groups = damageGroups([group], null);
  expect(await fullDps(build, groups, batch, signal)).toBeNull();
  const unknown = await fullDps(build, groups, async () => ({
    metric_ids: [...DPS_COLUMNS].reverse(),
    values: [0, 0, 0, 0, 0],
    unavailable_indices: [0, 4],
    complete: [false],
    unsupported_counts: [1],
  }), signal);
  expect(unknown?.rows[0].values).toEqual([undefined, 0, 0, 0, undefined]);
  expect(unknown?.total).toBeUndefined();
  expect(await fullDps(build, groups, async () => ({
    metric_ids: [...DPS_COLUMNS],
    values: [1],
    complete: [true],
    unsupported_counts: [0],
  }), signal)).toBeNull();
});

const stat = { stat_id: "life", value: 27, is_local: false };
const packet = (instance_id: string) => ({
  instance_id,
  domain: { kind: "item" },
  slots: [stat],
  provenance: { entity_id: "x", origin: "authored" },
});
const report: EvalReport = {
  complete: false,
  metrics: { combined_dps: 333, max_life: 500 },
  coverage_gate: {
    modeled_slots: 4,
    no_combat_slots: 0,
    ambiguous: [],
    unsupported: ([
      ["import_item_18_3", "unmatched line", 0, "unmatched_item_line"],
      ["buff_support:Buff:S", "life", 27, "unmodeled_buff_support"],
      ["wg_item:1:Ring:unm:1", "missing", 0, "unmatched_item_line"],
      ["scenario", "threshold", 0, "invalid"],
    ] as const).map(([instance_id, stat_id, value, reason]) => ({ instance_id, stat_id, value, reason })),
  },
  active_skill_stats: {},
  trigger_rates: {},
  source_stats: Object.fromEntries(
    [
      "import_item_18_2",
      "implicit:1:Ring:base",
      "passive:7:node",
      "passive:8:anoint",
      "linked_support:0:S",
      "buff_support:Buff:S",
      "jewel",
    ].map((id) => [id, [stat]]),
  ),
};

type Bindings = Pick<BuildStageEntry, "slotItemIds" | "jewelSocketItemIds">;

function inspectBuild(
  build: Partial<BuildSpec>,
  { slotItemIds = {}, jewelSocketItemIds = {} }: Bindings = {},
  evaluation = report,
) {
  return inspectSources({
    catalog: null, slotItemIds, slotItemTexts: {}, jewelSocketItemIds,
    build: { ...createBlankBuild(), ...build },
  }, evaluation);
}

test("a reflected line belongs to the mirror for attribution", () => {
  const marker = "import_item_19_1";
  const original = "import_item_18_2";
  const copy = packet(original + "_reflected");
  const reflected = { ...copy, provenance: { ...copy.provenance, reflection: [marker, original] } };
  const { byInstance } = inspectBuild(
    { packets: [packet(original), packet(marker), reflected] },
    { slotItemIds: { ring1: "18", ring2: "19" } },
  );
  expect(byInstance.get(copy.instance_id)?.id).toBe("ring2");
  expect(byInstance.get(original)?.id).toBe("ring1");
});

test("a single Ring 2 keeps its implicit and item packet in one probe", () => {
  const { sources } = inspectBuild(
    { equipped_bases: [["jewellery", "/Rings/B"]], packets: [packet("import_item_18_2")] },
    { slotItemIds: { ring2: "18" } },
    { ...report, source_stats: { "implicit:0:Ring:base": [stat] } },
  );
  expect(sources.filter((s) => s.category === "gear")).toMatchObject([{
    id: "ring2", patches: [{ op: "unequip_base_at", index: 0 }, { op: "remove_packet", instance_id: "import_item_18_2" }],
  }]);
});

test("Full DPS selects the requested granted effect without reusing the parent gem's stats", () => {
  const granted = { ...group, mainActiveSkill: 3, gems: [gem, { ...gem, skillId: "S", isSupport: true }] };
  const catalog = { skillById: new Map([["S", { additional_granted_effects: ["A", "B"] }]]) };
  expect(damageGroups([granted], catalog)[0].gem).toMatchObject({
    skillId: "B", level: 19, quality: 0, statSetIndex: 0,
  });
  const b = applySkillGroupToBuild(createBlankBuild(), granted, catalog);
  expect(b).toMatchObject({ skill_level: ["B", 19], skill_parent: "First", skill_quality: 0 });
  expect(applySkillGroupToBuild(b, group, null).skill_parent).toBeUndefined();
  expect(damageGroups([{ ...granted, mainActiveSkill: 4 }], catalog)).toEqual([]);
});

test("source probes isolate sibling rings, preserve occupied sockets and preserve signed deltas in one batch", async () => {
  const { sources, byInstance } = inspectBuild({
    equipped_bases: [["jewellery", "/Rings/A"], ["jewellery", "/Rings/B"]],
    packets: [packet("import_item_18_2"), packet("wg_item:1:Ring:local"), packet("wg_spirit:1:Ring")],
    allocated_passives: [7, 42],
    socketed_jewels: [[42, [packet("jewel")]]],
    socketed_jewel_anoints: [[42, [8]]],
    linked_supports: ["S"],
    active_buffs: [["Buff", 20]],
    active_buff_supports: [["Buff", "S"]],
  }, {
    slotItemIds: { ring1: "18", ring2: "wg_eq_2" },
    jewelSocketItemIds: { 42: "17" },
  });
  const ring1 = byInstance.get("import_item_18_3")!;
  expect(ring1.id).toBe("ring1");
  expect(ring1.patches).toEqual([
    { op: "unequip_base_at", index: 0 },
    { op: "remove_packet", instance_id: "import_item_18_2" },
  ]);
  const ring2 = byInstance.get("wg_item:1:Ring:unm:1")!;
  expect(ring2).toBe(byInstance.get("implicit:1:Ring:base"));
  expect(ring2.patches).toEqual([
    { op: "unequip_base_at", index: 1 },
    { op: "remove_packet", instance_id: "wg_item:1:Ring:local" },
    { op: "remove_packet", instance_id: "wg_spirit:1:Ring" },
  ]);
  expect(byInstance.get("passive:7:node")?.patches).toEqual([
    { op: "deallocate_passive", graph_id: 7 },
  ]);
  expect(byInstance.get("passive:8:anoint")).toBe(byInstance.get("jewel"));
  expect(byInstance.get("jewel")?.patches).toEqual([{ op: "remove_jewel", graph_id: 42 }]);
  expect(byInstance.get("linked_support:0:S")?.patches).toEqual([
    { op: "remove_linked_support", id: "S" },
  ]);
  const buff = byInstance.get("buff_support:Buff:S")!;
  expect(buff.stats).toHaveLength(1);
  expect(buff.stats[0].reason).toBe("unmodeled_buff_support");
  expect(buff.patches).toEqual([{ op: "remove_buff", id: "Buff" }]);
  const preview = mock(async (patches: SimulationPatch[][]) => ({
    metric_ids: ["max_life", "combined_dps"],
    values: patches.flatMap((p) => [p === ring1.patches ? 473 : 500, 333]),
    complete: patches.map(() => true),
    added_unsupported_counts: patches.map((p) => (p === buff.patches ? 2 : 0)),
  }));
  const result = await ablate(sources, report, preview, signal);
  const probes = sources.filter((s) => s.patches.length).map((s) => s.patches);
  expect(probes).toHaveLength(6);
  expect(probes).toContain(ring1.patches);
  expect(preview).toHaveBeenCalledTimes(1);
  expect(preview).toHaveBeenCalledWith(probes, ["combined_dps", "max_life"], signal);
  expect(result.get(ring1)?.deltas.max_life).toBe(-27);
  expect(result.get(ring1)?.complete).toBe(false);
  expect(result.get(ring1)?.addedUnsupported).toBe(0);
  expect(result.get(buff)?.addedUnsupported).toBe(2);
  expect(result.has(byInstance.get("scenario")!)).toBe(false);
});

test("cancelling attribution rejects a late batch", async () => {
  const controller = new AbortController();
  const { sources } = inspectBuild({ linked_supports: ["A", "B"] });
  const preview = mock(async () => {
    controller.abort();
    return { complete: false, deltas: [], coverage_gate: report.coverage_gate };
  });
  await expect(ablate(sources, report, preview, controller.signal)).rejects.toThrow();
  expect(preview).toHaveBeenCalledTimes(1);
});

test("inspectSources and overviewSupportCount prefer Core-normalized report.linked_supports over raw build.linked_supports", () => {
  const buildWithSibling: Partial<BuildSpec> = {
    linked_supports: ["SupportMeatShieldPlayerTwo", "SupportHexBloomPlayer"],
    linked_group_actives: ["WerewolfPackPlayer", "ElementalWeaknessPlayer"],
  };
  const subsetReport: EvalReport = {
    ...report,
    source_stats: {},
    coverage_gate: { modeled_slots: 1, no_combat_slots: 0, unsupported: [], ambiguous: [] },
    linked_supports: ["SupportMeatShieldPlayerTwo"],
  };
  const subset = inspectBuild(buildWithSibling, {}, subsetReport);
  expect(subset.sources.filter((s) => s.category === "supports")).toEqual([
    {
      category: "supports",
      id: "SupportMeatShieldPlayerTwo",
      itemId: undefined,
      patches: [{ op: "remove_linked_support", id: "SupportMeatShieldPlayerTwo" }],
      stats: [],
      ambiguous: [],
    },
  ]);
  expect(overviewSupportCount(buildWithSibling, subsetReport)).toBe(1);

  const emptyReport: EvalReport = { ...subsetReport, linked_supports: [] };
  const empty = inspectBuild(buildWithSibling, {}, emptyReport);
  expect(empty.sources.filter((s) => s.category === "supports")).toEqual([]);
  expect(
    empty.sources.flatMap((s) => s.patches).filter((p) => p.op === "remove_linked_support"),
  ).toEqual([]);
  expect(overviewSupportCount(buildWithSibling, emptyReport)).toBe(0);
  expect(
    overviewSupportCount({ ...buildWithSibling, supports: [{ id: "Custom", packet: packet("custom") }] }, emptyReport),
  ).toBe(1);

  // Older reports omitting `linked_supports` fall back cleanly to `build.linked_supports`.
  expect(overviewSupportCount(buildWithSibling, report)).toBe(2);

  // Provenance retains the coverage bucket even when sources overlap.
  const excludedReport: EvalReport = {
    ...subsetReport,
    complete: false,
    coverage_gate: {
      modeled_slots: 1,
      no_combat_slots: 0,
      unsupported: [{ instance_id: "ring", stat_id: "unmapped_gap", value: 1, reason: "unmapped_stat_id" }],
      inactive: [{ instance_id: "ring", stat_id: "shade_duration_+%", value: 10, reason: "no_active_shade" }],
      excluded: [
        { instance_id: "ring", stat_id: "gain_rare_monster_mods_on_kill_ms", value: 60000, reason: "in_game_random_effect" },
      ],
      ambiguous: [],
    },
  };
  const ringSource = inspectBuild({ packets: [packet("ring")] }, { ring1: "ring" }, excludedReport)
    .byInstance.get("ring")!;
  expect(ringSource.stats).toEqual([
    { instance_id: "ring", stat_id: "unmapped_gap", value: 1, reason: "unmapped_stat_id", bucket: "unsupported" },
    {
      instance_id: "ring",
      stat_id: "gain_rare_monster_mods_on_kill_ms",
      value: 60000,
      reason: "in_game_random_effect",
      bucket: "excluded",
    },
    { instance_id: "ring", stat_id: "shade_duration_+%", value: 10, reason: "no_active_shade", bucket: "inactive" },
  ]);
});

test("Coverage reason labels resolve to non-empty trilingual text", () => {
  for (const key of [
    "inapplicable_support",
    "conflicting_support_types",
    "duplicate_global_support",
    "conflicting_duplicate_buff",
    "unmodeled_buff_support",
    "inhibited_life_cost",
    "unmodeled_full_es_bypass",
    "no_active_shade", "no_active_minion", "no_control_hit", "no_matching_limit", "no_damaging_action", "no_projectile",
    "missing_shade_source",
    "ambiguous_shade_redirect",
    "missing_companion_source",
    "unmodeled_companion_redirect",
    "ambiguous_companion_redirect",
    "invalid_cull_threshold",
    "requires_instruments_of_power",
    "requires_arcane_archery",
    "requires_giants_blood",
    "two_handed_weapon_offhand",
    "two_handed_weapon_in_off_hand",
    "quiver_requires_bow",
    "unallocatable_passive",
  ]) {
    const labels = REASON_LABELS[key];
    expect(labels, key).toBeDefined();
    expect(labels).toHaveLength(3);
    for (const text of labels!) expect(text.trim().length, `${key}:${text}`).toBeGreaterThan(0);
  }
});
