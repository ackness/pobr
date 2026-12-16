import { getBackend } from '../api/backend';
import type { CalculateBuildRequest, GemCatalogEntry, GemInput, SocketGroupInput, VariantInput } from '../api/types';
import { COLLECT_STATS, compareObjectiveStats, evaluateVariants, feasibleOf, scoreOf, type EvaluateOptions, type Objective } from './optimize';
import type { TradeGem } from './tradeOptimizer';
import { activeSkillEffects, preserveSkillSelection } from './skillSelection';

export interface SupportMetadata extends TradeGem {
  active_effect_ids: string[];
}

export function skillSupportCatalog(entries: GemCatalogEntry[], trade: TradeGem[]): SupportMetadata[] {
  const tradeById = new Map(trade.map(gem => [gem.skill_id, gem]));
  return entries.map(entry => {
    const old = tradeById.get(entry.skill_id);
    const legacy = old?.is_support === entry.is_support ? old : undefined;
    const minimum = entry.support_level_requirement;
    const levelRequirements = legacy?.level_requirements?.length ? legacy.level_requirements.map(
      level => minimum === undefined ? level : Math.max(minimum, level))
      : minimum === undefined ? undefined : [minimum];
    return {
      ...legacy,
      skill_id: entry.skill_id,
      name: entry.name,
      family: legacy?.family ?? '',
      is_support: entry.is_support,
      is_lineage: entry.is_lineage || legacy?.is_lineage === true,
      max_level: legacy?.max_level ?? 1,
      level_requirements: levelRequirements,
      compatibility_known: entry.is_support
        ? !entry.is_unique_only && (minimum !== undefined || legacy?.compatibility_known === true)
        : legacy?.compatibility_known ?? entry.active_effect_ids.includes(entry.skill_id),
      skill_types: legacy?.skill_types ?? (entry.is_support ? undefined : entry.tags),
      active_effect_ids: entry.active_effect_ids,
    };
  });
}

export function usableSupportLevel(gem: TradeGem, characterLevel: number): number {
  return (gem.level_requirements ?? []).reduce((best, required, index) =>
    Number.isFinite(required) && required <= characterLevel && index < gem.max_level ? index + 1 : best, 0);
}

function known(gem: SupportMetadata | undefined): gem is SupportMetadata {
  return gem?.compatibility_known === true;
}

export function sameSupportFamily(a: SupportMetadata, b: SupportMetadata): boolean {
  const aFamilies = a.families?.length ? a.families : [a.family];
  const bFamilies = b.families?.length ? b.families : [b.family];
  return a.skill_id === b.skill_id || aFamilies.some(family => bFamilies.includes(family));
}

function hasSupportFamily(gem: SupportMetadata): boolean {
  return Boolean(gem.family || gem.families?.length);
}

/** Local candidate policy only; the engine owns skill-type compatibility. */
function supportSetAllowed(gems: GemInput[], byId: ReadonlyMap<string, SupportMetadata>): boolean {
  const entries = gems.map(input => byId.get(input.skill_id));
  if (!entries.every((gem): gem is SupportMetadata => known(gem) && gem.is_support)) return false;
  return entries.length < 2 || entries.every((gem, index) => hasSupportFamily(gem)
    && !entries.slice(0, index).some(other => sameSupportFamily(gem, other)));
}

/** Reordering supports must not silently select a different active effect. */
function groupWithSupports(group: SocketGroupInput, supports: GemInput[], catalog: ReadonlyMap<string, SupportMetadata>): SocketGroupInput | null {
  const gems = [...group.gems.filter(gem => !catalog.get(gem.skill_id)?.is_support), ...supports];
  return preserveSkillSelection(group, { ...group, gems }, catalog);
}

async function compatibleGroups(groups: SocketGroupInput[], signal?: AbortSignal): Promise<boolean[]> {
  signal?.throwIfAborted();
  if (!groups.length) return [];
  const backend = await getBackend();
  const result: boolean[] = [];
  for (let start = 0; start < groups.length; start += 512) {
    signal?.throwIfAborted();
    // Imported unresolved gems have no effect ID. They cannot participate in a
    // compatibility judgement, but must remain in the build and its diagnostics.
    // Otherwise one unresolved gem (e.g. Atziri's Communion in a trigger group)
    // makes the endpoint reject every otherwise legal support.
    const batch = groups.slice(start, start + 512).map(group => ({ ...group, gems: group.gems.filter(gem => gem.skill_id) }));
    const compatible = await backend.supportGroupsCompatible(batch);
    signal?.throwIfAborted();
    if (compatible.length !== batch.length) throw new Error('Invalid support compatibility response.');
    result.push(...compatible);
  }
  return result;
}

