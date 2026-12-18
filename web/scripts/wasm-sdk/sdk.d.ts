/// <reference lib="esnext.disposable" />
import type * as RawWasmModule from './pobr_wasm.js';
import type * as Api from './api-types.js';

export type * from './api-types.js';
export type { RawWasmModule };

export interface MinimalCalculateRequest {
  base_life?: number;
  base_mana?: number;
  base_fire_resistance?: number;
  base_cold_resistance?: number;
  base_lightning_resistance?: number;
  base_accuracy?: number;
  enemy_evasion?: number;
  base_hit_min?: number;
  base_hit_max?: number;
  base_action_rate?: number;
  modifiers?: string[];
}

export interface MinimalCalculateResponse {
  life: number;
  mana: number;
  fire_resistance: number;
  cold_resistance: number;
  lightning_resistance: number;
  crit_chance: number;
  crit_multiplier: number;
  total_hit_avg: number;
  hit_chance: number;
  action_rate: number;
  dps: number;
  unsupported_modifiers: string[];
}

export interface JewelBase {
  name: string;
  drop_level: number;
  tags: string[];
  implicits: string[];
}

export interface ReconcileJewelAllocationRequest {
  tree_version?: string | null;
  allocated: number[];
  remaining: number[];
  root: number;
  before_grants: readonly Api.PassiveAllocationGrant[];
  after_grants: readonly Api.PassiveAllocationGrant[];
}

export interface ReconcileJewelAllocationResult {
  retained: number[];
}

export type CraftingCatalog = Omit<Api.CraftCatalog, 'bases'> & {
  bases: Array<Api.CraftBase & { display_names?: Partial<Record<'zh-CN' | 'zh-TW', string>> }>;
};

export interface EnemyPreset {
  id: string;
  min_level: number;
  elemental_resist_bonus: number;
  chaos_resist_bonus: number;
  armour_mult_pct: { base: number; num: number; den: number };
  evasion_mult_pct: { base: number; num: number; den: number };
  enemy_mods: Array<{ name: string; mod_type: string; value: number; effective_only: boolean }>;
}

export interface EnemyPresets {
  max_enemy_level: number;
  tiers: EnemyPreset[];
}

export interface GemDescriptionIndex {
  scopes: Record<'ActiveSkills.Description' | 'GemEffects.SupportText', Record<string, string>>;
  variants: Record<string, string[]>;
  activeSkills: Record<string, string>;
  requirements: Record<string, Api.AttributeChoice[] | null>;
  catalogs: Array<{ locale: 'zh-CN' | 'zh-TW'; scopes: Record<string, Record<string, [string | null, string | null]>> }>;
}

export type GameNameKind = 'base_item' | 'skill' | 'affix' | 'passive_node' | 'word' | 'rare_word';

export type GameNameRequest =
  | { kind: 'passive'; id: string; name: string }
  | { kind: 'base'; name: string; id?: string }
  | { kind: 'itemClass'; id?: string | null; name: string }
  | { kind: 'monster'; id?: string | null; name: string };

export interface WasmMentionReplacement {
  target: string;
  target_script_convert?: boolean;
  aliases: string[];
}

export interface WasmLocalizedText {
  text: string;
  origin: Api.TextOrigin | null;
  script_convert?: boolean;
  mentions?: WasmMentionReplacement[];
}

export interface CharacterState {
  level: number;
  class_name: string;
  ascendancy_name: string;
}

export interface CalcParams {
  main_socket_group?: number;
  enemy_tier?: Api.EnemyTier;
  config_inputs: Record<string, Api.ConfigInputValue>;
  extra_modifiers?: string[];
  custom_modifier_blocks?: Api.CustomModifierBlock[];
  party?: Api.Party;
}

export interface BuildState {
  plannerSource?: string;
  sourceBackfillComplete?: boolean;
  treeVersion?: string | null;
  weaponSwap?: Api.WeaponSwap | null;
  pobCode: string | null;
  character: CharacterState;
  allocatedNodes: number[];
  attributeChoices: Record<string, Api.AttributeChoice>;
  variantOverrides?: Record<string, number>;
  socketGroups: Api.SocketGroupInput[];
  items: Api.SlotItemInput[];
  flasks: Api.UtilitySlotInput[];
  limbs: Api.SlotItemInput[];
  squireItems?: Api.SlotItemInput[];
  jewels: Api.JewelInput[];
  equipmentJewels?: Api.SlotItemInput[];
  tattooRunes?: Record<string, string>;
  beastCompanion?: string | null;
  annotations: Record<string, string>;
  params: CalcParams;
}

