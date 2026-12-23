import type {
  AttributeChoice,
  AttributionResponse,
  BuildJson,
  ClassNames,
  CalculateBuildRequest,
  CalculateBuildResponse,
  ConfigInputValue,
  CustomModifierBlock,
  EnemyTier,
  SkillMetricsResponse,
  JewelInput,
  LoadoutJson,
  SetSelection,
  PassiveTreeMeta,
  SlotItemInput,
  UtilitySlotInput,
  SocketGroupInput,
  WeaponSwap,
  TreeEditResult,
} from '../../api/types';
import type { Annotations } from '../../lib/annotations';
import type { StageSnapshot, BuildWorkspace } from '../../lib/buildWorkspace';

export interface CharacterState {
  level: number;
  class_name: string;
  ascendancy_name: string;
}

export interface CalcParams {
  main_socket_group?: number;
  enemy_tier?: EnemyTier;
  config_inputs: Record<string, ConfigInputValue>;
  /** Extra global modifier text (custom modifiers on Config page, one line per entry). */
  extra_modifiers?: string[];
  custom_modifier_blocks?: CustomModifierBlock[];
  party?: import('../../api/types').Party;
}

/** Full editable session state (recalculation requests derive from this). */
export interface BuildState {
  plannerSource?: string;
  /** Complete edited snapshot: source XML is metadata, not a source of missing overrides. */
  sourceBackfillComplete?: boolean;
  treeVersion?: string | null;
  weaponSwap?: WeaponSwap | null;
  pobCode: string | null;
  character: CharacterState;
  allocatedNodes: number[];
  /** 3-way attribute choice per travel node (skill id -> `str`/`dex`/`int`). */
  attributeChoices: Record<string, AttributeChoice>;
  /** Passive variant effect IDs by node ID, including unallocated nodes. Missing in legacy saves. */
  variantOverrides?: Record<string, number>;
  /** Socket groups (materialized on import, editable afterward; always uploaded as a full replacement). */
  socketGroups: SocketGroupInput[];
  /** Raw text per equipment slot (same full-replacement semantics). */
  items: SlotItemInput[];
  /** Equipped flasks/charms and active flags (slots `Flask 1/2`, `Charm 1..6` + PoB text; full replacement). */
  flasks: UtilitySlotInput[];
  /** Graft/limb slots (`arm1`/`arm2`/`leg1`/`leg2` + PoB text; sibling group alongside gear, full replacement). */
  limbs: SlotItemInput[];
  /** Summon Squire equipment slots (`squire_weapon1`..`squire_boots` + PoB text; full replacement). */
  squireItems?: SlotItemInput[];
  /** Socketed jewels with raw PoB text and the observed timeless choices for each socket. */
  jewels: JewelInput[];
  /** Exact PoB equipment socket names; undefined only in older saved states. */
  equipmentJewels?: SlotItemInput[];
  /** Body-tattoo runes from Runic Meridians (`<RuneSlot>`), keyed by slot name; undefined only in older saved states. */
  tattooRunes?: Record<string, string>;
  /** Captured beast companion variety ID (`<BeastCompanion id="..."/>`), when present. */
  beastCompanion?: string | null;
  /** Per-entity annotations (key format in `lib/annotations`); excluded from calculation, embedded into `<Notes>` on share. */
  annotations: Annotations;
  params: CalcParams;
}

/** What this tab was told after keeping in step with a change another tab made. */
export interface SyncNotice {
  kind: 'updated' | 'current-updated' | 'current-removed' | 'conflict';
  id: number;
}

export type ImportDestination = 'newBuild' | 'currentStage';
export interface ImportOptions { destination: ImportDestination; name?: string; onError?: (message: string) => void }

export interface TreePlan {
  jewels: JewelInput[];
  allocatedNodes: number[];
  attributeChoices: Record<string, AttributeChoice>;
}

/** Library entry: reusable gear or jewel (PoB item text). */
export interface LibraryItem {
  id: string;
  kind: 'item' | 'jewel';
  /** Display name (second line of PoB item text, i.e., the item name). */
  name: string;
  text: string;
  /** Source equipment slot (recorded on import/save; missing on legacy entries -> excluded from slot filter). */
  slot?: string;
  sourceBuild?: { id: string; name: string };
}

/** Skill-group set: full `socket_groups` snapshot for one-click switching. */
export interface SkillSet {
  id: string;
  name: string;
  groups: SocketGroupInput[];
  main_socket_group?: number;
}

/** Library (persisted independently from individual builds—reusable across builds). */
export interface Library {
  items: LibraryItem[];
  skillSets: SkillSet[];
}

