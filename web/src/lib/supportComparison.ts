import type { CalculateBuildRequest, GemInput, SocketGroupInput, VariantInput } from '../api/types';
import { bindT, type Lang } from './i18n';
import { evaluateVariants } from './optimize';
import { formatNumber, formatStat, signedPercent } from './statDisplay';
import { usableSupportLevel, type SupportMetadata } from './supportOptimizer';

export const DEFAULT_VISIBLE_COMPARE_COUNT = 16;
export const VISIBLE_COMPARE_CAP = 24;

const DELTA_EPSILON = 1e-6;

export type SupportComparisonStatus = 'gain' | 'flat' | 'no-metric' | 'unmodeled' | 'error';

export interface SupportCandidateComparison {
  skillId: string;
  status: SupportComparisonStatus;
  before?: number;
  after?: number;
  delta?: number;
  percent?: number;
  ehpBefore?: number;
  ehpAfter?: number;
  ehpPercent?: number;
  manaBefore?: number;
  manaAfter?: number;
  newUnsupported: string[];
  error?: string;
}

export interface SupportComparisonBaseline {
  stats: Record<string, number>;
  unsupported: string[];
}

export interface CompareSupportsOptions {
  request: CalculateBuildRequest;
  groupIndex: number;
  skillIds: readonly string[];
  tradeById: ReadonlyMap<string, SupportMetadata>;
  characterLevel: number;
  damageStat: string;
  baseline?: SupportComparisonBaseline;
  signal?: AbortSignal;
  evaluate?: typeof evaluateVariants;
}

export interface CompareSupportsResult {
  baseline: SupportComparisonBaseline;
  results: Map<string, SupportCandidateComparison>;
  aborted: boolean;
}

export interface FormattedSupportDelta {
  text: string;
  tone: 'positive' | 'negative' | 'neutral' | 'warning';
}

function finiteOrUndefined(value: number | undefined): number | undefined {
  return value !== undefined && Number.isFinite(value) ? value : undefined;
}

/** Exact GemInput appended when manually picking a support gem. */
export function supportGemInput(
  meta: SupportMetadata | undefined,
  skillId: string,
  characterLevel: number,
): GemInput {
  return {
    skill_id: skillId,
    level: meta ? usableSupportLevel(meta, characterLevel) : 1,
    quality: 0,
  };
}

/** Append one support to the end of a socket group without reordering existing gems or active selection. */
export function appendSupportGem(group: SocketGroupInput, gem: GemInput): SocketGroupInput {
  return { ...group, gems: [...group.gems, gem] };
}

/** Build a single-candidate variant matching manual support insertion verbatim. */
export function appendSupportVariant(
  request: CalculateBuildRequest,
  groupIndex: number,
  gem: GemInput,
): VariantInput {
  const groups = request.socket_groups ?? [];
  const target = groups[groupIndex];
  if (!target) throw new Error('Target skill group not found.');
  return {
    socket_groups: groups.map((group, index) => (index === groupIndex ? appendSupportGem(group, gem) : group)),
  };
}

/** Classify one evaluated candidate row while separating newly unmodeled effects from baseline diagnostics. */
export function classifySupportRow(
  skillId: string,
  baseline: Record<string, number>,
  baselineUnsupported: ReadonlySet<string>,
  row: { stats: Record<string, number>; unsupported?: string[] | null; error?: string | null } | undefined,
  damageStat: string,
): SupportCandidateComparison {
  if (!row) {
    return { skillId, status: 'error', newUnsupported: [], error: 'Missing evaluation result' };
  }
  const newUnsupported = (row.unsupported ?? []).filter(line => !baselineUnsupported.has(line));
  const rawBefore = baseline[damageStat];
  const rawAfter = row.stats[damageStat];
  const ehpBefore = finiteOrUndefined(baseline.TotalEHP);
  const ehpAfter = finiteOrUndefined(row.stats.TotalEHP);
  const ehpPercent = ehpBefore !== undefined && ehpBefore > 0 && ehpAfter !== undefined
    ? ((ehpAfter - ehpBefore) / ehpBefore) * 100
    : undefined;
  const manaBefore = finiteOrUndefined(baseline.ManaCost);
  const manaAfter = finiteOrUndefined(row.stats.ManaCost);

  if (row.error) {
    return {
      skillId,
      status: 'error',
      ehpBefore,
      ehpAfter,
      ehpPercent,
      manaBefore,
      manaAfter,
      newUnsupported,
      error: row.error,
    };
  }
  if ((rawBefore !== undefined && !Number.isFinite(rawBefore)) || (rawAfter !== undefined && !Number.isFinite(rawAfter))) {
    return {
      skillId,
      status: 'error',
      ehpBefore,
      ehpAfter,
      ehpPercent,
      manaBefore,
      manaAfter,
      newUnsupported,
    };
  }

  const before = rawBefore;
  const after = rawAfter;
  if (before === undefined || after === undefined || (before <= 0 && after <= 0)) {
    return {
      skillId,
      status: newUnsupported.length > 0 ? 'unmodeled' : 'no-metric',
      before,
      after,
      ehpBefore,
      ehpAfter,
      ehpPercent,
      manaBefore,
      manaAfter,
      newUnsupported,
    };
  }

  const delta = after - before;
  const percent = before > 0 ? (delta / before) * 100 : undefined;
  if (Math.abs(delta) <= DELTA_EPSILON) {
    return {
      skillId,
      status: newUnsupported.length > 0 ? 'unmodeled' : 'flat',
      before,
      after,
      delta: 0,
      percent: before > 0 ? 0 : undefined,
      ehpBefore,
      ehpAfter,
      ehpPercent,
      manaBefore,
      manaAfter,
      newUnsupported,
    };
  }

  return {
    skillId,
    status: 'gain',
    before,
    after,
    delta,
    percent,
    ehpBefore,
    ehpAfter,
    ehpPercent,
    manaBefore,
    manaAfter,
    newUnsupported,
  };
}

