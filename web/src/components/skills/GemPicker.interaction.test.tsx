import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { GemCatalogEntry } from '../../api/types';
import type { GemDescriptionIndex } from '../../lib/gemDescriptions';
import { GemDescriptionPanel } from './GemDescriptionPanel';
import { GemPicker } from './GemPicker';

const ui = vi.hoisted(() => ({ descriptions: undefined as GemDescriptionIndex | null | undefined, descriptionsEnabled: false,
  input: {} as ComponentProps<'input'>, buttons: [] as ComponentProps<'button'>[],
  root: {} as ComponentProps<'div'>,
  options: [] as ComponentProps<'li'>[], panel: {} as ComponentProps<'div'>,
}));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness();
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../../hooks/useGemDescriptions', () => ({ useGemDescriptions: (enabled: boolean) => { ui.descriptionsEnabled = enabled; return ui.descriptions; } }));
vi.mock('../shared/controls', () => ({
  AppButton: (props: ComponentProps<'button'>) => { ui.buttons.push(props); return <button {...props} />; },
  AppInput: (props: ComponentProps<'input'>) => { ui.input = props; return <input {...props} />; },
}));
vi.mock('../ui/popover', () => ({
  Popover: ({ open, children }: { open: boolean; children: React.ReactNode }) => open ? children : null,
  PopoverContent: (props: ComponentProps<'div'>) => { ui.panel = props; return <div {...props} />; },
}));
vi.mock('react/jsx-dev-runtime', async original => {
  const runtime = await original<typeof import('react/jsx-dev-runtime')>();
  return { ...runtime, jsxDEV: (...args: Parameters<typeof runtime.jsxDEV>) => {
    if (args[0] === 'div' && (args[1] as ComponentProps<'div'>).className === 'gem-picker') ui.root = args[1] as ComponentProps<'div'>;
    if (args[0] === 'li') ui.options.push(args[1] as ComponentProps<'li'>);
    return runtime.jsxDEV(...args);
  } };
});

const gems: GemCatalogEntry[] = [
  { skill_id: 'Area', name: 'Area Support', name_zh_cn: '范围辅助', name_zh_tw: '範圍輔助',
    is_support: true, is_lineage: false, is_unique_only: false, active_effect_ids: [], colour: 'int', tags: ['Area'] },
  { skill_id: 'Bolt', name: 'Bolt', name_zh_cn: '闪电箭', name_zh_tw: '閃電箭',
    is_support: false, is_lineage: false, is_unique_only: false, active_effect_ids: ['Bolt'], colour: 'dex', tags: ['Projectile'] },
];
const data: GemDescriptionIndex = {
  scopes: {
    'GemEffects.SupportText': { AreaVariant: 'Supports [Area] Skills.\r\nSecond line.' },
    'ActiveSkills.Description': { bolt: 'Fires a [Projectile|bolt].' },
  },
  variants: { Area: ['AreaVariant'] },
  activeSkills: { Bolt: 'bolt' },
  requirements: { Area: ['str', 'int'] },
  catalogs: [],
};
const pick = vi.fn();
function render(lang: 'en-US' | 'zh-CN' | 'zh-TW' = 'en-US') {
  hooks.beginRender(); ui.buttons = []; ui.options = [];
  return renderToStaticMarkup(<GemPicker entries={gems} placeholder="Pick a gem" disabled={false} lang={lang} onPick={pick} />);
}
function open(lang: 'en-US' | 'zh-CN' | 'zh-TW' = 'en-US') {
  render(lang);
  ui.input.onFocus!({} as never);
  return render(lang);
}
function key(key: string, extra = {}) {
  const event = { key, nativeEvent: {}, preventDefault: vi.fn(), ...extra };
  ui.input.onKeyDown!(event as never);
  return event;
}
const matchMedia = vi.fn(() => ({ matches: false }));
beforeEach(() => {
  hooks.reset(); ui.descriptions = data; pick.mockClear();
  matchMedia.mockReset().mockReturnValue({ matches: false });
  vi.stubGlobal('window', { matchMedia });
});
afterEach(() => vi.unstubAllGlobals());

