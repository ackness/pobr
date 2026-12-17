// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

import type { BreakdownActor, SlotIssue } from './request.js';

export type AilmentBreakdown = {
/**
 * The non-critical and critical hit the ailment is applied by (the
 * damage types that can apply it, before the enemy's mitigation), taken
 * at `damage_roll` percent of the damage range.
 */
source_hit: number, source_crit: number,
/**
 * 50 = the average hit. Higher when more instances are applied than can
 * be active, because only the strongest ones count.
 */
damage_roll: number,
/**
 * The percentage of instances applied by a critical hit: the step's
 * starting hit is `source_hit` and `source_crit` averaged with this share.
 */
crit_share: number,
/**
 * The chance for a hit to apply the ailment, in percent.
 */
apply_chance: number,
/**
 * Estimated contribution of earlier hits in percentage points, capped at 100.
 */
prior_flammability?: number,
/**
 * The chance to hit, in percent.
 */
hit_chance: number,
/**
 * How long one instance lasts, in seconds: its duration stretched by
 * the enemy and divided by the `ailment_rate` step (damage dealt faster
 * ends sooner).
 */
duration: number,
/**
 * Hits per second (uses per second and the skill's damage per second multiplier).
 */
hits_per_second: number,
/**
 * `hit_chance × apply_chance × duration × hits_per_second`: the average
 * number of instances on the enemy. `0` when the skill has no hit rate;
 * the steps then use `chance_to_apply` instead of `active_stacks`.
 */
stacks: number,
/**
 * The most instances that deal damage at once. The `active_stacks` step
 * multiplies by the smaller of `stacks` and this.
 */
max_stacks: number,
/**
 * `source_hit` and `source_crit` per damage type that can apply the
 * ailment; the rows add up to the two totals.
 */
source: Array<AilmentSourceRow>,
/**
 * `duration` before modifiers, in seconds, and the multiplier from how
 * fast effects expire on the enemy: `duration` is `base_duration`
 * scaled by the `duration_mods` lines, times `enemy_duration`, divided
 * by `rate`.
 */
base_duration: number, enemy_duration: number,
/**
 * How much faster the ailment deals its damage (the `ailment_rate`
 * step): the same damage in less time.
 */
rate: number,
/**
 * The player's lines behind `apply_chance` (the ailment's own chance
 * name and `AilmentChance`), `duration`, the `ailment_effect` step and
 * the `ailment_rate` step, inactive lines included. Modifiers on the
 * enemy that add to these are not listed.
 */
chance_mods: Array<BreakdownMod>, duration_mods: Array<BreakdownMod>, effect_mods: Array<BreakdownMod>, rate_mods: Array<BreakdownMod>, };

export type AilmentSourceRow = {
/**
 * `Physical` / `Fire` / `Cold` / `Lightning` / `Chaos`.
 */
damage_type: string, hit: number, crit: number, };

export type Breakdown = { kind?: DetailKind, sources?: Array<SourceDetail>, derived?: DerivedDetail,
/**
 * The actor whose modifiers and formula this breakdown describes.
 */
actor?: BreakdownActor,
/**
 * The active BASE mod-line total (no class/base injection).
 */
base_total: number,
/**
 * The active INC mod-line total (in percentage points).
 */
inc_total: number,
/**
 * The product of the active MORE mod lines, as a multiplier (`1.0` when there are none).
 */
more_total: number,
/**
 * The per-mod-line source list, inactive lines included.
 */
mods: Array<BreakdownMod>,
/**
 * How the calculation gets from the starting value to the displayed
 * stat (`null` = the steps are not available for this stat).
 */
formula: BreakdownFormula | null,
/**
 * `TotalHitAvg` only: how each damage type of the hit is built.
 */
damage?: HitDamageTable,
/**
 * `TotalDPS` only: the `enemy_mitigation` step per damage type.
 */
mitigation?: Array<HitMitigationRow>,
/**
 * `TotalDotDPS` only: the `skill_dot` step per damage type.
 */
skill_dot?: Array<SkillDotRow>,
/**
 * `IgniteDPS` / `BleedDPS` / `PoisonDPS` only: the hit the ailment comes
 * from and how many instances are active.
 */
ailment?: AilmentBreakdown,
/**
 * `ActionRate` / `TotalDPS` only: the cycle behind the `reload` step.
 */
reload?: ReloadBreakdown,
/**
 * `Armour` / `Evasion` / `EnergyShield` only: the `slot_scaled` step
 * per item slot. The `extra` amounts add up to that step's operand.
 */
slots?: Array<DefenceSlotBreakdown>,
/**
 * Two weapon passes only, for the stats each pass computes on its own
 * (`ActionRate`, `HitChance`, `CritChance`, `CritMultiplier`,
 * `TotalHitAvg`, `TotalDPS` and an ailment both hands apply): main hand
 * then off hand. `formula` then holds the steps that merge the two
 * hands' values, and `damage` / `mitigation` / `ailment` are per hand.
 */
hands?: Array<HandBreakdown>, };