/** Batch the authoritative group judgement before scoring, preserving candidate order. */
export async function supportSetsCompatible(group: SocketGroupInput, sets: GemInput[][],
  catalog: SupportMetadata[], signal?: AbortSignal): Promise<boolean[]> {
  signal?.throwIfAborted();
  const result = sets.map(() => false);
  const byId = new Map(catalog.map(gem => [gem.skill_id, gem]));
  const eligible = sets.flatMap((gems, index) => {
    if (!supportSetAllowed(gems, byId)) return [];
    const candidate = groupWithSupports(group, gems, byId);
    return candidate ? [{ candidate, index }] : [];
  });
  const compatible = await compatibleGroups(eligible.map(({ candidate }) => candidate), signal);
  eligible.forEach(({ index }, position) => { result[index] = compatible[position]; });
  return result;
}

export async function compatibleSupportAdds(groups: SocketGroupInput[], groupIndex: number,
  byId: ReadonlyMap<string, SupportMetadata>, characterLevel: number, signal?: AbortSignal): Promise<Map<string, GemInput>> {
  const group = groups[groupIndex];
  const equipped = group.gems.filter(gem => byId.get(gem.skill_id)?.is_support);
  if (equipped.length >= 5 || !activeSkillEffects(group, byId)[(group.main_active_skill ?? 1) - 1]) return new Map();
  if (!group.gems.some(gem => {
    const entry = byId.get(gem.skill_id);
    return gem.enabled !== false && known(entry) && !entry.is_support;
  })) return new Map();
  const candidates: GemInput[] = [];
  for (const gem of byId.values()) {
    if (!gem.is_support || !known(gem) || !lineageAvailable(gem, groups, groupIndex)) continue;
    const level = usableSupportLevel(gem, characterLevel);
    if (!level) continue;
    const candidate = { skill_id: gem.skill_id, level, quality: 0 };
    if (supportSetAllowed([...equipped, candidate], byId)) candidates.push(candidate);
  }
  const compatible = await compatibleGroups(candidates.map(gem => ({ ...group, gems: [...group.gems, gem] })), signal);
  return new Map(candidates.filter((_, position) => compatible[position]).map(gem => [gem.skill_id, gem]));
}

export type SupportPickerStatus = 'loading' | 'error' | 'full' | 'unknown' | 'empty' | 'ready';

/** A full slot count takes precedence over the candidate list's loading state. */
export function supportPickerStatus(group: SocketGroupInput, catalog: SupportMetadata[],
  candidates: number | undefined, failed = false): { status: SupportPickerStatus; remaining: number; partial: boolean } {
  const byId = new Map(catalog.map(gem => [gem.skill_id, gem]));
  const occupied = group.gems.filter(gem => byId.get(gem.skill_id)?.is_support).length;
  const remaining = Math.max(0, 5 - occupied);
  const partial = group.gems.some(gem => gem.enabled !== false && !known(byId.get(gem.skill_id)));
  const active = group.gems.some(gem => gem.enabled !== false && known(byId.get(gem.skill_id)) && !byId.get(gem.skill_id)!.is_support);
  const status = !remaining ? 'full' : failed ? 'error' : candidates === undefined ? 'loading'
    : !active ? 'unknown' : candidates ? 'ready' : partial ? 'unknown' : 'empty';
  return { status, remaining, partial };
}

export async function supportSetCompatible(group: SocketGroupInput, gems: GemInput[],
  catalog: SupportMetadata[]): Promise<boolean> {
  return (await supportSetsCompatible(group, [gems], catalog))[0];
}

/** Without a modeled copy-limit modifier, keep the game's default of one copy.
 * Include inactive weapon groups conservatively because materialized requests disable them.
 */
