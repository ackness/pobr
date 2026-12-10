import { renderToStaticMarkup } from 'react-dom/server';
import type { ComponentProps } from 'react';
import { beforeEach, expect, test, vi } from 'vitest';
import { ComparisonBaseline } from './ComparisonBaseline';
import type { BuildSession } from '../hooks/useBuildSession';
import { createWorkspace, defaultStarterSession, recordWorkspaceBaseline } from '../lib/buildWorkspace';

const ui = vi.hoisted(() => ({ buttons: [] as ComponentProps<'button'>[] }));
vi.mock('../components/ui/button', () => ({ Button: (props: ComponentProps<'button'>) => { ui.buttons.push(props); return <button {...props} />; } }));
beforeEach(() => { ui.buttons = []; });

test('renders only after a baseline is recorded and handles compare, update, and busy state', () => {
  const workspace = createWorkspace(defaultStarterSession('Ranger'));
  const saveComparisonBaseline = vi.fn(), startBaselineComparison = vi.fn(), onNavigate = vi.fn();
  const session = { workspace, saveComparisonBaseline, startBaselineComparison, busy: false } as unknown as BuildSession;
  expect(renderToStaticMarkup(<ComparisonBaseline session={session} lang="zh-CN" onNavigate={onNavigate} />)).toBe('');
  session.workspace = recordWorkspaceBaseline(workspace, 1000);
  ui.buttons = [];
  const html = renderToStaticMarkup(<ComparisonBaseline session={session} lang="zh-CN" onNavigate={onNavigate} />);
  expect(html).toMatch(/基线：[0-9]{2}:[0-9]{2} 记下/);
  ui.buttons.find(button => button.children === '与基线对比')!.onClick!({} as never);
  expect(startBaselineComparison).toHaveBeenCalledOnce();
  expect(onNavigate).toHaveBeenCalledWith('compare');
  ui.buttons.find(button => button.children === '更新基线')!.onClick!({} as never);
  expect(saveComparisonBaseline).toHaveBeenCalledOnce();
});

test('updating baseline is disabled while calculation or loading is busy', () => {
  const workspace = recordWorkspaceBaseline(createWorkspace(defaultStarterSession('Ranger')), 1000);
  const session = { workspace, busy: true } as unknown as BuildSession;
  renderToStaticMarkup(<ComparisonBaseline session={session} lang="en-US" onNavigate={() => {}} />);
  expect(ui.buttons.find(button => button.children === 'Update baseline')!.disabled).toBe(true);
});
