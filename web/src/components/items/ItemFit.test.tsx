import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, expect, it, vi } from 'vitest';
import type { BuildSession } from '../../hooks/useBuildSession';
import { ItemFit, fitError } from './ItemFit';

const ui = vi.hoisted(() => ({
  buttons: [] as ComponentProps<'button'>[],
  textareas: [] as ComponentProps<'textarea'>[],
}));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness();
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../shared/controls', () => ({
  AppButton: (props: ComponentProps<'button'>) => { ui.buttons.push(props); return <button {...props} />; },
  AppTextarea: (props: ComponentProps<'textarea'>) => { ui.textareas.push(props); return <textarea {...props} />; },
}));
vi.mock('../../hooks/useLocalizedLines', () => ({
  useItemDisplayNames: (texts: (string | undefined)[]) => texts.map(text => text?.split('\n')[1] ?? ''),
  useLocalizedNames: (names: { name: string }[]) => names.map(entry => entry.name),
}));
vi.mock('./ItemDisplay', () => ({ ItemDisplay: ({ text }: { text: string }) => <div className="mock-item-display">{text}</div> }));
vi.mock('../shared/UnincludedModifiers', () => ({ UnincludedModifiers: ({ lines }: { lines: string[] }) => <ul>{lines.map(l => <li key={l}>{l}</li>)}</ul> }));

const baseSession = {
  busy: false,
  calc: { stats: [{ id: 'CombinedDPS', value: 100 }, { id: 'TotalEHP', value: 500 }, { id: 'Life', value: 200 }] },
} as unknown as BuildSession;

function render(props: Partial<ComponentProps<typeof ItemFit>> = {}) {
  hooks.beginRender();
  ui.buttons.length = 0;
  ui.textareas.length = 0;
  return renderToStaticMarkup(
    <ItemFit
      session={baseSession}
      lang="en-US"
      input=""
      onCompare={vi.fn()}
      onReset={vi.fn()}
      report={null}
      pending={false}
      error={null}
      onApply={vi.fn()}
      onClose={vi.fn()}
      preferred="ring2"
      nameOf={slot => (slot === 'ring1' ? 'Left Ring' : slot === 'ring2' ? 'Right Ring' : null)}
      {...props}
    />,
  );
}

beforeEach(() => hooks.reset());

it('maps known incompatibility reasons to localized messages and preserves unknown diagnostics', () => {
  expect(fitError('no-compatible-slot', 'en-US')).toBe('This item cannot be tried in this position.');
  expect(fitError('no-compatible-slot', 'zh-CN')).toBe('这件物品不能在当前部位试穿。');
  expect(fitError('weapon-type', 'en-US')).toContain('weapon');
  expect(fitError('weapon-pair-unverified', 'en-US')).toContain('cannot be verified');
  expect(fitError('weapon-pair-unverified', 'zh-CN')).toContain('当前无法验证这组主副手搭配');
  expect(fitError('custom engine issue', 'en-US')).toBe('custom engine issue');
});

it('auto-compares pasted items, resets when edited, and defaults to preferred position', () => {
  const onCompare = vi.fn();
  const onReset = vi.fn();
  const onApply = vi.fn();
  const pasted = 'Rarity: RARE\nPasted Ring\nSapphire Ring\n+60 to maximum Life';

  render({ onCompare, onReset });
  const preventDefault = vi.fn();
  ui.textareas[0].onPaste!({
    clipboardData: { getData: () => pasted },
    preventDefault,
  } as never);
  expect(preventDefault).toHaveBeenCalledOnce();
  expect(onReset).toHaveBeenCalledTimes(1);
  expect(onCompare).toHaveBeenCalledExactlyOnceWith(pasted);

  const report = {
    text: pasted,
    before: [{ id: 'CombinedDPS', value: 100 }, { id: 'TotalEHP', value: 500 }, { id: 'Life', value: 200 }],
    positions: [
      { slot: 'ring1', after: [{ id: 'CombinedDPS', value: 110 }, { id: 'TotalEHP', value: 520 }, { id: 'Life', value: 220 }], unsupported: [] },
      { slot: 'ring2', after: [{ id: 'CombinedDPS', value: 140 }, { id: 'TotalEHP', value: 560 }, { id: 'Life', value: 260 }], unsupported: ['Unmodeled line'] },
    ],
  };
  const html = render({ report, onCompare, onReset, onApply });
  expect(html).toContain('Trying on Pasted Ring');
  expect(html).toContain('Preview only');
  expect(html).toContain('Equip in Ring 2');
  expect(html).toContain('Unmodeled line');
  expect(html).toContain('mock-item-display');

  // Editing the textarea resets the report so stale results cannot be applied.
  ui.textareas[0].onChange!({ target: { value: `${pasted}\n+10 to Strength` } } as never);
  expect(onReset).toHaveBeenCalledTimes(2);
  expect(onCompare).toHaveBeenCalledTimes(1);
});
