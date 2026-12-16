// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

import type { CalculateBuildRequest } from './request.js';

export type AllocationPoints = { points_used: number, points_max: number, weapon_points_used: [number, number], third_weapon_points_used?: number, };

export type JewelAllocationGrant = { source: number, nodes: Array<number>, roots: Array<number>, };

export type TreeAllocation = { shared: Array<number>, exclusive: [Array<number>, Array<number>], exclusive_third?: Array<number>, };

export type TreeConnectivityRequest = { tree_version?: string | null, allocated: Array<number>, exclusive_nodes?: [Array<number>, Array<number>] | null, third_exclusive_nodes?: Array<number> | null, root: number | null, grants: Array<JewelAllocationGrant>, };

export type TreeConnectivityResult = { disconnected: boolean, free_nodes: Array<number>, };

export type TreeEditAction = "allocate" | "refund" | "promote";

export type TreeEditRequest = { request: CalculateBuildRequest, node: number, mode: 0 | 1 | 2 | 3, action: TreeEditAction,
/**
 * Campaign reward points earned. Planning defaults to the complete campaign.
 */
quest_points?: number, };

export type TreeEditResponse = { valid: boolean, reason: string | null, result: TreeEditResult | null, current_points?: AllocationPoints | null, };

export type TreeEditResult = { allocation: TreeAllocation, added: Array<number>, removed: Array<number>, promoted: Array<number>, path: Array<number>, points_used: number, points_max: number, weapon_points_used: [number, number], third_weapon_points_used?: number, weapon_points_max: number, };