export interface SavedSession {
  version: 1;
  data_version?: string;
  state: BuildState;
  notes: string;
}

export type PobrErrorCode = Api.ApiErrorCode | (string & {});

export interface PobrApiErrorDetails {
  code?: PobrErrorCode;
  message: string;
  slot?: string;
  raw?: unknown;
  exportName?: string;
  cause?: unknown;
}

export declare class PobrApiError extends Error {
  readonly code: PobrErrorCode;
  readonly slot?: string;
  readonly raw: unknown;
  exportName?: string;
  constructor(details: PobrApiErrorDetails);
  static from(err: unknown, exportName?: string): PobrApiError;
  toJSON(): { name: string; code: PobrErrorCode; message: string; slot?: string; exportName?: string };
}

export type WasmBinarySource = URL | string | ArrayBuffer | ArrayBufferView | WebAssembly.Module | Response;
export interface DataPackObject { version?: string | null; files: Record<string, string | Uint8Array>; }
export type DataPackSource = URL | string | ArrayBuffer | ArrayBufferView | Response | DataPackObject;
export type DigestFn = (bytes: Uint8Array) => string | Promise<string>;

export interface ReloadDataOptions {
  dataPack?: DataPackSource | null | false;
  dataFiles?: Record<string, string | Uint8Array>;
  dataOverlay?: Record<string, string | Uint8Array>;
  /** Verify schema-3 `manifest.json` SHA-256 digests (default `true`; uses native crypto + `initStagedDataVerified`, else `initStagedData`). */
  verifyIntegrity?: boolean;
  digest?: DigestFn | null;
  forceReload?: boolean;
}

export interface CreatePobrEngineOptions extends ReloadDataOptions {
  baseUrl?: URL | string;
  wasm?: WasmBinarySource;
  wasmModule?: Partial<typeof RawWasmModule> & Record<string, unknown>;
  expectedSchemaVersion?: number;
  defaultLocale?: string;
}

export type BuildSource =
  | string | SavedSession | BuildState | Api.BuildJson | Api.SelectedLoadoutJson
  | Api.CalculateBuildRequest | Record<string, unknown> | null | undefined;

export interface OpenBuildOptions {
  calculate?: boolean;
  breakdowns?: string[];
  mode_effective?: boolean;
  enemy_tier?: Api.EnemyTier;
  full_dps?: boolean;
  notes?: string;
}

export interface InspectBuildOptions {
  breakdown?: boolean | string[];
  breakdownActor?: Api.BreakdownActor;
  attribution?: boolean | string[];
  usage?: boolean;
  skillMetrics?: boolean;
  overrides?: Partial<Api.CalculateBuildRequest>;
}

export interface InspectBuildResult {
  build: BuildState;
  decoded: Api.BuildJson | null;
  calculation: Api.CalculateBuildResponse;
  breakdown?: Record<string, Api.Breakdown>;
  attribution?: Api.AttributionResponse;
  usage?: Api.LineUsageResponse;
  skillMetrics?: Api.SkillMetricsResponse;
}

export type ItemTextOrDraft = string | { text: string };
export interface EquipItemOptions { target?: Api.EquipmentTarget; }

export type EquipmentUpdate = Api.SlotItemInput[] | {
  items?: Api.SlotItemInput[];
  alternate_items?: Api.SlotItemInput[];
  third_items?: Api.SlotItemInput[];
  active?: 1 | 2 | 3;
  exclusive_nodes?: [number[], number[]];
  third_exclusive_nodes?: number[];
  allocated_nodes?: number[];
  attribute_choices?: Record<string, Api.AttributeChoice>;
};

export interface CalcOptionsPatch {
  mode_effective?: boolean | null;
  enemy_tier?: Api.EnemyTier | null;
}

export interface NodePowerBuildOptions {
  power_stat?: string;
  max_depth?: number | null;
  nodes?: number[] | null;
  window?: Api.NodePowerWindow | null;
}

