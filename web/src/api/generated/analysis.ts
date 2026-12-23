// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

import type { CalculateBuildRequest, GemInput, JewelInput, SlotIssue, SlotItemInput, SocketGroupInput, UtilitySlotInput } from './request.js';

export type AddGemsInput = {
/**
 * The target skill group (0-based, aligned with the request's socket_groups).
 */
group_index: number, gems: Array<GemInput>, };

export type AffinityStacksOverride = "equipped" | "max" | { "fixed": number } | { "by_tag": { [key in string]: number } };

export type AffinityTagSummary = { tag: string, certain_count: number, possible_count: number, certain_slots: Array<string>, ambiguous_slots: Array<string>, };

export type AttributionEntry = {
/**
 * The source category: `item` / `socket_group` / `flask` / `limb`.
 */
kind: 'item' | 'socket_group' | 'flask' | 'limb',
/**
 * The source's stable id (equipment slot id / group index / flask slot
 * name / limb slot id).
 */
id: string,
/**
 * This source's marginal contribution to each field (`baseline - the
 * value after removal`; positive = a gain).
 */
deltas: { [key in string]: number }, };

export type AttributionRequest = {
/**
 * The full calculation request (baseline; overrides apply as usual).
 */
request: CalculateBuildRequest,
/**
 * The target display fields for attribution (display_catalog ids); defaults to `TotalDPS`/`Life`/`TotalEHP`.
 */
fields?: Array<string>, };

export type AttributionResponse = {
/**
 * The baseline (full build) value for each field.
 */
baseline: { [key in string]: number }, entries: Array<AttributionEntry>, };

export type BuildAffinityTagsResponse = { tags: Array<AffinityTagSummary>, equipped_affinity_sockets: Array<number>, has_equipment_affinity_jewel: boolean, };

export type ConditionUsage = { condition: string,
/**
 * The config option that sets it, which the build leaves off. `null`:
 * nothing in the engine or the config sets it.
 */
config_option: string | null,
/**
 * A stored `Condition:<condition>` flag says it holds, and nothing
 * copies that flag into the calculation's conditions.
 */
flagged: boolean, modifiers: Array<UsageRef>, };

export type GemStatUsage = { stat: string,
/**
 * The gem or support it belongs to.
 */
owner: string,
/**
 * `unmapped`: the stat map has an entry the engine rejected, for
 * `reason`. `unknown`: no entry at all; most are display or animation
 * data, so this is where a missing mechanic of the skill in use shows,
 * not a list of gaps.
 */
status: 'unmapped' | 'unknown', reason: string | null, };

export type LineSource = {
/**
 * `PassiveNode`, `Config`, `Item` (an equipped item), `Limb` (a
 * Transcendent limb), `Flask` (a flask or charm), `Jewel`.
 */
kind: 'PassiveNode' | 'Config' | 'Item' | 'Limb' | 'Flask' | 'Jewel',
/**
 * The node id; the equipment or limb slot id; the flask or charm slot;
 * for a jewel its socket's kind and position among the build's jewels,
 * or the tree socket that grants it. `null` for the config.
 */
id: string | null,
/**
 * What holds it, by name: the passive node, the item's base type.
 */
holder: string | null, };

export type LineStatus = "applied" | "partial" | "inactive" | "unread" | "outside" | "no_effect" | "unmodelled" | "unparsed" | "no_modifier";

export type LineUsage = {
/**
 * Counts of what is below.
 */
summary: UsageSummary,
/**
 * The effect that was calculated: the main skill whose base or hit
 * context explains the reasons below. `null` when no skill resolves.
 */
main_skill: string | null,
/**
 * Every line of the build the calculation received, and every other
 * stored player modifier grouped by the line or source it came from; by
 * source kind, source id and text.
 */
lines: Array<UsageLine>,
/**
 * The lines no rule parses, in the order the calculation met them. Those
 * of the build's items, nodes and config are also among [`Self::lines`],
 * with their exact source; this list also has what the calculation notes
 * as text, such as a limit of the engine.
 */
unparsed: Array<UnparsedLine>,
/**
 * Gem stats the engine could not turn into modifiers: by owner, then stat.
 */
gem_stats: Array<GemStatUsage>,
/**
 * Conditions modifiers wait for that the calculation never set: those
 * nothing sets first, then those a config option the build leaves off sets.
 */
conditions: Array<ConditionUsage>,
/**
 * Config setters for referenced conditions, including states already set
 * (even to false) or normally derived by a pass, absent from `conditions`.
 */
condition_configs?: { [key in string]: string },
/**
 * Referenced conditions set from the build or derived by a calc pass,
 * including ones this build does not meet.
 */
condition_states?: Array<string>,
/**
 * Multipliers modifiers scale by, or are gated on, that nothing provided.
 */
multipliers: Array<MultiplierUsage>,
/**
 * Every active effect of the enabled groups, at the level and quality
 * it runs at.
 */
skills: Array<SkillLevel>,
/**
 * Per stored name the calculation read, the queries that read it
 * ([`ReadSnapshot::sites`]): the kind of query and the names it asked
 * for together, such as `INC Damage+FireDamage+ElementalDamage`.
 */
reads: { [key in string]: Array<string> },
/**
 * Variables queried by calculation passes, including absent inputs.
 */
condition_reads: Array<string>, multiplier_reads: Array<string>,
/**
 * Variables referenced by stored modifier tags (conditions or multipliers).
 */
referenced_variables: Array<string>, };

