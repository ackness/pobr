// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

export type AttributeChoice = "str" | "dex" | "int";

export type BreakdownActor = { "kind": "player" } | { "kind": "minion", index: number, };

export type CalculateBuildRequest = {
/**
 * Omitted: legacy defaults; empty: no detail work; otherwise only these ids.
 */
breakdowns?: Array<string>,
/**
 * Select an actor for requested ids; omitted keeps the player (legacy defaults include minions).
 */
breakdown_actor?: BreakdownActor,
/**
 * Put `breakdown_descriptors` in the response. It is left out by default: the table
 * depends only on the engine build and is about a third of a response, so a client
 * takes it once from `breakdown_descriptors_json` instead. No other field changes.
 */
include_descriptors?: boolean,
/**
 * Collect visibility facts for Config; ordinary calculations keep read tracking off.
 */
config_context?: boolean,
/**
 * Opt in to evaluating all included effects; ordinary edits stay on the main-skill path.
 */
full_dps?: boolean,
/**
 * The weapon set in use (`active`, which calculation reads), plus the
 * editable inactive weapons and weapon-set passives that export writes.
 * `None` keeps the set of the code's active item set (a new build: 1).
 */
weapon_swap?: WeaponSwap | null, pob_code?: string,
/**
 * Omit for the current tree. Older and unknown labels are rejected.
 */
tree_version?: string | null,
/**
 * The character-identity override (level / class / ascendancy; each field optional).
 */
character?: CharacterOverride,
/**
 * The allocated-node-set override (interactive point allocation:
 * wholesale replaces the build's allocated_nodes).
 */
allocated_nodes?: Array<number>,
/**
 * The attribute-choice small-node override (node skill id ->
 * `"str"|"dex"|"int"`; wholesale replaces them).
 */
attribute_choices?: { [key in string]: AttributeChoice },
/**
 * Alternate effect IDs keyed by passive node ID. Omission keeps the code's choices;
 * a supplied map replaces them, including when empty.
 */
variant_overrides?: { [key in string]: number },
/**
 * The skill-group override (manual editing: wholesale replaces them;
 * `None` = keep the code's decoded result).
 */
socket_groups?: Array<SocketGroupInput>,
/**
 * The equipment override (manual editing: wholesale replaces every equipment slot).
 */
items?: Array<SlotItemInput>,
/**
 * Equipped utilities: omission keeps both imported collections; an explicit
 * list replaces both, partitioned by selection. Empty clears every utility.
 */
flasks?: Array<UtilitySlotInput>,
/**
 * The Transcendent limb override (wholesale replaces `limbs`; slots are
 * `arm1`, `arm2`, `leg1`, `leg2`).
 */
limbs?: Array<SlotItemInput>,
/**
 * Summon Squire equipment override (wholesale replaces `squire_items`; slots are
 * `squire_weapon1`, `squire_weapon2`, `squire_helmet`, `squire_bodyarmour`,
 * `squire_gloves`, `squire_boots`).
 */
squire_items?: Array<SlotItemInput>,
/**
 * The tree-socket jewel override (including radius jewels: `in Radius
 * also grant` lines rewrite passive mod lines via geometric expansion).
 */
jewels?: Array<JewelInput>,
/**
 * Equipment-socket jewels, by exact PoB ItemSet slot name. An explicit
 * empty list clears these; omission retains imported equipment jewels.
 */
equipment_jewels?: Array<SlotItemInput>,
/**
 * Body-tattoo runes from Runic Meridians (`<RuneSlot slotName="..." runeName="..."/>`),
 * keyed by slot name. An explicit empty map clears them; omission retains imported runes.
 */
tattoo_runes?: { [key in string]: string },
/**
 * Captured beast companion monster variety id (`<BeastCompanion id="..."/>`).
 * Omission retains an imported companion; an empty string clears it.
 */
beast_companion?: string | null,
/**
 * The main-socket-group override (0-based, used for switching the main skill on the Skills page).
 */
main_socket_group?: number,
/**
 * The effective-DPS basis (defaults to true, matching PoB2's main panel basis).
 */
mode_effective?: boolean,
/**
 * The enemy-tier override (`"none" | "boss" | "pinnacle" | "uber"`).
 */
enemy_tier?: EnemyTier,
/**
 * Extra global modifier text (for debugging / hypothetical analysis).
 */
extra_modifiers?: Array<string>,
/**
 * Editable PoB groups. `None` keeps the legacy request behavior; an
 * explicit empty array clears imported custom modifiers.
 */
custom_modifier_blocks?: Array<CustomModifierBlock>, party?: Party,
/**
 * The `<Config>` input override (Config page toggles; bool/number/string).
 */
config_inputs?: { [key in string]: ConfigInputValue },
/**
 * Notes (only written into `<Notes>` by `encode_build_json`; ignored by the calculation path).
 */
notes?: string | null,
/**
 * The original build code at import time (used only by
 * `encode_build_json`): the output is based on it, replacing only the
 * currently active set, with every other loadout preserved as-is.
 * Defaults to generating a single set from scratch.
 */
base_code?: string, };

