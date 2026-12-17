// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

import type { AttributeChoice, ConfigInputValue, CustomModifierBlock, Party } from './request.js';

export type BuildJson = { party?: Party, weapon_swap?: DecodedWeaponSwap | null, character: CharacterJson, tree: TreeJson, items: ItemsJson, socket_groups: Array<SocketGroupJson>,
/**
 * The main socket group's index (0-based; `None` = unspecified).
 */
main_socket_group: number | null,
/**
 * The raw `<Config>` input key/values.
 */
config_inputs: { [key in string]: ConfigInputValue }, config_sets?: Array<NamedSetJson>, active_config_set?: number, skill_sets?: Array<NamedSetJson>, active_skill_set?: number,
/**
 * Editable groups from the selected ConfigSet, including disabled text.
 */
custom_modifier_blocks?: Array<CustomModifierBlock>,
/**
 * Free-text notes (`None` if absent).
 */
notes: string | null,
/**
 * Switchable loadouts.
 */
loadouts: Array<LoadoutJson>,
/**
 * Active loadout index within `loadouts`.
 */
active_loadout: number | null,
/**
 * Original Build Planner JSON, attached only by the planner import projection.
 */
planner_source?: string,
/**
 * Captured beast companion monster variety id (`<BeastCompanion id="..."/>`), when present.
 */
beast_companion?: string,
/**
 * Structured non-fatal diagnostics emitted while decoding a build file (e.g. WeGame share).
 * Omitted when empty to keep PoB XML and planner responses backward-compatible.
 */
import_warnings?: Array<ImportWarningJson>, };

export type BuildPlannerExport = { files: Array<BuildPlannerExportFile>, warnings: Array<string>, };

export type BuildPlannerExportFile = { content: string, filename: string, };

export type BuildPlannerExportRequest = { code: string, name: string, all_loadouts?: boolean, source?: string, };

export type CharacterJson = { level: number, class_name: string, ascendancy_name: string, };

export type DecodedWeaponSwap = { active: 1 | 2 | 3, alternate_items: Array<SlotItemJson>,
/**
 * The second inactive weapon set's weapons (`active == 1|2` -> Set 3, `active == 3` -> Set 2).
 */
third_items?: Array<SlotItemJson>, exclusive_nodes: [Array<number>, Array<number>],
/**
 * Weapon Set 3 exclusive passive nodes, present when Set 3 is active or populated.
 */
third_exclusive_nodes?: Array<number>, };

export type GemJson = { enabled?: boolean, count?: number, enable_global_1?: boolean, enable_global_2?: boolean, skill_id: string, level: number, quality: number, stat_set_index?: number,
/**
 * Per-granted-effect stat-set selections (`<StatSetIndex grantedEffect="X" index="N"/>`, 1-based).
 */
stat_set_indexes?: { [key in string]: number }, name_spec?: string,
/**
 * Written only for a corrupted gem.
 */
corrupted?: boolean,
/**
 * The monster a minion gem summons, when the build chooses one.
 */
minion?: string,
/**
 * Which of the minion's skills it uses (1-based), when the build
 * chooses one.
 */
minion_skill?: number, };

export type ImportWarningJson = { kind: ImportWarningKind,
/**
 * Affected equipment slot, socket id, passive node id, gem name, or item base, if any.
 */
target?: string,
/**
 * Human-readable English diagnostic (also mirrored into `[import]` lines in `notes`).
 */
message: string, };

export type ImportWarningKind = "skipped_item" | "ambiguous_item_base" | "equipment_jewels_review" | "shaman_bond_omitted" | "inactive_specialisation_omitted" | "unknown_passive_node" | "equipment_slot_omitted" | "unknown_jewel_socket" | "unknown_gem" | "missing_gem_level" | "check_setup" | "weapon_set_bindings" | "choice_quests_omitted" | "squire_equipment_omitted" | "megalomaniac_mods_omitted" | "timeless_jewel_review";