export type LineUsageResponse = { usage: LineUsage,
/**
 * The items whose text could not be read, as `calculate_build_json`
 * reports them: the ledger is of a character without them.
 */
item_errors: Array<SlotIssue>, };

export type ModifierStatus = "applied" | "inactive" | "unread" | "outside";

export type MultiplierUsage = { multiplier: string, modifiers: Array<UsageRef>, };

export type NodePowerEntry = {
/**
 * The node's skill id.
 */
skill: number,
/**
 * The target stat's delta after a single-point trial allocation (can be negative).
 */
delta: number,
/**
 * The distance from the frontier; 0 for an explicit probe without route discovery.
 */
distance: number, };

export type NodePowerRequest = {
/**
 * The full calculation request (baseline).
 */
request: CalculateBuildRequest,
/**
 * The target display stat id (e.g. `TotalDPS` / `Life` / `TotalEHP`).
 */
power_stat: string,
/**
 * The max BFS depth from the allocated frontier (PoB2's nodePowerMaxDepth; defaults to 5).
 */
max_depth?: number | null,
/**
 * Explicit single-node probes for the report, at most 16 per request.
 * The caller obtains legal route cost from the passive planner.
 */
nodes?: Array<number> | null,
/**
 * Calculates only a slice of the candidates, so a heatmap over thousands of
 * nodes can be asked for in steps that report progress and can be abandoned.
 * Absent: every candidate, as before.
 */
window?: NodePowerWindow | null, };

export type NodePowerResponse = {
/**
 * The baseline stat value.
 */
base: number, entries: Array<NodePowerEntry>,
/**
 * How many candidates the whole request has; only given for a windowed request.
 */
total?: number, };

export type NodePowerWindow = { offset: number, limit: number, };

export type OptimizeVariantsRequest = {
/**
 * The full calculation request (baseline; overrides apply as usual).
 */
request: CalculateBuildRequest,
/**
 * The display stat ids to collect (display_catalog; an unknown id records 0).
 */
stats: Array<string>, variants: Array<VariantInput>,
/**
 * Defaults to true; the frontend turns this off in later batches when
 * calling in batches, to skip one baseline calculation.
 */
include_baseline?: boolean | null, };

export type OptimizeVariantsResponse = { baseline: { [key in string]: number } | null, variants: Array<VariantStats>, };

export type ReadGate = { state: string, config_option: string | null, };

export type SkillLevel = { skill_id: string,
/**
 * The effect's actual data level after gem bonuses and row selection.
 * Single-row effects retain that row's level; ordinary skills clamp at
 * the highest level present in the game's table.
 */
level: number, quality: number, };

export type UnparsedLine = {
/**
 * The line, without the `Tree:<node>:` or `Config:` the calculation
 * records it under.
 */
text: string,
/**
 * How many times the calculation met it from these sources.
 */
count: number,
/**
 * What holds it: the node or the config it is recorded under, or the
 * items with a line that contains it, failing that a line of the same
 * words with other numbers (a value rolled from a range). Empty when no
 * item has one: a limit of the engine noted as text, or a line
 * rewritten before it was parsed.
 */
sources: Array<LineSource>, };

