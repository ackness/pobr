import type { ComponentProps } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, expect, it, vi } from 'vitest';
import type { BuildSession } from '../../hooks/useBuildSession';
import { bindT, type Lang } from '../../lib/i18n';
import type { GemCatalogEntry, SkillMetricsEntry } from '../../api/types';
import type { SkillMetricsSnapshot } from '../../app/pages/skills/useSkillMetrics';
import { SkillsPanel, SkillSets } from './SkillsPanel';
import { NamedSets } from '../shared/NamedSets';

const harness = vi.hoisted(() => ({ buttons: [] as ComponentProps<'button'>[],
  inputs: [] as ComponentProps<'input'>[], selects: [] as { ariaLabel: string; value: string; options: { value: string; label: string }[]; onChange: (value: string) => void }[],
  metrics: null as SkillMetricsSnapshot | null, localized: {} as Record<string, string>, confirm: vi.fn(), valid: true,
  pickers: [] as { placeholder: string; disabled: boolean; supportCompare?: { canCompare: boolean; unavailableReason?: string } }[] }));
const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness();
});
vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../shared/controls', () => ({
  AppButton: (props: ComponentProps<'button'>) => { harness.buttons.push(props); return <button {...props} />; },
  AppInput: (props: ComponentProps<'input'>) => { harness.inputs.push(props); return <input {...props} />; },
  AppTooltip: ({ children }: ComponentProps<'span'>) => children,
  AppSelectControl: (props: ComponentProps<'select'>) => <select {...props} />,
}));
vi.mock('../shared/AppDialogs', () => ({ useAppDialogs: () => ({ confirm: harness.confirm }) }));
vi.mock('../shared/useSessionAction', () => ({ useSessionAction: () => () => () => harness.valid }));
vi.mock('../shared/AppSelect', () => ({ AppSelect: (props: typeof harness.selects[number]) => { harness.selects.push(props); return null; } }));
vi.mock('../shared/WeaponSetControl', () => ({ WeaponSetControl: () => null }));
vi.mock('../shared/NoteEditor', () => ({ NoteEditor: () => null }));
vi.mock('./GemNameCopy', () => ({ GemNameCopy: () => null }));
vi.mock('./GemOptimizer', () => ({ GemOptimizer: () => <div className="gem-optimizer">Recommendations</div> }));
vi.mock('./MinionSelection', () => ({ MinionSelection: () => null }));
vi.mock('./GemPicker', () => ({ GemPicker: (props: typeof harness.pickers[number]) => { harness.pickers.push(props); return <input placeholder={props.placeholder} disabled={props.disabled} />; } }));
vi.mock('../../app/pages/skills/useSkillMetrics', () => ({ useSkillMetrics: () => harness.metrics }));
vi.mock('../../hooks/useLocalizedLines', async original => ({
  ...await original<typeof import('../../hooks/useLocalizedLines')>(),
  useLocalizedLines: (lines: string[]) => lines.map(line => harness.localized[line] ?? line),
  useLocalizedNames: (entries: { name: string }[]) => entries.map(({ name }) => harness.localized[name] ?? name),
}));

const fire: GemCatalogEntry = { skill_id: 'Fireball', name: 'Fireball', name_zh_cn: '火球', name_zh_tw: '火球',
  colour: 'int', is_support: false, is_lineage: false, is_unique_only: false, active_effect_ids: ['Fireball'], tags: [] };