export type BreakdownFormula = { steps: Array<BreakdownFormulaStep>,
/**
 * The displayed stat value the steps end at.
 */
value: number, };

export type BreakdownFormulaStep = {
/**
 * `base` / `flat` / `enemy_flat` / `converted` / `increased` / `more` / `added_time` /
 * `action_speed` / `override` / `cap` / `cooldown_cap` /
 * `server_tick_cap` / `floor` / `bonus_to_multiplier` / `gear_adjusted` /
 * `gained` / `slot_scaled` / `flat_after` / `round` / `truncate` / `hit_chance` /
 * `lucky` / `bifurcate` / `inevitable` / `inevitable_penalty` /
 * `bifurcate_bonus` / `enemy_increased` / `accuracy_rating` /
 * `vs_evasion` / `always_hits` / `enemy_block` / `non_crit_hit` /
 * `crit_hits` / `average_hit` / `enemy_mitigation` / `uses_per_second` /
 * `chance_to_hit` / `dps_multiplier` / `skill_dot` / `poison_dps` /
 * `ignite_dps` / `bleed_dps` / `hit_dps` / `dot_dps` /
 * `culling_strike` / `enemy_life_reservation` / `ailment_source` /
 * `per_second` / `active_stacks` / `chance_to_apply` / `ailment_effect` /
 * `ailment_rate` / `enemy_increase_added` / `never_crit` /
 * `no_crit_bonus` / `main_hand` / `off_hand_average` / `off_hand_added` /
 * `off_hand_either` / `off_hand_alternating` / `stronger_hand` /
 * `stronger_share` / `weaker_hand` / `reload` / `hit_interval`.
 */
op: FormulaOp,
/**
 * The amount the step applies (percentage points for `increased`,
 * `converted`, `hit_chance`, `enemy_block`, `inevitable_penalty`,
 * `bifurcate_bonus` and `enemy_increased`, the enemy's evasion for
 * `vs_evasion`, a multiplier for `more` and `action_speed`, seconds
 * for `added_time`, the limit for caps and the floor, the number of
 * rolls for `lucky` and `bifurcate`, the percentage of hits that crit
 * for `crit_hits`, the chance to hit for `chance_to_hit`, a multiplier for `enemy_mitigation`,
 * `uses_per_second`, `dps_multiplier`, `ailment_effect` and `ailment_rate`,
 * the starting damage per second for `skill_dot` and `hit_dps`, the hit the
 * ailment starts from for `ailment_source`, the percentage of it dealt per
 * second for `per_second`, the number of instances for `active_stacks`, the
 * chance in percent for `chance_to_apply`, the enemy's increase in
 * percentage points for `enemy_increase_added`, the value the step sets
 * for `never_crit` and `no_crit_bonus`, a hand's own value for
 * `main_hand`, the `off_hand_*` steps, `stronger_hand` and
 * `weaker_hand`, the percentage of instances from the stronger hand for
 * `stronger_share`, a multiplier for `reload`, the seconds before a
 * target can be hit again for `hit_interval`, the amount added otherwise).
 */
operand: number,
/**
 * The running value after the step.
 */
result: number, };

