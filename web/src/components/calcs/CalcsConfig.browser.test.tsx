import { useState } from 'react';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import { getBackend } from '../../api/backend';
import { createMockBackend } from '../../api/mockBackend';
import type { Breakdown, CalculateBuildRequest, ConfigInputValue, ConfigOption } from '../../api/types';
import { useBuildSession } from '../../hooks/useBuildSession';
import type { Lang } from '../../lib/i18n';
import { ConfigPanel } from '../config/ConfigPanel';
import { AppButton } from '../shared/controls';
import { UiProvider } from '../shared/UiContext';
import { TooltipProvider } from '../ui/tooltip';
import { CalcsPanel } from './CalcsPanel';

type Probe = {
  requests: CalculateBuildRequest[];
  metrics: number;
  attribution: number;
  holdNextDetail: boolean;
  release: () => void;
  inputs: Record<string, ConfigInputValue>;
  edit: (key: string, value: ConfigInputValue | null) => void;
  focus: (id: string) => void;
  language: (lang: Lang) => void;
  busy: boolean;
};

const probe: Probe = {
  requests: [],
  metrics: 0,
  attribution: 0,
  holdNextDetail: false,
  release: () => {},
  inputs: {},
  edit: () => {},
  focus: () => {},
  language: () => {},
  busy: false,
};

const detailRequests = () => probe.requests.filter(request => request.breakdowns?.length);
const idle = () => expect.poll(() => probe.busy).toBe(false);

function Harness() {
  const [view, setView] = useState<'calcs' | 'config'>('calcs');
  const [lang, setLang] = useState<Lang>('en-US');
  const [focus, setFocus] = useState<{ id: string } | null>(null);
  const session = useBuildSession(view === 'config');
  probe.edit = session.setConfigInput;
  probe.inputs = session.calcParams.config_inputs;
  probe.focus = id => { setView('calcs'); setFocus({ id }); };
  probe.language = setLang;
  probe.busy = session.busy;

  return <UiProvider lang={lang}>
    <TooltipProvider>
      <div className="shell-root dark" style={{ minHeight: '100dvh', height: 'auto', overflow: 'visible' }}>
        <main className="shell-main" data-display-mode="grouped">
          <nav aria-label="Test harness" style={{ display: 'flex', flexWrap: 'wrap', gap: '1rem', marginBottom: '1rem' }}>
            <AppButton onClick={() => setView('calcs')}>Open calcs</AppButton>
            <AppButton onClick={() => setView('config')}>Open config</AppButton>
            <AppButton disabled={session.busy || !!session.bootMessage} onClick={() => void session.importCode('fixture')}>
              Import baseline
            </AppButton>
          </nav>
          {view === 'calcs'
            ? <CalcsPanel session={session} lang={lang} focus={focus} onFocusConsumed={() => setFocus(null)} />
            : <ConfigPanel session={session} lang={lang} />}
        </main>
      </div>
    </TooltipProvider>
  </UiProvider>;
}