export interface OptimizeBuildVariantsOptions {
  stats?: string[];
  include_baseline?: boolean | null;
}

export interface EncodeBuildOptions { includeBaseCode?: boolean; notes?: string; }
export interface EncodeBuildFileOptions extends EncodeBuildOptions { all_loadouts?: boolean; source?: string; }

// Planner API types (all 17 `PlanRequest` / `PlanResponse` kinds)
export type ObjectivePresetId = 'balanced' | 'dps' | 'dpsPerMana' | 'life' | 'ehp';
export type PassivePlanMode = 'allocate' | 'reallocate';
export type TradeRealm = 'intl' | 'cn';
export type ConfigBasis = 'own' | 'a';
export type Applicability = 'applicable' | 'not_applicable' | 'unknown';
export type StatsMap = Record<string, number>;
export type TradeCatalog = Record<string, unknown>;
type PlanOf<T, K extends keyof T = never> = Omit<T, 'request' | K>;
type NodeDelta = { allocate: number[]; deallocate: number[]; target: number };
interface ObjOpts { objective?: PlannerObjective; objective_preset?: ObjectivePresetId | string; catalog?: TradeCatalog; }
interface ReqOpts { request: Api.CalculateBuildRequest; }
interface EvalMeta { baseline: StatsMap; evaluated: number; limited: boolean; unmodeled: number; }
interface OptSlot { slot: string; category?: string; item_level?: number; max_evaluations?: number; }

export interface PlannerObjective { stat?: string; per?: string; secondary_stat?: string; soft_minimums?: Array<{ stat: string; min: number }>; constraints?: Api.StatConstraint[]; }
export interface TradeStatTemplate { id: string; line: string; value: number; kind?: string; [k: string]: unknown; }
export interface WeightedStat extends TradeStatTemplate { weight: number; }
export interface WeightedAffixResult extends WeightedStat { gain: number; gain_percent: number; reference?: Record<string, unknown>; }
export interface TradeQueryOptions { category: string; realm?: TradeRealm; price?: { max: number; currency?: string }; minimum_weight?: number; max_level?: number; include_unique?: boolean; required_stats?: string[]; }
export interface GemTradeFilter { name: string; level: number; quality: number; }
export interface EquipmentScore { score: number; complete: boolean; matched_lines: number; total_lines: number; contributions: Array<WeightedStat & { score: number }>; unscored_lines: string[]; }
export interface TradeOptimizationData {
  baseline: StatsMap; weighted: WeightedAffixResult[]; combinations: Array<{ mods: Array<Record<string, unknown>>; text: string; stats: StatsMap; score: number }>;
  evaluated: number; limited: boolean; minimum_weight: number; unsupported: string[]; current_item_score: EquipmentScore | null; score_warnings: string[];
}