export type BreakdownMod = {
/**
 * `BASE` / `INC` / `MORE` / `FLAG` / `OVERRIDE` / `LIST`.
 */
mod_type: BreakdownModType,
/**
 * The numeric view (`null` for Flag/Text mod lines). For an active
 * BASE/INC/MORE line this is the applied number (per-stat scaling and
 * shared caps included); an inactive line keeps its stored number.
 */
value: number | null,
/**
 * Whether the inspected skill's calculation counts this line. `false`
 * means its condition, skill type or weapon requirement is not met.
 */
active: boolean,
/**
 * The mod line's raw text (the source it was parsed from).
 */
source_text: string | null,
/**
 * The attribution source category (`SourceKind`'s Debug name, e.g. `PassiveNode` / `ItemAffix`).
 */
origin_kind: string | null,
/**
 * The attribution source's stable id (node id / item slot / gem id).
 */
origin_id: string | null,
/**
 * The source slot (for equipment mod lines).
 */
slot: string | null, };

export type BreakdownModType = "BASE" | "INC" | "MORE" | "FLAG" | "OVERRIDE" | "LIST";

export type BuildEvent = { kind: BuildEventKind,
/**
 * Modelled non-critical Thorns hit before enemy mitigation.
 */
average_hit?: number,
/**
 * Percentage for a qualifying kill, when the source can be determined.
 */
chance_percent?: number, };

export type BuildEventKind = "thorns" | "enemy_explode";

export type CalculateBuildResponse = { provenance?: CalculationProvenance, minions?: Array<MinionOutput>, main_minion_index?: number | null,
/**
 * Absent unless requested. Rows include counts and their allocated DPS.
 */
full_dps?: FullDpsOutput, energy_trigger?: EnergyTriggerTerms,
/**
 * The main skill's meta gem cannot supply a modelled Energy event rate.
 */
unmodelled_meta_trigger?: UnmodelledMetaTrigger,
/**
 * The full set of display_catalog Computed fields (id/value/category).
 */
stats: Array<DisplayStatValue>,
/**
 * Only requested by a client displaying configuration applicability.
 */
config_context?: ConfigContext,
/**
 * Unparsed modifier text and confirmed source-specific calculation limits,
 * preserved verbatim for display and baseline-versus-edit comparison.
 */
unsupported_modifiers: Array<string>,
/**
 * The mod-line breakdown for aggregated stats (keyed by display stat id, see [`BREAKDOWN_STATS`]).
 */
breakdowns: { [key in string]: Breakdown },
/**
 * Present only when the request asks for it (`include_descriptors`); the table is
 * otherwise available once from [`breakdown_descriptors_json`].
 */
breakdown_descriptors?: { [key in string]: DetailKind },
/**
 * The main skill's identity plus damage breakdown (`null` = the build has no resolvable damage main skill).
 */
main_skill: MainSkillBreakdown | null,
/**
 * The selected PoB event and its static values, when the main group selects one.
 */
main_event?: MainBuildEvent,
/**
 * Degraded records for a single equipment/flask/jewel item's text
 * failing to parse (that item is skipped, everything else still
 * calculates; the frontend flags it red by slot). An empty array means
 * everything parsed successfully.
 */
item_errors: Array<SlotIssue>, tree_effects?: PassiveJewelState, };

export type CalculationProvenance = { engine_version: string, data_version: string | null, data_sha256: string, };

export type ConfigContext = { main_skill: string | null, skill_types: Array<string>,
/**
 * Predicate family -> catalog argument -> true/false/unknown.
 */
predicates: { [key in string]: { [key in string]: boolean | null } }, };