const support: GemCatalogEntry = { ...fire, skill_id: 'Support', name: 'Support', active_effect_ids: [], is_support: true };
const catalog = new Map([[fire.skill_id, fire], [support.skill_id, support]]);
function session() {
  return { socketGroups: [{ enabled: true, gems: [{ skill_id: 'Fireball', level: 20, quality: 20 }, { skill_id: 'Support', level: 1, quality: 0 }] }],
    character: { level: 80 }, calcParams: { main_socket_group: 0 }, socketGroupRevision: 1, stateVersion: 1,
    annotations: {}, items: [], library: { skillSets: [{ id: 'template', name: 'Caster', groups: [] }] },
    classNames: { classes: {}, ascendancies: {} }, setSocketGroups: vi.fn(), applySkillSet: vi.fn(),
  } as unknown as BuildSession;
}
function render(current: BuildSession, templates = false, lang: Lang = 'en-US') {
  hooks.beginRender(); harness.buttons = []; harness.inputs = []; harness.pickers = []; harness.selects = [];
  return renderToStaticMarkup(templates ? <SkillSets session={current} lang="en-US" catalog={catalog} /> : <SkillsPanel session={current} lang={lang} active />);
}
beforeEach(() => { hooks.reset(); harness.metrics = null; harness.localized = {}; harness.valid = true; harness.confirm.mockReset().mockResolvedValue(false); });

it('lists every replaced group and gems, cancelling or approving the template without bypassing stale-state guards', async () => {
  const current = session();
  render(current, true);
  const apply = () => harness.buttons.find(button => button.children === 'Apply (replace current skill groups)')!.onClick!({} as never);
  await apply();
  expect(harness.confirm).toHaveBeenCalledWith(expect.stringContaining('1. Fireball (Fireball · Support)'));
  expect(current.applySkillSet).not.toHaveBeenCalled();
  harness.confirm.mockResolvedValueOnce(true);
  await apply();
  expect(current.applySkillSet).toHaveBeenCalledWith('template');
  vi.mocked(current.applySkillSet).mockClear();
  harness.confirm.mockResolvedValueOnce(true);
  harness.valid = false;
  await apply();
  expect(current.applySkillSet).not.toHaveBeenCalled();
});

it('waits for localized skill names before showing imported groups and preserves access after a load error', () => {
  const current = session();
  hooks.slots = [[], [], false, false];
  const loading = render(current, false, 'zh-CN');
  expect(loading).toContain('role="status"');
  expect(loading).toContain('class="skill-groups" hidden=""');
  hooks.slots = [[fire, support], [], false, false];
  const ready = render(current, false, 'zh-CN');
  expect(ready).not.toContain('class="skill-groups" hidden');
  expect(ready).toContain('火球');
  hooks.slots = [[], [], true, false];
  const failed = render(current, false, 'zh-CN');
  expect(failed).not.toContain('class="skill-groups" hidden');
  expect(failed).toContain('Fireball');
});

it('shows support level and quality as inapplicable and keeps count/corruption in gem options', () => {
  const current = session();
  hooks.slots = [[fire, support], [], false, false];
  const html = render(current);
  // The active gem has editable level/quality; the support does not.
  expect(harness.inputs.filter(input => input['aria-label'] === 'Level')).toHaveLength(1);
  expect(harness.inputs.filter(input => input['aria-label'] === 'Quality')).toHaveLength(1);
  expect(html).toContain('<span class="gem-number gem-level">Level<span aria-label="Not applicable">—</span></span>');
  expect(html).toContain('<span class="gem-number gem-quality">Quality<span aria-label="Not applicable">—</span></span>');
  const tt = bindT('en-US');
  expect(harness.buttons.some(button => button.className === 'skill-remove' && button['aria-label'] === tt('skills.removeGem'))).toBe(true);
  expect(harness.buttons.some(button => button.className?.includes('skill-main-toggle') && button['aria-label'] === tt('skills.setMain'))).toBe(true);
  expect(harness.buttons.some(button => button.className === 'skill-remove' && button['aria-label'] === tt('skills.removeGroup'))).toBe(true);
  expect(html).toContain('<details class="gem-advanced"><summary class="disclosure">Gem options</summary>');
  expect(html.indexOf('placeholder="Add a support gem…"')).toBeLessThan(html.indexOf('class="gem-optimizer"'));
  const count = harness.inputs.find(input => input['aria-label'] === 'Gem count')!;
  count.onChange!({ target: { value: '1.5' } } as never);
  expect(current.setSocketGroups).toHaveBeenLastCalledWith([{ ...current.socketGroups[0], gems: [{ ...current.socketGroups[0].gems[0], count: 1.5 }, current.socketGroups[0].gems[1]] }]);
  harness.inputs.find(input => input['aria-label'] === 'Corrupted')!.onChange!({ target: { checked: true } } as never);
  expect(vi.mocked(current.setSocketGroups).mock.calls.at(-1)![0][0].gems[0].corrupted).toBe(true);
  current.socketGroups = [{ ...current.socketGroups[0], gems: [{ ...current.socketGroups[0].gems[0], corrupted: true }, current.socketGroups[0].gems[1]] }];
  render(current);
  harness.inputs.find(input => input['aria-label'] === 'Corrupted')!.onChange!({ target: { checked: false } } as never);
  expect(vi.mocked(current.setSocketGroups).mock.calls.at(-1)![0][0].gems[0]).not.toHaveProperty('corrupted');
});

