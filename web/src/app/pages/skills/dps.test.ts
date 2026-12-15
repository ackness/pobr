import { describe, expect, it } from 'vitest';
import type { SkillMetricsEntry } from '../../../api/types';
import { barShare, groupDps, topDps } from './dps';

const entry = (group_index: number, active_skill_index: number, combined_dps: number | null, status: SkillMetricsEntry['status'] = 'calculated'): SkillMetricsEntry => ({
  group_index, active_skill_index, skill_id: `skill${group_index}`, status,
  metrics: combined_dps === null ? null : { hit_dps: combined_dps, dot_dps: 0, combined_dps, average_hit: 0, action_rate: 0, mana_cost: 0, life_cost: 0, cooldown: 0 },
  unsupported_modifiers: [], error: null,
});

describe('groupDps', () => {
  it('keeps event amounts separate from zero damage, errors and sustained DPS', () => {
    const event = { kind: 'thorns', average_hit: 800 } as const;
    const rows = groupDps([{ ...entry(0, 1, null, 'event'), event }, entry(1, 1, 20)], [{}, {}]);
    expect(rows.get(0)).toEqual({ kind: 'event', event });
    expect(topDps(rows)).toBe(20);
  });

  it('reads the effect each group has selected, defaulting to the first', () => {
    const rows = groupDps([entry(0, 1, 100), entry(0, 2, 900), entry(1, 1, 50)], [{ main_active_skill: 2 }, {}]);
    expect(rows.get(0)).toEqual({ kind: 'damage', dps: 900 });
    expect(rows.get(1)).toEqual({ kind: 'damage', dps: 50 });
  });

  it('tells a skill with no damage apart from one that has no figure', () => {
    const rows = groupDps([entry(0, 1, 0), entry(1, 1, null, 'unavailable')], [{}, {}, {}]);
    expect(rows.get(0)).toEqual({ kind: 'none' });
    expect(rows.get(1)).toEqual({ kind: 'unavailable' });
    expect(rows.get(2)).toEqual({ kind: 'unavailable' });
  });

  it('keeps an unmodelled meta trigger at zero with its explanation on the selected effect', () => {
    const trigger = { meta_gem_id: 'MetaCastOnDodgePlayer', host_skill_id: 'CometPlayer' };
    const affected = { ...entry(0, 2, 0), skill_id: trigger.host_skill_id, unmodelled_meta_trigger: trigger };
    const skills = [entry(0, 1, 0), affected, entry(1, 1, 200)];
    const rows = groupDps(skills, [{ main_active_skill: 2 }, {}]);
    expect(rows.get(0)).toEqual({ kind: 'damage', dps: 0, unmodelled_meta_trigger: trigger });
    expect(groupDps(skills, [{ main_active_skill: 1 }]).get(0)).toEqual({ kind: 'none' });
    expect(topDps(rows)).toBe(200);
  });

  it('gives the calculated summoning skill its minion\'s damage and marks other summoners', () => {
    const summoner = (id: string) => id === 'skill0' || id === 'skill1';
    const rows = groupDps([entry(0, 1, 0), entry(1, 1, 0), entry(2, 1, 0), entry(3, 1, 400)], [{}, {}, {}, {}],
      { group_index: 0, active_skill_index: 1, dps: 5307 }, summoner);
    expect(rows.get(0)).toEqual({ kind: 'minion', dps: 5307 });
    expect(rows.get(1)).toEqual({ kind: 'summoner' });
    expect(rows.get(2)).toEqual({ kind: 'none' });
    expect(topDps(rows)).toBe(5307);
    // A different effect of the same group is not the calculated one.
    expect(groupDps([entry(0, 2, 0)], [{ main_active_skill: 2 }], { group_index: 0, active_skill_index: 1, dps: 5307 }, summoner).get(0))
      .toEqual({ kind: 'summoner' });
  });

  it('does not invent a figure for a non-finite result', () => {
    expect(groupDps([entry(0, 1, Number.NaN)], [{}]).get(0)).toEqual({ kind: 'unavailable' });
    expect(groupDps([entry(0, 1, Number.POSITIVE_INFINITY)], [{}]).get(0)).toEqual({ kind: 'unavailable' });
  });

  it('ignores a calculated entry that carries no metrics', () => {
    expect(groupDps([entry(0, 1, null)], [{}]).get(0)).toEqual({ kind: 'unavailable' });
  });
});

describe('topDps and barShare', () => {
  it('scales every bar to the strongest damaging group', () => {
    const rows = groupDps([entry(0, 1, 200), entry(1, 1, 50), entry(2, 1, 0)], [{}, {}, {}]);
    expect(topDps(rows)).toBe(200);
    expect(barShare(200, 200)).toBe(1);
    expect(barShare(50, 200)).toBe(0.25);
  });

  it('keeps a tiny contribution visible and an absent one empty', () => {
    expect(barShare(1, 1_000_000)).toBe(0.02);
    expect(barShare(0, 100)).toBe(0);
    expect(barShare(10, 0)).toBe(0);
    expect(topDps(new Map())).toBe(0);
  });
});
