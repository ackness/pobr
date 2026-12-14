import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it, vi } from 'vitest';
import type { BuildSession } from '../hooks/useBuildSession';
import { CommandPalette, type PaletteProps } from './CommandPalette';

const command = vi.hoisted(() => ({
  rootProps: {} as {
    onAction?: (value: string) => unknown;
    onQueryChange?: (query: string, details: { reason: string; cancel: () => void }) => void;
    items?: unknown[];
    query?: string;
    filter?: unknown;
    autoHighlight?: boolean;
    loop?: boolean;
  },
}));

vi.mock('../hooks/useSkillName', () => ({ useSkillCatalog: () => new Map() }));
vi.mock('../components/ui/dialog', () => {
  const Wrap = ({ children }: { children?: ReactNode }) => <div>{children}</div>;
  return { Dialog: Wrap, DialogContent: Wrap, DialogDescription: Wrap, DialogTitle: Wrap };
});
vi.mock('../components/ui/command', async original => {
  const actual = await original<typeof import('../components/ui/command')>();
  return {
    ...actual,
    Command: (props: Parameters<typeof actual.Command>[0]) => {
      command.rootProps = props as typeof command.rootProps;
      return actual.Command(props);
    },
  };
});

function render(overrides: Partial<PaletteProps> = {}) {
  const props: PaletteProps = {
    open: true,
    onOpenChange: vi.fn(),
    session: { socketGroups: [], updateParams: vi.fn(), canUndo: false, canRedo: false } as unknown as BuildSession,
    view: { calc: null, previous: null, stale: false },
    lang: 'en-US',
    pageLabel: route => route,
    onNavigate: vi.fn(),
    onInspect: vi.fn(),
    onOpenImport: vi.fn(),
    onSettings: vi.fn(),
    onToggleTheme: vi.fn(),
    themeLabel: 'Theme',
    ...overrides,
  };
  const html = renderToStaticMarkup(<CommandPalette {...props} />);
  return { html, props, rootProps: command.rootProps };
}

it('shows one calculated-skill command per skill, without duplicating identical groups', () => {
  const session = { socketGroups: ['Spark', 'Spark', 'Fireball'].map(skill_id => ({ enabled: true, gems: [{ skill_id }] })) } as BuildSession;
  const { html } = render({ session });
  expect(html.match(/data-command="skill:/g)).toHaveLength(2);
  expect(html).toContain('1. Spark');
  expect(html).not.toContain('2. Spark');
  expect(html).toContain('3. Fireball');
});

it('prefers an enabled duplicate and selects its original group index', () => {
  const updateParams = vi.fn();
  const onOpenChange = vi.fn();
  const session = { socketGroups: [false, true].map(enabled => ({ enabled, gems: [{ skill_id: 'Spark' }] })), updateParams } as unknown as BuildSession;
  const { html, rootProps } = render({ session, onOpenChange });
  expect(html.match(/data-command="skill:/g)).toHaveLength(1);
  expect(html).toContain('2. Spark');
  expect(html).not.toContain('1. Spark');
  rootProps.onAction?.('skill:1');
  expect(onOpenChange).toHaveBeenCalledWith(false);
  expect(updateParams).toHaveBeenCalledWith({ main_socket_group: 1 });
});

it('renders Command ARIA roles, dispatches action commands, and closes on escape query change', () => {
  const onSettings = vi.fn();
  const onOpenChange = vi.fn();
  const { html, rootProps } = render({ onSettings, onOpenChange });

  expect(html).toContain('role="combobox"');
  expect(html).toContain('role="listbox"');
  expect(html).toContain('role="option"');
  expect(html).not.toContain('data-empty=""');
  expect(rootProps.filter).toBe(false);
  expect(rootProps.autoHighlight).toBe(true);
  expect(rootProps.loop).toBe(true);

  rootProps.onAction?.('action:settings');
  expect(onSettings).toHaveBeenCalledOnce();
  expect(onOpenChange).toHaveBeenCalledWith(false);

  const cancel = vi.fn();
  rootProps.onQueryChange?.('', { reason: 'escape-key', cancel });
  expect(cancel).toHaveBeenCalledOnce();
  expect(onOpenChange).toHaveBeenCalledTimes(2);
  expect(onOpenChange).toHaveBeenLastCalledWith(false);
});
