// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

import type { DisplayStatCategory } from './calculation.js';
import type { AttributeChoice, SocketGroupInput } from './request.js';

export type AffinityBonusDef = {
/**
 * Stable game stat ID (`Stats.Id`).
 */
stat_id: string,
/**
 * Signed raw integer stat value from `Affinities.Value1..7`.
 */
value: number,
/**
 * Canonical English text rendered from the game's CSD, when present in the
 * item or passive stat description scopes.
 */
text?: string, };

export type AffinityEntryDef = {
/**
 * Display/identifier name (e.g. `Lesser Impact Affinity`, `Moderate Glacial Affinity`).
 */
id: string,
/**
 * Internal tier ID (`Lesser`, `Medium`, `Greater`).
 */
tier: string,
/**
 * 1-based selection key within the tier.
 */
key: number,
/**
 * Required modifier tag (`Tags.Id`).
 */
tag: string,
/**
 * Sequential bonuses unlocked at 1..=`bonuses.len()` matching equipped items.
 * Source order, duplicate stat IDs, and negative values are preserved verbatim.
 */
bonuses: Array<AffinityBonusDef>, };

export type AffinityTablesDef = { tiers: Array<AffinityTierDef>, types: Array<AffinityTypeDef>, entries: Array<AffinityEntryDef>, };

export type AffinityTierDef = {
/**
 * Internal tier identifier (`Lesser`, `Medium`, `Greater`).
 */
id: string,
/**
 * Number of sequential bonus slots unlocked at 1..=`bonus_count` matching items.
 */
bonus_count: number,
/**
 * Total selectable affinities in this tier.
 */
affinity_count: number,
/**
 * Selector stat ID on the jewel (e.g. `unique_jewel_conquerors_demand_medium_affinity_selection`).
 */
selector_stat: string, };

export type AffinityTypeDef = {
/**
 * Modifier tag ID (`Tags.Id`, e.g. `cold`, `physical`, `aura`).
 */
tag: string,
/**
 * Stat ID counting equipped items carrying a modifier with `tag`.
 */
item_count_stat: string,
/**
 * Stat ID enabling tracking for `tag`.
 */
tracking_stat: string, };

export type CatalogMinion = { id: string,
/**
 * The game's `MonsterVarieties.Id` display names are keyed by.
 */
monster_variety_id?: string, name: string, beast: boolean, spectre: boolean, skills: Array<MinionSkill>, };

export type CraftBase = { id: string, item_class: string, mod_domain: number, name: string, tags: Array<string>,
/**
 * Equipment only. Drop level is not a character-level requirement.
 */
drop_level?: number,
/**
 * Renderable implicit lines at the upper displayed roll, in base order.
 */
implicits?: Array<string>,
/**
 * Preserve incomplete coverage, including skill grants without text.
 */
missing_implicits?: number, };

export type CraftCatalog = { bases: Array<CraftBase>, mods: Array<CraftMod>, };

export type CraftMod = { domain: number, group: string, id: string, kind: 'prefix' | 'suffix', level: number, spawn_weights: Array<SpawnWeight>,
/**
 * Canonical English item lines at a valid representative roll.
 */
lines?: Array<string>,
/**
 * Display ranges, in the same line order as `lines`.
 */
roll_lines?: Array<string>,
/**
 * Ordered by variable range within roll_lines. Non-unit conversions
 * carry legal display values for the slider. Ordinary ranges are empty.
 */
roll_steps?: Array<Array<string>>, };

export type DetailedLine = { text: string,
/**
 * `agent` / `human` for the translation repository's own supplement
 * text; `null` for official text and for a line kept as given.
 */
origin: TextOrigin | null, };

export type DisplayCatalogEntry = { id: string, category: DisplayStatCategory, value_type: StatValueType, higher_is_better: boolean | null, };

export type EffectForms = { skill_id: string, stat_sets: Array<SkillForm>,
/**
 * English source of the localized effect name, for matching section labels.
 */
effect_name?: string,
/**
 * Localized active effect names when a secondary effect has no gem of its own.
 */
name_zh_cn?: string, name_zh_tw?: string, };

