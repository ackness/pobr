import { describe, expect, it, vi } from 'vitest';
import type { CalculateBuildRequest } from '../api/types';
import type { SupportMetadata } from './supportOptimizer';
import {
  VISIBLE_COMPARE_CAP,
  appendSupportGem,
  appendSupportVariant,
  classifySupportRow,
  compareSupportCandidates,
  formatSupportDelta,
  supportGemInput,
} from './supportComparison';

const makeMeta = (skill_id: string, max_level = 1, level_requirements = [1]): SupportMetadata => ({
  skill_id,
  name: skill_id,
  family: skill_id,
  is_support: true,
  max_level,
  level_requirements,
  active_effect_ids: [],
});

const baseRequest: CalculateBuildRequest = {
  character: { level: 80, class_name: 'Sorceress' },
  main_socket_group: 0,
  socket_groups: [
    {
      enabled: true,
      main_active_skill: 2,
      gems: [
        { skill_id: 'SparkPlayer', level: 20, quality: 0 },
        { skill_id: 'FireballPlayer', level: 20, quality: 10 },
        { skill_id: '', name_spec: 'Unresolved Imported Gem', level: 1, quality: 0 },
        { skill_id: 'SupportExisting', level: 1, quality: 0 },
      ],
    },
  ],
};

describe('appendSupportVariant & supportGemInput', () => {
  it('appends the candidate at the end without reordering gems or changing active selection', () => {
    const meta = makeMeta('SupportRapidCasting', 3, [1, 45, 72]);
    const gem = supportGemInput(meta, meta.skill_id, 60);
    expect(gem).toEqual({ skill_id: 'SupportRapidCasting', level: 2, quality: 0 });

    const variant = appendSupportVariant(baseRequest, 0, gem);
    expect(variant.socket_groups).toHaveLength(1);
    const updated = variant.socket_groups![0];
    expect(updated.main_active_skill).toBe(2);
    expect(updated.gems).toEqual([...baseRequest.socket_groups![0].gems, gem]);
    expect(appendSupportGem(baseRequest.socket_groups![0], gem)).toEqual(updated);
  });
});

describe('classifySupportRow & formatSupportDelta', () => {
  const baseline = { CombinedDPS: 1000, TotalEHP: 4000, ManaCost: 20 };
  const baseUnsup = new Set(['Remove Bleeding on use']);

  it('distinguishes positive, negative, tiny, partial, flat, unmodeled, no-metric, and error outcomes', () => {
    const pos = classifySupportRow('A', baseline, baseUnsup, {
      stats: { CombinedDPS: 1250, TotalEHP: 4200, ManaCost: 26 },
      unsupported: ['Remove Bleeding on use'],
    }, 'CombinedDPS');
    expect(pos.status).toBe('gain');
    expect(pos.newUnsupported).toEqual([]);
    expect(formatSupportDelta(pos, 'CombinedDPS', 'en-US')).toEqual({ text: '+25.0%', tone: 'positive' });
    expect(pos.ehpPercent).toBeCloseTo(5, 5);
    expect(pos.manaBefore).toBe(20);
    expect(pos.manaAfter).toBe(26);

    const neg = classifySupportRow('B', baseline, baseUnsup, {
      stats: { CombinedDPS: 920 },
    }, 'CombinedDPS');
    expect(formatSupportDelta(neg, 'CombinedDPS', 'zh-CN')).toEqual({ text: '−8.0%', tone: 'negative' });

    const tiny = classifySupportRow('C', baseline, baseUnsup, {
      stats: { CombinedDPS: 1000.1 },
    }, 'CombinedDPS');
    expect(tiny.status).toBe('gain');
    expect(formatSupportDelta(tiny, 'CombinedDPS', 'en-US')).toEqual({ text: '+<0.1%', tone: 'positive' });

    const partial = classifySupportRow('D', baseline, baseUnsup, {
      stats: { CombinedDPS: 1120 },
      unsupported: ['Remove Bleeding on use', 'Some unmodeled support effect'],
    }, 'CombinedDPS');
    expect(partial.status).toBe('gain');
    expect(partial.newUnsupported).toEqual(['Some unmodeled support effect']);
    expect(formatSupportDelta(partial, 'CombinedDPS', 'zh-CN')).toEqual({ text: '+12.0% · 部分', tone: 'warning' });

    const flat = classifySupportRow('E', baseline, baseUnsup, {
      stats: { CombinedDPS: 1000 },
      unsupported: ['Remove Bleeding on use'],
    }, 'CombinedDPS');
    expect(flat.status).toBe('flat');
    expect(formatSupportDelta(flat, 'CombinedDPS', 'zh-CN')).toEqual({ text: '面板持平', tone: 'neutral' });
    expect(formatSupportDelta(flat, 'CombinedDPS', 'en-US')).toEqual({ text: 'No DPS Δ', tone: 'neutral' });

    const unmodeled = classifySupportRow('F', baseline, baseUnsup, {
      stats: { CombinedDPS: 1000 },
      unsupported: ['Remove Bleeding on use', 'Unmodeled trigger mechanic'],
    }, 'CombinedDPS');
    expect(unmodeled.status).toBe('unmodeled');
    expect(formatSupportDelta(unmodeled, 'CombinedDPS', 'zh-CN')).toEqual({ text: '含未建模', tone: 'warning' });

    const noMetric = classifySupportRow('G', { CombinedDPS: 0 }, baseUnsup, {
      stats: { CombinedDPS: 0 },
    }, 'CombinedDPS');
    expect(noMetric.status).toBe('no-metric');
    expect(formatSupportDelta(noMetric, 'CombinedDPS', 'zh-CN')).toEqual({ text: '无伤害指标', tone: 'neutral' });

    const fromZero = classifySupportRow('H', { CombinedDPS: 0 }, baseUnsup, {
      stats: { CombinedDPS: 120 },
    }, 'CombinedDPS');
    expect(fromZero.status).toBe('gain');
    expect(formatSupportDelta(fromZero, 'CombinedDPS', 'en-US')).toEqual({ text: '+120', tone: 'positive' });

    const err = classifySupportRow('I', baseline, baseUnsup, {
      stats: {},
      error: 'Engine failed',
    }, 'CombinedDPS');
    expect(err.status).toBe('error');
    expect(formatSupportDelta(err, 'CombinedDPS', 'zh-CN')).toEqual({ text: '计算失败', tone: 'negative' });

    const nonFinite = classifySupportRow('J', baseline, baseUnsup, {
      stats: { CombinedDPS: Number.NaN },
    }, 'CombinedDPS');
    expect(nonFinite.status).toBe('error');
  });
});

