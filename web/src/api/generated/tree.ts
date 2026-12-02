// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

import type { CalculateBuildRequest } from './request.js';

export type AllocationPoints = { points_used: number, points_max: number, weapon_points_used: [number, number], };

export type SpecConversion = { index: number, title: string, from_version: string, to_version: string, kept: Array<number>, dropped: Array<TreeConversionNode>, disconnected: Array<TreeConversionNode>, disconnected_by_set: [Array<number>, Array<number>, Array<number>], allocation: TreeAllocation, };

export type TreeAllocation = { shared: Array<number>, exclusive: [Array<number>, Array<number>], };

export type TreeConversionNode = { id: number, name: string, stats: Array<string>, reason: 'missing' | 'changed_identity' | 'socket_missing_or_changed' | 'disconnected' | null, jewel_item_id: number | null, };

export type TreeConversionRequest = { code: string, all_specs?: boolean, };

export type TreeConversionResponse = { code: string, specs: Array<SpecConversion>, };

export type TreeEditAction = "allocate" | "refund" | "promote";

export type TreeEditRequest = { request: CalculateBuildRequest, node: number, mode: 0 | 1 | 2, action: TreeEditAction,
/**
 * Campaign reward points earned. Planning defaults to the complete campaign.
 */
quest_points?: number, };

export type TreeEditResponse = { valid: boolean, reason: string | null, result: TreeEditResult | null, current_points?: AllocationPoints | null, };

export type TreeEditResult = { allocation: TreeAllocation, added: Array<number>, removed: Array<number>, promoted: Array<number>, path: Array<number>, points_used: number, points_max: number, weapon_points_used: [number, number], weapon_points_max: number, };
