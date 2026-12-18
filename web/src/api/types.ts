/** Public WASM JSON types, generated from Rust. Static data files and Web-only
 * types remain below; they do not pass through the WASM JSON API.
 */
export type * from './generated/request.js';
export type * from './generated/dataInfo.js';
export type * from './generated/build.js';
export type * from './generated/calculation.js';
export type * from './generated/analysis.js';
export type * from './generated/catalog.js';
export type * from './generated/tree.js';
export type * from './generated/session.js';

// Compatibility names and projections of the generated types.
export type {
  AilmentBreakdown as AilmentDetail, BreakdownFormulaStep as FormulaStep,
  DefenceSlotBreakdown as DefenceSlotRow, HandBreakdown as BreakdownHand,
  MainSkillBreakdown as MainSkillInfo, MainSkillHitPart as HitDamagePart,
  ReloadBreakdown as ReloadDetail,
} from './generated/calculation.js';
export type {
  ConditionUsage as LineUsageCondition, GemStatUsage as LineUsageGemStat,
  LineSource as LineUsageSource, LineStatus as LineUsageStatus,
  ModifierStatus as LineUsageModifierStatus, MultiplierUsage as LineUsageMultiplier,
  SkillLevel as LineUsageSkill, UnparsedLine as LineUsageUnparsed, UsageLine as LineUsageLine,
  UsageModifier as LineUsageModifier, UsageRef as LineUsageRef, UsageSummary as LineUsageSummary,
} from './generated/analysis.js';
export type ApiErrorCode = import('./generated/session.js').ApiErrorJson['code'];
export type ItemLineKind = import('./generated/catalog.js').ItemLineJson['kind'];
export type AttributionSourceKind = import('./generated/analysis.js').AttributionEntry['kind'];
export type TreeAllocationMode = import('./generated/tree.js').TreeEditRequest['mode'];
export type SetSelection = Omit<import('./generated/build.js').LoadoutRequest, 'code'>;

// Paired with Rust's SCHEMA_VERSION; checked by the generator and boot handshake.
export const EXPECTED_SCHEMA_VERSION = 29;

// Web optimizer state (not a WASM argument).
export interface StatConstraint {
  stat: string;
  min?: number;
  max?: number;
}


// ---------------------------------------------------------------------------
// Passive tree data (served from schema-23 WASM `passiveTreeJson`)
// ---------------------------------------------------------------------------

export type PassiveNodeKind =
  | 'normal'
  | 'notable'
  | 'keystone'
  | 'mastery'
  | 'jewel_socket'
  | 'ascendancy_start';

export interface PassiveNode {
  skill: number;
  id: string;
  name?: string;
  kind: PassiveNodeKind;
  stats?: string[];
  group?: number;
  orbit?: number;
  orbit_index?: number;
  x?: number;
  y?: number;
  connections?: number[];
  ascendancy_id?: string;
  unlock_constraint?: { nodes: number[]; ascendancy?: string };
  icon?: string;
}

// ---------------------------------------------------------------------------
// Class/ascendancy metadata (`passiveTreeMetaJson`, for new build selector)
// ---------------------------------------------------------------------------

export interface PassiveAscendancy {
  id: string;
  name: string;
}

export interface PassiveClass {
  name: string;
  base_str: number;
  base_dex: number;
  base_int: number;
  ascendancies?: PassiveAscendancy[];
}

export interface PassiveTreeMeta {
  tree: string;
  classes: PassiveClass[];
}

/** Simplified Chinese class/ascendancy lookup (`classNamesJson`, English -> zh-CN, e.g. `"Druid": "德鲁伊"`). */
export interface ClassNames {
  classes: Record<string, string>;
  ascendancies: Record<string, string>;
  /** Null blocks older dictionary text. A separately matched international name may still be used. */
  locales?: Partial<Record<'zh-CN' | 'zh-TW', {
    classes: Record<string, string | null>;
    ascendancies: Record<string, string | null>;
  }>>;
}

// ---------------------------------------------------------------------------
// Built-in config catalog (`configOptionsJson` — shared with `config_interpreter`)
// ---------------------------------------------------------------------------

export type ConfigInputType =
  | 'check'
  | 'count'
  | 'count_allow_zero'
  | 'integer'
  | 'float'
  | 'list'
  | 'text';

export interface ConfigListOption {
  value: string;
  label: string;
}

export interface ConfigOption {
  var: string;
  input_type: ConfigInputType;
  /** PoB2 Config page section name (e.g. `"When In Combat"`). */
  section?: string;
  label?: string;
  tooltip?: string;
  visibility?: ConfigVisibility;
  /** Options for `list` type; `default.index` is 1-based. */
  list_options?: ConfigListOption[];
  default?: { index?: number; state_bool?: boolean; state_number?: number; placeholder_number?: number } | number | boolean | string;
}

/** Catalog predicate families are extensible; unknown families stay visible. */
export interface ConfigVisibility {
  [family: string]: string[] | undefined;
  if_skill?: string[];
  if_skill_type?: string[];
  if_cond?: string[];
  if_enemy_cond?: string[];
  if_minion_cond?: string[];
  if_stat?: string[];
  if_flag?: string[];
  if_option?: string[];
}

export interface ConfigCatalogFile {
  options: ConfigOption[];
}