export type DefenceSlotBreakdown = {
/**
 * The slot name, as in `mods[].slot`.
 */
slot: string,
/**
 * The amount in that slot the lines scale: the item's own value after
 * keystones and conversion. An amount converted in from another
 * defence of the same item is its own row.
 */
base: number,
/**
 * The INC total (percentage points) and MORE product of the lines
 * scoped to this slot; they add to and multiply with the global ones.
 */
increased: number, more: number,
/**
 * `base × ((1 + (global increased + increased) / 100) × global more ×
 * more − (1 + global increased / 100) × global more)`.
 */
extra: number, };

export type DerivedDetail = { formula: string, inputs: Array<DetailInput>, context: Array<DetailInput>, };

export type DetailInput = { id: string, value: number | null, };

export type DetailKind = "steps" | "sources" | "derived" | "none";

export type DisplayStatCategory = "Offence" | "HitDamage" | "DotDamage" | "Ailment" | "SkillMechanics" | "Defence" | "Resistance" | "Avoidance" | "Mitigation" | "Resource" | "Recovery" | "Degen" | "Cost" | "Requirement" | "Minion" | "Enemy" | "Utility" | "Misc";

export type DisplayStatValue = { id: string,
/**
 * `null` = marked unavailable by the calculation side (e.g. `∞` for ChaosMaxHit).
 */
value: number | null, category: DisplayStatCategory, };

export type EnergyTriggerTerms = { maximum_energy: number, energy_per_trigger: number, source: string | null,
/**
 * Legacy compatibility flag, always `false`: missing sources report 0
 * trigger rate and 0 DPS rather than fabricating the spell's own rate.
 */
at_own_rate: boolean,
/**
 * Stable explanation id identifying the missing input or mechanic.
 */
missing_source: string | null, events_per_second: number, energy_per_event: number, refund_half_chance: number, events_per_trigger: number, energy_limited_rate: number, trigger_rate_cap: number, triggers_per_second: number, invocation: boolean,
/**
 * Hit-rate/DPS adjustment after the payload converts triggered uses into hits.
 */
rate_multiplier: number, };

export type FormulaOp = "base" | "flat" | "enemy_flat" | "converted" | "increased" | "more" | "added_time" | "action_speed" | "override" | "cap" | "cooldown_cap" | "server_tick_cap" | "floor" | "bonus_to_multiplier" | "gear_adjusted" | "gained" | "slot_scaled" | "flat_after" | "round" | "truncate" | "hit_chance" | "lucky" | "bifurcate" | "inevitable" | "inevitable_penalty" | "bifurcate_bonus" | "enemy_increased" | "accuracy_rating" | "vs_evasion" | "always_hits" | "enemy_block" | "non_crit_hit" | "crit_hits" | "average_hit" | "enemy_mitigation" | "uses_per_second" | "chance_to_hit" | "dps_multiplier" | "skill_dot" | "poison_dps" | "ignite_dps" | "bleed_dps" | "hit_dps" | "dot_dps" | "culling_strike" | "enemy_life_reservation" | "ailment_source" | "per_second" | "active_stacks" | "chance_to_apply" | "ailment_effect" | "ailment_rate" | "enemy_increase_added" | "never_crit" | "no_crit_bonus" | "main_hand" | "off_hand_average" | "off_hand_added" | "off_hand_either" | "off_hand_alternating" | "reload" | "energy_trigger" | "hit_interval" | "channel_attack_time" | "channel_maximum_stages" | "channel_default_stages" | "channel_requested_stages" | "channel_stages" | "channel_time" | "channel_release" | "stronger_hand" | "stronger_share" | "weaker_hand";

export type FullDpsOutput = { dps: number, dot_dps: number, skills: Array<FullDpsSkill>, };

export type FullDpsSkill = { group_index: number, active_skill_index: number, skill_id: string, count: number, hit_dps: number, dot_dps: number, dps: number, unsupported_modifiers: Array<string>, error: string | null, };

