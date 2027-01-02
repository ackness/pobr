/** Shared browser and Worker contract for the Rust evaluator. */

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
  | "strength"
  | "dexterity"
  | "intelligence"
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
  | "minion_avg_hit"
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
  | "extra_combo_chance"
  | "max_fire_infusions"
  | "max_cold_infusions"
  | "max_lightning_infusions"
  | "infusion_duration_sec"
  | "infusion_retention_chance"
  | "extra_infusion_chance"
  | "melee_range"
  | "cooldown_uses"
  | "bleed_duration"
  | "shock_duration"
  | "freeze_duration";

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
  "unknown",
] as const;
export type SlotKind = (typeof SLOT_KINDS)[number];

export const LOCALE_CODES = ["en", "zh-CN", "zh-TW"] as const;
export type LocaleCode = (typeof LOCALE_CODES)[number];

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
  excluded?: UnsupportedEntry[];
  inactive?: UnsupportedEntry[];
  ambiguous: string[];
}

/** Optional inspection evidence. A route alone does not establish a numeric effect. */
export type SourceRoute =
  | { kind: "equipment_defence" | "displayed_defence" | "equipment_effect" | "equipment_slot" | "reflected_ring"
      | "sceptre_spirit" | "missing_spirit" | "gem_bonus" | "buff_effect" | "banner_maximum" | "unplanted_banner" | "granted_only"
      | "jewel_sockets" | "jewel_affinity" | "jewel_radius" | "jewel_anoint" }
  | { kind: "buff_link" | "granted_buff" | "outside_projection"; target: string }
  | { kind: "buff_gem"; target: string; level: number; quality: number }
  | { kind: "requires_grant"; stat: string }
  | { kind: "needs_input"; var: string };

export interface SourceSlot {
  stat_id: string;
  value: number;
  is_local: boolean;
}

export const ARROWS = ["crescendo", "splinter", "reversing", "diamond", "covetous", "blunt"] as const;
export interface ProjectilePath {
  /** Saved observations round-trip, but never alter calculated damage. */
  arrow?: (typeof ARROWS)[number] | null;
  pierced?: number;
  chained?: number;
  forked?: boolean;
  terrain_chain?: boolean;
}

export const CHARM_EVENTS = [
  "freeze", "bleed", "poison", "ignite", "shock", "stun", "slow",
  "fire_hit", "cold_hit", "lightning_hit", "chaos_hit", "rare_or_unique_kill", "curse",
] as const;
export type CharmEvent = (typeof CHARM_EVENTS)[number];

export interface FlaskReport {
  base_index: number;
  charm_slot?: number;
  base_id: string;
  max_charges: number;
  charges_used: number;
  uses_from_full: number;
  charges_per_minute: number;
  charge_gain_mult: number;
  duration_seconds: number;
  life: number;
  mana: number;
  instant_pct: number;
  trigger: CharmEvent | null;
  triggered: boolean;
  on_use?: Record<string, number>;
  kill_charges?: Record<string, [onKill: number, afterFourSeconds: number]>;
  continuous?: Record<string, number>;
}

export type ScenarioSource = "explicit" | "derived" | "assumed" | "missing";

/** Physical, fire, cold, lightning, chaos, in that order. */
export type HitDamage = [number, number, number, number, number];

export interface HitStageBound {
  entry: HitDamage;
  after_flat: HitDamage;
  after_skill_conversion: HitDamage;
  after_global_conversion: HitDamage;
  /** Inherent extra damage after global conversion, excluding the converted base. */
  inherent_gains: HitDamage;
  /** Extra damage from the converted base, excluding inherent gains. */
  global_gains: HitDamage;
  after_all_gains: HitDamage;
  after_scaling: HitDamage;
}

export interface HitStageTrace {
  min: HitStageBound;
  max: HitStageBound;
  /** Expected roll including luck and endpoint selection, before critical scaling. */
  pre_crit_roll: HitDamage;
  unscalable_phys: number;
}

export interface HitBreakdown {
  slot: SlotKind;
  /** Primary hit only. Omitted on older reports or if any stage is non-finite. */
  first_hit_stages?: HitStageTrace;
  before_mitigation: HitDamage;
  after_mitigation: HitDamage;
  hit_chance: number;
  /** Includes misses, before repeats. */
  average_hit: number;
  sequence_damage: number;
}