export interface OptimizeSupportsParams extends ReqOpts, ObjOpts { group_index?: number; capacity?: number; include_lineage?: boolean; excluded_skill_ids?: string[]; }
export interface OptimizeSupportsResult { kind: 'optimize_supports'; baseline: StatsMap; baseline_unsupported: string[]; plans: Array<{ supports: Api.GemInput[]; variant: Api.VariantInput; stats: StatsMap }>; excluded: Array<Record<string, unknown>>; candidates: number; evaluated: number; unmodeled: number; }
export interface CompareSupportsParams extends ReqOpts { group_index?: number; skill_ids: string[]; candidate_gems?: Record<string, Api.GemInput>; damage_stat?: string; baseline?: { stats: StatsMap; unsupported: string[] }; catalog?: TradeCatalog; }
export interface CompareSupportsResult { kind: 'compare_supports'; baseline: { stats: StatsMap; unsupported: string[] }; results: Record<string, { skill_id: string; status: 'gain' | 'flat' | 'no-metric' | 'unmodeled' | 'error'; before?: number; after?: number; delta?: number; percent?: number; ehp_after?: number; ehp_percent?: number; new_unsupported: string[]; error?: string }>; }
export interface PlanPassivesParams extends ReqOpts, Omit<ObjOpts, 'catalog'> { points?: number; mode?: PassivePlanMode; exclusive_nodes?: number[]; tree_effects?: Api.PassiveJewelState; }
export interface PlanPassivesResult extends EvalMeta { kind: 'plan_passives'; baseline_unsupported: string[]; excluded: Array<{ plan: NodeDelta; unsupported: string[]; error?: string }>; plans: Array<NodeDelta & { stats: StatsMap }>; }
export interface JewelPassiveCandidate { id: string; label: string; jewel: Api.JewelInput; }
export interface PlanJewelPassivesParams extends ReqOpts, ObjOpts { candidates: JewelPassiveCandidate[]; points?: number; mode?: PassivePlanMode; exclusive_nodes?: number[]; }
export interface PlanJewelPassivesResult extends EvalMeta { kind: 'plan_jewel_passives'; diagnostics: string[]; plans: Array<NodeDelta & { candidate_id: string | null; candidate_label: string; jewels: Api.JewelInput[]; allocated_nodes: number[]; attribute_choices: Record<string, string>; stats: StatsMap }>; }
export interface EquipmentCandidate { id: string; item_id: string; label: string; slot: string; text: string; }
export interface PlanEquipmentParams extends ReqOpts, ObjOpts { candidates: EquipmentCandidate[]; max_replacements?: number; }
export interface PlanEquipmentResult { kind: 'plan_equipment'; baseline: StatsMap; evaluated: number; limited: boolean; max_replacements: number; plans: Array<{ candidate_ids: string[]; items: Api.SlotItemInput[]; stats: StatsMap; unsupported: string[]; warnings?: string[]; error?: string }>; }
export interface FitStatValue { id: string; value: number | null; }
export interface FitEquipmentParams extends ReqOpts { raw: string; slots: string[]; before?: FitStatValue[]; catalog?: TradeCatalog; }
export interface FitEquipmentResult { kind: 'fit_equipment'; text: string; before: FitStatValue[]; positions: Array<{ slot: string; after: FitStatValue[]; unsupported: string[]; limit_warning?: boolean; unchecked?: boolean; charm_limit?: number; outside_pack?: boolean }>; rejected?: Array<{ slot: string; reason: string }>; }
export interface TradeWeightsParams extends ReqOpts, ObjOpts, OptSlot {}
export interface TradeWeightsResult extends TradeOptimizationData { kind: 'trade_weights'; }
export interface OptimizeTradeAffixesParams extends TradeWeightsParams { beam_width?: number; combinations?: boolean; }
export interface OptimizeTradeAffixesResult extends TradeOptimizationData { kind: 'optimize_trade_affixes'; }
export interface ScoreTradeItemsParams { items: string[]; weighted: WeightedStat[]; templates?: TradeStatTemplate[]; catalog?: TradeCatalog; }
export interface ScoreTradeItemsResult { kind: 'score_trade_items'; scores: EquipmentScore[]; }
export interface GemPlan { acquisition: 'skill-adjustment' | 'market-lineage' | 'market-skill'; gem: { skill_id: string; name: string; [k: string]: unknown }; group: number; position: number; level: number; quality: number; variant: Api.VariantInput; gain_percent?: number; gain?: number; stats?: StatsMap; baseline?: StatsMap; }
export interface PlanGemUpgradesParams extends ReqOpts, ObjOpts { group_index?: number; }
export interface PlanGemUpgradesResult { kind: 'plan_gem_upgrades'; plans: GemPlan[]; }
export interface PositionAnalysis { category?: string; weights?: TradeOptimizationData; gems?: GemPlan[]; error?: string; }
export interface TradePriorityParams extends ObjOpts { results?: Record<string, PositionAnalysis>; request?: Api.CalculateBuildRequest; slots?: string[]; damage_stat?: string; max_evaluations_per_slot?: number; }
export interface TradePriorityResult { kind: 'trade_priority'; positions: Array<{ slot: string; gain: number; gain_percent?: number; dps_percent?: number; ehp_percent?: number; life_delta: number; dps_delta: number; ehp_delta: number; deficit: number; reference: string; limited: boolean }>; analyses: Record<string, PositionAnalysis>; }
export interface BuildTradeUrlParams { league: string; weighted: WeightedStat[]; options?: TradeQueryOptions; }
export interface BuildTradeUrlResult { kind: 'build_trade_url'; url: string; query: Record<string, unknown>; }
export interface BuildGemTradeUrlParams { league: string; gem: GemTradeFilter; options?: Partial<TradeQueryOptions>; }
export interface BuildGemTradeUrlResult { kind: 'build_gem_trade_url'; url: string; }
export interface BuildTradeUrlSlotOptions extends PlanOf<TradeWeightsParams, 'slot'>, Partial<TradeQueryOptions> { league?: string; options?: Partial<TradeQueryOptions>; }
export interface CompareBuildsParams { a: Api.CalculateBuildRequest | PobrBuild; b: Api.CalculateBuildRequest | PobrBuild; basis?: ConfigBasis; include_structural_diff?: boolean; }
export interface StatComparison { id: string; before?: number | null; after?: number | null; delta: number | null; percent: number | null; changed: boolean; }
export interface CompareBuildsResult { kind: 'compare_builds'; basis: ConfigBasis; before: Record<string, unknown>; after: Record<string, unknown>; stats: StatComparison[]; diffs: Array<{ id: string; before: number; after: number; delta: number }>; structural?: { items: Array<Record<string, unknown>>; weapons: Array<Record<string, unknown>>; skills: Array<Record<string, unknown>>; config: Array<Record<string, unknown>>; tree: { only_a: number[]; only_b: number[]; both: number[]; overlay: Array<Record<string, unknown>>; unplaced_a: number[]; unplaced_b: number[] } }; }
export interface CraftBaseTextParams { base?: Record<string, unknown>; base_name?: string; rarity: string; item_level: number; quality?: number; catalog?: TradeCatalog; }
export interface CraftBaseTextResult { kind: 'craft_base_text'; text: string; }
export interface ItemEditRow { start: number; end: number; text: string; line?: { source_lines?: [number, number]; text: string; kind: string; modifier_sources?: string[] }; }
export interface EditItemLinesParams { text: string; rows?: ItemEditRow[]; edits?: Record<number, string | null>; added?: string[]; }
export interface EditItemLinesResult { kind: 'edit_item_lines'; text: string; rows: ItemEditRow[]; }
export interface ResolveConfigParams { request?: Api.CalculateBuildRequest; context?: Api.ConfigContext; options?: Api.ConfigOption[]; config_inputs?: Record<string, Api.ConfigInputValue>; enemy_tier?: Api.EnemyTier | string; character_level?: number; all_options?: boolean; data_version?: string; audited_data_version?: string; }
export interface ResolvedConfigOption { var: string; input_type: string; section?: string; label?: string; exists_in_game: boolean; applicability: Applicability; visible: boolean; inherits_enemy_preset: boolean; default_value?: unknown; effective_value?: unknown; is_explicit: boolean; }
export interface ResolveConfigResult { kind: 'resolve_config'; enemy_tier: string; inherited_enemy_values: StatsMap; hit_types: string[]; has_energy_trigger: boolean; config_context?: Api.ConfigContext; options: ResolvedConfigOption[]; visible_vars: string[]; }
export type PlanRequest = Record<string, unknown> & { kind: string };
export type PlanResponse = OptimizeSupportsResult | CompareSupportsResult | PlanPassivesResult | PlanJewelPassivesResult | PlanEquipmentResult | FitEquipmentResult | TradeWeightsResult | OptimizeTradeAffixesResult | ScoreTradeItemsResult | TradePriorityResult | PlanGemUpgradesResult | BuildTradeUrlResult | BuildGemTradeUrlResult | CompareBuildsResult | CraftBaseTextResult | EditItemLinesResult | ResolveConfigResult;