export type CharacterOverride = { level?: number, class_name?: string, ascendancy_name?: string, };

export type ConfigInputValue = boolean | number | string;

export type CustomModifierBlock = { title: string, enabled: boolean, text: string, };

export type EnemyTier = "none" | "boss" | "pinnacle" | "uber";

export type GemInput = { enabled?: boolean, count?: number | null, enable_global_1?: boolean | null, enable_global_2?: boolean | null, skill_id: string, level: number, quality: number,
/**
 * PoB stat-set selection (1-based); omitted selects the primary form.
 */
stat_set_index?: number | null,
/**
 * Per-granted-effect stat-set selections (PoB2 `<StatSetIndex grantedEffect="X" index="N"/>`,
 * 1-based); takes precedence over `stat_set_index` for exact effect ids.
 */
stat_set_indexes?: { [key in string]: number },
/**
 * Source display metadata for unresolved slots; never used to resolve calculation effects.
 */
name_spec?: string | null,
/**
 * Whether the gem is corrupted; omitted means it is not.
 */
corrupted?: boolean,
/**
 * The monster a minion gem summons (PoB `skillMinion`); a Companion's
 * beast and a Spectre's monster set the Spirit it reserves.
 */
minion?: string | null,
/**
 * Which of the minion's skills it uses (PoB `skillMinionSkill`,
 * 1-based); omitted is the first.
 */
minion_skill?: number | null, };

export type JewelInput = { socket_node: number, text: string,
/**
 * Observed results for conquered notables, keyed by their original skill IDs.
 */
timeless_choices?: { [key in string]: string }, };

export type Party = { members: Array<PartyMember>,
/**
 * The source build's outgoing blocks, never applied to itself.
 */
exports: { [key in string]: string }, };

export type PartyMember = { id: string, name: string, enabled: boolean, blocks: { [key in string]: string }, warnings: Array<string>, };

export type SlotIssue = {
/**
 * The equipment slot id / `Flask N`·`Charm N` slot name / `Jewel@<socket_node>`.
 */
slot: string, message: string, };

export type SlotItemInput = { slot: string, text: string, };

export type SocketGroupInput = {
/**
 * Legacy clients used this before masking enabled by weapon set. New
 * requests preserve user enablement independently of weapon-set activity.
 */
full_dps_enabled?: boolean | null, include_in_full_dps?: boolean, group_count?: number | null, weapon_set?: 1 | 2 | 3 | null, weapon_set_mask?: [boolean, boolean, boolean] | null, slot?: string | null, enabled: boolean,
/**
 * PoB's 1-based selection among non-support gems; absent selects the first.
 */
main_active_skill?: number | null,
/**
 * The source marker for an equipment-granted skill group (passed
 * through from decode; `None` for a manual group).
 */
source?: string | null, gems: Array<GemInput>, };

export type UtilitySlotInput = { slot: string, text: string, active?: boolean, };

export type WeaponSwap = {
/**
 * The weapon set in use, 1, 2, or 3.
 */
active: 1 | 2 | 3,
/**
 * The first inactive set's weapons (`active == 1` -> Set 2, `active == 2|3` -> Set 1).
 */
alternate_items: Array<SlotItemInput>,
/**
 * The second inactive set's weapons (`active == 1|2` -> Set 3, `active == 3` -> Set 2).
 */
third_items?: Array<SlotItemInput>,
/**
 * The passives allocated exclusively in Weapon Set 1 and Weapon Set 2.
 */
exclusive_nodes: [Array<number>, Array<number>],
/**
 * The passives allocated exclusively in Weapon Set 3.
 */
third_exclusive_nodes?: Array<number>, };
