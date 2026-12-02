// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.
// Regenerate: mise run schema:generate

import type { CalculateBuildResponse } from './calculation.js';
import type { ConfigInputValue } from './request.js';

export type ApiErrorJson = { code: 'not_initialized' | 'bad_request' | 'decode_error' | 'internal' | 'unknown_tree_version' | 'tree_version_mismatch', message: string, slot?: string, };

export type BuildPatch = { "op": "config_input", key: string, value: ConfigInputValue | null, } | { "op": "equipment_slot", target: EquipmentTarget, slot: string, text: string | null, index?: number, };

export type BuildSessionResponse = { revision: number, response: CalculateBuildResponse, };

export type EquipmentTarget = "active" | "alternate";