export declare class PobrBuild {
  readonly sessionId: number;
  readonly revision: number | null;
  readonly disposed: boolean;
  readonly state: BuildState;
  readonly notes: string;
  readonly lastResult: Api.CalculateBuildResponse | null;

  constructor(
    engine: PobrEngine,
    state: BuildState,
    options?: { notes?: string; calcOptions?: { mode_effective?: boolean; full_dps?: boolean; breakdowns?: string[] }; calculate?: boolean },
  );

  toRequest(overrides?: Partial<Api.CalculateBuildRequest>): Api.CalculateBuildRequest;
  patch(buildPatch: Api.BuildPatch): Api.CalculateBuildResponse;
  setConfig(key: string, value: Api.ConfigInputValue | null | undefined): Api.CalculateBuildResponse;
  equipItem(slot: string, itemTextOrDraft: ItemTextOrDraft, options?: EquipItemOptions): Api.CalculateBuildResponse;
  unequipItem(slot: string, options?: EquipItemOptions): Api.CalculateBuildResponse;
  setEquipment(equipment: EquipmentUpdate): Api.CalculateBuildResponse;
  setTree(nodes: number[], attrOverrides?: Record<string, Api.AttributeChoice>): Api.CalculateBuildResponse;
  setSkills(groups: Api.SocketGroupInput[], mainGroupIndex?: number | null): Api.CalculateBuildResponse;
  setCharacter(patch: { level?: number | null; class_name?: string | null; ascendancy_name?: string | null }): Api.CalculateBuildResponse;
  setCustomModifiers(blocks: Api.CustomModifierBlock[] | string[] | null): Api.CalculateBuildResponse;
  setCalcOptions(opts: CalcOptionsPatch): Api.CalculateBuildResponse;
  setFlaskActive(indexOrSlot: number | string, active: boolean): Api.CalculateBuildResponse;
  setNotes(notes: string): this;