export type ItemsJson = { equipped: Array<SlotItemJson>, jewels: Array<string>,
/**
 * Tree-socketed jewels (editable: maintained per-socket on the passive tree page).
 */
socket_jewels: Array<SocketJewelJson>, equipment_jewels?: Array<SlotItemJson>, flasks: Array<UtilitySlotJson>,
/**
 * Transcendent limbs, by stable slot id (`arm1` … `leg2`).
 */
limbs: Array<SlotItemJson>,
/**
 * Summon Squire equipment, by stable slot id (`squire_weapon1` … `squire_boots`).
 */
squire_items?: Array<SlotItemJson>,
/**
 * Body-tattoo runes from Runic Meridians (`<RuneSlot slotName="..." runeName="..."/>`), keyed by slot name.
 */
tattoo_runes?: { [key in string]: string }, };

export type LoadoutJson = { name: string, tree: number, item: number | null, skill: number | null, config?: number | null, };

export type LoadoutRequest = { code: string, tree?: number | null, item?: number | null, skill?: number | null, config?: number | null, };

export type ManageLoadoutRequest = { kind?: string | null, code: string, op: string, name?: string | null, tree?: number | null, item?: number | null, skill?: number | null, config?: number | null, };

export type NamedSetJson = { id: number, title: string, };

export type SelectedLoadoutJson = { code: string, party?: Party, weapon_swap?: DecodedWeaponSwap | null, character: CharacterJson, tree: TreeJson, items: ItemsJson, socket_groups: Array<SocketGroupJson>,
/**
 * The main socket group's index (0-based; `None` = unspecified).
 */
main_socket_group: number | null,
/**
 * The raw `<Config>` input key/values.
 */
config_inputs: { [key in string]: ConfigInputValue }, config_sets?: Array<NamedSetJson>, active_config_set?: number, skill_sets?: Array<NamedSetJson>, active_skill_set?: number,
/**
 * Editable groups from the selected ConfigSet, including disabled text.
 */
custom_modifier_blocks?: Array<CustomModifierBlock>,
/**
 * Free-text notes (`None` if absent).
 */
notes: string | null,
/**
 * Switchable loadouts.
 */
loadouts: Array<LoadoutJson>,
/**
 * Active loadout index within `loadouts`.
 */
active_loadout: number | null,
/**
 * Original Build Planner JSON, attached only by the planner import projection.
 */
planner_source?: string,
/**
 * Captured beast companion monster variety id (`<BeastCompanion id="..."/>`), when present.
 */
beast_companion?: string,
/**
 * Structured non-fatal diagnostics emitted while decoding a build file (e.g. WeGame share).
 * Omitted when empty to keep PoB XML and planner responses backward-compatible.
 */
import_warnings?: Array<ImportWarningJson>, };

export type SlotItemJson = { slot: string, text: string, };

export type SocketGroupJson = { include_in_full_dps?: boolean, group_count?: number | null, weapon_set?: 1 | 2 | 3 | null, weapon_set_mask?: [boolean, boolean, boolean], slot: string | null, enabled: boolean,
/**
 * PoB's 1-based selection among this group's active skills.
 */
main_active_skill?: number,
/**
 * PoB `<Skill source>` (equipment-granted skill groups get `Item:<id>:<name>`); `None` = a manual group.
 */
source: string | null, active_skill_id: string | null, gems: Array<GemJson>, };

export type SocketJewelJson = {
/**
 * The tree node's skill id for the jewel socket.
 */
socket_node: number, text: string,
/**
 * Observed results for conquered notables, keyed by their original skill IDs.
 */
timeless_choices?: { [key in string]: string }, };

export type TreeJson = { allocated_nodes: Array<number>, tree_version: string | null,
/**
 * Attribute-choice small nodes (node skill id -> `"str"|"dex"|"int"`).
 */
attribute_choices: { [key in string]: AttributeChoice },
/**
 * Alternate effect IDs keyed by passive node ID.
 */
variant_overrides?: { [key in string]: number }, };

export type UtilitySlotJson = { slot: string, text: string, active: boolean, };
