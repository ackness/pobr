export { ARROWS, CHARM_EVENTS, type ProjectilePath } from "../../../packages/sdk/src/index";
import type { CharmEvent, ProjectilePath, EvalReport as SdkReport } from "../../../packages/sdk/src/index";
import type { BuildDocument, PlannerExport, PlannerImport, PobImport } from "./buildExchange";

// Generated from core by bun scripts/sync-metric-ids.ts.
export type MetricId =
  | "combined_dps"
  | "hit_dps"
  | "combined_aps"
  | "main_hand_aps"
  | "off_hand_aps"
  | "main_hand_avg_hit"
  | "off_hand_avg_hit"
  | "projectile_count"
  | "ignite_mult"
  | "ignite_dps"
  | "bleed_dps"
  | "poison_dps"
  | "shock_effect"
  | "ignite_chance"
  | "bleed_chance"
  | "poison_chance"
  | "shock_chance"
  | "total_trigger_rate"
  | "max_life"
  | "max_mana"
  | "max_es"
  | "armour"
  | "evasion"
  | "fire_res"
  | "cold_res"
  | "lightning_res"
  | "chaos_res"
  | "phys_max_hit"
  | "fire_max_hit"
  | "cold_max_hit"
  | "lightning_max_hit"
  | "chaos_max_hit"
  | "worst_max_hit"
  | "ehp"
  | "crit_chance"
  | "crit_mult"
  | "life_regen"
  | "life_recovery_rate_mult"
  | "mana_recovery_rate_mult"
  | "life_before_hit"
  | "life_on_reaching_low_life"
  | "mana_regen"
  | "evade_chance"
  | "block_chance"
  | "chaos_es_absorbed"
  | "chaos_life_taken"
  | "ally_in_presence_bonus_damage"
  | "ally_out_of_presence_bonus_damage"
  | "minion_dps"
  | "minion_max_life"
  | "minion_aps"
  | "minion_elem_resist"
  | "minion_chaos_resist"
  | "minion_life_regen"
  | "minion_glory_gen_mult"
  | "minion_rage_regen"
  | "spirit"
  | "movement_speed"
  | "area_of_effect"
  | "skill_duration"
  | "skill_duration_sec"
  | "mana_cost_efficiency"
  | "es_recharge_delay"
  | "es_recharge_rate_mult"
  | "dodge_roll_speed_mult"
  | "hit_damage_taken_mult"
  | "dot_damage_taken_mult"
  | "chaos_dot_damage_taken_mult"
  | "stun_threshold"
  | "ailment_threshold"
  | "freeze_threshold"
  | "max_rage"
  | "crit_damage_reduction"
  | "life_recoup"
  | "mana_recoup"
  | "life_leech_amount"
  | "stun_buildup"
  | "freeze_buildup"
  | "armour_break_amount"
  | "slow_potency"
  | "maim_chance"
  | "blind_chance"
  | "knockback_chance"
  | "knockback_distance_mult"
  | "curse_delay_mult"
  | "max_ward"
  | "thorns_damage"
  | "reservation_efficiency"
  | "flask_recovery_mult"
  | "flask_mana_recovery_mult"
  | "flask_life_recovery_rate_mult"
  | "flask_mana_recovery_rate_mult"
  | "flask_es_recovery_mult"
  | "flask_charges_per_min"
  | "life_flask_charges_per_min"
  | "mana_flask_charges_per_min"
  | "charm_charges_per_min"
  | "dodge_roll_distance_bonus"
  | "life_flask_charges_gained_mult"
  | "life_flask_charges_used_mult"
  | "mana_flask_charges_gained_mult"
  | "mana_flask_charges_used_mult"
  | "charm_charges_gained_mult"
  | "charm_charges_used_mult"
  | "presence_area_mult"
  | "remnant_pickup_range_mult"
  | "charm_duration_mult"
  | "flask_duration_mult"
  | "flask_instant_pct"
  | "flask_charge_on_kill_chance"
  | "charm_utility_mult"
  | "charm_life_recovery"
  | "charm_mana_recovery"
  | "charm_spirit_duration"
  | "charm_ignite_dps"
  | "guard_pool"
  | "life_on_kill"
  | "mana_on_kill"
  | "life_on_block"
  | "mana_on_block"
  | "es_on_block"
  | "life_gain_on_hit"
  | "warcry_recovery_pct"
  | "banner_recovery_pct"
  | "es_regen"
  | "self_ailment_duration_mult"
  | "self_ailment_avoidance"
  | "self_immunity_count"
  | "curse_effect_on_self"
  | "blind_effect"
  | "rage_on_hit"
  | "warcry_power_mult"
  | "exerted_attacks"
  | "glory_gen_mult"
  | "meta_energy_gen_mult"
  | "projectile_chains"
  | "mark_effect_mult"
  | "remnant_effect_mult"
  | "mana_remnant_gain"
  | "archon_effect_mult"
  | "parry_debuff_mult"
  | "fissure_chance"
  | "max_frenzy_charges"
  | "max_power_charges"
  | "max_endurance_charges"
  | "charge_gen_chance"
  | "enemy_unlucky_damage_chance"
  | "intimidate_chance"
  | "intimidate_effect_mult"
  | "combo_infusion_bonus"
  | "melee_range"
  | "cooldown_uses"
  | "bleed_duration"
  | "shock_duration"
  | "freeze_duration";

