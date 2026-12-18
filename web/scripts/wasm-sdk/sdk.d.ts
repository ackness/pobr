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
  plan<T = Record<string, unknown>>(request: Record<string, unknown> & { kind: string }): T;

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