  stat(id: string): number | null;
  calculate(overrides?: Partial<Api.CalculateBuildRequest>): Api.CalculateBuildResponse;
  breakdown(statIds?: readonly string[], actor?: Api.BreakdownActor): Record<string, Api.Breakdown>;
  attribution(fields?: readonly string[]): Api.AttributionResponse;
  usage(): Api.LineUsageResponse;
  skillMetrics(): Api.SkillMetricsResponse;
  nodePower(powerStat?: string | NodePowerBuildOptions, options?: NodePowerBuildOptions): Api.NodePowerResponse;
  optimizeVariants(variants: Api.VariantInput[], statsOrOptions?: string[] | OptimizeBuildVariantsOptions): Api.OptimizeVariantsResponse;

  // Stateful Planner Helpers (auto-injecting live `this.toRequest()`)
  optimizeSupports(options?: PlanOf<OptimizeSupportsParams>): OptimizeSupportsResult;
  compareSupports(skillIdsOrOptions: readonly string[] | PlanOf<CompareSupportsParams>, options?: PlanOf<CompareSupportsParams, 'skill_ids'>): CompareSupportsResult;
  planPassives(options?: PlanOf<PlanPassivesParams>): PlanPassivesResult;
  planJewelPassives(candidatesOrOptions: JewelPassiveCandidate[] | PlanOf<PlanJewelPassivesParams>, options?: PlanOf<PlanJewelPassivesParams, 'candidates'>): PlanJewelPassivesResult;
  planEquipment(candidatesOrOptions: EquipmentCandidate[] | PlanOf<PlanEquipmentParams>, options?: PlanOf<PlanEquipmentParams, 'candidates'>): PlanEquipmentResult;
  fitEquipment(rawOrOptions: string | (PlanOf<FitEquipmentParams, 'slots'> & { slots?: string[] }), slots?: string[], options?: PlanOf<FitEquipmentParams, 'raw' | 'slots'>): FitEquipmentResult;
  tradeWeights(slotOrOptions: string | PlanOf<TradeWeightsParams>, options?: PlanOf<TradeWeightsParams, 'slot'>): TradeWeightsResult;
  optimizeTradeAffixes(slotOrOptions: string | PlanOf<OptimizeTradeAffixesParams>, options?: PlanOf<OptimizeTradeAffixesParams, 'slot'>): OptimizeTradeAffixesResult;
  scoreTradeItems(itemsOrOptions: string[] | ScoreTradeItemsParams, weightedOrSlot?: WeightedStat[] | string, options?: PlanOf<TradeWeightsParams, 'slot'> & Omit<ScoreTradeItemsParams, 'items' | 'weighted'>): ScoreTradeItemsResult;
  tradePriority(slotsOrOptions?: readonly string[] | PlanOf<TradePriorityParams>, options?: PlanOf<TradePriorityParams, 'slots'>): TradePriorityResult;
  planGemUpgrades(options?: PlanOf<PlanGemUpgradesParams>): PlanGemUpgradesResult;
  buildTradeUrl(slotOrParams: string | BuildTradeUrlParams | ({ slot: string } & BuildTradeUrlSlotOptions), options?: BuildTradeUrlSlotOptions): BuildTradeUrlResult;
  compareWith(other: PobrBuild | BuildSource, options?: { basis?: ConfigBasis; include_structural_diff?: boolean }): CompareBuildsResult;
  resolveConfig(options?: PlanOf<ResolveConfigParams>): ResolveConfigResult;