export const PRIMARY_METRICS = [
  "combined_dps",
  "ehp",
  "max_life",
  "max_es",
  "max_mana",
] as const satisfies readonly MetricId[];

type MetricUnit =
  | "value" | "integer" | "count" | "decimal" | "percent" | "fraction" | "ratio"
  | "seconds" | "decimetres" | "perSecond" | "perMinute";

// Neutral values are still searchable and pinnable. An empty list keeps even zero visible.
function rows(unit: MetricUnit, ids: readonly MetricId[], neutral: readonly number[] = [0]) {
  return ids.map((id) => ({ id, unit, neutral }));
}

export const METRIC_GROUPS = [
  ["results.primaryMetrics", rows("value", PRIMARY_METRICS, [])],
  ["calcs.sectionOffence", [
    ...rows("value", ["hit_dps", "main_hand_avg_hit", "off_hand_avg_hit", "thorns_damage"]),
    ...rows("decimal", ["combined_aps", "main_hand_aps", "off_hand_aps", "total_trigger_rate"]),
    ...rows("fraction", ["crit_chance"]),
    ...rows("ratio", ["crit_mult"], []),
    ...rows("decimetres", ["melee_range"]),
    ...rows("count", ["projectile_count", "cooldown_uses"], [1]),
    ...rows("count", ["projectile_chains", "exerted_attacks"]),
    ...rows("percent", ["fissure_chance"]),
    ...rows("value", ["combo_infusion_bonus"]),
  ]],
  ["calcs.sectionDefence", [
    ...rows("percent", ["fire_res", "cold_res", "lightning_res", "chaos_res"], []),
    ...rows("value", ["armour", "evasion", "max_ward", "guard_pool"]),
    ...rows("percent", ["evade_chance", "block_chance", "crit_damage_reduction", "enemy_unlucky_damage_chance"]),
    ...rows("percent", [
      "hit_damage_taken_mult", "dot_damage_taken_mult", "chaos_dot_damage_taken_mult", "curse_effect_on_self",
    ], [100]),
    ...rows("integer", ["stun_threshold", "ailment_threshold"]),
    ...rows("value", [
      "freeze_threshold", "life_before_hit", "chaos_es_absorbed", "chaos_life_taken",
      "phys_max_hit", "fire_max_hit", "cold_max_hit", "lightning_max_hit", "chaos_max_hit", "worst_max_hit",
    ]),
  ]],
  ["results.resourcesGroup", [
    ...rows("integer", ["spirit", "max_rage"]),
    ...rows("count", ["max_frenzy_charges", "max_power_charges", "max_endurance_charges"], [3]),
    ...rows("percent", ["charge_gen_chance"]),
    ...rows("value", ["rage_on_hit"]),
    ...rows("perSecond", ["life_regen", "mana_regen", "es_regen"]),
    ...rows("seconds", ["es_recharge_delay"], []),
    ...rows("percent", [
      "life_recovery_rate_mult", "mana_recovery_rate_mult", "es_recharge_rate_mult",
      "life_leech_amount", "mana_cost_efficiency", "reservation_efficiency",
    ], [100]),
    ...rows("percent", ["life_recoup", "mana_recoup", "warcry_recovery_pct", "banner_recovery_pct"]),
    ...rows("value", [
      "life_on_reaching_low_life", "life_gain_on_hit", "life_on_kill", "mana_on_kill",
      "life_on_block", "mana_on_block", "es_on_block", "mana_remnant_gain",
    ]),
  ]],
  ["calcs.sectionAilments", [
    ...rows("fraction", ["ignite_chance", "bleed_chance", "poison_chance", "shock_chance", "shock_effect"]),
    ...rows("decimal", ["ignite_mult"], [1]),
    ...rows("value", ["ignite_dps", "bleed_dps", "poison_dps"]),
    ...rows("seconds", ["bleed_duration"], [5]),
    ...rows("seconds", ["shock_duration", "freeze_duration"], [4]),
    ...rows("percent", ["self_ailment_duration_mult"], [100]),
    ...rows("percent", ["self_ailment_avoidance"]),
    ...rows("count", ["self_immunity_count"]),
  ]],
  ["calcs.sectionUtility", [
    ...rows("percent", ["movement_speed", "dodge_roll_speed_mult", "area_of_effect", "skill_duration"], [100]),
    ...rows("decimetres", ["dodge_roll_distance_bonus"]),
    ...rows("seconds", ["skill_duration_sec"]),
    ...rows("fraction", ["maim_chance", "blind_chance", "knockback_chance"]),
    ...rows("percent", ["intimidate_chance"]),
    ...rows("percent", [
      "stun_buildup", "freeze_buildup", "armour_break_amount", "slow_potency", "blind_effect",
      "knockback_distance_mult", "curse_delay_mult", "intimidate_effect_mult", "parry_debuff_mult",
      "mark_effect_mult", "remnant_pickup_range_mult", "remnant_effect_mult",
    ], [100]),
  ]],
  ["calcs.buffs", [
    ...rows("percent", [
      "warcry_power_mult", "glory_gen_mult", "meta_energy_gen_mult", "archon_effect_mult", "presence_area_mult",
    ], [100]),
    ...rows("value", ["ally_in_presence_bonus_damage", "ally_out_of_presence_bonus_damage"]),
  ]],
  ["calcs.filterFlaskCharm", [
    ...rows("percent", [
      "flask_recovery_mult", "flask_mana_recovery_mult", "flask_life_recovery_rate_mult",
      "flask_mana_recovery_rate_mult", "flask_duration_mult", "life_flask_charges_gained_mult",
      "life_flask_charges_used_mult", "mana_flask_charges_gained_mult", "mana_flask_charges_used_mult",
      "charm_utility_mult", "charm_duration_mult", "charm_charges_gained_mult", "charm_charges_used_mult",
    ], [100]),
    ...rows("percent", ["flask_es_recovery_mult", "flask_instant_pct", "flask_charge_on_kill_chance"]),
    ...rows("perMinute", [
      "flask_charges_per_min", "life_flask_charges_per_min", "mana_flask_charges_per_min", "charm_charges_per_min",
    ]),
    ...rows("value", ["charm_life_recovery", "charm_mana_recovery", "charm_ignite_dps"]),
    ...rows("seconds", ["charm_spirit_duration"]),
  ]],
  ["calcs.sectionMinion", [
    ...rows("value", ["minion_dps", "minion_max_life"]),
    ...rows("decimal", ["minion_aps"]),
    ...rows("percent", ["minion_elem_resist", "minion_chaos_resist"]),
    ...rows("perSecond", ["minion_life_regen", "minion_rage_regen"]),
    ...rows("percent", ["minion_glory_gen_mult"], [0, 100]),
  ]],
] as const;