export function lineageAvailable(gem: SupportMetadata, groups: SocketGroupInput[], groupIndex: number, maxCopies = 1): boolean {
  if (!gem.is_lineage) return true;
  const elsewhere = groups.reduce((count, group, index) => index === groupIndex ? count
    : count + group.gems.filter(input => input.skill_id === gem.skill_id).length, 0);
  return elsewhere < maxCopies;
}

export interface SupportPool { gems: SupportMetadata[]; unknown: number; levelBlocked: number; incompatible: number }

/** Track possible truth values while assembling a candidate pool. A type added by
 * another support may be present or absent; actual combinations use exact matching.
 */
function possibleExpression(expression: string[], base: Set<string>, added: Set<string>): Set<boolean> {
  const stack: Set<boolean>[] = [];
  for (const token of expression) {
    if (token === 'NOT') {
      const value = stack.pop();
      if (!value) return new Set([false]);
      stack.push(new Set([...value].map(entry => !entry)));
    } else if (token === 'AND' || token === 'OR') {
      const right = stack.pop();
      const left = stack.pop();
      if (!right || !left) return new Set([false]);
      stack.push(new Set([...left].flatMap(a => [...right].map(b => token === 'AND' ? a && b : a || b))));
    } else stack.push(base.has(token) ? new Set([true]) : added.has(token) ? new Set([false, true]) : new Set([false]));
  }
  if (!stack.length) return new Set([false]);
  return new Set([
    ...(stack.every(values => values.has(false)) ? [false] : []),
    ...(stack.some(values => values.has(true)) ? [true] : []),
  ]);
}

/** Build a permissive type closure; each actual combination is checked again before evaluation. */
export function eligibleSupports(group: SocketGroupInput, catalog: SupportMetadata[], characterLevel: number,
  includeLineage = true): SupportPool {
  const active = group.gems.map(input => catalog.find(gem => gem.skill_id === input.skill_id))
    .filter(gem => known(gem) && !gem.is_support) as SupportMetadata[];
  const all = catalog.filter(gem => gem.is_support && (includeLineage || !gem.is_lineage));
  const unknown = all.filter(gem => !known(gem)).length;
  const withData = all.filter(known);
  const usable = withData.filter(gem => usableSupportLevel(gem, characterLevel) > 0);
  const added = new Set(usable.flatMap(gem => gem.add_skill_types ?? []));
  const possible = usable.filter(gem => active.some(skill => {
    if (skill.cannot_be_supported || (gem.support_gems_only && group.source)) return false;
    const types = new Set(skill.skill_types ?? []);
    return (!(gem.require_skill_types?.length) || possibleExpression(gem.require_skill_types, types, added).has(true))
      && possibleExpression(gem.exclude_skill_types ?? [], types, added).has(false);
  }));
  return { gems: possible, unknown, levelBlocked: withData.length - usable.length,
    incompatible: usable.length - possible.length };
}

export interface SupportPlan {
  supports: GemInput[];
  variant: VariantInput;
  stats: Record<string, number>;
}
export interface SupportExclusion {
  supports: GemInput[];
  variant: VariantInput;
  unsupported: string[];
  error?: string;
  invalidStats?: true;
}
export interface SupportOptimization {
  baseline: Record<string, number>;
  baselineUnsupported: string[];
  plans: SupportPlan[];
  excluded: SupportExclusion[];
  candidates: number;
  evaluated: number;
  unmodeled: number;
}

export function supportVariant(request: CalculateBuildRequest, groupIndex: number,
  supports: GemInput[], catalog: SupportMetadata[]): VariantInput {
  const byId = new Map(catalog.map(gem => [gem.skill_id, gem]));
  const source = request.socket_groups?.[groupIndex];
  const candidate = source ? groupWithSupports(source, supports, byId) : null;
  if (!candidate) throw new Error('The support plan removes the inspected active effect. Select another skill before optimizing.');
  return { socket_groups: (request.socket_groups ?? []).map((group, index) => index === groupIndex ? candidate : group) };
}

/** Apply the evaluated gems and exact ordinal, retaining inactive weapon-group metadata. */
export function applySupportPlan(groups: SocketGroupInput[], groupIndex: number, plan: Pick<SupportPlan, 'variant'>): SocketGroupInput[] {
  const candidate = plan.variant.socket_groups?.[groupIndex];
  return candidate ? groups.map((group, index) => index === groupIndex
    ? { ...group, gems: candidate.gems, main_active_skill: candidate.main_active_skill } : group) : groups;
}

