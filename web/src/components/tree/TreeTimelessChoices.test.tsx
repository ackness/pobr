import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, expect, test, vi } from 'vitest';
import type { PassiveNode, TimelessJewel } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { TreeTimelessChoices } from './TreeTimelessChoices';

interface SelectCapture {
  ariaLabel: string;
  value: string;
  disabled?: boolean;
  options: { value: string; label: string; hint?: string }[];
  onChange: (value: string) => void;
}

const ui = vi.hoisted(() => ({
  selects: [] as SelectCapture[],
  localizedNames: {} as Record<string, string>,
  localizedLines: {} as Record<string, string>,
}));

vi.mock('../../hooks/useLocalizedLines', () => ({
  useLocalizedNames: (requests: { id?: string; name: string }[]) =>
    requests.map(req => ui.localizedNames[req.id ?? req.name] ?? req.name),
  useLocalizedLines: (lines: string[]) =>
    lines.map(line => ui.localizedLines[line] ?? line),
}));

vi.mock('../shared/AppSelect', () => ({
  AppSelect: (props: SelectCapture) => {
    ui.selects.push(props);
    return <select aria-label={props.ariaLabel} value={props.value} disabled={props.disabled} onChange={() => {}} />;
  },
}));

const originalNodes: PassiveNode[] = [
  { skill: 101, id: 'notable_a', name: 'Arcane Surge', kind: 'notable' },
  { skill: 102, id: 'notable_b', name: 'Blood Drinker', kind: 'notable' },
  { skill: 103, id: 'notable_c', name: 'Iron Reflexes', kind: 'notable' },
];

const group: TimelessJewel = {
  socket_node: 500,
  notables: [101, 102, 103],
  candidates: [
    { id: 'timeless_zeta', name: 'Zeta Blessing', stats: ['+20 to Spirit'] },
    { id: 'timeless_alpha', name: 'Alpha Might', stats: ['+10% to maximum Life', '+5 to Strength'] },
  ],
};

function makeSession(overrides: Partial<BuildSession> = {}): BuildSession {
  return {
    jewels: [
      { socket_node: 500, text: 'Rarity: UNIQUE\nUndying Hate', timeless_choices: { '101': 'timeless_alpha' } },
      { socket_node: 600, text: 'Rarity: RARE\nOther Jewel' },
    ],
    busy: false,
    setJewels: vi.fn(),
    ...overrides,
  } as unknown as BuildSession;
}

beforeEach(() => {
  ui.selects = [];
  ui.localizedNames = {};
  ui.localizedLines = {};
});

test('returns null when the socket jewel, matching notables, or candidates are absent', () => {
  const session = makeSession({ jewels: [{ socket_node: 600, text: 'Other' }] });
  expect(renderToStaticMarkup(
    <TreeTimelessChoices session={session} group={group} originalNodes={originalNodes} selected={null} allocated={new Set([101])} lang="en-US" />,
  )).toBe('');

  expect(renderToStaticMarkup(
    <TreeTimelessChoices session={makeSession()} group={{ ...group, notables: [999] }} originalNodes={originalNodes} selected={null} allocated={new Set()} lang="en-US" />,
  )).toBe('');

  expect(renderToStaticMarkup(
    <TreeTimelessChoices session={makeSession()} group={{ ...group, candidates: [] }} originalNodes={originalNodes} selected={null} allocated={new Set([101])} lang="en-US" />,
  )).toBe('');
});

test('renders allocated and selected notables visibly, collapses unallocated ones, and sorts localized options', () => {
  const session = makeSession();
  const html = renderToStaticMarkup(
    <TreeTimelessChoices
      session={session}
      group={group}
      originalNodes={originalNodes}
      selected={102}
      allocated={new Set([101])}
      lang="en-US"
    />,
  );
  expect(html).toContain('#101 · Arcane Surge');
  expect(html).toContain('#102 · Blood Drinker');
  expect(html).toContain('<details><summary>not allocated · 1</summary>');
  expect(html).toContain('#103 · Iron Reflexes');
  expect(ui.selects).toHaveLength(3);
  const firstSelect = ui.selects.find(select => select.ariaLabel === '#101 · Arcane Surge')!;
  expect(firstSelect.value).toBe('timeless_alpha');
  expect(firstSelect.options.map(option => option.value)).toEqual(['', 'timeless_alpha', 'timeless_zeta']);
  expect(firstSelect.options[1].hint).toBe('+10% to maximum Life · +5 to Strength');
});

test('updates and clears timeless_choices on the matching jewel while preserving unrelated jewels', () => {
  const session = makeSession();
  renderToStaticMarkup(
    <TreeTimelessChoices
      session={session}
      group={group}
      originalNodes={originalNodes}
      selected={null}
      allocated={new Set([101, 102])}
      lang="en-US"
    />,
  );
  const second = ui.selects.find(select => select.ariaLabel === '#102 · Blood Drinker')!;
  second.onChange('timeless_zeta');
  expect(session.setJewels).toHaveBeenLastCalledWith([
    { socket_node: 500, text: 'Rarity: UNIQUE\nUndying Hate', timeless_choices: { '101': 'timeless_alpha', '102': 'timeless_zeta' } },
    { socket_node: 600, text: 'Rarity: RARE\nOther Jewel' },
  ]);

  const first = ui.selects.find(select => select.ariaLabel === '#101 · Arcane Surge')!;
  first.onChange('');
  expect(session.setJewels).toHaveBeenLastCalledWith([
    { socket_node: 500, text: 'Rarity: UNIQUE\nUndying Hate', timeless_choices: undefined },
    { socket_node: 600, text: 'Rarity: RARE\nOther Jewel' },
  ]);
});

test('disables choice selectors while the session is busy and localizes names/lines in zh-CN', () => {
  ui.localizedNames = { notable_a: '秘术涌动', timeless_alpha: '永恒之力', timeless_zeta: '异界祝福' };
  ui.localizedLines = { '+20 to Spirit': '+20 精魂', '+10% to maximum Life': '最大生命提高 10%', '+5 to Strength': '+5 力量' };
  const session = makeSession({ busy: true });
  const html = renderToStaticMarkup(
    <TreeTimelessChoices
      session={session}
      group={group}
      originalNodes={originalNodes}
      selected={null}
      allocated={new Set([101])}
      lang="zh-CN"
    />,
  );
  expect(html).toContain('#101 · 秘术涌动');
  expect(ui.selects.every(select => select.disabled)).toBe(true);
  const alphaOption = ui.selects[0].options.find(option => option.value === 'timeless_alpha')!;
  expect(alphaOption.label).toBe('永恒之力');
  expect(alphaOption.hint).toBe('最大生命提高 10% · +5 力量');
});
