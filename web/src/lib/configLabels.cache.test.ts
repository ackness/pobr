import { expect, test, vi } from 'vitest';

test('zhTwLabelCache invalidates entries cached before opencc-js finishes loading', async () => {
  vi.resetModules();
  const { promise: pending, resolve: resolveConverter } =
    Promise.withResolvers<{ Converter: () => (text: string) => string }>();
  vi.doMock('opencc-js/cn2t', () => pending);
  try {
    // Dynamic imports load fresh module instances after vi.resetModules() + vi.doMock().
    const { configLabel } = await import('./configLabels');
    const { ensureChineseScript } = await import('./scriptFallback.mjs');
    const option = { var: 'conditionEnemyUndead', label: 'Is the enemy Undead?' };
    // Before OpenCC resolves, conversion falls back to Simplified Chinese.
    expect(configLabel('zh-TW', option)).toBe('敌人是亡灵？');
    resolveConverter({
      Converter: () => (text: string) => text.replace('敌', '敵').replace('灵', '靈'),
    });
    await ensureChineseScript('zh-TW');
    // Once OpenCC resolves, the subscriber clears zhTwLabelCache so Traditional is returned.
    expect(configLabel('zh-TW', option)).toBe('敵人是亡靈？');
  } finally {
    vi.doUnmock('opencc-js/cn2t');
    vi.resetModules();
  }
});