it('labels a nonempty unrecognised group and preserves the raw gem name', () => {
  const current = session();
  current.socketGroups[0].gems = [{ skill_id: '', name_spec: 'Imported Gem', level: 1, quality: 0 }];
  hooks.slots = [[fire, support], [], false, false];
  const html = render(current);
  expect(html).toContain('(Unrecognized active skill)');
  expect(html).toContain('The active gem in this group is unrecognized and is not calculated.');
  expect(html).toContain('Imported Gem');
});

for (const lang of ['en-US', 'zh-CN', 'zh-TW'] as const) {
  it(`retains and displays an imported unique-granted gem in ${lang}`, () => {
    const current = session();
    const spark: GemCatalogEntry = { ...fire, skill_id: 'UniqueEarthboundTriggeredSparkPlayer', name: 'Spark',
      name_zh_cn: '电球', name_zh_tw: '電球', active_effect_ids: ['UniqueEarthboundTriggeredSparkPlayer'],
      effect_forms: [{ skill_id: 'UniqueEarthboundTriggeredSparkPlayer', stat_sets: [] }],
      tags: ['InbuiltTrigger', 'Lightning', 'Spell', 'Triggered'] };
    current.socketGroups[0].gems = [{ skill_id: spark.skill_id, name_spec: 'Spark', level: 17, quality: 12 }];
    const original = structuredClone(current.socketGroups);
    hooks.slots = [[fire, support, spark], [], false, false];
    const html = render(current, false, lang);
    expect(html).toContain(lang === 'en-US' ? 'Spark' : lang === 'zh-CN' ? '电球' : '電球');
    expect(html).not.toContain(bindT(lang)('skills.unrecognisedActive'));
    expect(harness.inputs.find(input => input['aria-label'] === bindT(lang)('skills.level'))?.value).toBe(17);
    expect(current.socketGroups).toEqual(original);
    expect(current.setSocketGroups).not.toHaveBeenCalled();
  });
}

it('localises the default skill-set title as well as the configuration-set title', () => {
  const current = session();
  const html = renderToStaticMarkup(<NamedSets session={current} lang="zh-CN" kind="skill" />);
  expect(html).toContain('技能配置');
  expect(html).toContain('默认');
  expect(html).not.toContain('Default');
});


it('uses the localized rare base for a source badge and preserves the generated title', () => {
  const current = session();
  current.socketGroups[0].source = 'Item:7:Brood Chant, Shrine Sceptre';
  current.items = [{ slot: 'weapon1', text: 'Rarity: RARE\nBrood Chant\nShrine Sceptre' }];
  harness.localized['Shrine Sceptre'] = '神殿权杖';
  hooks.slots = [[fire, support], [], false, false];
  const html = render(current, false, 'zh-CN');
  expect(html).toContain('装备附赠 · 神殿权杖');
  expect(html).toContain('title="Brood Chant, Shrine Sceptre"');
  expect(html).not.toContain('Brood Chant（未翻译）');
  expect(current.socketGroups[0].source).toBe('Item:7:Brood Chant, Shrine Sceptre');
});