export type GemCatalogEntry = {
/**
 * The granted effect id (the key sent up as [`GemInput::skill_id`]).
 */
skill_id: string,
/**
 * Ordered active effects counted by the 1-based main_active_skill ordinal.
 * Pure support gems have no active effects; stat-set aliases are excluded.
 */
active_effect_ids: Array<string>, effect_forms?: Array<EffectForms>,
/**
 * Secondary effect/stat-set IDs used to localize calculated skill names.
 * They are aliases of this gem, not additional gem-picker entries.
 */
additional_skill_ids?: Array<string>,
/**
 * The display name (the gem base's canonical name by id; falls back to the gem id if missing).
 */
name: string,
/**
 * The Traditional Chinese name (the `i18n/zh-TW/base_items.json` sidecar; `null` if missing).
 */
name_zh_tw: string | null,
/**
 * The Simplified Chinese name (the `i18n/zh-CN/base_items.json`
 * sidecar, transcribed from the China-server dictionary; `null` if missing).
 */
name_zh_cn: string | null,
/**
 * Name from a reviewed display supplement, never an import alias.
 */
supplemented_name?: boolean,
/**
 * The gem's colour (`"str"` red / `"dex"` green / `"int"` blue; `null`
 * if unknown), used for category filtering.
 */
colour: AttributeChoice | null, is_support: boolean,
/**
 * Whether this Lineage support has the native lineage tag or legacy base id.
 */
is_lineage: boolean,
/**
 * Known minimum character level for using this support at gem level one.
 */
support_level_requirement?: number,
/**
 * Whether this unique-granted effect is hidden by the gem picker.
 */
is_unique_only: boolean,
/**
 * Skill tags (sorted, deduplicated). For active gems, taken from the
 * granted effect's `skill_types`; for support gems, taken from
 * `require_skill_types` (i.e. "what it can support"), with logical
 * connectives like `AND`/`OR`/`NOT` filtered out — those are gating-expression
 * operators, not tags. The frontend picks readable entries to display via an allowlist.
 */
tags: Array<string>, };

export type ItemAugmentInfo = { sockets: number, max_sockets: number, runes: Array<string>, editable: boolean, reason?: string, options: Array<RuneCatalogEntry>, };

export type ItemLineJson = {
/**
 * Half-open line range in the original item text.
 */
source_lines?: [number, number], text: string,
/**
 * `name` / `base` / `struct` / `implicit` / `explicit` / `enchant` / `rune` / `class_req`.
 */
kind: 'name' | 'base' | 'struct' | 'implicit' | 'explicit' | 'enchant' | 'rune' | 'class_req', modifier_sources?: Array<'crafted' | 'fractured' | 'desecrated' | 'mutated' | 'custom'>, mod_tags?: Array<string>,
/**
 * The affix tier (1 = strongest in its pool; only given for rare/magic/normal explicit lines with a reverse-lookup hit).
 */
tier?: number,
/**
 * The total number of tiers rollable on this base within the pool (paired with `tier`).
 */
tier_total?: number,
/**
 * The verified affix kind: `prefix` / `suffix`, independent of tier availability.
 */
affix?: 'prefix' | 'suffix', };

export type ItemTextResponse = { text: string, };

export type MinionCatalog = { monsters: Array<CatalogMinion>, summoners: Array<MinionSummoner>, };

export type MinionSkill = { index: number, skill_id: string, name: string | null, };

export type MinionSummoner = { skill_id: string, choice: 'beast' | 'spectre' | null, minion_ids: Array<string>, };

export type ReforgeRequest = { text: string, runes: Array<string>, sockets?: number | null, };

export type RuneCatalogEntry = { name: string, name_zh_tw: string | null, name_zh_cn: string | null, is_soul_core: boolean, kind?: 'Rune' | 'SoulCore' | 'Idol', required_level?: number, lines: Array<string>, limit?: number, limit_id?: string, };

export type SkillForm = { index: number, id: string, label: string | null, stage: StageControl | null, };

export type SpawnWeight = {
/**
 * The base tag this matches (resolves `Tags.Id`, e.g. `ring` /
 * `str_armour`; `default` is the catch-all).
 */
tag: string,
/**
 * Weight value (0 = can't roll under this tag).
 */
weight: number, };

export type StageControl = { config_input: string, min: number, max: number, default: number, };

export type StatValueType = "Number" | "Percent" | "TimeSeconds" | "Text" | "Bool" | "Unknown";

export type SupportGroupsRequest = { groups: Array<SocketGroupInput>, };

export type TextOrigin = "agent" | "human";

export type TradeItemImportResult = { text: string, warnings: Array<string>, } | { error: string, };

export type UniqueBase = { item_class: string, name: string, };

export type UniqueDraft = { base: string, required_level: number | null, text: string, };

export type UniqueEntry = { bases: Array<UniqueBase>, id: number, item_type: string, name: string, raw: string, };

export type UniqueSelection = { id: number, variant?: number, alts: Array<number>, version?: number, groups: { [key in number]: number }, rolls: { [key in number]: number }, };
