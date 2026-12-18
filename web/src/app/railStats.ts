const EQUIVALENTS: Record<string, string[]> = {
  TotalDPS: ['CombinedDPS'], FullDPS: ['CombinedDPS', 'MainMinionDPS'],
  WithIgniteDPS: ['CombinedDPS', 'TotalDPS'], WithBleedDPS: ['CombinedDPS', 'TotalDPS'],
  WithPoisonDPS: ['CombinedDPS', 'TotalDPS'], WithDotDPS: ['CombinedDPS', 'TotalDPS'],
  Spirit: ['SpiritUnreserved'],
};

const RESIST_STAT_IDS = new Set(['FireResist', 'ColdResist', 'LightningResist', 'ChaosResist']);

/** The compact first screen; all other values belong to the remembered detail folds. */
export function headlineRows(values: ReadonlyMap<string, number | null>): string[] {
  const pool = (values.get('EnergyShield') ?? 0) > (values.get('Life') ?? 0) ? 'EnergyShield' : 'Life';
  return ['TotalEHP', pool, 'FireResist', 'ColdResist', 'LightningResist', 'ChaosResist', 'SpiritUnreserved']
    .filter(id => values.has(id));
}

/** Only equivalent derivatives are hidden; unrelated stats may happen to share a value. */
export function hideDuplicateRow(id: string, values: ReadonlyMap<string, number | null>): boolean {
  const value = values.get(id);
  return typeof value === 'number' && (EQUIVALENTS[id] ?? []).some(other => values.get(other) === value);
}

/**
 * Compact suffix for resistance rows:
 * - Uncapped (`value < max`): ` / 75%` (shows shortfall against cap at a glance)
 * - Capped (`value >= max` with uncapped total): ` (78%)` (matches PoE2 in-game `75% (78%)` / `80% (89%)`)
 */
export function resistanceDetailSuffix(
  id: string,
  shown: number | null | undefined,
  values: ReadonlyMap<string, number | null> | null,
  formatPercent: (val: number) => string,
): string {
  if (!RESIST_STAT_IDS.has(id) || typeof shown !== 'number' || !Number.isFinite(shown) || !values) {
    return '';
  }
  const max = values.get(`${id}Max`);
  if (typeof max !== 'number' || !Number.isFinite(max)) return '';
  if (shown < max) return ` / ${formatPercent(max)}`;
  const total = values.get(`${id}Total`);
  if (typeof total === 'number' && Number.isFinite(total)) {
    return ` (${formatPercent(total)})`;
  }
  const overCap = values.get(`${id}OverCap`);
  if (typeof overCap === 'number' && Number.isFinite(overCap)) {
    return ` (${formatPercent(shown + overCap)})`;
  }
  return '';
}