export type HandBreakdown = {
/**
 * `main_hand` / `off_hand`.
 */
hand: 'main_hand' | 'off_hand',
/**
 * The actor whose modifiers and formula this breakdown describes.
 */
actor?: BreakdownActor,
/**
 * The active BASE mod-line total (no class/base injection).
 */
base_total: number,
/**
 * The active INC mod-line total (in percentage points).
 */
inc_total: number,
/**
 * The product of the active MORE mod lines, as a multiplier (`1.0` when there are none).
 */
more_total: number,
/**
 * The per-mod-line source list, inactive lines included.
 */
mods: Array<BreakdownMod>,
/**
 * How the calculation gets from the starting value to the displayed
 * stat (`null` = the steps are not available for this stat).
 */
formula: BreakdownFormula | null,
/**
 * `TotalHitAvg` only: how each damage type of the hit is built.
 */
damage?: HitDamageTable,
/**
 * `TotalDPS` only: the `enemy_mitigation` step per damage type.
 */
mitigation?: Array<HitMitigationRow>,
/**
 * `TotalDotDPS` only: the `skill_dot` step per damage type.
 */
skill_dot?: Array<SkillDotRow>,
/**
 * `IgniteDPS` / `BleedDPS` / `PoisonDPS` only: the hit the ailment comes
 * from and how many instances are active.
 */
ailment?: AilmentBreakdown,
/**
 * `ActionRate` / `TotalDPS` only: the cycle behind the `reload` step.
 */
reload?: ReloadBreakdown,
/**
 * `Armour` / `Evasion` / `EnergyShield` only: the `slot_scaled` step
 * per item slot. The `extra` amounts add up to that step's operand.
 */
slots?: Array<DefenceSlotBreakdown>,
/**
 * Two weapon passes only, for the stats each pass computes on its own
 * (`ActionRate`, `HitChance`, `CritChance`, `CritMultiplier`,
 * `TotalHitAvg`, `TotalDPS` and an ailment both hands apply): main hand
 * then off hand. `formula` then holds the steps that merge the two
 * hands' values, and `damage` / `mitigation` / `ailment` are per hand.
 */
hands?: Array<HandBreakdown>, };

export type HitDamageRow = {
/**
 * `Physical` / `Fire` / `Cold` / `Lightning` / `Chaos`.
 */
damage_type: string,
/**
 * The range before increases: the weapon or skill base, added damage
 * and what conversion and gain moved into this type.
 */
base_min: number, base_max: number,
/**
 * The INC total (in percentage points).
 */
increased: number,
/**
 * The MORE product, as a multiplier.
 */
more: number,
/**
 * MORE multipliers that apply to the minimum or the maximum only.
 */
more_min: number, more_max: number,
/**
 * The range of a non-critical hit:
 * `base × (1 + increased / 100) × more × more_min|max × damage_effect`.
 */
min: number, max: number,
/**
 * The average non-critical hit (`(min + max) / 2` unless rolls are lucky).
 */
avg: number,
/**
 * The average critical hit.
 */
crit_avg: number,
/**
 * The INC / MORE lines that scale this type only (its own damage name
 * and, for an element, elemental damage), inactive lines included.
 * With `shared_mods`, the active INC values add up to `increased` and
 * the active MORE values multiply to `more` (which the calculation
 * rounds to two decimals per modifier name).
 */
mods: Array<BreakdownMod>,
/**
 * The MORE lines behind `more_min` and `more_max`.
 */
min_mods: Array<BreakdownMod>, max_mods: Array<BreakdownMod>, };

export type HitDamageSource = {
/**
 * `Physical` / `Fire` / `Cold` / `Lightning` / `Chaos`.
 */
damage_type: string,
/**
 * The range before conversion: for physical the weapon's or skill's
 * own hit plus `added × added_effect`, otherwise `added × added_effect`.
 */
min: number, max: number,
/**
 * The totals of the added damage lines, before `added_effect`.
 */
added_min: number, added_max: number,
/**
 * The added damage effectiveness, `(1 + INC / 100) × MORE` of `added_effect_mods`.
 */
added_effect: number,
/**
 * The BASE lines of added minimum and maximum damage (a skill's own
 * damage of a non-physical type is one of them), inactive lines included.
 */
added_min_mods: Array<BreakdownMod>, added_max_mods: Array<BreakdownMod>, added_effect_mods: Array<BreakdownMod>,
/**
 * The lines that convert this type to another (the skill's own
 * conversion, then global conversion) and the lines that add a share
 * of it as another type. How much each one moves is not listed: with
 * either list active, `rows[].base_min|max` differ from these ranges.
 */
convert_mods: Array<BreakdownMod>, gain_mods: Array<BreakdownMod>, };