it.each([
  ['Default Attack', '默认攻击'], ['Thorns', '荆棘'], ['Explode', '爆炸'],
])('localizes the %s exporter badge', (source, expected) => {
  const current = session();
  current.socketGroups[0].source = source;
  hooks.slots = [[fire, support], [], false, false];
  const html = render(current, false, 'zh-CN');
  expect(html).toContain(expected);
  expect(html).not.toContain(source);
});

it('labels triggered skills and resolves unique item source names through the existing translation path', () => {
  const current = session();
  const trigger = { ...fire, skill_id: 'Trigger', name: 'Trigger', tags: ['Meta'], active_effect_ids: ['Trigger'] };
  current.socketGroups[0] = { ...current.socketGroups[0], main_active_skill: 2, source: 'Item:7:Known Unique, Sapphire Ring',
    gems: [{ skill_id: 'Trigger', level: 20, quality: 0 }, ...current.socketGroups[0].gems] };
  current.items = [{ slot: 'ring1', text: 'Rarity: UNIQUE\nKnown Unique\nSapphire Ring' }];
  harness.localized['Known Unique'] = '语言包中的传奇名';
  hooks.slots = [[fire, support, trigger], [], false, false];
  const html = render(current);
  expect(html).toContain('Triggered by Trigger');
  expect(html).toContain('from item · 语言包中的传奇名');
});