const keyOf = (supports: GemInput[]) => supports.map(gem => {
  const entries = gem.stat_set_indexes ? Object.entries(gem.stat_set_indexes).sort(([a], [b]) => a.localeCompare(b)) : [];
  const perEffect = entries.length ? `:${entries.map(([effect, index]) => `${effect}=${index}`).join(',')}` : '';
  return `${gem.skill_id}:${gem.level}:${gem.quality}:${gem.stat_set_index ?? 1}${perEffect}`;
}).sort().join('|');

/** Every eligible support gets an individual probe. A bounded beam then explores combinations,
 * retaining the current set and neutral candidates so replacements and pair interactions can win.
 * Final results are complete group snapshots, identical to the state applied by the editor.
 */
export async function optimizeSupports(options: {
  request: CalculateBuildRequest;
  groupIndex: number;
  catalog: SupportMetadata[];
  capacity: number;
  objective: Objective;
  includeLineage?: boolean;
  excludedSkillIds?: readonly string[];
  signal?: AbortSignal;
  onProgress?: EvaluateOptions['onProgress'];
  evaluate?: typeof evaluateVariants;
}): Promise<SupportOptimization> {
  const { request, groupIndex, catalog, objective, signal, onProgress } = options;
  signal?.throwIfAborted();
  const group = request.socket_groups?.[groupIndex];
  if (!group?.enabled) throw new Error('Select an enabled skill before optimizing supports.');
  const capacity = Math.max(0, Math.min(5, Math.trunc(options.capacity)));
  const level = request.character?.level ?? 1;
  const excludedIds = new Set(options.excludedSkillIds);
  const pool = eligibleSupports(group, catalog, level, options.includeLineage ?? true).gems
    .filter(gem => !excludedIds.has(gem.skill_id) && lineageAvailable(gem, request.socket_groups ?? [], groupIndex));
  const byId = new Map(catalog.map(gem => [gem.skill_id, gem]));
  const equipped = group.gems.filter(gem => byId.get(gem.skill_id)?.is_support);
  const allowedIds = new Set(pool.map(gem => gem.skill_id));
  // Preferences restrict search seeds as well as new candidates. The unchanged
  // request remains the baseline, even when an equipped support is excluded.
  const current = equipped.filter(gem => allowedIds.has(gem.skill_id));
  const toInput = (gem: SupportMetadata): GemInput => equipped.find(input => input.skill_id === gem.skill_id)
    ?? { skill_id: gem.skill_id, level: usableSupportLevel(gem, level), quality: 0 };
  const evaluate = options.evaluate ?? evaluateVariants;
  // Combined DPS is displayed on cards and previews even when the shared goal
  // ranks hit DPS. Request it for the baseline and every candidate batch.
  const stats = [...new Set([...COLLECT_STATS, 'CombinedDPS'])];
  const identity = await evaluate({ request, variants: [{}], stats, signal });
  if (identity.aborted) throw new DOMException('Support optimization cancelled', 'AbortError');
  signal?.throwIfAborted();
  const identityRow = identity.results[0];
  if (identityRow?.error) throw new Error(identityRow.error);
  const baseline = identity.baseline;
  const baselineUnsupported = identityRow?.unsupported ?? [];
  const baselineUnsupportedSet = new Set(baselineUnsupported);
  const seen = new Set<string>([keyOf(equipped)]);
  const rows: SupportPlan[] = [];
  const excluded: SupportExclusion[] = [];
  let evaluated = 0;
  let unmodeled = 0;
  const refinementBudget = 768;
  const estimate = pool.length * 2 + current.length + refinementBudget;
  const run = async (sets: GemInput[][], limit = Infinity): Promise<SupportPlan[]> => {
    const proposed = sets.filter(supports => {
      const key = keyOf(supports);
      if (supports.length > capacity || seen.has(key) || supports.some(gem => !allowedIds.has(gem.skill_id))
        || supports.some(input => !lineageAvailable(byId.get(input.skill_id)!, request.socket_groups ?? [], groupIndex))) return false;
      seen.add(key);
      return true;
    });
    const compatible = await supportSetsCompatible(group, proposed, catalog, signal);
    signal?.throwIfAborted();
    const candidates = proposed.filter((_, index) => compatible[index]).slice(0, limit);
    const accepted: SupportPlan[] = [];
    for (let start = 0; start < candidates.length; start += 512) {
      signal?.throwIfAborted();
      const selected = candidates.slice(start, start + 512);
      const variants = selected.map(supports => supportVariant(request, groupIndex, supports, catalog));
      const result = await evaluate({ request, variants, stats, signal,
        onProgress: done => onProgress?.(evaluated + done, Math.max(estimate, evaluated + candidates.length)) });
      if (result.aborted) throw new DOMException('Support optimization cancelled', 'AbortError');
      signal?.throwIfAborted();
      evaluated += selected.length;
      for (const row of result.results) {
        const unsupported = (row.unsupported ?? []).filter(line => !baselineUnsupportedSet.has(line));
        const invalidStats = Object.values(row.stats).some(value => !Number.isFinite(value));
        const invalid = Boolean(row.error) || invalidStats;
        if (invalid || unsupported.length) {
          excluded.push({ supports: selected[row.index], variant: variants[row.index], unsupported,
            ...(row.error != null ? { error: row.error } : {}), ...(invalidStats ? { invalidStats: true } : {}) });
          if (!invalid) unmodeled++;
          continue;
        }
        const plan = { supports: selected[row.index], variant: variants[row.index], stats: row.stats };
        accepted.push(plan);
        rows.push(plan);
      }
    }
    return accepted;
  };
  await run([current]);
  const removals = await run(current.map((_, index) => current.filter((_, i) => i !== index)));
  removals.sort((a, b) => compareObjectiveStats(a.stats, b.stats, objective));
  const weakestRemoved = removals[0]?.supports ?? current.slice(0, Math.max(0, capacity - 1));
  const replace = (state: GemInput[], candidate: SupportMetadata, fallback: GemInput[]): GemInput[] => {
    const withoutFamily = state.filter(input => !sameSupportFamily(byId.get(input.skill_id)!, candidate));
    const retained = withoutFamily.length < capacity ? withoutFamily : fallback;
    return [...retained, toInput(candidate)];
  };
  const initialSets = pool.flatMap(gem => [[toInput(gem)], replace(current, gem, weakestRemoved)]);
  const singles = await run(initialSets);
  const compare = (a: SupportPlan, b: SupportPlan) => compareObjectiveStats(a.stats, b.stats, objective);
  singles.sort(compare);
  // Retain a bounded union of strong probes and type-changing supports. Unknown effects
  // never enter the result list; type-changing combinations still receive full recalculation.
  const shortlistIds = new Set(singles.slice(0, 24).flatMap(plan => plan.supports.map(gem => gem.skill_id)));
  for (const gem of pool.filter(gem => gem.add_skill_types?.length).slice(0, 12)) shortlistIds.add(gem.skill_id);
  for (const gem of pool) if (shortlistIds.size < 32) shortlistIds.add(gem.skill_id);
  const shortlist = pool.filter(gem => shortlistIds.has(gem.skill_id));
  let beam: SupportPlan[] = [{ supports: [], variant: {}, stats: baseline }];
  let remaining = refinementBudget;
  for (let depth = 1; depth <= capacity && remaining > 0; depth++) {
    const proposals = beam.flatMap(state => shortlist
      .filter(gem => !state.supports.some(input => sameSupportFamily(byId.get(input.skill_id)!, gem)))
      .map(gem => [...state.supports, toInput(gem)]));
    const before = evaluated;
    const round = await run(proposals, remaining);
    remaining -= evaluated - before;
    const depthRows = rows.filter(plan => plan.supports.length === depth).sort(compare);
    beam = depthRows.slice(0, 6);
    if (!beam.length && !round.length) break;
  }
  signal?.throwIfAborted();
  const unique = new Map<string, SupportPlan>();
  for (const plan of rows.sort(compare)) {
    if (!feasibleOf(plan.stats, objective) || compareObjectiveStats(plan.stats, baseline, objective) >= 0) continue;
    if (scoreOf(plan.stats, objective) === 0) continue;
    unique.set(keyOf(plan.supports), plan);
  }
  onProgress?.(evaluated, evaluated);
  return { baseline, baselineUnsupported, plans: [...unique.values()].slice(0, 8), excluded,
    candidates: pool.length, evaluated, unmodeled };
}