it('shows the highlighted gem, follows arrows/Home/End and pointer hover, and keeps aria-activedescendant', () => {
  let html = open();
  expect(html).toContain('Supports Area Skills.\nSecond line.');
  expect(html).toContain('Support · Area · Requires: Strength / Intelligence');
  expect(ui.input['aria-activedescendant']).toMatch(/-0$/);
  expect(key('ArrowDown').preventDefault).toHaveBeenCalledOnce();
  html = render();
  expect(html).toContain('Fires a bolt.');
  expect(html).not.toContain('Supports Area Skills.');
  expect(ui.input['aria-activedescendant']).toMatch(/-1$/);
  key('Home'); expect(render()).toContain('Supports Area Skills.');
  key('End'); expect(render()).toContain('Fires a bolt.');
  key('ArrowUp'); expect(render()).toContain('Supports Area Skills.');
  ui.options[1].onPointerMove!({ pointerType: 'touch', clientX: 10, clientY: 20 } as never);
  expect(render()).toContain('Supports Area Skills.');
  ui.options[1].onPointerMove!({ pointerType: 'mouse', clientX: 10, clientY: 20 } as never);
  key('Home');
  ui.options[1].onPointerMove!({ pointerType: 'mouse', clientX: 10, clientY: 20 } as never);
  expect(render()).toContain('Supports Area Skills.');
  ui.options[1].onPointerMove!({ pointerType: 'mouse', clientX: 12, clientY: 20 } as never);
  expect(render()).toContain('Fires a bolt.');
  key('Escape');
  expect(render()).not.toContain('gem-description-panel');
});

it('enables descriptions only while the picker is open', () => {
  render(); expect(ui.descriptionsEnabled).toBe(false);
  open(); expect(ui.descriptionsEnabled).toBe(true);
  key('Escape'); render(); expect(ui.descriptionsEnabled).toBe(false);
});

it('Add, Enter and the list row use the same pick path and close the picker', () => {
  for (const path of ['add', 'enter', 'row']) {
    hooks.reset(); pick.mockClear();
    open(); key('ArrowDown'); render();
    if (path === 'add') ui.buttons.find(button => button.children === 'Add')!.onClick!({} as never);
    else if (path === 'enter') key('Enter');
    else ui.options[1].onClick!({} as never);
    expect(pick).toHaveBeenCalledExactlyOnceWith('Bolt');
    expect(render()).not.toContain('gem-description-panel');
    expect(ui.input.value).toBe('');
  }
});

it('marks English fallback as 英文原文 with lang=en in zh-CN and keeps bilingual gem names', () => {
  const html = open('zh-CN');
  expect(html).toContain('范围辅助 / <span lang="en">Area Support</span>');
  expect(html).toContain('>英文原文</small>');
  expect(html).toContain('class="gem-description-text" lang="en">Supports Area Skills.');
  expect(ui.buttons.some(button => button.children === '添加')).toBe(true);
});

it.each([null, undefined])('leaves the original picker and filter buttons when descriptions are %s', descriptions => {
  ui.descriptions = descriptions;
  const html = open();
  expect(html).not.toContain('gem-description-panel');
  expect(html).not.toContain('gem-picker-body');
  expect(html).not.toContain('has-descriptions');
  expect(ui.buttons).toHaveLength(4);
  key('ArrowDown'); render(); key('Enter');
  expect(pick).toHaveBeenCalledExactlyOnceWith('Bolt');
});

it('includes Add in the existing Tab loop, with the last button returning focus through the field', () => {
  open();
  const focus = vi.fn();
  const buttons = ui.buttons.map(() => ({ focus: vi.fn(), tabIndex: 0, getClientRects: () => [{}] }));
  (ui.input.ref as { current: unknown }).current = { focus };
  (ui.panel.ref as { current: unknown }).current = { querySelector: () => buttons[0] };
  key('Tab');
  expect(buttons[0].focus).toHaveBeenCalledOnce();
  expect(ui.buttons.at(-1)?.children).toBe('Add');
  const tab = (target: unknown, shiftKey = false) => {
    const event = { key: 'Tab', shiftKey, target, currentTarget: { querySelectorAll: () =>
      [...buttons, { tabIndex: -1 }, { tabIndex: 0, getClientRects: () => [] }] }, preventDefault: vi.fn() };
    ui.panel.onKeyDown!(event as never);
    return event;
  };
  tab(buttons.at(-2)); expect(focus).not.toHaveBeenCalled();
  tab(buttons.at(-1)); expect(focus).toHaveBeenCalledOnce();
  expect(tab(buttons[0], true).preventDefault).toHaveBeenCalledOnce();
  expect(focus).toHaveBeenCalledTimes(2);
});