describe('compareSupportCandidates', () => {
  it('probes identity on first call to separate baseline diagnostics, reuses baseline on follow-up, and caps slice size', async () => {
    const tradeById = new Map<string, SupportMetadata>([
      ['SupA', makeMeta('SupA', 1, [1])],
      ['SupB', makeMeta('SupB', 1, [1])],
      ['SupC', makeMeta('SupC', 1, [1])],
    ]);
    const evaluate = vi.fn()
      .mockResolvedValueOnce({
        baseline: { CombinedDPS: 500, TotalEHP: 2000 },
        aborted: false,
        results: [
          { index: 0, stats: { CombinedDPS: 500 }, unsupported: ['Baseline limit'] },
          { index: 1, stats: { CombinedDPS: 600 }, unsupported: ['Baseline limit'] },
          { index: 2, stats: { CombinedDPS: 500 }, unsupported: ['Baseline limit', 'New unmodeled'] },
        ],
      })
      .mockResolvedValueOnce({
        baseline: { CombinedDPS: 500, TotalEHP: 2000 },
        aborted: false,
        results: [
          { index: 0, stats: { CombinedDPS: 550 }, unsupported: ['Baseline limit'] },
        ],
      });

    const first = await compareSupportCandidates({
      request: baseRequest,
      groupIndex: 0,
      skillIds: ['SupA', 'SupB'],
      tradeById,
      characterLevel: 80,
      damageStat: 'CombinedDPS',
      evaluate,
    });
    expect(evaluate).toHaveBeenCalledTimes(1);
    expect(evaluate.mock.calls[0][0].variants).toHaveLength(3);
    expect(evaluate.mock.calls[0][0].variants[0]).toEqual({});
    expect(first.baseline.unsupported).toEqual(['Baseline limit']);
    expect(first.results.get('SupA')?.status).toBe('gain');
    expect(first.results.get('SupA')?.newUnsupported).toEqual([]);
    expect(first.results.get('SupB')?.status).toBe('unmodeled');
    expect(first.results.get('SupB')?.newUnsupported).toEqual(['New unmodeled']);

    const second = await compareSupportCandidates({
      request: baseRequest,
      groupIndex: 0,
      skillIds: ['SupC'],
      tradeById,
      characterLevel: 80,
      damageStat: 'CombinedDPS',
      baseline: first.baseline,
      evaluate,
    });
    expect(evaluate).toHaveBeenCalledTimes(2);
    expect(evaluate.mock.calls[1][0].variants).toHaveLength(1);
    expect(second.results.get('SupC')?.percent).toBeCloseTo(10, 5);

    const manyIds = Array.from({ length: 100 }, (_, i) => `Sup${i}`);
    const evaluateCap = vi.fn().mockResolvedValue({
      baseline: { CombinedDPS: 100 },
      aborted: false,
      results: Array.from({ length: VISIBLE_COMPARE_CAP }, (_, i) => ({ index: i, stats: { CombinedDPS: 110 } })),
    });
    await compareSupportCandidates({
      request: baseRequest,
      groupIndex: 0,
      skillIds: manyIds,
      tradeById,
      characterLevel: 80,
      damageStat: 'CombinedDPS',
      baseline: first.baseline,
      evaluate: evaluateCap,
    });
    expect(evaluateCap.mock.calls[0][0].variants).toHaveLength(VISIBLE_COMPARE_CAP);
  });
});
