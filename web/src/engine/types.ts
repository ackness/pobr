export const METRIC_IDS = [
  "combined_dps",
  "combined_aps",
  "main_hand_aps",
  "off_hand_aps",
  "main_hand_avg_hit",
  "off_hand_avg_hit",
  "projectile_count",
  "ignite_mult",
  "ignite_dps",
  "poison_dps",
  "total_trigger_rate",
  "max_life",
  "max_mana",
  "max_es",
  "armour",
  "evasion",
  "fire_res",
  "cold_res",
  "lightning_res",
  "chaos_res",
  "phys_max_hit",
  "fire_max_hit",
  "cold_max_hit",
  "lightning_max_hit",
  "chaos_max_hit",
  "crit_chance",
  "crit_mult",
] as const;

export type MetricId =
  | (typeof METRIC_IDS)[number]
  | "chaos_es_absorbed"
  | "chaos_life_taken"
  | "ally_in_presence_bonus_damage"
  | "ally_out_of_presence_bonus_damage";

export const PRIMARY_METRICS: readonly MetricId[] = [
  "combined_dps",
  "combined_aps",
  "max_life",
  "max_mana",
  "max_es",
];

export const COMBAT_METRICS: readonly MetricId[] = [
  "main_hand_avg_hit",
  "off_hand_avg_hit",
  "main_hand_aps",
  "off_hand_aps",
  "projectile_count",
  "ignite_dps",
  "ignite_mult",
  "poison_dps",
  "total_trigger_rate",
];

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

export const CONDITION_KEYS = [
  "on_full_life",
  "on_low_life",
  "on_low_mana",
  "during_flask",
  "during_mana_flask",
  "while_leeching",
  "not_hit_recently",
  "blocked_recently",
  "melee_hit_recently",
  "crit_recently",
  "enemy_marked",
  "enemy_immobilised",
  "enemy_frozen",
  "enemy_dazed",
  "enemy_cursed",
  "while_frozen",
  "while_shocked",
  "on_elemental_ground",
] as const;

export type ConditionKey = (typeof CONDITION_KEYS)[number];

export interface ScenarioSpec {
  enemy_level?: number;
  enemy_armour?: number;
  conditions?: ConditionKey[];
  vars?: Record<string, number>;
}

export interface BuildSpec {
  level: number;
  base_life: number;
  base_mana: number;
  base_es: number;
  equipped_bases?: Array<[SlotKind, string]>;
  allocated_passives?: number[];
  supports?: SupportSpec[];
  scenario?: ScenarioSpec;
  skill_base_multiplier?: number;
  skill_attack_speed_multiplier?: number;
  [key: string]: unknown;
}

export interface SourceDomain {
  kind: string;
  effect_id?: string;
  set_id?: string;
  [key: string]: unknown;
}

export interface SourceSlot {
  stat_id: string;
  value: number;
  is_local: boolean;
}

export interface SourceProvenance {
  entity_id: string;
  origin: string;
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

export type BuildPatch =
  | { op: "add_packet"; packet: SourcePacket }
  | { op: "remove_packet"; instance_id: string }
  | { op: "add_support"; support: SupportSpec }
  | { op: "remove_support"; id: string }
  | { op: "set_condition"; condition: ConditionKey; active: boolean }
  | { op: "set_scenario_var"; var: string; value: number }
  | { op: "allocate_passive"; graph_id: number }
  | { op: "deallocate_passive"; graph_id: number }
  | { op: "equip_base"; slot: SlotKind; base_id: string }
  | { op: "unequip_base"; slot: SlotKind };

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

export interface EvalReport {
  complete: boolean;
  metrics: Partial<Record<MetricId, number>>;
  coverage_gate: CoverageGate;
  active_skill_stats: Record<string, [number, string]>;
  trigger_rates: Record<string, number>;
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

export interface RankedCandidate {
  id: string;
  before: number;
  after: number;
  delta: number;
  pct_change: number;
  complete: boolean;
  unsupported_count: number;
}

export interface CandidatePlanReport {
  metric: MetricId;
  baseline: number;
  baseline_complete: boolean;
  ranked: RankedCandidate[];
  incomplete: RankedCandidate[];
}

export interface PlanRequest {
  build: BuildSpec;
  kind: PlanKind;
  candidates: Array<string | number | SupportSpec>;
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

export interface SampleBuild {
  id: string;
  title: string;
  level: number;
  code: string;
}

export interface HealthResponse {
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
  whatIf(
    build: BuildSpec,
    patches: BuildPatch[],
    metrics: MetricId[],
    signal?: AbortSignal,
  ): Promise<WhatIfReport>;
  plan(req: PlanRequest, signal?: AbortSignal): Promise<CandidatePlanReport>;
  importBuildCode(
    code: string,
    signal?: AbortSignal,
  ): Promise<ImportedBuild>;
  fetchSampleBuilds?(signal?: AbortSignal): Promise<SampleBuild[]>;
}