export type UsageLine = {
/**
 * The attribution source category (`SourceKind`'s name: `ItemAffix`,
 * `PassiveNode`, `SkillGem` …). `null` for modifiers that carry no
 * source, such as a jewel's lines, parsed as text.
 */
source_kind: string | null,
/**
 * The source's stable id (`item.helmet.explicit`, `node.12345`, a gem id).
 */
source_id: string | null,
/**
 * The item slot, for an item's line.
 */
slot: string | null,
/**
 * What holds the line, by name: the passive node, the item's base type.
 */
holder: string | null,
/**
 * The line as written; `null` for modifiers not parsed from a line,
 * such as a gem's stats.
 */
text: string | null, status: LineStatus,
/**
 * For a line that stored no modifier: what read it, why it was left
 * out, or what became of its modifiers.
 */
reason: string | null,
/**
 * The breakdown stats any of its modifiers reaches ([`UsageModifier::used_in`]).
 */
used_in: Array<string>,
/**
 * By name, then type.
 */
modifiers: Array<UsageModifier>, };

export type UsageModifier = { name: string,
/**
 * `BASE` / `INC` / `MORE` / `FLAG` / `OVERRIDE` / `LIST`.
 */
mod_type: 'BASE' | 'INC' | 'MORE' | 'FLAG' | 'OVERRIDE' | 'LIST',
/**
 * The value as stored: a number, `true` / `false`, a text, or `[nested N]`.
 */
value: UsageValue,
/**
 * An applied number's value in the main skill's context (or its hit
 * context for hit-keyword modifiers), scaling tags applied (caps shared
 * with other modifiers are not). `null` for a modifier that is not an
 * applied number or does not match that context.
 */
applied: number | null, status: ModifierStatus,
/**
 * `inactive`: the requirement it did not meet; `outside`: what consumes
 * it. `null` otherwise.
 */
reason: string | null,
/**
 * A registered reader whose state this calculation did not reach.
 */
read_gate?: ReadGate,
/**
 * The breakdown stats ([`BREAKDOWN_STATS`]) whose lines list it as
 * applied, active and not 0.
 */
used_in: Array<string>, };

export type UsageRef = { name: string, mod_type: 'BASE' | 'INC' | 'MORE' | 'FLAG' | 'OVERRIDE' | 'LIST', value: string,
/**
 * Source kind and id, and the line: `ItemAffix:item.ring1.explicit | <line>`.
 */
source: string, };

export type UsageSummary = {
/**
 * Every line, and the lines by [`LineStatus`].
 */
lines: number, lines_applied: number, lines_partial: number, lines_inactive: number, lines_unread: number, lines_outside: number, lines_no_effect: number, lines_unmodelled: number, lines_unparsed: number, lines_no_modifier: number,
/**
 * Every stored modifier, and the modifiers by [`ModifierStatus`].
 */
modifiers: number, modifiers_applied: number, modifiers_inactive: number, modifiers_unread: number, modifiers_outside: number,
/**
 * Distinct unparsed lines ([`LineUsage::unparsed`]).
 */
unparsed: number, unmapped_gem_stats: number, unknown_gem_stats: number, unset_conditions: number, unprovided_multipliers: number, };

export type UsageValue = number | boolean | string;

export type VariantInput = {
/**
 * An echo label (for display in the frontend's result rows; not consumed by the calculation).
 */
label?: string, add_gems?: AddGemsInput,
/**
 * Overrides an equipment slot (an empty `text` means unequip that slot).
 */
set_items?: Array<SlotItemInput>,
/**
 * Whole-list replacements use the same validation and socket gating as normal edits.
 */
jewels?: Array<JewelInput>, flasks?: Array<UtilitySlotInput>, socket_groups?: Array<SocketGroupInput>,
/**
 * Additional allocated nodes (connectivity isn't validated — this is a
 * hypothetical what-if, so pathing is the caller's responsibility).
 */
allocate_nodes?: Array<number>, deallocate_nodes?: Array<number>,
/**
 * Arbitrary mod text (the catch-all channel: "as long as there's a mod
 * line, it can be calculated"; Chinese lines are automatically reverse-translated to English).
 */
extra_modifiers?: Array<string>,
/**
 * Optional stack-count override for `Pale Sovereign's Demand` Affinity jewels
 * (e.g. `"max"` to preview full-stack potential regardless of current gear tags).
 */
affinity_stacks?: AffinityStacksOverride, };

export type VariantStats = {
/**
 * The index within the request (lets the frontend map back to a variant's definition).
 */
index: number, label: string | null,
/**
 * An empty table plus an error when the calculation fails (a single
 * variant failing doesn't take down the whole batch).
 */
stats: { [key in string]: number }, error: string | null, unsupported?: Array<string>, };