/** One direct attack under the selected conditions, excluding damage over time. */
export interface AttackSample {
  empowered: boolean;
  first_hit: number;
  expected_repeats: number;
  damage_per_use: number;
  uses_per_second: number;
}

export interface BarrageComparison {
  /** Activation time and upfront costs are in buff_stats[buff_id]. */
  buff_id: string;
  without_barrage: AttackSample;
  with_barrage: AttackSample;
  stored_uses: number;
  cooldown_seconds?: number;
  /** Single-use recharge after server tick rounding, independent of stored uses. */
  recharge_per_second: number;
}

export type SpiritStatus = "within_budget" | "over_budget" | "unknown";

export type SkillExecutor = "trigger" | "clone" | "companion";

export interface WeaponSetSelection {
  saved: 1 | 2 | 3;
  effective: 1 | 2 | 3;
}

export type ReservationIssue = { group_id: string; skill_id: string } & (
  | { reason: "missing_group" | "ambiguous_group" | "too_many_gems" | "unknown_owner" |
      "missing_level" | "missing_count" | "missing_monster" | "unknown_monster" |
      "unknown_monster_cost" | "invalid_conversion" | "invalid_modifier" }
  | { reason: "invalid_gem" | "duplicate_link" | "inapplicable_support" | "inapplicable_skill"; link_id: string }
  | { reason: "conflicting_support"; link_id: string; other_id: string }
);

export type ReservationLink = { skill_id: string; added_spirit: number } & (
  | { kind: "active"; executor?: SkillExecutor }
  | { kind: "support"; owner_eligible: boolean; claims: string[]; multiplier: number; life_percent_per_spirit: number }
);

/** The player pays the group cost once, even when several effects claim a link. */
export interface ReservationBreakdown {
  group_id: string;
  skill_id: string;
  resource: "spirit" | "life";
  level: number;
  quality: number;
  count: number;
  paid_count: number;
  base_spirit: number;
  added_spirit: number;
  base_percent: number;
  support_multiplier: number;
  amount_multiplier: number;
  efficiency_multiplier: number;
  life_percent_per_spirit: number;
  unrounded_per_paid: number;
  unrounded_per_free: number;
  fixed: number;
  unrounded_percent: number;
  percent: number;
  all_weapon_sets: boolean;
  sets?: [boolean, boolean, boolean];
  waiver?: "item" | "passive";
  monster?: string;
  monster_name?: string;
  links: ReservationLink[];
}

export interface SpiritBudget {
  weapon_sets?: WeaponSetSelection;
  /** A lower bound, even if a different group has an unknown price. */
  known_reserved?: number;
  known_fixed?: number;
  known_percent?: number;
  percent_cost?: number;
  minimum_shortfall?: number;
  issues?: ReservationIssue[];
  /** Only present on detailed evaluations. Includes waived and Life-converted costs. */
  breakdown?: ReservationBreakdown[];
  status: SpiritStatus;
  total: number | null;
  reserved: number | null;
  remaining: number | null;
  /** Fixed points and optional percent of the total pool. Percentages round together. */
  groups: Array<{ group_id: string; skill_id: string; count: number; spirit: number; percent?: number }>;
  unknown_groups: string[];
}

export interface ScenarioRequirement {
  field: string;
  sources: UnsupportedEntry[];
  /** Only metrics explicitly blocked by this field. Other changes require a second evaluation. */
  blocked: MetricId[];
}

/** Group the engine's evidence without inferring numeric dependencies from stat names. */
export function scenarioRequirements(report: Pick<EvalReport, "coverage_gate" | "unavailable_metrics">) {
  const groups = new Map<string, ScenarioRequirement>();
  const prefix = "missing_scenario_input:";
  function group(reason: string) {
    if (!reason.startsWith(prefix) || reason.length === prefix.length) return;
    const field = reason.slice(prefix.length);
    let entry = groups.get(field);
    if (!entry) {
      entry = { field, sources: [], blocked: [] };
      groups.set(field, entry);
    }
    return entry;
  }
  for (const source of report.coverage_gate.unsupported) group(source.reason)?.sources.push(source);
  for (const [id, reason] of Object.entries(report.unavailable_metrics ?? {})) {
    if (reason) group(reason)?.blocked.push(id as MetricId);
  }
  return [...groups.values()];
}