export type HitDamageTable = { rows: Array<HitDamageRow>,
/**
 * Each damage type the hit starts with, before conversion and gain
 * move it into the `rows` ranges. Types without damage are left out.
 */
sources: Array<HitDamageSource>,
/**
 * The INC / MORE lines that scale every damage type of the hit
 * (damage, attack / spell / projectile / area / melee damage and the
 * skill's keyword damage names), inactive lines included.
 */
shared_mods: Array<BreakdownMod>,
/**
 * The double / triple damage multiplier every range includes (`1.0` without one).
 */
damage_effect: number, };

export type HitMitigationRow = {
/**
 * `Physical` / `Fire` / `Cold` / `Lightning` / `Chaos`.
 */
damage_type: string,
/**
 * The type's share of the average hit (crits included), before the enemy.
 */
average: number,
/**
 * The enemy's resistance before penetration (`null` for physical).
 */
resist: number | null,
/**
 * What a non-critical hit is reduced by, in percent: the resistance
 * after penetration, or for physical the reduction from the enemy's
 * armour, flat reduction and Overwhelm. Negative means more damage.
 */
reduction: number,
/**
 * The enemy's damage-taken multiplier for this type.
 */
taken: number,
/**
 * `mitigated / average`. Equals `taken × (1 − reduction / 100)` unless
 * critical hits are mitigated differently (armour depends on hit size).
 */
multiplier: number,
/**
 * The share after the enemy. The rows add up to the result of the
 * `enemy_mitigation` step.
 */
mitigated: number,
/**
 * The percentage of hits that treat the resistance as inverted
 * (`0` without such a modifier). `resist` already includes it:
 * the lines' total times `1 − 2 × resist_inverted / 100`.
 */
resist_inverted: number,
/**
 * The enemy's own lines behind `resist` (exposure and curses included;
 * an active OVERRIDE line replaces the others, and the total is kept
 * within the resistance limits), or for physical its armour and flat
 * reduction lines. Inactive lines included.
 */
defence_mods: Array<BreakdownMod>,
/**
 * The enemy's own lines behind `taken`: `(1 + INC / 100) × MORE`.
 */
taken_mods: Array<BreakdownMod>, };

export type JewelNodeOverride = { name: string, stats: Array<string>, replace: boolean, };

export type JewelRing = { source: number, center: number, inner: number, outer: number, };

export type MainBuildEvent = { group_index: number, active_skill_index: number, skill_id: string, event: BuildEvent, };

export type MainSkillBreakdown = {
/**
 * The selected skill group (0-based, aligned with the build's socket groups).
 */
group_index: number,
/**
 * PoB's 1-based ordinal among all active effects, including support-granted skills.
 */
active_skill_index: number,
/**
 * That group's main skill's granted effect id.
 */
skill_id: string,
/**
 * The hit-damage components, split by damage type.
 */
hit_damage: Array<MainSkillHitPart>,
/**
 * Hit DPS (`TotalDPS`).
 */
hit_dps: number,
/**
 * The total of every damage-over-time source (`TotalDotDPS`).
 */
dot_dps: number,
/**
 * Combined DPS (`CombinedDPS`).
 */
combined_dps: number, };

export type MainSkillHitPart = {
/**
 * `Physical` / `Fire` / `Cold` / `Lightning` / `Chaos`.
 */
damage_type: string, min: number, max: number,
/**
 * `(min + max) / 2`.
 */
avg: number, };