  encode(options?: EncodeBuildOptions): string;
  encodeBuildFile(name?: string, options?: EncodeBuildFileOptions): Api.BuildPlannerExport;
  toSavedSession(notes?: string): SavedSession;
  clone(options?: { notes?: string; calculate?: boolean }): PobrBuild;
  dispose(): void;
  [Symbol.dispose](): void;
}

export declare class PobrEngine {
  readonly raw: typeof RawWasmModule & Record<string, unknown>;
  readonly schemaVersion: number;
  defaultLocale: string;

  constructor(wasm: Partial<typeof RawWasmModule> & Record<string, unknown>, options?: { baseUrl?: URL; defaultLocale?: string });

  callRawJson<T = unknown>(exportName: string, ...args: unknown[]): T;
  reloadData(options?: ReloadDataOptions): Promise<void>;

  // Meta / Lifecycle
  dataInfo(): Api.DataInfo;
  isDataReady(): boolean;
  availableLocales(): Api.LocaleInfo[];

  // Decode / Encode / Import / Loadouts
  decodeBuild(code: string): Api.BuildJson;
  encodeBuild(request: Api.CalculateBuildRequest): string;
  decodeBuildLoadout(request: Api.LoadoutRequest): Api.SelectedLoadoutJson;
  manageLoadout(request: Api.ManageLoadoutRequest): string;
  decodeBuildFile(content: string | Record<string, unknown>): Api.BuildJson;
  encodeBuildFile(request: Api.BuildPlannerExportRequest): Api.BuildPlannerExport;
  importTradeItems(items: unknown[]): Api.TradeItemImportResult[];
  importPartyMember(code: string): Api.PartyMember;

  // Calculation, Incremental Session & Analysis
  calculate(input: MinimalCalculateRequest): MinimalCalculateResponse;
  calculateBuild(request: Api.CalculateBuildRequest): Api.CalculateBuildResponse;
  startBuildSession(request: Api.CalculateBuildRequest): Api.BuildSessionResponse;
  applyBuildPatch(revision: number, patch: Api.BuildPatch): Api.BuildSessionResponse;
  skillMetrics(request: Api.CalculateBuildRequest): Api.SkillMetricsResponse;
  breakdownDescriptors(): Record<string, Api.DetailKind>;
  attribution(request: Api.AttributionRequest): Api.AttributionResponse;
  lineUsage(request: Api.CalculateBuildRequest): Api.LineUsageResponse;
  nodePower(request: Api.NodePowerRequest): Api.NodePowerResponse;
  optimizeVariants(request: Api.OptimizeVariantsRequest): Api.OptimizeVariantsResponse;
  plan<T = PlanResponse>(request: PlanRequest | (Record<string, unknown> & { kind: string })): T;

  // Typed Planners (17 operations backed by `planJson`)
  optimizeSupports(params: OptimizeSupportsParams): OptimizeSupportsResult;
  compareSupports(params: CompareSupportsParams): CompareSupportsResult;
  planPassives(params: PlanPassivesParams): PlanPassivesResult;
  planJewelPassives(params: PlanJewelPassivesParams): PlanJewelPassivesResult;
  planEquipment(params: PlanEquipmentParams): PlanEquipmentResult;
  fitEquipment(params: FitEquipmentParams): FitEquipmentResult;
  tradeWeights(params: TradeWeightsParams): TradeWeightsResult;
  optimizeTradeAffixes(params: OptimizeTradeAffixesParams): OptimizeTradeAffixesResult;
  scoreTradeItems(params: ScoreTradeItemsParams): ScoreTradeItemsResult;
  tradePriority(params: TradePriorityParams): TradePriorityResult;
  planGemUpgrades(params: PlanGemUpgradesParams): PlanGemUpgradesResult;
  buildTradeUrl(params: BuildTradeUrlParams): BuildTradeUrlResult;
  buildGemTradeUrl(params: BuildGemTradeUrlParams): BuildGemTradeUrlResult;
  compareBuilds(params: CompareBuildsParams): CompareBuildsResult;
  craftBaseText(params: CraftBaseTextParams): CraftBaseTextResult;
  editItemLines(params: EditItemLinesParams): EditItemLinesResult;
  resolveConfig(params?: ResolveConfigParams): ResolveConfigResult;