const metrics = METRIC_GROUPS.flatMap(([, group]) => group);
export const METRIC_IDS: readonly MetricId[] = metrics.map(({ id }) => id);
export const METRIC_UNITS: ReadonlyMap<string, MetricUnit> = new Map(metrics.map(({ id, unit }) => [id, unit]));

export const SLOT_KINDS = [
  "weapon_main",
  "weapon_off",
  "armour",
  "shield",
  "jewellery",
  "quiver",
  "flask",
  "charm",
  "jewel",
] as const;

export type SlotKind = (typeof SLOT_KINDS)[number];

export type UiSlotGroup =
  | "weapon_main"
  | "body"
  | "helmet"
  | "gloves"
  | "boots"
  | "shield"
  | "quiver"
  | "focus"
  | "amulet"
  | "ring"
  | "belt"
  | "flask"
  | "charm"
  | "jewel"
  | "arm"
  | "leg";

export const PLAYER_CONDS = [
  "on_full_life",
  "on_low_life",
  "on_low_mana",
  "during_flask",
  "during_mana_flask",
  "while_leeching",
  "while_moving",
  "sprinting",
  "majority_red_supports",
  "majority_green_supports",
  "majority_blue_supports",
  "dodge_rolled_recently",
  "while_surrounded",
  "weapon_set_one",
  "weapon_set_two",
  "while_frozen",
  "while_shocked",
  "while_poisoned",
  "on_elemental_ground",
  "while_mana_leeching",
] as const;

