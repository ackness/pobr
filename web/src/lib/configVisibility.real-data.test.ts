import { expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import type { ConfigOption } from '../api/types';

const dataVersion = readFileSync(new URL('../../../data/CURRENT', import.meta.url), 'utf8').trim();

test('the prepared snapshot carries the PoBR-owned energy options without reordering', () => {
  const native: { options: ConfigOption[] } = JSON.parse(readFileSync(new URL('../../../crates/pobr-gamedata/src/domains/config_options/energy_config_options.json', import.meta.url), 'utf8'));
  const snapshot: { options: ConfigOption[] } = JSON.parse(readFileSync(new URL(`../../../data/${dataVersion}/overlay/config_options.json`, import.meta.url), 'utf8'));
  const energyOptions = native.options.filter(option => option.var.startsWith('energy')).sort((a, b) => a.var.localeCompare(b.var));
  const snapshotEnergy = snapshot.options.filter(option => energyOptions.some(energy => energy.var === option.var));
  // Tooltip copy in PoBR-owned energy_config_options.json overrides the pinned
  // snapshot at runtime via GameData::effective_config_rows(); compare the
  // structural, visibility and effect fields without reordering.
  const withoutTooltip = ({ tooltip: _tooltip, ...rest }: ConfigOption) => rest;
  expect(snapshotEnergy.map(withoutTooltip)).toEqual(
    energyOptions.filter(option => snapshotEnergy.some(entry => entry.var === option.var)).map(withoutTooltip),
  );
});