export interface EvalReport {
  /** Absent when the build has no active group projection. */
  spirit_budget?: SpiritBudget;
  /** These numeric cells are compatibility placeholders. */
  unavailable_metrics?: Partial<Record<MetricId, string>>;
  /** Hosted action context. Check coverage for invalid links. */
  skill_executor?: SkillExecutor;
  /** Optional reserving socket when the selected action has a separate owner. */
  reservation_owner?: string;
  trigger_status?: "observed" | "scheduled" | "energy" | "missing" | "inhibited" | "insufficient_capacity" | "invalid_group";
  scenario_sources?: Record<string, ScenarioSource>;
  condition_sources?: Record<string, ScenarioSource>;
  linked_supports?: string[];
  skill_level?: [string, number];
  active_skill_effect?: string;
  skill_use?: Record<string, number>;
  flasks?: FlaskReport[];
  buff_stats?: Record<string, Record<string, number>>;
  self_effects?: Record<string, Record<string, number>>;
  derived_conditions?: string[];
  relevant_conditions?: string[];
  relevant_vars?: string[];
  complete: boolean;
  metrics: Partial<Record<MetricId, number>>;
  coverage_gate: CoverageGate;
  source_stats?: Record<string, SourceSlot[]>;
  source_routes?: Record<string, SourceRoute[]>;
  hit_breakdown?: HitBreakdown[];
  barrage_comparison?: BarrageComparison;
  active_skill_stats: Record<string, [number, string]>;
  trigger_rates: Record<string, number>;
}

export interface BatchEvalResult {
  /** Sparse indices into the row-major values array. */
  unavailable_indices?: number[];
  metric_ids: MetricId[];
  values: number[];
  complete: boolean[];
  unsupported_counts: number[];
  excluded_counts?: number[];
  inactive_counts?: number[];
  added_unsupported_counts: number[];
}

export interface TreeScope {
  class_starts: number[];
  start_node?: number;
  ascendancy_start?: number;
  weapon_sets?: [number[], number[], number[]];
  protected_ids?: number[];
}

export type TreeRequest = { scope?: Partial<TreeScope> } & (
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
  spirit_status?: SpiritStatus;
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
  baseline_spirit_status?: SpiritStatus;
  metric: MetricId;
  baseline: number;
  baseline_complete: boolean;
  baseline_unsupported_count: number;
  ranked: RankedCandidate[];
  incomplete: RankedCandidate[];
}