export const COMBAT_CONDS = [
  "on_full_es",
  "charm_active",
  "guard_active",
  "not_hit_recently",
  "been_hit_recently",
  "blocked_recently",
  "killed_recently",
  "critical_kill",
  "melee_hit_recently",
  "crit_recently",
  "banner_planted",
  "arcane_surge",
  "used_warcry_recently",
  "has_rage",
  "have_momentum",
  "has_ice_bite",
  "buff_lifetap",
  "impaled_recently",
  "shield_wall_slammed",
  "has_ally_in_presence",
  "companion_in_presence",
  "pack_commanded",
  "hit_enemy_recently",
  "stunned_recently",
  "stunned_enemy_recently",
  "stunned_with_two_handed_melee_recently",
  "heavy_stunned_enemy_recently",
  "chilled_enemy_recently",
  "ignited_enemy_recently",
  "shocked_enemy_recently",
] as const;

export const ENEMY_CONDS = [
  "enemy_magic",
  "enemy_rare",
  "enemy_rare_or_unique",
  "enemy_in_banner",
  "enemy_cursed",
  "enemy_marked",
  "enemy_bleeding",
  "enemy_ignited",
  "enemy_intimidated",
  "enemy_blinded",
  "enemy_hindered",
  "enemy_armour_broken",
  "enemy_low_life",
  "enemy_full_life",
  "enemy_maimed",
  "enemy_frozen",
  "enemy_immobilised",
  "enemy_dazed",
  "enemy_isolated",
  "enemy_stunned",
  "enemy_heavy_stunned",
  "enemy_unique",
] as const;

export const CONDITION_KEYS = [...PLAYER_CONDS, ...COMBAT_CONDS, ...ENEMY_CONDS] as const;
export type ConditionKey = (typeof CONDITION_KEYS)[number];

// These inputs distinguish an explicit zero from an unspecified event or resource state.
export const hasExplicitZero = (key: string) =>
  key.startsWith("seconds_since_") || ["missing_life_pct", "missing_mana_pct", "skill_life_cost", "demon_flame_stacks", "metres_moved_during_skill"].includes(key);

