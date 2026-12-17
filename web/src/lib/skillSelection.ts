import type { GemCatalogEntry, GemInput, SkillMetricsEntry, SocketGroupInput } from '../api/types';

/** PoB ordinals count all active effects, not gems or display/stat-set aliases. */
export function activeSkillEffects(group: SocketGroupInput, catalog: ReadonlyMap<string, Pick<GemCatalogEntry, 'active_effect_ids'>>) {
  return group.gems.flatMap((gem, gemIndex) => {
    if (!gem.skill_id || gem.enabled === false) return [];
    const entry = catalog.get(gem.skill_id);
    const ids = entry ? entry.active_effect_ids : [gem.skill_id];
    return ids.map(skillId => ({ skillId, gemIndex }));
  });
}

/** Upgrade comparisons retain the exact effect, even when supports move or grant extra effects. */
export function preserveSkillSelection(group: SocketGroupInput, next: SocketGroupInput,
  catalog: ReadonlyMap<string, Pick<GemCatalogEntry, 'active_effect_ids'>>): SocketGroupInput | null {
  const effects = activeSkillEffects(group, catalog);
  const selectedIndex = (group.main_active_skill ?? 1) - 1;
  const selected = effects[selectedIndex];
  if (!selected) return null;
  const selectedGem = group.gems[selected.gemIndex];
  const preservedIndex = next.gems.indexOf(selectedGem);
  const gemIndex = preservedIndex >= 0 ? preservedIndex
    : next.gems[selected.gemIndex]?.skill_id === selectedGem.skill_id ? selected.gemIndex
    : next.gems.findIndex(gem => gem.skill_id === selectedGem.skill_id);
  if (gemIndex < 0) return null;
  const nextEffects = activeSkillEffects(next, catalog);
  const effectOffset = effects.slice(0, selectedIndex).filter(effect => effect.gemIndex === selected.gemIndex).length;
  const firstEffect = nextEffects.findIndex(effect => effect.gemIndex === gemIndex);
  const nextIndex = firstEffect + effectOffset;
  if (firstEffect < 0 || nextEffects[nextIndex]?.gemIndex !== gemIndex
    || nextEffects[nextIndex]?.skillId !== selected.skillId) return null;
  return { ...next, main_active_skill: nextIndex === selectedIndex ? group.main_active_skill : nextIndex + 1 };
}

/** Preserve the selected effect when removing another gem, including its granted effects. */
export function removeSkillGem(group: SocketGroupInput, gemIndex: number, catalog: ReadonlyMap<string, GemCatalogEntry>): SocketGroupInput {
  const effects = activeSkillEffects(group, catalog);
  const selected = (group.main_active_skill ?? 1) - 1;
  const remaining = effects.filter(effect => effect.gemIndex !== gemIndex);
  const selectedEffect = effects[selected];
  let mainActiveSkill = group.main_active_skill;
  if (selectedEffect) {
    const nextIndex = remaining.indexOf(selectedEffect);
    if (nextIndex >= 0) mainActiveSkill = nextIndex + 1;
    else {
      const preceding = effects.slice(0, selected).filter(effect => effect.gemIndex !== gemIndex).length;
      mainActiveSkill = remaining.length ? Math.max(1, preceding) : undefined;
    }
  }
  return { ...group, gems: group.gems.filter((_, index) => index !== gemIndex), main_active_skill: mainActiveSkill };
}

/**
 * A gem with its corrupted state set. The field is present only on a corrupted
 * gem, so an untouched gem and one toggled back compare and save the same.
 */
export function withGemCorrupted<Gem extends { corrupted?: boolean }>(gem: Gem, corrupted: boolean): Gem {
  const { corrupted: _state, ...rest } = gem;
  return (corrupted ? { ...rest, corrupted: true } : rest) as Gem;
}

/**
 * The default inspected skill when nothing is selected: the highest combined
 * (hit + damage over time) DPS among calculated effects of enabled groups.
 * Ties and all-zero builds keep the earliest row, so the choice is stable.
 */
