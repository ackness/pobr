/**
 * Minimal zero-dependency TypeScript SDK over `pobr-wasm` (browser / Cloudflare Workers).
 * Every method is a 1:1 typed bridge to the ~12 WASM primitives; zero duplicated calc logic.
 */

export type MetricId =
  | "combined_dps"
  | "hit_dps"
  | "combined_aps"
  | "main_hand_aps"
  | "off_hand_aps"
  | "main_hand_avg_hit"
  | "off_hand_avg_hit"
  | "projectile_count"
  | "ignite_mult"
  | "ignite_dps"
  | "bleed_dps"
  | "poison_dps"
  | "shock_effect"
  | "ignite_chance"
  | "bleed_chance"
  | "poison_chance"
  | "shock_chance"
  | "total_trigger_rate"
  | "max_life"
  | "max_mana"
  | "max_es"
  | "armour"
  | "evasion"
  | "fire_res"
  | "cold_res"
  | "lightning_res"
  | "chaos_res"
  | "phys_max_hit"
  | "fire_max_hit"
  | "cold_max_hit"
  | "lightning_max_hit"
  | "chaos_max_hit"
  | "worst_max_hit"
  | "ehp"
  | "crit_chance"
  | "crit_mult"
  | "life_regen"
  | "mana_regen"
  | "evade_chance"
  | "block_chance"
  | "chaos_es_absorbed"
  | "chaos_life_taken"
  | "ally_in_presence_bonus_damage"
  | "ally_out_of_presence_bonus_damage"
  | "minion_dps"
  | "minion_max_life"
  | "minion_aps"
  | "minion_elem_resist";

export type SlotKind =
  | "weapon_main"
  | "weapon_off"
  | "armour"
  | "shield"
  | "jewellery"
  | "quiver"
  | "flask"
  | "charm"
  | "jewel"
  | "unknown";

export type LocaleCode = "en" | "zh-CN" | "zh-TW";

export interface CoverageGate {
  modeled_slots: number;
  no_combat_slots: number;
  unsupported: Array<{
    instance_id: string;
    stat_id: string;
    value: number;
    reason: string;
  }>;
  ambiguous: string[];
}

export interface EvalReport {
  complete: boolean;
  metrics: Partial<Record<MetricId, number>>;
  coverage_gate: CoverageGate;
  source_stats?: Record<string, Array<{ stat_id: string; value: number; is_local: boolean }>>;
  active_skill_stats: Record<string, [number, string]>;
  trigger_rates: Record<string, number>;
}

export interface BatchEvalResult {
  metric_ids: MetricId[];
  values: number[];
  complete: boolean[];
  unsupported_counts: number[];
}

export interface TreeScope {
  class_starts: number[];
  start_node?: number;
  ascendancy_start?: number;
  weapon_sets?: [number[], number[], number[]];
  protected_ids?: number[];
}

export type TreeRequest = { scope: TreeScope } & (
  | { mode: "paths" }
  | { mode: "power"; metric: MetricId; include_small: boolean }
  | { mode: "refund"; metric: MetricId }
  | { mode: "route"; metric: MetricId; budget: number; reallocate: boolean }
);

export interface TreeRow {
  ids: number[];
  delta: number;
  per_point: number;
  pct_change: number;
  complete: boolean;
  added_unsupported: number;
}

export type TreeResult =
  | { mode: "paths"; paths: Record<number, number[]>; bridges: number[] }
  | { mode: "refund" | "power"; rows: TreeRow[] }
  | {
      mode: "route";
      added: number[];
      removed: number[];
      after: number;
      delta: number;
      pct_change: number;
      refund_delta: number;
      complete: boolean;
      steps: TreeRow[];
    };

export interface RankedCandidate {
  id: string;
  before: number;
  after: number;
  delta: number;
  pct_change: number;
  complete: boolean;
  unsupported_count: number;
}

export interface CandidatePlanReport {
  metric: MetricId;
  baseline: number;
  baseline_complete: boolean;
  ranked: RankedCandidate[];
  incomplete: RankedCandidate[];
}

export interface MetricDelta {
  metric: MetricId;
  before: number;
  after: number;
  delta: number;
  pct_change: number;
}

export interface ImportSummary {
  level: number;
  class_name: string;
  ascendancy_name: string;
  main_skill: string;
  passive_count: number;
  equipped_bases_count: number;
  decoded_item_packets: number;
  unmatched_item_lines: number;
}

export interface ImportedBuild {
  build: Record<string, unknown>;
  summary: ImportSummary;
}

