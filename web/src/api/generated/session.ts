// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

import type { CalculateBuildResponse } from './calculation.js';
import type { ConfigInputValue, CustomModifierBlock, SocketGroupInput } from './request.js';

export type ApiErrorJson = { code: 'not_initialized' | 'bad_request' | 'decode_error' | 'internal' | 'unknown_tree_version' | 'tree_version_mismatch', message: string, slot?: string, };

export type BuildPatch = { "op": "compound", patches: Array<BuildPatch>, } | { "op": "config_input", key: string, value: ConfigInputValue | null, } | { "op": "equipment_slot", target: EquipmentTarget, slot: string, text: string | null, index?: number, } | { "op": "equipment", items?: Array<PatchSlotItem>, alternate_items?: Array<PatchSlotItem>, third_items?: Array<PatchSlotItem>, active?: 1 | 2 | 3, exclusive_nodes?: [Array<number>, Array<number>], third_exclusive_nodes?: Array<number>, allocated_nodes?: Array<number>, attribute_choices?: { [key in string]: string }, } | { "op": "tree", allocated_nodes?: Array<number>, attribute_choices?: { [key in string]: string }, } | { "op": "skills", socket_groups?: Array<SocketGroupInput>, main_socket_group?: number | null, full_dps?: boolean, } | { "op": "character", level?: number | null, class_name?: string | null, ascendancy_name?: string | null, } | { "op": "custom_modifier_blocks", blocks: Array<CustomModifierBlock> | null, } | { "op": "calc_options", mode_effective?: boolean | null, enemy_tier?: string | null, } | { "op": "flask_active", slots: Array<FlaskActiveEntry>, };

export type BuildSessionResponse = { revision: number, response: CalculateBuildResponse, };

export type EquipmentTarget = "active" | "alternate" | "third";

export type FlaskActiveEntry = { slot: string, active: boolean, };

export type PatchSlotItem = { slot: string,
/**
 * Omitted (or null) reuses the retained text and outcome of this slot;
 * present text parses only when it differs from what the session retains.
 */
text?: string, };