it('preserves the highlighted gem while crossing rows to Add in the stacked layout, with keyboard selection still working', () => {
  matchMedia.mockReturnValue({ matches: true });
  open();
  ui.options[1].onPointerMove!({ pointerType: 'mouse', clientX: 10, clientY: 20 } as never);
  expect(render()).toContain('Supports Area Skills.');
  expect(ui.input['aria-activedescendant']).toMatch(/-0$/);
  expect(matchMedia).toHaveBeenCalledWith('(max-width: 719px)');
  key('ArrowDown');
  expect(render()).toContain('Fires a bolt.');
  ui.options[0].onPointerMove!({ pointerType: 'mouse', clientX: 10, clientY: 30 } as never);
  expect(render()).toContain('Fires a bolt.');
  ui.buttons.find(button => button.children === 'Add')!.onClick!({} as never);
  expect(pick).toHaveBeenCalledExactlyOnceWith('Bolt');
});

it('Add prevents mousedown blur, leaves the popover open until click, and picks the shown gem', () => {
  open(); key('ArrowDown'); render();
  const add = ui.buttons.find(button => button.children === 'Add')!;
  const event = { defaultPrevented: false, preventDefault: vi.fn(() => { event.defaultPrevented = true; }) };
  add.onMouseDown!(event as never);
  // Safari/macOS Firefox keep button focus on the field only when mousedown's default is cancelled.
  if (!event.defaultPrevented) ui.root.onBlur!({ relatedTarget: null, currentTarget: { contains: () => false } } as never);
  expect(event.preventDefault).toHaveBeenCalledOnce();
  expect(render()).toContain('Fires a bolt.');
  expect(ui.input['aria-expanded']).toBe(true);
  add.onClick!({} as never);
  expect(pick).toHaveBeenCalledExactlyOnceWith('Bolt');
  render(); expect(ui.input['aria-expanded']).toBe(false);
});

it('every colour chip prevents mousedown blur', () => {
  open();
  for (const chip of ui.buttons.slice(0, 4)) {
    const event = { preventDefault: vi.fn() };
    chip.onMouseDown!(event as never);
    expect(event.preventDefault).toHaveBeenCalledOnce();
  }
});

it.each([
  ['en-US', 'Add Area Support', 'Add'],
  ['zh-CN', '添加 范围辅助', '添加'],
  ['zh-TW', '新增 範圍輔助', '新增'],
] as const)('Add names its gem for assistive technology in %s', (lang, label, visible) => {
  ui.buttons = [];
  renderToStaticMarkup(<GemDescriptionPanel gem={gems[0]} index={data} lang={lang} onAdd={() => {}} />);
  const add = ui.buttons.find(button => button.children === visible)!;
  expect(add['aria-label']).toBe(label);
  expect(add.children).toBe(visible);
});

it('labels non-official name and description supplements in the gem picker', () => {
  const gem = { ...gems[0], supplemented_name: true };
  const index: typeof data = { ...data, catalogs: [{ locale: 'zh-CN', scopes: {
    'PoBR.GemEffects.SupportText': { AreaVariant: [data.scopes['GemEffects.SupportText'].AreaVariant, '辅助范围技能。'] as [string, string] },
  } }] };
  const html = renderToStaticMarkup(<GemDescriptionPanel gem={gem} index={index} lang="zh-CN" />);
  expect(html).toContain('名称为非官方补译');
  expect(html).toContain('说明为非官方补译');
  expect(html).toContain('辅助范围技能。');
  expect(renderToStaticMarkup(<GemDescriptionPanel gem={gem} index={index} lang="en-US" />)).not.toContain('Unofficial');
});

it('aria-describedby links only to the currently shown description text', () => {
  let html = open();
  const id = ui.input['aria-describedby'];
  expect(id).toBeTruthy();
  expect(html).toContain(`<p id="${id}" class="gem-description-text" lang="en">Supports Area Skills.`);
  key('ArrowDown');
  html = render();
  expect(html).toContain(`<p id="${ui.input['aria-describedby']}" class="gem-description-text" lang="en">Fires a bolt.`);
  key('Escape'); render();
  expect(ui.input['aria-describedby']).toBeUndefined();
  ui.descriptions = { ...data, scopes: { 'ActiveSkills.Description': {}, 'GemEffects.SupportText': {} } };
  open();
  expect(ui.input['aria-describedby']).toBeUndefined();
  ui.descriptions = null; render();
  expect(ui.input['aria-describedby']).toBeUndefined();
});