it.each([
  ['en-US', 'Triggered by Cast when Stunned', 'DPS is shown as 0. Average hit is still calculated.'],
  ['zh-CN', '由 晕眩时施放 触发', 'DPS 显示为 0。平均击中伤害仍会计算。'],
  ['zh-TW', '由 暈眩時施放 觸發', 'DPS 顯示為 0。仍會計算平均擊中傷害。'],
] as const)('keeps zero damage and explains the meta trigger in the skill list and detail in %s', (lang, name, note) => {
  const current = session();
  const meta = { ...fire, skill_id: 'MetaCastWhenStunnedPlayer', name: 'Cast when Stunned',
    name_zh_cn: '晕眩时施放', name_zh_tw: '暈眩時施放', active_effect_ids: ['MetaCastWhenStunnedPlayer'], tags: ['Meta'] };
  current.socketGroups[0] = { enabled: true, main_active_skill: 2, gems: [
    { skill_id: meta.skill_id, level: 20, quality: 0 }, { skill_id: fire.skill_id, level: 20, quality: 0 },
  ] };
  harness.metrics = { revision: current.socketGroupRevision, skills: [{
    group_index: 0, active_skill_index: 2, skill_id: fire.skill_id, status: 'calculated', error: null, unsupported_modifiers: [],
    metrics: { combined_dps: 0, hit_dps: 0, dot_dps: 0, average_hit: 123, action_rate: 0, mana_cost: 0, life_cost: 0, cooldown: 0 },
    unmodelled_meta_trigger: { meta_gem_id: meta.skill_id, host_skill_id: fire.skill_id },
  }] };
  hooks.slots = [[fire, support, meta], [], false, false];
  const html = render(current, false, lang);
  const list = html.match(/class="skill-group is-main[^]*?class="skill-detail"/)![0];
  expect(list).toContain('data-kind="damage">0<span class="sr-only"> DPS</span>');
  expect(list).toContain(name);
  expect(list).toContain(note);
  const detail = html.slice(html.indexOf('class="skill-detail"'));
  expect(detail).toContain(name);
  expect(detail).toContain(note);
  expect(detail).toContain('<strong>0</strong>');
});

it('keeps supported synthetic skills named even though they have no gem-catalog entry', () => {
  const current = session();
  current.socketGroups[0].gems = [{ skill_id: 'ThornsPlayer', level: 1, quality: 0 }];
  hooks.slots = [[fire, support], [], false, false];
  const html = render(current);
  expect(html).toContain('Thorns');
  expect(html).not.toContain('Unrecognized active skill');
});

it('shows a selected Thorns hit as an event with no DPS bar', () => {
  const current = session();
  current.socketGroups[0].gems = [{ skill_id: 'ThornsPlayer', level: 1, quality: 0 }];
  current.socketGroups[0].source = 'Thorns';
  harness.metrics = { revision: current.socketGroupRevision, skills: [{
    group_index: 0, active_skill_index: 1, skill_id: 'ThornsPlayer', status: 'event', error: null,
    unsupported_modifiers: [], metrics: null, event: { kind: 'thorns', average_hit: 7.5 },
  }] };
  hooks.slots = [[fire, support], [], false, false];
  const html = render(current, false, 'zh-CN');
  expect(html).toContain('data-kind="event"');
  expect(html).toContain('每次触发荆棘的平均伤害为 7.5');
  expect(html).not.toContain('data-kind="damage"');
});


for (const lang of ['en-US', 'zh-CN', 'zh-TW'] as const) {
  for (const state of ['disabledActive', 'missingActive', 'unrecognisedActive'] as const) {
    it(`distinguishes ${state} without a misleading replacement hint in ${lang}`, () => {
      const current = session();
      current.socketGroups[0].gems = state === 'disabledActive'
        ? [{ skill_id: 'Fireball', level: 20, quality: 0, enabled: false }]
        : state === 'missingActive' ? [{ skill_id: 'Support', level: 1, quality: 0 }]
        : [{ skill_id: '', name_spec: 'Imported Gem', level: 1, quality: 0 }];
      hooks.slots = [[fire, support], [], false, false];
      const html = render(current, false, lang);
      const tt = bindT(lang);
      expect(html).toContain(tt(`skills.${state}`));
      expect(html).toContain(tt(`skills.${state}Hint`));
      if (state !== 'unrecognisedActive') {
        expect(html).not.toContain(tt('skills.unrecognisedActiveHint'));
        expect(html).not.toContain(tt('skills.unrecognisedActive'));
      }
    });
  }
}


for (const lang of ['en-US', 'zh-CN', 'zh-TW'] as const) {
  it(`keeps minion and summoner figures, accessible explanations and shared bars inside groupViews in ${lang}`, () => {
    const current = session();
    const wolf = { ...fire, skill_id: 'WolfPack', name: 'Wolf Pack', tags: ['CreatesMinion'], active_effect_ids: ['WolfPack'] };
    const zombie = { ...wolf, skill_id: 'Zombie', name: 'Zombie', active_effect_ids: ['Zombie'] };
    const aura = { ...fire, skill_id: 'Aura', active_effect_ids: ['Aura'] };
    const unavailable = { ...fire, skill_id: 'Unavailable', active_effect_ids: ['Unavailable'] };
    const gems = [wolf, zombie, fire, aura, unavailable];
    current.socketGroups = gems.map(gem => ({ enabled: true, gems: [{ skill_id: gem.skill_id, level: 20, quality: 0 }] }));
    current.calc = { main_skill: { group_index: 0, active_skill_index: 1 }, main_minion_index: 7,
      minions: [{ index: 7, dps: 5307.37 }],
    } as unknown as BuildSession['calc'];
    const skills: SkillMetricsEntry[] = gems.map((gem, index) => ({
      group_index: index, active_skill_index: 1, skill_id: gem.skill_id,
      status: index === 4 ? 'unavailable' : 'calculated', error: null, unsupported_modifiers: [],
      metrics: index === 4 ? null : { combined_dps: index === 2 ? 1000 : 0, hit_dps: 0, dot_dps: 0,
        average_hit: 0, action_rate: 0, mana_cost: 0, life_cost: 0, cooldown: 0 },
    }));
    harness.metrics = { revision: current.socketGroupRevision, skills };
    hooks.slots = [gems, [], false, false];
    const html = render(current, false, lang);
    const tt = bindT(lang);
    expect(html).toContain(`data-kind="minion" title="${tt('skills.minionDps')}">5,307<span class="sr-only"> ${tt('skills.minionDps')}</span>`);
    expect(html).toContain(`data-kind="summoner" title="${tt('skills.summonerPending')}"><span class="sr-only">${tt('skills.summonerPending')}</span>`);
    expect(html).toContain('data-kind="damage">1,000<span class="sr-only"> DPS</span>');
    expect(html).toContain('data-kind="none"><span class="sr-only">');
    expect(html).toContain('data-kind="unavailable"></span>');
    const widths = [...html.matchAll(/class="skill-dps-bar" aria-hidden="true"><span style="width:([^"%]+)%/g)].map(match => Number(match[1]));
    expect(widths).toHaveLength(2);
    expect(widths[0]).toBe(100);
    expect(widths[1]).toBeCloseTo(1000 / 5307.37 * 100);
    expect(html).toContain(`<div class="skill-detail-dps"><span>${tt('skills.minionDps')}</span><strong>5,307</strong></div>`);

    harness.buttons.filter(button => button.className?.split(' ').includes('skill-group-title'))[1].onClick!({} as never);
    expect(render(current, false, lang)).toContain(`<p class="skill-detail-dps">${tt('skills.summonerPending')}</p>`);
    harness.buttons.filter(button => button.className?.split(' ').includes('skill-group-title'))[2].onClick!({} as never);
    expect(render(current, false, lang)).toContain(`<div class="skill-detail-dps"><span>${tt('sidebar.combinedDps')}</span><strong>1,000</strong></div>`);
  });
}

