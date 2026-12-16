import { expect, test } from 'vitest';
import type { ClassNames } from '../api/types';
import { classDisplayName } from './nativeDisplayNames';

const legacy: ClassNames = { classes: { Warrior: '旧战士' }, ascendancies: { Titan: '旧泰坦' } };

test('classDisplayName reads per-locale names, honours kind and leaves unknown or English names untouched', () => {
  const names: ClassNames = {
    ...legacy,
    locales: {
      'zh-CN': { classes: { Warrior: '战士' }, ascendancies: { Titan: '泰坦' } },
      'zh-TW': { classes: { Warrior: '戰士' }, ascendancies: { Titan: '泰坦王' } },
    },
  };
  expect(classDisplayName(names, 'Warrior', 'zh-CN', 'classes')).toBe('战士');
  expect(classDisplayName(names, 'Warrior', 'zh-TW')).toBe('戰士');
  expect(classDisplayName(names, 'Titan', 'zh-CN')).toBe('泰坦');
  expect(classDisplayName(names, 'Titan', 'zh-TW', 'ascendancies')).toBe('泰坦王');
  expect(classDisplayName(names, 'Titan', 'en-US')).toBe('Titan');
  expect(classDisplayName(names, 'User set', 'zh-CN')).toBe('User set');
});

test('classDisplayName falls back from zh-CN to zh-TW, blocks legacy names on explicit null, and keeps legacy when unowned', () => {
  const fallback: ClassNames = {
    ...legacy,
    locales: {
      'zh-CN': { classes: { Warrior: null }, ascendancies: { Titan: null } },
      'zh-TW': { classes: { Warrior: '戰士' }, ascendancies: { Titan: null } },
    },
  };
  expect(classDisplayName(fallback, 'Warrior', 'zh-CN')).toBe('战士');
  expect(classDisplayName(fallback, 'Titan', 'zh-CN')).toBe('Titan');
  expect(classDisplayName(legacy, 'Titan', 'zh-CN')).toBe('旧泰坦');
  expect(classDisplayName(legacy, 'Warrior', 'zh-TW')).toBe('舊戰士');
});