  // Items / Crafting / Runes / Supports
  classifyItemLines(text: string): Api.ItemLineJson[];
  runeCatalog(itemText?: string): Api.RuneCatalogEntry[];
  itemAugmentInfo(itemText: string): Api.ItemAugmentInfo;
  reforgeRunes(request: Api.ReforgeRequest): Api.ItemTextResponse;
  uniqueCatalog(): Api.UniqueEntry[];
  uniqueItemDraft(selection: Api.UniqueSelection): Api.UniqueDraft;
  itemCraftingCatalog(): CraftingCatalog;
  normalizeItemDraft(text: string): Api.ItemTextResponse;
  supportGroupsCompatible(input: Api.SocketGroupInput[] | Api.SupportGroupsRequest): boolean[];

  // Passive Tree
  previewTreeEdit(request: Api.TreeEditRequest): Api.TreeEditResponse;
  reconcileJewelAllocation(request: ReconcileJewelAllocationRequest): ReconcileJewelAllocationResult;
  checkTreeConnectivity(request: Api.TreeConnectivityRequest): Api.TreeConnectivityResult;

  // Catalogs
  displayCatalog(): Api.DisplayCatalogEntry[];
  gemCatalog(): Api.GemCatalogEntry[];
  minionCatalog(): Api.MinionCatalog;
  tradeCatalog(): Record<string, unknown>;
  jewelBases(): JewelBase[];
  passiveTree(treeVersion?: string): Api.PassiveNode[];
  passiveTreeMeta(): Api.PassiveTreeMeta;
  configOptions(): Api.ConfigOption[];
  enemyPresets(): EnemyPresets | null;
  classNames(): Api.ClassNames;
  gemDescriptions(): GemDescriptionIndex | null;

  // i18n
  gameName(kind: GameNameKind, id: string, lang?: string): string | undefined;
  translateLines(lines: readonly string[], lang?: string): string[];
  translateLinesDetailed(lines: readonly string[], lang?: string): Api.DetailedLine[];
  parseLocalizedLines(lines: readonly string[], lang?: string): string[];
  localizeLinesDetailed(lines: readonly string[], lang?: string): WasmLocalizedText[];
  localizeNamesDetailed(requests: readonly GameNameRequest[], lang?: string): WasmLocalizedText[];

  // High-level Developer Helpers
  openBuild(source?: BuildSource, options?: OpenBuildOptions): PobrBuild;
  inspectBuild(source: BuildSource, options?: InspectBuildOptions): InspectBuildResult;
}

export declare function createPobrEngine(options?: CreatePobrEngineOptions): Promise<PobrEngine>;
export declare function parseApiError(err: unknown): Api.ApiErrorJson;
export declare function getStat(result: { stats?: ReadonlyArray<{ id: string; value: number | null }> } | null | undefined, id: string): number | null;
export declare function isGzipBytes(bytes: Uint8Array): boolean;
export declare function parseDataPack(input: DataPackSource, baseUrl?: URL): Promise<{ version: string | null; files: Record<string, string | Uint8Array> }>;
export declare function verifyDataFilesIntegrity(files: Record<string, string | Uint8Array>, digestFn: DigestFn | null): Promise<{ verified: boolean; encodedBytes: Map<string, Uint8Array> }>;
export declare function buildJsonToState(decoded: Api.BuildJson | Api.SelectedLoadoutJson, options?: { pobCode?: string | null }): BuildState;
export declare function buildStateToRequest(state: BuildState, overrides?: Partial<Api.CalculateBuildRequest>): Api.CalculateBuildRequest;
export declare function applyPatchToBuildState(
  prevState: BuildState,
  patch: Api.BuildPatch,
  prevCalcOptions?: { mode_effective?: boolean; full_dps?: boolean; breakdowns?: string[] },
  baselineCharacter?: CharacterState,
): { state: BuildState; calcOptions: { mode_effective?: boolean; full_dps?: boolean; breakdowns?: string[] } };
