import { expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import type { ConfigOption } from '../api/types';

const dataVersion = readFileSync(new URL('../../../data/CURRENT', import.meta.url), 'utf8').trim();

test('PoBR-owned energy options are no longer duplicated in overlay/config_options.json', () => {
  const native: { options: ConfigOption[] } = JSON.parse(readFileSync(new URL('../../../crates/pobr-gamedata/src/domains/config_options/energy_config_options.json', import.meta.url), 'utf8'));
  const snapshot: { options: ConfigOption[] } = JSON.parse(readFileSync(new URL(`../../../data/${dataVersion}/overlay/config_options.json`, import.meta.url), 'utf8'));
  const ownedVars = new Set(native.options.map(option => option.var));
  const duplicated = snapshot.options.filter(option => ownedVars.has(option.var)).map(option => option.var);
  expect(duplicated).toEqual([]);
});