describe('CalcsPanel and ConfigPanel browser workflows', () => {
  beforeAll(async () => {
    const backend = await getBackend();
    const calculate = createMockBackend().calculateBuild;
    const decode = backend.decodeBuild;
    const metrics = backend.skillMetrics;
    const attribution = backend.attribution;

    backend.decodeBuild = async code => ({
      ...await decode(code),
      config_inputs: { TestNumber: 0, TestSaved: false, rawText: '0', rawZero: 0, rawFalse: false },
    });
    backend.loadConfigOptions = async () => [
      { var: 'TestNumber', label: 'Test number', input_type: 'count', section: 'General', default: { state_number: 5 }, tooltip: 'Numeric values commit on blur.' },
      { var: 'TestSaved', label: 'Saved inapplicable', input_type: 'check', section: 'General', visibility: { if_skill: ['Absent'] } },
      { var: 'TestUnknown', label: 'Unknown applicability', input_type: 'count', section: 'General', visibility: { if_stat: ['Unknown'] } },
      { var: 'TestHidden', label: 'Unsaved inapplicable', input_type: 'check', section: 'General', visibility: { if_skill: ['Absent'] } },
      { var: 'TestList', label: 'Test choice', input_type: 'list', section: 'General', default: { index: 1 }, list_options: [{ value: 'default', label: 'Default' }, { value: 'alternate', label: 'Alternate' }] },
      { var: 'conditionEnemyShocked', label: 'Is the enemy Shocked?', input_type: 'check', section: 'For Effective DPS' },
    ] as ConfigOption[];
    backend.calculateBuild = async request => {
      probe.requests.push(structuredClone(request));
      const result = structuredClone(await calculate(request));
      const life = Number(request.config_inputs?.probeLife ?? 1234);
      const detail = (value: number): Breakdown => ({
        base_total: value,
        inc_total: 0,
        more_total: 1,
        mods: [],
        kind: 'steps',
        formula: { steps: [{ op: 'base', operand: value, result: value }], value },
      });
      result.stats = result.stats.map(row => row.id === 'Life' ? { ...row, value: life } : row);
      if (request.breakdowns?.includes('Life') && request.breakdown_actor?.kind !== 'minion') {
        result.breakdowns.Life = detail(life);
      }
      result.minions = [{
        index: 0,
        minion_id: 'test-minion',
        name: 'Test minion',
        summoned_by: 'fixture',
        skill_id: 'test',
        level: 20,
        dps: 300,
        life: 9876,
        armour: 0,
        energy_shield: 0,
        evasion: 0,
        stats: { Life: 9876, FireResistMax: 75 },
        breakdown_descriptors: { Life: 'steps', FireResistMax: 'none' },
        breakdowns: request.breakdown_actor?.kind === 'minion' && request.breakdowns?.includes('Life')
          ? { Life: { ...detail(9876), actor: { kind: 'minion', index: 0 } } }
          : {},
      }];
      result.main_minion_index = undefined;
      result.full_dps = {
        dps: 300,
        dot_dps: 0,
        skills: [{ group_index: 0, active_skill_index: 1, skill_id: 'Fireball', count: 1, hit_dps: 300, dot_dps: 0, dps: 300, unsupported_modifiers: [], error: null }],
      };
      if (request.config_context) {
        result.config_context = { main_skill: 'Fireball', skill_types: [], predicates: { if_skill: { Absent: false } } };
      }
      if (probe.holdNextDetail && request.breakdowns?.length) {
        probe.holdNextDetail = false;
        await new Promise<void>(resolve => { probe.release = resolve; });
      }
      return result;
    };
    backend.skillMetrics = async request => { probe.metrics++; return metrics(request); };
    backend.attribution = async request => { probe.attribution++; return attribution(request); };
  });

  beforeEach(async () => {
    probe.requests = [];
    probe.metrics = 0;
    probe.attribution = 0;
    probe.holdNextDetail = false;
    probe.release = () => {};
    probe.inputs = {};
    probe.busy = false;
    await page.viewport(1280, 900);
    await render(<Harness />);
    const importBtn = page.getByRole('button', { name: 'Import baseline', exact: true });
    await expect.element(importBtn).toBeEnabled();
    await importBtn.click();
    await idle();
    await expect.element(page.getByRole('button', { name: /^Life\b/ }).first()).toBeVisible();
  });

  it('details load one actor and field, preserve search-independent selection and cache a repeat', async () => {
    expect(probe.requests.every(request => (request.breakdowns?.length ?? 0) <= 1)).toBe(true);
    expect(probe.metrics).toBe(0);

    await page.elementLocator(document.querySelector('#breakdown-Life')!).click();
    await expect.poll(() => document.querySelector('#calcs-detail .formula-final')?.textContent).toContain('1,234');
    const playerRequests = detailRequests();
    expect(playerRequests.at(-1)).toMatchObject({ breakdowns: ['Life'], breakdown_actor: { kind: 'player' } });

    const commonCount = document.querySelectorAll('.calcs-metric-row').length;
    await page.getByRole('button', { name: 'All metrics', exact: true }).click();
    await expect.poll(() => document.querySelectorAll('.calcs-metric-row').length).toBeGreaterThan(commonCount);
    await page.getByRole('button', { name: 'Common', exact: true }).click();

    const search = page.getByRole('searchbox');
    await search.fill('FireResistMax');
    await expect.poll(() => !!document.querySelector('#breakdown-FireResistMax')).toBe(true);
    await search.fill('nonesuch');
    await expect.poll(() => document.querySelector('#calcs-detail-heading')?.textContent).toBe('Life');

    probe.focus('Minion:0:Life');
    await expect.element(search).toHaveValue('');
    await expect.poll(() => document.querySelector('#calcs-detail .formula-final')?.textContent).toContain('9,876');
    expect(detailRequests().at(-1)).toMatchObject({ breakdowns: ['Life'], breakdown_actor: { kind: 'minion', index: 0 } });

    probe.focus('Life');
    await expect.poll(() => document.querySelector('#calcs-detail .formula-final')?.textContent).toContain('1,234');
    expect(detailRequests()).toHaveLength(playerRequests.length + 1);

    probe.focus('Minion:0:FireResistMax');
    await expect.poll(() => !!document.querySelector('#calcs-detail [role="status"]')).toBe(true);
    expect(detailRequests()).toHaveLength(playerRequests.length + 1);
  });

  it('late details cannot replace a newer calculation', async () => {
    await page.elementLocator(document.querySelector('#breakdown-Life')!).click();
    await expect.poll(() => document.querySelector('#calcs-detail .formula-final')?.textContent).toContain('1,234');
    const before = detailRequests().length;

    probe.holdNextDetail = true;
    probe.edit('probeLife', 1235);
    await expect.poll(() => detailRequests().length).toBe(before + 1);

    probe.edit('probeLife', 7777);
    await idle();
    await expect.poll(() => document.querySelector('#calcs-detail .formula-final')?.textContent).toContain('7,777');

    probe.release();
    await new Promise(resolve => setTimeout(resolve, 20));
    await expect.poll(() => document.querySelector('#calcs-detail .formula-final')?.textContent).toContain('7,777');
  });

  it('overview, Full DPS and attribution remain separate and attribution is requested explicitly', async () => {
    await page.getByRole('tab', { name: 'Skill metrics', exact: true }).click();
    await expect.poll(() => !!document.querySelector('.skill-metrics-table')).toBe(true);
    expect(probe.metrics).toBe(1);
    expect(document.querySelectorAll('.full-dps-table')).toHaveLength(0);

    await page.getByRole('tab', { name: 'Full DPS', exact: true }).click();
    await expect.poll(() => !!document.querySelector('.full-dps-table')).toBe(true);
    expect(document.querySelectorAll('.skill-metrics-table')).toHaveLength(0);
    expect(document.querySelector('.full-dps-view')?.textContent).toContain('as if active together');
    expect(document.querySelector('.full-dps-view')?.textContent).toContain('Combined DPS is for the calculated skill.');

    await page.getByRole('tab', { name: 'Removal impact', exact: true }).click();
    expect(probe.attribution).toBe(0);
    await page.getByRole('button', { name: 'Calculate removal impact', exact: true }).click();
    await expect.poll(() => !!document.querySelector('.attribution-table')).toBe(true);
    expect(probe.attribution).toBe(1);
  });

  it('config preserves unknown and saved-inapplicable values, commits numeric drafts and resets to imported zero', async () => {
    await page.getByRole('button', { name: 'Open config', exact: true }).click();
    await idle();
    await expect.element(page.getByLabelText('Unknown applicability', { exact: true })).toBeVisible();
    await expect.element(page.getByLabelText('Unsaved inapplicable', { exact: true })).not.toBeInTheDocument();

    const saved = document.querySelector('.config-item[data-config-var="TestSaved"]')!;
    expect(saved.textContent).toContain('Saved value kept visible');
    await expect.element(page.elementLocator(saved).getByRole('checkbox')).not.toBeChecked();

    const number = page.getByLabelText('Test number', { exact: true });
    await number.fill('8.5');
    expect(probe.inputs.TestNumber).toBe(0);
    await userEvent.keyboard('{Enter}');
    await idle();
    expect(probe.inputs.TestNumber).toBe(8.5);

    await page.getByRole('button', { name: 'Restore imported/default value: Test number', exact: true }).click();
    await idle();
    await expect.element(number).toHaveValue(0);
    expect(probe.inputs.TestNumber).toBe(0);

    await page.getByLabelText('Test choice', { exact: true }).click();
    await page.getByRole('option', { name: 'Alternate', exact: true }).click();
    await idle();
    expect(probe.inputs.TestList).toBe('alternate');

    await page.getByRole('radio', { name: 'All', exact: true }).click();
    await expect.element(page.getByLabelText('Unsaved inapplicable', { exact: true })).toBeVisible();
    expect(probe.requests.at(-1)).toMatchObject({ config_context: true, breakdowns: [] });

    await page.getByRole('button', { name: 'Open calcs', exact: true }).click();
    probe.edit('probeLife', 999);
    await idle();
    expect(probe.requests.at(-1)?.config_context).toBeUndefined();
  });

  it('typed raw values remain distinct and party blocks are localized', async () => {
    await page.getByRole('button', { name: 'Open config', exact: true }).click();
    await idle();
    await page.getByRole('tab', { name: 'Advanced values', exact: true }).click();

    await expect.element(page.getByLabelText('Value type: rawText', { exact: true })).toHaveTextContent('Text');
    await expect.element(page.getByLabelText('Value type: rawZero', { exact: true })).toHaveTextContent('Number');
    await expect.element(page.getByLabelText('Value type: rawFalse', { exact: true })).toHaveTextContent('Boolean');

    const rawText = page.getByLabelText('rawText', { exact: true });
    await rawText.fill('20');
    await userEvent.keyboard('{Enter}');
    await idle();
    expect(probe.inputs.rawText).toBe('20');

    await page.getByLabelText('Value type: rawText', { exact: true }).click();
    await page.getByRole('option', { name: 'Unset', exact: true }).click();
    await idle();
    expect(probe.inputs.rawText).toBeUndefined();

    await page.getByRole('button', { name: 'Restore imported/default value: rawText', exact: true }).click();
    await idle();
    expect(probe.inputs.rawText).toBe('0');

    await page.getByRole('tab', { name: 'Party', exact: true }).click();
    await page.getByRole('button', { name: 'Add member', exact: true }).click();
    await idle();
    await expect.poll(() => document.querySelector('.party-editor')?.textContent).toContain('Enemy modifiers');
    probe.language('zh-TW');
    await expect.poll(() => document.querySelector('.party-editor')?.textContent).toContain('敵人詞綴');
    expect(document.querySelector('.party-editor')?.textContent).not.toContain('EnemyMods');
  });

  it('mobile detail navigation and config groups stay within the viewport', async () => {
    await page.viewport(390, 844);
    const filters = document.querySelector('.calcs-filters')!.getBoundingClientRect();
    expect(filters.width).toBeGreaterThan(0);
    expect(filters.left).toBeGreaterThanOrEqual(0);
    expect(filters.right).toBeLessThanOrEqual(window.innerWidth + 1);
    await expect.element(page.elementLocator(document.querySelector('#calcs-detail')!)).not.toBeVisible();

    await page.elementLocator(document.querySelector('#breakdown-Life')!).click();
    await expect.element(page.getByRole('button', { name: 'Back to metrics', exact: true })).toBeVisible();
    await expect.element(page.elementLocator(document.querySelector('.calcs-metric-browser')!)).not.toBeVisible();

    const tabs = page.getByRole('tablist').element().getBoundingClientRect();
    const panel = page.getByRole('tabpanel').element().getBoundingClientRect();
    expect(tabs.y + tabs.height).toBeLessThanOrEqual(panel.y + 1);
    expect(document.documentElement.scrollWidth <= window.innerWidth + 1).toBe(true);

    await page.getByRole('button', { name: 'Open config', exact: true }).click();
    await idle();
    await expect.element(page.getByLabelText('Test number', { exact: true })).toBeVisible();
    expect(document.documentElement.scrollWidth <= window.innerWidth + 1).toBe(true);
  });

  it('desktop metric details stay beside the browser and config quick access focuses form controls', async () => {
    await page.viewport(1600, 1000);
    await page.elementLocator(document.querySelector('#breakdown-Life')!).click();
    await expect.poll(() => document.querySelector('#calcs-detail .formula-final')?.textContent).toContain('1,234');
    const browser = document.querySelector('.calcs-metric-browser')!.getBoundingClientRect();
    const detail = document.querySelector('.calcs-detail-pane')!.getBoundingClientRect();
    expect(browser.x + browser.width).toBeLessThan(detail.x);

    await page.getByRole('button', { name: 'Open config', exact: true }).click();
    await idle();
    await page.elementLocator(document.querySelector('.config-quick-disclosure > summary')!).click();
    await page.elementLocator(document.querySelector('.config-quick-entry button')!).click();
    await expect.element(page.elementLocator(document.querySelector('#config-conditionEnemyShocked')!)).toHaveFocus();
  });
});