export type MinionOutput = { index: number, minion_id: string,
/**
 * The game's `MonsterVarieties.Id`, which display names are keyed by;
 * absent when the data links none.
 */
monster_variety_id?: string, name: string, summoned_by: string, skill_id: string, level: number, dps: number, life: number, armour: number, evasion: number, energy_shield: number, stats: { [key in string]: number }, breakdowns: { [key in string]: Breakdown }, breakdown_descriptors?: { [key in string]: DetailKind }, };

export type PassiveAllocationGrant = { source: number,
/**
 * These points may be allocated individually, but are not path roots.
 */
nodes: Array<number>,
/**
 * Implicit class starts allow connected paths without spending a start point.
 */
roots: Array<number>, };

export type PassiveJewelState = { class_starts: { [key in string]: number }, allocation_grants: Array<PassiveAllocationGrant>, nodes: { [key in string]: JewelNodeOverride }, conquered: Array<number>, unresolved: Array<number>, rings: Array<JewelRing>,
/**
 * One catalog per socket. Unallocated notables can be configured before spending a point.
 */
timeless?: Array<TimelessJewel>, warnings: Array<string>, };

export type ReloadBreakdown = {
/**
 * Uses per second while firing (the value before the `reload` step).
 */
firing_rate: number,
/**
 * Bolts fired per magazine, the chance not to consume one included
 * (`null` when a bolt is never consumed).
 */
bolts: number | null,
/**
 * Seconds to fire the magazine: `bolts / firing_rate`.
 */
firing_time: number,
/**
 * Seconds to reload, the chance to reload instantly included.
 */
reload_time: number,
/**
 * `bolts / (firing_time + reload_time)`: uses per second over the cycle.
 * The `reload` step multiplies by `rate / firing_rate`.
 */
rate: number, };

export type SkillDotRow = {
/**
 * `Physical` / `Fire` / `Cold` / `Lightning` / `Chaos`.
 */
damage_type: string,
/**
 * Damage per second before scaling, from the skill gem.
 */
base: number,
/**
 * The INC total (in percentage points).
 */
increased: number,
/**
 * The MORE product, as a multiplier.
 */
more: number,
/**
 * The damage over time multiplier (in percentage points).
 */
dot_multiplier: number,
/**
 * The aura effect multiplier (`1.0` unless the skill is an aura).
 */
aura: number,
/**
 * The enemy's resistance and damage taken as one multiplier.
 */
enemy: number,
/**
 * `base × (1 + increased / 100) × more × (1 + dot_multiplier / 100) × aura × enemy`.
 * The rows add up to the operand of the `skill_dot` step.
 */
total: number,
/**
 * The INC / MORE damage lines and the BASE damage over time multiplier
 * lines this type reads, inactive lines included. The active INC values
 * add up to `increased`, the active MORE values multiply to `more`
 * (rounded to two decimals per modifier name by the calculation).
 */
mods: Array<BreakdownMod>, };

export type SkillMetricValues = { hit_dps: number, dot_dps: number, combined_dps: number, average_hit: number, action_rate: number, mana_cost: number, life_cost: number, cooldown: number, minion_dps?: number, };

export type SkillMetricsEntry = { group_index: number, active_skill_index: number, skill_id: string, status: 'calculated' | 'event' | 'unavailable', metrics: SkillMetricValues | null, event?: BuildEvent, unmodelled_meta_trigger?: UnmodelledMetaTrigger, unsupported_modifiers: Array<string>, error: string | null, };

export type SkillMetricsResponse = { skills: Array<SkillMetricsEntry>, item_errors: Array<SlotIssue>, };

export type SourceDetail = { name: string,
/**
 * None: nearest two decimals; Some(p): floor at p decimals.
 */
more_precision: number | null, base_total: number, inc_total: number, more_total: number, mods: Array<BreakdownMod>, };

export type TimelessCandidate = { id: string, name: string, stats: Array<string>, };

export type TimelessJewel = { socket_node: number, notables: Array<number>, candidates: Array<TimelessCandidate>, };

export type UnmodelledMetaTrigger = { meta_gem_id: string, host_skill_id: string, };