/** Local save envelope (shared schema between `localStorage` and JSON export files). */
export interface SavedSession {
  /** Save format version (forward-compatibility gate). */
  version: 1;
  /** Game data used when this stage was saved; absent in legacy saves. */
  data_version?: string;
  state: BuildState;
  notes: string;
}

/** One undo entry: the state a step returns to plus the decoded source view that went with it. */
export interface HistoryEntry {
  state: BuildState;
  build: BuildJson | null;
}

export interface BuildSession {
  saveComparisonBaseline: () => void;
  comparisonRevision: number;
  startBaselineComparison: () => void;
  treeVersion?: string | null;
  dataVersion: string | null;
  workspace: BuildWorkspace | null;
  storageFailed: boolean;
  libraryStorageFailed: boolean;
  retryLibrarySave: () => void;
  /** Unmodified browser save from before opening a blank build at startup. */
  unsupportedTreeBackup?: string | null;
  /** Original unreadable entries remain in storage while recovered edits stay in memory. */
  workspaceRecovery?: string | null;
  /** Set for a few seconds after another tab changed the library and this one followed. */
  syncNotice: SyncNotice | null;
  dismissSyncNotice: () => void;
  selectStage: (buildId: string, stageId?: string) => void;
  createLocalBuild: (name: string) => void;
  duplicateStage: (name: string) => void;
  /** Remove a build by ID (defaults to the active one); the library always keeps one build. */
  removeBuild: (buildId?: string) => void;
  duplicateBuild: (buildId: string, name: string) => void;
  removeStage: () => void;
  renameWorkspace: (kind: 'build' | 'stage', name: string, buildId?: string) => void;
  applyComparedStage: (a: StageSnapshot, b: StageSnapshot, state: SavedSession['state']) => boolean;
  exportWorkspace: () => string;
  exportLocalBuild: () => string;
  activeWeaponSet: 1 | 2 | 3;
  weaponSwap?: WeaponSwap | null;
  setWeaponSet: (set: 1 | 2 | 3, options?: { preserveSkillBinding?: boolean }) => void;
  bootMessage: string | null;
  bootError: string | null;
  /** Decoded source build (read-only view for jewels/flasks, etc.; null for scratch builds). */
  build: BuildJson | null;
  treeMeta: PassiveTreeMeta | null;
  /** Simplified Chinese class/ascendancy lookup table (English -> zh-CN; UI keeps English names when empty). */
  classNames: ClassNames;
  character: CharacterState | null;
  allocatedNodes: number[];
  attributeChoices: Record<string, AttributeChoice>;
  socketGroups: SocketGroupInput[];
  /** Ownership epoch for wholesale skill-set replacement or group compaction. */
  socketGroupRevision: number;
  items: SlotItemInput[];
  flasks: UtilitySlotInput[];
  limbs: SlotItemInput[];
  squireItems: SlotItemInput[];
  jewels: JewelInput[];
  calc: CalculateBuildResponse | null;
  /** Wall time of the calculation behind `calc`, in milliseconds; null while it is pending. */
  calcMs: number | null;
  calcParams: CalcParams;
  busy: boolean;
  /** Failure of the latest baseline calculation; retained output is not a valid baseline. */
  calcError: string | null;
  /** Rejected source/edit operation; does not invalidate the unchanged calculation. */
  operationError: string | null;
  /** Free-form notes (persisted locally; overwritten by imported build's `<Notes>`). */
  notes: string;
  setNotes: (text: string) => void;
  /** Unapplied item text, retained across tabs until saved, cancelled or the build is replaced. */
  editorDrafts: Record<string, string>;
  setEditorDraft: (key: string, text: string | null) => void;
  /** Per-entity annotations (next to gear/socket groups/jewels; round-tripped in codes and saves). */
  annotations: Annotations;
  /** Set or clear a single annotation (empty string removes; does not trigger recalculation). */
  setAnnotation: (key: string, text: string) => void;
  /** Delete a socket group and shift subsequent `skill:<index>` annotation keys (Skills delete handler). */
  removeSocketGroup: (index: number) => void;
  /** Export complete session (build state + notes) as JSON text. */
  exportSession: () => string;
  /** Editable state -> PoB2 share code (importable back into PoB2 or PoBR). */
  exportCode: () => Promise<string>;
  exportBuildFiles: (name: string, all: boolean) => Promise<import('../../api/types').BuildPlannerExport>;
  /** Restore session from exported JSON; throws on invalid input. */
  importSession: (json: string, destination?: ImportDestination) => Promise<void>;
  importCode: (code: string, options?: ImportOptions) => Promise<boolean>;
  /** Source of the last successful import, for the transient review notice only. */
  importSource: 'wegame' | null;
  /** Whether the library holds only the untouched default stage. */
  isStarterWorkspace: boolean;
  /** Switch to a different loadout (bulk swap tree/gear/skills); overwrites local edits. */
  switchLoadout: (sel: SetSelection) => Promise<void>;
  /** Available loadouts for current build (available after import; empty for scratch builds). */
  loadouts: LoadoutJson[];
  changeNamedSet: (kind: 'config' | 'skill', op: 'select' | 'create' | 'duplicate' | 'rename' | 'remove', id: number, name?: string) => Promise<void>;
  /** Index of currently active loadout. */
  activeLoadout: number | null;
  /** Duplicate / rename / delete current loadout (writes matching title to all 3 sets, then reloads whole build). */
  manageLoadout: (op: 'duplicate' | 'rename' | 'remove', name?: string) => Promise<void>;
  newBuild: (className: string, ascendancyName: string) => void;
  setCharacter: (patch: Partial<CharacterState>) => void;
  /** Toggle allocate/refund for a passive node; travel attribute nodes include a 3-way choice. */
  toggleNode: (skill: number, choice?: AttributeChoice) => void;
  /** Replace entire allocated node set (tree pathfinder activates/refunds a full path at once). */
  setAllocatedNodes: (skills: number[], choices?: Record<string, AttributeChoice>) => void;
  canUndoTree: boolean;
  /** Every edit, not only the tree's: step back and forward through this stage's changes. Replacing the whole build or switching stage starts a new history. */
  undoEdit: () => void;
  redoEdit: () => void;
  canUndo: boolean;
  canRedo: boolean;
  undoTree: () => void;
  applyTreeEdit: (result: TreeEditResult, request: CalculateBuildRequest, choices?: Record<string, AttributeChoice>) => boolean;
  /** Replace the full attribute-choice map (used by bulk distribution / hotkey tweaks). */
  setAttributeChoices: (choices: Record<string, AttributeChoice>) => void;
  /** Build current full calculation request (used by comparison preview: clone and tweak one field). */
  currentRequest: () => CalculateBuildRequest | null;
  /** Cache namespace: calculation versions are only unique within one session. */
  calculationScope: object;
  /** Calculation input revision; annotations, notes and unapplied drafts leave it unchanged. */
  stateVersion: number;
  /** Whether any edits occurred since last import / loadout switch (prompts before full overwrite). */
  isDirty: boolean;
  /** Whether starting over would discard character progress, including restored saves. */
  hasBuildContent: boolean;
  /** Reusable library of items, jewels, and skill sets (persisted separately across builds). */
  library: Library;
  saveLibraryItem: (kind: 'item' | 'jewel', text: string, slot?: string) => void;
  updateLibraryItem: (id: string, text: string) => void;
  removeLibraryItem: (id: string) => void;
  saveSkillSet: (name: string) => void;
  applySkillSet: (id: string) => void;
  removeSkillSet: (id: string) => void;
  /** Replace full socket groups (Skills editor). */
  setSocketGroups: (groups: SocketGroupInput[]) => void;
  /** Replace full equipment items (Items editor). */
  setItems: (items: SlotItemInput[]) => void;
  /** Replace full equipped flasks/charms and active flags (Items editor). */
  setFlasks: (flasks: UtilitySlotInput[]) => void;
  /** Replace full graft/limb slots (Items editor). */
  setLimbs: (limbs: SlotItemInput[]) => void;
  /** Replace full Summon Squire equipment slots (Items editor). */
  setSquireItems: (squireItems: SlotItemInput[]) => void;
  /** Replace full tree jewel sockets (Tree jewel editor). */
  setJewels: (jewels: JewelInput[], onApplied?: () => void) => void;
  /** Apply a complete shared-tree jewel/passive plan against its original request. */
  applyTreePlan: (expectedRequest: CalculateBuildRequest, plan: TreePlan) => boolean;
  removeJewelSocket: (socket: number, allocatedNodes: number[]) => void;
  updateParams: (patch: Partial<CalcParams>) => void;
  /** Select an exact effect atomically; reject rows from an obsolete overview. */
  inspectSkill: (groupIndex: number, activeSkillIndex: number, expectedVersion: number) => void;
  setConfigInput: (key: string, value: ConfigInputValue | null) => void;
  sourceContributions?: AttributionResponse | null;
  runAttribution: (fields: string[]) => Promise<AttributionResponse>;
  /** Independent per-effect metrics across weapon sets, without an aggregate sum. */
  runSkillMetrics: () => Promise<SkillMetricsResponse>;
}