export interface ScenarioSpec {
  charm_event?: CharmEvent | null;
  projectile?: ProjectilePath | null;
  stolen_mods?: [string, number][];
  enemy_level?: number | null;
  enemy_armour?: number | null;
  enemy_evasion?: number | null;
  enemy_accuracy?: number | null;
  enemy_distance?: number | null;
  enemy_ailment_threshold?: number | null;
  enemy_phys_overwhelm?: number;
  base_resistance_penalty?: number;
  apply_crit_average?: boolean;
  armour_applies_to_elem?: boolean;
  enemy_resists?: [number, number, number, number, number];
  enemy_exposures?: [number, number, number, number, number];
  enemy_hit_damage?: [number, number, number, number, number] | null;
  conditions?: ConditionKey[];
  vars?: Record<string, number>;
  [key: string]: unknown;
}

export interface WeaponSpec {
  slot: SlotKind;
  base_phys_min: number;
  base_phys_max: number;
  base_aps: number;
  base_range_dm?: number;
  base_crit_pct: number;
  ignore_poison_cap?: boolean;
  base_poison_dps?: number;
}

export type ArmourOverride = [SlotKind, string, [number, number, number, number], ward?: number, quality?: number];

export interface BuildSpec {
  level: number;
  class_name?: string;
  base_life: number;
  base_mana: number;
  base_es: number;
  base_armour?: number;
  base_evasion?: number;
  base_block_chance?: number;
  skip_base_implicits?: boolean;
  import_unsupported?: UnsupportedEntry[];
  equipped_bases?: Array<[SlotKind, string]>;
  item_armour_overrides?: ArmourOverride[];
  allocated_passives?: number[];
  passive_attribute_choices?: Array<[number, string]>;
  passive_variant_overrides?: Array<[number, number]>;
  socketed_jewels?: Array<[number, SourcePacket[]]>;
  socketed_jewel_anoints?: Array<[number, number[]]>;
  radius_jewel_grants?: Array<[number, number, boolean, string, number]>;
  life_reserved_groups?: Array<[string, number, string[]]>;
  use_max_charges?: [boolean, boolean, boolean];
  skill_level?: [string, number] | null;
  skill_quality?: number;
  skill_corrupted?: boolean;
  corrupted_buffs?: string[];
  skill_set_index?: number;
  linked_supports?: string[];
  linked_support_levels?: Array<[string, number]>;
  active_buffs?: Array<[string, number]>;
  active_buff_qualities?: Array<[string, number]>;
  active_buff_supports?: Array<[string, string]>;
  active_minion?: [string, number, number] | null;
  squire_weapons?: WeaponSpec[];
  has_squire?: boolean;
  packets?: SourcePacket[];
  supports?: SupportSpec[];
  scenario?: ScenarioSpec;
  skill_base_multiplier?: number | null;
  skill_attack_speed_multiplier?: number | null;
  flask_quality?: Record<string, number>;
  weapon_quality?: [number, number];
  [key: string]: unknown;
}

export interface SourceDomain {
  kind: string;
  effect_id?: string;
  set_id?: string;
  slot?: SlotKind;
  locale?: string;
  [key: string]: unknown;
}

export interface SourceSlot {
  stat_id: string;
  value: number;
  is_local: boolean;
}

export interface SourceProvenance {
  charm?: { slot: number; quality: number; unique?: boolean };
  reflection?: [string, string];
  entity_id: string;
  origin: string;
  raw_text?: string | null;
  [key: string]: unknown;
}

export interface SourcePacket {
  instance_id: string;
  domain: SourceDomain;
  slots: SourceSlot[];
  provenance: SourceProvenance;
  [key: string]: unknown;
}

export interface SupportSpec {
  id: string;
  packet: SourcePacket;
}

export type ScenarioPatch =
  | { op: "set_condition"; condition: ConditionKey; active: boolean }
  | { op: "set_scenario_var"; var: string; value: number }
  | { op: "allocate_passive"; graph_id: number }
  | { op: "deallocate_passive"; graph_id: number };