/** Format a concise signed inline delta badge without collapsing unmodeled, flat, or missing states into "+0%". */
export function formatSupportDelta(
  item: SupportCandidateComparison,
  damageStat: string,
  lang: Lang,
): FormattedSupportDelta {
  const tt = bindT(lang);
  switch (item.status) {
    case 'error':
      return { text: tt('picker.compareError'), tone: 'negative' };
    case 'no-metric':
      return { text: tt('picker.compareNoMetric'), tone: 'neutral' };
    case 'unmodeled':
      return { text: tt('picker.compareUnmodeled'), tone: 'warning' };
    case 'flat':
      return { text: tt('picker.compareFlat'), tone: 'neutral' };
    case 'gain': {
      const delta = item.delta ?? 0;
      const positive = delta > 0;
      let core: string;
      if (item.percent !== undefined) {
        core = Math.abs(item.percent) < 0.05
          ? `${positive ? '+' : '−'}<0.1%`
          : signedPercent(item.percent, 1);
      } else {
        core = `${positive ? '+' : '−'}${formatStat(damageStat, Math.abs(delta), lang)}`;
      }
      if (item.newUnsupported.length > 0) {
        return { text: `${core} · ${tt('picker.comparePartialSuffix')}`, tone: 'warning' };
      }
      return { text: core, tone: positive ? 'positive' : 'negative' };
    }
  }
}

export function formatSignedPercentShort(percent: number): string {
  if (Math.abs(percent) < 0.05 && Math.abs(percent) > DELTA_EPSILON) {
    return `${percent > 0 ? '+' : '−'}<0.1%`;
  }
  return signedPercent(percent, 1);
}

export function formatManaChange(before: number, after: number): string {
  return `${formatNumber(before, 1)} → ${formatNumber(after, 1)}`;
}

/**
 * Evaluate a bounded slice of visible support candidates by appending each candidate
 * at the end of the target socket group (leaving all existing gems untouched).
 * The first evaluation for a context probes `{}` to separate baseline diagnostics.
 */
export async function compareSupportCandidates(options: CompareSupportsOptions): Promise<CompareSupportsResult> {
  const { request, groupIndex, tradeById, characterLevel, damageStat, signal } = options;
  signal?.throwIfAborted();
  const uniqueIds = [...new Set(options.skillIds)].slice(0, VISIBLE_COMPARE_CAP);
  const needsIdentity = !options.baseline;
  const candidateVariants = uniqueIds.map(skillId =>
    appendSupportVariant(request, groupIndex, supportGemInput(tradeById.get(skillId), skillId, characterLevel)),
  );
  const variants: VariantInput[] = needsIdentity ? [{}, ...candidateVariants] : candidateVariants;
  if (!variants.length) {
    return {
      baseline: options.baseline ?? { stats: {}, unsupported: [] },
      results: new Map(),
      aborted: false,
    };
  }

  const evaluate = options.evaluate ?? evaluateVariants;
  const stats = [...new Set([damageStat, 'TotalEHP', 'ManaCost'])];
  const response = await evaluate({ request, variants, stats, signal });
  if (response.aborted || signal?.aborted) {
    return {
      baseline: options.baseline ?? { stats: {}, unsupported: [] },
      results: new Map(),
      aborted: true,
    };
  }

  let baseline = options.baseline;
  if (needsIdentity) {
    const identityRow = response.results.find(row => row.index === 0);
    if (identityRow?.error) throw new Error(identityRow.error);
    baseline = {
      stats: response.baseline,
      unsupported: identityRow?.unsupported ?? [],
    };
  }
  const resolvedBaseline = baseline!;
  const baselineUnsupportedSet = new Set(resolvedBaseline.unsupported);
  const offset = needsIdentity ? 1 : 0;
  const rowsByIndex = new Map(response.results.map(row => [row.index, row]));
  const results = new Map<string, SupportCandidateComparison>();
  uniqueIds.forEach((skillId, idx) => {
    results.set(
      skillId,
      classifySupportRow(skillId, resolvedBaseline.stats, baselineUnsupportedSet, rowsByIndex.get(idx + offset), damageStat),
    );
  });

  return { baseline: resolvedBaseline, results, aborted: false };
}