it.each([
  ['en-US', 'Set 1 / 3', 'Switch to Set 1 / 3 to compare'],
  ['zh-CN', '武器组 1 / 3', '切换到 武器组 1 / 3 后可比较'],
  ['zh-TW', '武器組 1 / 3', '切換到 武器組 1 / 3 後可比較'],
] as const)('formats weapon_set_mask badges, select options, and inactive compare hints without literal null in %s', (lang, badge, reason) => {
  const current = session();
  current.activeWeaponSet = 2;
  current.socketGroups[0] = {
    ...current.socketGroups[0],
    weapon_set: null,
    weapon_set_mask: [true, false, true],
  };
  hooks.slots = [[fire, support], [], false, false];
  const html = render(current, false, lang);
  expect(html).toContain(`<span class="ui-badge">${badge}</span>`);
  expect(html).not.toContain('null');
  const supportPicker = harness.pickers.find(picker => picker.supportCompare);
  expect(supportPicker?.supportCompare?.canCompare).toBe(false);
  expect(supportPicker?.supportCompare?.unavailableReason).toBe(reason);
  expect(supportPicker?.supportCompare?.unavailableReason).not.toContain('null');

  const binding = harness.selects.find(select => select.ariaLabel === bindT(lang)('weapons.binding'))!;
  expect(binding.value).toBe('1,3');
  expect(binding.options.map(option => option.value)).toEqual(['0', '1', '2', '3', '1,2', '1,3', '2,3']);
  binding.onChange('2,3');
  expect(current.setSocketGroups).toHaveBeenLastCalledWith([
    expect.objectContaining({ weapon_set: null, weapon_set_mask: [false, true, true] }),
  ]);
});

it('resolves granted skill source labels from weaponSwap.third_items', () => {
  const current = session();
  current.socketGroups[0].source = 'Item:9:Storm Song, Gemini Bow';
  current.items = [];
  current.weaponSwap = {
    active: 1,
    alternate_items: [],
    third_items: [{ slot: 'weapon1', text: 'Rarity: RARE\nStorm Song\nGemini Bow' }],
    exclusive_nodes: [[], []],
    third_exclusive_nodes: [],
  };
  harness.localized['Gemini Bow'] = '双生弓';
  hooks.slots = [[fire, support], [], false, false];
  const html = render(current, false, 'zh-CN');
  expect(html).toContain('装备附赠 · 双生弓');
  expect(html).not.toContain('Storm Song（未翻译）');
});