export type SimulationPatch =
  | ScenarioPatch
  | { op: "add_packet"; packet: SourcePacket }
  | { op: "remove_packet"; instance_id: string }
  | { op: "add_support"; support: SupportSpec }
  | { op: "remove_support"; id: string }
  | { op: "equip_base"; slot: SlotKind; base_id: string }
  | { op: "unequip_base"; slot: SlotKind }
  | {
      op: "set_skill_group";
      skill_level: [string, number];
      skill_quality: number;
      skill_corrupted?: boolean;
      skill_set_index: number;
      linked_supports: string[];
      linked_support_levels: Array<[string, number]>;
      active_minion?: BuildSpec["active_minion"];
      has_squire: boolean;
    }
  | { op: "remove_linked_support" | "remove_buff"; id: string }
  | { op: "remove_jewel"; graph_id: number }
  | { op: "unequip_base_at"; index: number }
  | { op: "remove_squire_weapon"; slot: SlotKind };

export interface UnsupportedEntry {
  instance_id: string;
  stat_id: string;
  value: number;
  reason: string;
}

export interface CoverageGate {
  modeled_slots: number;
  no_combat_slots: number;
  unsupported: UnsupportedEntry[];
  ambiguous: string[];
}

export interface EvalReport extends Pick<SdkReport, "flasks" | "buff_stats" | "self_effects" | "skill_use"> {
  complete: boolean;
  metrics: Partial<Record<MetricId, number>>;
  coverage_gate: CoverageGate;
  source_stats?: Record<string, SourceSlot[]>;
  active_skill_stats: Record<string, [number, string]>;
  trigger_rates: Record<string, number>;
}

export interface BatchEvalResult {
  metric_ids: MetricId[];
  values: number[];
  complete: boolean[];
  unsupported_counts: number[];
  added_unsupported_counts: number[];
}

export interface WhatIfDelta {
  metric: string;
  before: number;
  after: number;
  delta: number;
  pct_change: number;
}

export interface WhatIfReport {
  complete: boolean;
  deltas: WhatIfDelta[];
  coverage_gate: CoverageGate;
}

export type PlanKind = "supports" | "passives" | "bases";

export interface TreeScope {
  class_starts: number[];
  start_node?: number;
  ascendancy_start?: number;
  weapon_sets?: [number[], number[], number[]];
  protected_ids?: number[];
}

export type TreeRequest = { scope: TreeScope } & (
  | { mode: "paths" }
  | { mode: "power"; metric: MetricId; include_small: boolean }
  | { mode: "refund"; metric: MetricId }
  | { mode: "route"; metric: MetricId; budget: number; reallocate: boolean }
);

export interface TreeRow {
  ids: number[];
  delta: number;
  per_point: number;
  pct_change: number;
  complete: boolean;
  added_unsupported: number;
}

export type TreeResult =
  | { mode: "paths"; paths: Record<number, number[]>; bridges: number[] }
  | { mode: "refund" | "power"; rows: TreeRow[] }
  | {
      mode: "route";
      added: number[];
      removed: number[];
      after: number;
      delta: number;
      pct_change: number;
      refund_delta: number;
      complete: boolean;
      steps: TreeRow[];
    };

export interface RankedCandidate {
  id: string;
  before: number;
  after: number;
  delta: number;
  pct_change: number;
  complete: boolean;
  unsupported_count: number;
  added_unsupported_count: number;
}

export interface CandidatePlanReport {
  metric: MetricId;
  baseline: number;
  baseline_complete: boolean;
  baseline_unsupported_count: number;
  ranked: RankedCandidate[];
  incomplete: RankedCandidate[];
}

export interface PlanRequest {
  build: BuildSpec;
  kind: PlanKind;
  candidates: Array<string | number | SupportSpec | { gem: string; buffs?: string[] }>;
  slot?: SlotKind;
  metric: MetricId;
  top_k: number;
}

export interface ImportSummary {
  level: number;
  class_name: string;
  ascendancy_name: string;
  main_skill: string;
  passive_count: number;
  equipped_bases_count: number;
  decoded_item_packets: number;
  unmatched_item_lines: number;
}

export interface ImportedBuild {
  build: BuildSpec;
  summary: ImportSummary;
}

export interface DecodeCandidate {
  stat_ids: string[];
  slots: SourceSlot[];
  template: string;
  any_local: boolean;
}