export interface MetricDelta {
  metric: MetricId;
  before: number;
  after: number;
  delta: number;
  pct_change: number;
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

export interface ParsedGemMeta {
  count?: number;
  skillId: string;
  corrupted?: boolean;
  gemId?: string;
  nameSpec: string;
  level: number;
  quality: number;
  enabled: boolean;
  statSetIndex: number;
  isSupport: boolean;
  skillMinion?: string;
  pobMinionKey?: string;
  skillMinionSkill?: number;
}

export interface ParsedSkillGroup {
  id: string;
  label: string;
  slot?: string;
  source?: string;
  enabled: boolean;
  includeInFullDps?: boolean;
  mainActiveSkill: number;
  sets?: [boolean, boolean, boolean] | null;
  gems: ParsedGemMeta[];
}

export interface ImportedBuild<T = Record<string, unknown>> {
  build: T;
  summary: ImportSummary;
  meta: Record<string, unknown> & {
    mainSocketGroup: number;
    activeWeaponSet: 1 | 2 | 3;
    hasNativeInputs: boolean;
    name: string;
    notes: string;
    plannerSource?: string | null;
    skillGroups: ParsedSkillGroup[];
    weaponSetNodes: [number[], number[], number[]];
    slotItemIds?: Record<string, string>;
    vaultItems?: Record<string, string>;
  };
}

export interface PlannerExport {
  json: string;
  warnings: string[];
}

export interface WhatIfReport {
  complete: boolean;
  deltas: MetricDelta[];
  coverage_gate: CoverageGate;
}

export const CATALOG_KINDS = ["skills", "supports", "passives", "bases", "monsters"] as const;
export type CatalogKind = typeof CATALOG_KINDS[number];

export interface CatalogQuery {
  kind?: CatalogKind;
  query?: string;
  tags?: string[];
  slot?: SlotKind;
  limit?: number;
}

export interface PassiveUnlockConstraint {
  ascendancy?: string;
  nodes?: number[];
}

export interface CatalogItem {
  id: string;
  name: string;
  kind: CatalogKind;
  tags?: string[];
  detail:
    | { kind: "monster" }
    | {
        kind: "skill";
        base_id?: string;
        base_skill_effect?: string;
        colour?: number;
        allowed?: string[];
        gem_families?: string[];
        is_lineage?: boolean;
        uncraftable_gem?: boolean;
      }
    | {
        kind: "passive";
        graph_id: number;
        stats?: [string, number][];
        unlock_constraint?: PassiveUnlockConstraint;
        is_blighted?: boolean;
        is_free?: boolean;
        granted_passive_points?: number;
        weapon_passive_points?: number;
      }
    | {
        kind: "base";
        drop_level: number;
        weapon_dps?: [number, number, number, number];
        armour?: [number, number, number, number];
        max_sockets?: number;
        req_str?: number;
        req_dex?: number;
        req_int?: number;
        granted_skills?: string[];
      };
}

export interface CatalogPage {
  kind: CatalogKind;
  total: number;
  items: CatalogItem[];
}

export interface SkillLevelSummary {
  level: number;
  base_mana_cost: number;
  cost_multiplier: number;
  reservation_multiplier: number;
  spirit_reservation: number;
  cast_time_ms: number;
  attack_time_ms: number;
  attack_speed_multiplier_pct: number;
  cooldown_ms: number;
  stored_uses: number;
  attack_multiplier?: number;
  attack_crit_chance_pct?: number;
  spell_crit_chance_pct?: number;
  other_costs?: [string, number][];
  level_stats?: [string, number][];
}

export interface SkillDetailReport {
  effect_id: string;
  set_index: number;
  available_sets: number[];
  active_id?: string;
  base_id?: string;
  name: string;
  is_support: boolean;
  support_colour: number;
  gem_families?: string[];
  is_lineage?: boolean;
  uncraftable_gem?: boolean;
  gem_tags?: string[];
  skill_types?: string[];
  allowed_skill_types?: string[];
  excluded_skill_types?: string[];
  added_skill_types?: string[];
  constant_stats?: [string, number][];
  quality_stats?: [string, number][];
  levels: SkillLevelSummary[];
}

export type TargetRef =
  | { kind: "slot"; slot: string }
  | { kind: "passive"; graph_id: number }
  | { kind: "jewel_socket"; graph_id: number }
  | { kind: "skill"; skill_id: string; group_id?: string }
  | { kind: "scenario_field"; field: string }
  | { kind: "coverage"; category: string }
  | { kind: "source"; instance_id: string };

export interface InspectReport {
  complete: boolean;
  character: {
    name?: string;
    class_name: string;
    ascendancy?: string;
    level: number;
    active_weapon_set: number;
    meta_present: boolean;
  };
  skills: {
    main_skill_id?: string;
    main_skill_name?: string;
    main_skill_level?: number;
    main_skill_quality: number;
    linked_supports: string[];
    active_buffs: [string, number][];
    skill_groups?: { id: string; label: string; enabled: boolean; slot?: string; gems: string[] }[];
  };
  gear: { slot: string; label: string; base_id?: string; target_ref: TargetRef }[];
  passives: {
    total_allocated: number;
    ascendancy_allocated: number;
    jewel_sockets: { graph_id: number; name: string; kind: string; target_ref: TargetRef }[];
    keystones: { graph_id: number; name: string; kind: string; target_ref: TargetRef }[];
    notables: { graph_id: number; name: string; kind: string; target_ref: TargetRef }[];
  };
  metrics: Partial<Record<MetricId, number>>;
  coverage: {
    modeled_slots: number;
    no_combat_slots: number;
    unsupported_count: number;
    excluded_count?: number;
    inactive_count?: number;
    ambiguous_count: number;
    missing_scenario_inputs: string[];
    by_category: Record<string, number>;
  };
  coverage_gate: CoverageGate;
}

export interface DiagnosticFinding {
  severity: "error" | "warn" | "info";
  code: string;
  target_ref: TargetRef;
  value?: number;
  target?: number;
  count?: number;
  field?: string;
}

export interface DiagnoseReport {
  complete: boolean;
  primary_damage_metric: MetricId;
  findings: DiagnosticFinding[];
  top_impacts?: {
    kind: string;
    id: string;
    baseline: number;
    without: number;
    impact: number;
    impact_pct: number;
    complete: boolean;
  }[];
  refundable_passives?: TreeRow[];
  coverage_gate: CoverageGate;
}

export interface BuildDiffReport {
  base_complete: boolean;
  target_complete: boolean;
  base_unsupported_count: number;
  target_unsupported_count: number;
  base_excluded_count?: number;
  base_inactive_count?: number;
  target_excluded_count?: number;
  target_inactive_count?: number;
  deltas: MetricDelta[];
  passives_added: number[];
  passives_removed: number[];
  bases_added: [SlotKind, string][];
  bases_removed: [SlotKind, string][];
  supports_added: string[];
  supports_removed: string[];
  buffs_added: string[];
  buffs_removed: string[];
  main_skill_change?: [string | null, string | null];
}

export interface ApplyPatchesReport<T = Record<string, unknown>> {
  complete: boolean;
  what_if: WhatIfReport;
  build: T;
}

/** Raw wasm-bindgen module surface exported by `pobr-wasm`. */
export interface PobrWasmBindings {
  coreVersion?(): string;
  loadPack(packBytes: Uint8Array): string;
  loadLocalePack(localeBytes: Uint8Array): string;
  openSession(buildJson: string): number;
  applyPatch(sessionId: number, patchJson: string): void;
  evalSession(sessionId: number, metricsJson: string): string;
  evalBatch(sessionId: number, patchesJson: string, metricsJson: string): string;
  whatIf(sessionId: number, patchesJson: string, metricsJson: string): string;
  inspectSession(sessionId: number, metaJson: string, locale: string): string;
  diagnoseSession(sessionId: number, metaJson: string, locale: string, deep: boolean): string;
  diffSessions(baseSessionId: number, targetSessionId: number, metricsJson: string): string;
  applyPatches(sessionId: number, patchesJson: string, metricsJson: string): string;
  searchCatalog(kindJson: string, queryJson: string, locale: string): string;
  skillDetail(effectId: string, setIndex: number, levelsJson: string, locale: string): string;
  planSupports(
    sessionId: number,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  planTree(sessionId: number, requestJson: string): string;
  planPassives(
    sessionId: number,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  planBaseItems(
    sessionId: number,
    slotJson: string,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  decodeItemText(text: string, localeJson: string, slotJson: string): string;
  decodeBuildCode(code: string): string;
  importBuildCode(code: string): string;
  importPlannerFile(json: string): string;
  importWeGameJson(json: string): string;
  exportBuildCode(doc: string): string;
  exportPlannerFile(doc: string): string;
  closeSession(sessionId: number): boolean;
}

export class PobrSession {
  constructor(
    private readonly wasm: PobrWasmBindings,
    public readonly id: number,
  ) {}

  applyPatch(patch: unknown): void {
    this.wasm.applyPatch(this.id, JSON.stringify(patch));
  }

  eval(metrics: MetricId[]): EvalReport {
    return JSON.parse(this.wasm.evalSession(this.id, JSON.stringify(metrics)));
  }

  evalBatch(patches: unknown[][], metrics: MetricId[]): BatchEvalResult {
    return JSON.parse(
      this.wasm.evalBatch(this.id, JSON.stringify(patches), JSON.stringify(metrics)),
    );
  }

  whatIf(patches: unknown[], metrics: MetricId[]): WhatIfReport {
    return JSON.parse(
      this.wasm.whatIf(this.id, JSON.stringify(patches), JSON.stringify(metrics)),
    );
  }

  inspect(meta?: unknown, locale = "en"): InspectReport {
    return JSON.parse(
      this.wasm.inspectSession(this.id, meta ? JSON.stringify(meta) : "", locale),
    );
  }

  diagnose(meta?: unknown, locale = "en", deep = false): DiagnoseReport {
    return JSON.parse(
      this.wasm.diagnoseSession(this.id, meta ? JSON.stringify(meta) : "", locale, deep),
    );
  }

  applyPatches(patches: unknown[], metrics: MetricId[] = []): ApplyPatchesReport {
    return JSON.parse(
      this.wasm.applyPatches(this.id, JSON.stringify(patches), JSON.stringify(metrics)),
    );
  }

  planSupports(candidates: unknown[], metric: MetricId, topK = 10): CandidatePlanReport {
    return JSON.parse(
      this.wasm.planSupports(
        this.id,
        JSON.stringify(candidates),
        JSON.stringify(metric),
        topK,
      ),
    );
  }

  planTree(request: TreeRequest): TreeResult {
    return JSON.parse(this.wasm.planTree(this.id, JSON.stringify(request)));
  }

  planPassives(candidateGraphIds: number[], metric: MetricId, topK = 10): CandidatePlanReport {
    return JSON.parse(
      this.wasm.planPassives(
        this.id,
        JSON.stringify(candidateGraphIds),
        JSON.stringify(metric),
        topK,
      ),
    );
  }

  planBaseItems(
    slot: SlotKind,
    candidateBaseIds: string[],
    metric: MetricId,
    topK = 10,
  ): CandidatePlanReport {
    return JSON.parse(
      this.wasm.planBaseItems(
        this.id,
        JSON.stringify(slot),
        JSON.stringify(candidateBaseIds),
        JSON.stringify(metric),
        topK,
      ),
    );
  }

  close(): boolean {
    return this.wasm.closeSession(this.id);
  }
}

export class PobrClient {
  constructor(private readonly wasm: PobrWasmBindings) {}

  loadPack(packBytes: Uint8Array): Record<string, unknown> {
    return JSON.parse(this.wasm.loadPack(packBytes));
  }

  loadLocalePack(localeBytes: Uint8Array): Record<string, unknown> {
    return JSON.parse(this.wasm.loadLocalePack(localeBytes));
  }

  openSession(build: unknown): PobrSession {
    const id = this.wasm.openSession(JSON.stringify(build));
    return new PobrSession(this.wasm, id);
  }

  diffSessions(baseId: number, targetId: number, metrics: MetricId[] = []): BuildDiffReport {
    return JSON.parse(this.wasm.diffSessions(baseId, targetId, JSON.stringify(metrics)));
  }

  searchCatalog(kind: CatalogKind, query: CatalogQuery = {}, locale = "en"): CatalogPage {
    return JSON.parse(
      this.wasm.searchCatalog(JSON.stringify(kind), JSON.stringify(query), locale),
    );
  }

  skillDetail(
    effectId: string,
    setIndex = 0,
    levels: number[] = [],
    locale = "en",
  ): SkillDetailReport {
    return JSON.parse(
      this.wasm.skillDetail(effectId, setIndex, JSON.stringify(levels), locale),
    );
  }

  decodeItemText(text: string, locale: LocaleCode, slot: SlotKind): unknown {
    return JSON.parse(
      this.wasm.decodeItemText(text, JSON.stringify(locale), JSON.stringify(slot)),
    );
  }

  exportBuildCode(document: unknown): string {
    return this.wasm.exportBuildCode(JSON.stringify(document));
  }

  exportPlannerFile(document: unknown): PlannerExport {
    return JSON.parse(this.wasm.exportPlannerFile(JSON.stringify(document)));
  }

  decodeBuildCode(code: string): unknown {
    return JSON.parse(this.wasm.decodeBuildCode(code));
  }

  importBuildCode(code: string): ImportedBuild {
    return JSON.parse(this.wasm.importBuildCode(code));
  }

  importPlannerFile(json: string): ImportedBuild {
    return JSON.parse(this.wasm.importPlannerFile(json));
  }

  importWeGameJson(json: string): ImportedBuild {
    return JSON.parse(this.wasm.importWeGameJson(json));
  }
}

export function createWasmClient(wasm: PobrWasmBindings): PobrClient {
  return new PobrClient(wasm);
}