export function highestDpsSkill(
  skills: SkillMetricsEntry[],
  groups: ReadonlyArray<{ enabled?: boolean } | undefined>,
  dpsOf: (entry: SkillMetricsEntry) => number = entry => Math.max(entry.metrics!.combined_dps, entry.metrics!.minion_dps ?? 0),
): SkillMetricsEntry | null {
  let best: SkillMetricsEntry | null = null;
  for (const entry of skills) {
    if (entry.status !== 'calculated' || !entry.metrics || !groups[entry.group_index]?.enabled) continue;
    if (!best || dpsOf(entry) > dpsOf(best)) best = entry;
  }
  return best;
}

/** Preserve the inspected effect when another gem is enabled or disabled. */
export function withGemEnabled(group: SocketGroupInput, gemIndex: number, enabled: boolean,
  catalog: ReadonlyMap<string, GemCatalogEntry>): SocketGroupInput {
  const next = { ...group, gems: group.gems.map((gem, index) => index === gemIndex ? { ...gem, enabled } : gem) };
  return preserveSkillSelection(group, next, catalog) ?? { ...next, main_active_skill: 1 };
}

/** Only classify a known, non-damaging effect; zero damage alone proves nothing. */
export function isNonDamagingSkill(entry: SkillMetricsEntry, catalog: ReadonlyMap<string, GemCatalogEntry>): boolean {
  const gem = catalog.get(entry.skill_id);
  if (!gem || gem.is_support || !entry.metrics || entry.status !== 'calculated') return false;
  const tags = gem.tags;
  return tags.length > 0 && tags.some(tag => ['Buff', 'Persistent', 'AppliesCurse', 'Aura'].includes(tag))
    && !tags.some(tag => ['Damage', 'Attack', 'DamageOverTime', 'Minion', 'SummonsTotem'].includes(tag))
    && entry.metrics.combined_dps === 0 && entry.metrics.average_hit === 0;
}

/** A summoning skill that deals no damage itself: its minions do. */
export function isSummonerSkill(entry: SkillMetricsEntry, catalog: ReadonlyMap<string, GemCatalogEntry>): boolean {
  const gem = catalog.get(entry.skill_id);
  return !!gem && !gem.is_support && gem.tags.includes('CreatesMinion') && entry.status === 'calculated'
    && !!entry.metrics && entry.metrics.combined_dps === 0 && entry.metrics.average_hit === 0;
}

/**
 * Resolves the active 1-based stat-set form for an effect granted by `gem`.
 * Matches Rust `resolve_gem_stat_set_index`: explicit per-effect entries win;
 * otherwise legacy `stat_set_index` applies to the primary effect (and to
 * additional effects when no per-effect map is present).
 */
export function gemStatSetIndex(
  gem: Pick<GemInput, 'skill_id' | 'stat_set_index' | 'stat_set_indexes'>,
  effectId: string = gem.skill_id,
): number | undefined {
  const explicit = gem.stat_set_indexes?.[effectId];
  if (explicit != null) return explicit;
  const hasMap = gem.stat_set_indexes != null && Object.keys(gem.stat_set_indexes).length > 0;
  if (effectId === gem.skill_id || !hasMap) return gem.stat_set_index ?? undefined;
  return undefined;
}

/** Updates the selected 1-based stat-set form for `effectId` on `gem`. */
export function withGemStatSetIndex<Gem extends Pick<GemInput, 'skill_id' | 'stat_set_index' | 'stat_set_indexes'>>(
  gem: Gem,
  effectId: string,
  index: number,
): Gem {
  const hasMap = gem.stat_set_indexes != null && Object.keys(gem.stat_set_indexes).length > 0;
  if (effectId === gem.skill_id && !hasMap) {
    return { ...gem, stat_set_index: index };
  }
  return {
    ...gem,
    ...(effectId === gem.skill_id ? { stat_set_index: index } : {}),
    stat_set_indexes: { ...gem.stat_set_indexes, [effectId]: index },
  };
}