export type LineDecode =
  | ({ status: "resolved" } & DecodeCandidate)
  | { status: "ambiguous"; raw_line: string; candidates: DecodeCandidate[] }
  | { status: "unmatched"; raw_line: string };

export interface SampleBuild {
  id: string;
  title: string;
  level: number;
  code: string;
}

export interface HealthResponse {
  wasm_bound?: boolean;
  status: string;
  runtime: string;
  pack?: string;
  locale?: string;
}

export interface EngineAdapter {
  health(signal?: AbortSignal): Promise<HealthResponse>;
  eval(
    build: BuildSpec,
    metrics: MetricId[],
    signal?: AbortSignal,
  ): Promise<EvalReport>;
  evalBatch?(
    build: BuildSpec,
    patches: SimulationPatch[][],
    metrics: MetricId[],
    signal?: AbortSignal,
  ): Promise<BatchEvalResult>;
  whatIf(
    build: BuildSpec,
    patches: SimulationPatch[],
    metrics: MetricId[],
    signal?: AbortSignal,
  ): Promise<WhatIfReport>;
  planTree(build: BuildSpec, request: TreeRequest, signal?: AbortSignal): Promise<TreeResult>;
  plan(req: PlanRequest, signal?: AbortSignal): Promise<CandidatePlanReport>;
  importBuildCode(
    code: string,
    signal?: AbortSignal,
  ): Promise<PobImport>;
  importPlannerFile?(rawJson: string): Promise<PlannerImport>;
  exportPlannerFile?(doc: BuildDocument): Promise<PlannerExport>;
  exportBuildCode?(doc: BuildDocument): Promise<string>;
  importWeGameJson?(
    rawJson: string,
    signal?: AbortSignal,
  ): Promise<ImportedBuild>;
  decodeItemText?(
    text: string,
    locale: "en" | "zh-CN" | "zh-TW",
    slot: SlotKind,
    signal?: AbortSignal,
  ): Promise<LineDecode[]>;
  setLocale?(locale: "en" | "zh-CN" | "zh-TW"): Promise<void>;
  fetchSampleBuilds?(signal?: AbortSignal): Promise<SampleBuild[]>;
}

/* ── Decoupled UI Catalog schema (`pobr-pack --ui-catalog`) ── */

export interface UiAscendancy {
  id: string;
  name: string;
}

export interface UiClass {
  name: string;
  base_str: number;
  base_dex: number;
  base_int: number;
  start_node?: number;
  overrides?: Record<number, Pick<UiPassiveNode, "key" | "name" | "stats" | "icon">>;
  ascendancies: UiAscendancy[];
}

export type UiPassiveKind =
  | "normal"
  | "notable"
  | "keystone"
  | "jewel_socket"
  | "ascendancy_start"
  | "class_start";

export interface UiPassiveNode {
  id: number;
  key: string;
  name: string;
  kind: UiPassiveKind;
  is_attr?: boolean;
  asc?: string;
  x: number;
  y: number;
  icon?: string;
  stats?: string[];
  out?: number[];
}

export interface UiSkillEntry {
  id: string;
  base_id?: string;
  active_id?: string;
  name: string;
  is_support?: boolean;
  additional_granted_effects?: string[];
  reserves_life?: boolean;
  color: number;
  types?: string[];
  is_buff?: boolean;
  is_curse?: boolean;
  is_minion?: boolean;
  support_text?: string;
  allowed?: string[];
  excluded?: string[];
}

export interface UiBaseItem {
  id: string;
  name: string;
  slot_group: UiSlotGroup;
  drop_level: number;
  weapon?: [number, number, number, number];
  armour?: [number, number, number, number];
}

export interface UiMinionEntry {
  id: string;
  name: string;
  skill_count: number;
}

export interface UiCatalog {
  meta: {
    schema_version: number;
    game_patch: string;
    realm: string;
    facts_sha256: string;
  };
  classes: UiClass[];
  passives: UiPassiveNode[];
  skills: UiSkillEntry[];
  bases: UiBaseItem[];
  minions: UiMinionEntry[];
  stolen_mods?: string[];
  jewel_slots?: [number, number][];
}