export interface WhatIfReport {
  complete: boolean;
  deltas: MetricDelta[];
  coverage_gate: CoverageGate;
}

/** Raw wasm-bindgen module surface exported by `pobr-wasm`. */
export interface PobrWasmBindings {
  loadPack(packBytes: Uint8Array): string;
  loadLocalePack(localeBytes: Uint8Array): string;
  openSession(buildJson: string): number;
  applyPatch(sessionId: number, patchJson: string): void;
  evalSession(sessionId: number, metricsJson: string): string;
  evalBatch(sessionId: number, patchesJson: string, metricsJson: string): string;
  whatIf(sessionId: number, patchesJson: string, metricsJson: string): string;
  planSupports(
    sessionId: number,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  planTree(sessionId: number, requestJson: string): string;
  planPassives(
    sessionId: number,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  planBaseItems(
    sessionId: number,
    slotJson: string,
    candidatesJson: string,
    metricJson: string,
    topK: number,
  ): string;
  decodeItemText(text: string, localeJson: string, slotJson: string): string;
  decodeBuildCode(code: string): string;
  importBuildCode(code: string): string;
  closeSession(sessionId: number): boolean;
}

export class PobrSession {
  constructor(
    private readonly wasm: PobrWasmBindings,
    public readonly id: number,
  ) {}

  applyPatch(patch: unknown): void {
    this.wasm.applyPatch(this.id, JSON.stringify(patch));
  }

  eval(metrics: MetricId[]): EvalReport {
    return JSON.parse(this.wasm.evalSession(this.id, JSON.stringify(metrics)));
  }

  evalBatch(patches: unknown[][], metrics: MetricId[]): BatchEvalResult {
    return JSON.parse(
      this.wasm.evalBatch(this.id, JSON.stringify(patches), JSON.stringify(metrics)),
    );
  }

  whatIf(patches: unknown[], metrics: MetricId[]): WhatIfReport {
    return JSON.parse(
      this.wasm.whatIf(this.id, JSON.stringify(patches), JSON.stringify(metrics)),
    );
  }

  planSupports(candidates: unknown[], metric: MetricId, topK = 10): CandidatePlanReport {
    return JSON.parse(
      this.wasm.planSupports(
        this.id,
        JSON.stringify(candidates),
        JSON.stringify(metric),
        topK,
      ),
    );
  }

  planTree(request: TreeRequest): TreeResult {
    return JSON.parse(this.wasm.planTree(this.id, JSON.stringify(request)));
  }

  planPassives(candidateGraphIds: number[], metric: MetricId, topK = 10): CandidatePlanReport {
    return JSON.parse(
      this.wasm.planPassives(
        this.id,
        JSON.stringify(candidateGraphIds),
        JSON.stringify(metric),
        topK,
      ),
    );
  }

  planBaseItems(
    slot: SlotKind,
    candidateBaseIds: string[],
    metric: MetricId,
    topK = 10,
  ): CandidatePlanReport {
    return JSON.parse(
      this.wasm.planBaseItems(
        this.id,
        JSON.stringify(slot),
        JSON.stringify(candidateBaseIds),
        JSON.stringify(metric),
        topK,
      ),
    );
  }

  close(): boolean {
    return this.wasm.closeSession(this.id);
  }
}

export class PobrClient {
  constructor(private readonly wasm: PobrWasmBindings) {}

  loadPack(packBytes: Uint8Array): Record<string, unknown> {
    return JSON.parse(this.wasm.loadPack(packBytes));
  }

  loadLocalePack(localeBytes: Uint8Array): Record<string, unknown> {
    return JSON.parse(this.wasm.loadLocalePack(localeBytes));
  }

  openSession(build: unknown): PobrSession {
    const id = this.wasm.openSession(JSON.stringify(build));
    return new PobrSession(this.wasm, id);
  }

  decodeItemText(text: string, locale: LocaleCode, slot: SlotKind): unknown {
    return JSON.parse(
      this.wasm.decodeItemText(text, JSON.stringify(locale), JSON.stringify(slot)),
    );
  }

  decodeBuildCode(code: string): unknown {
    return JSON.parse(this.wasm.decodeBuildCode(code));
  }

  importBuildCode(code: string): ImportedBuild {
    return JSON.parse(this.wasm.importBuildCode(code)) as ImportedBuild;
  }
}

export function createWasmClient(wasm: PobrWasmBindings): PobrClient {
  return new PobrClient(wasm);
}
