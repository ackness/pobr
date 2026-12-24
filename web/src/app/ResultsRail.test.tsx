import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import type { CalculateBuildResponse, SocketGroupInput } from '../api/types';
import type { BuildSession } from '../hooks/useBuildSession';
import { UiProvider } from '../components/shared/UiContext';
import { TooltipProvider } from '../components/ui/tooltip';
import { ResultsRail } from './ResultsRail';
import type { Route } from './routes';
import { statLabel } from './inspector/statId';

vi.mock('../hooks/useSkillName', () => ({ useSkillCatalog: () => new Map() }));

afterEach(() => vi.unstubAllGlobals());

function render(route: Route, {
  quantity = 1, withIgnite = 100, hasContent = true, dot = 0, lang = 'en-US', hit = 100, extra = {},
  groups = hasContent ? [{ enabled: true, gems: [] }] : [],
}: { quantity?: number; withIgnite?: number; hasContent?: boolean; dot?: number; lang?: 'en-US' | 'zh-CN' | 'zh-TW'; hit?: number;
  extra?: Partial<CalculateBuildResponse>; groups?: SocketGroupInput[] } = {}) {
  const calc = { stats: Object.entries({ CritMultiplier: 7.36, QuantityMultiplier: quantity, TotalDPS: hit,
    CombinedDPS: 100, TotalDotDPS: dot, TotalDot: 17, Life: 1000, EnergyShield: 500, TotalEHP: 5000, FireResist: 75, ColdResist: 60, LightningResist: 75, ChaosResist: -20, Spirit: 100, SpiritUnreserved: 100, WithIgniteDPS: withIgnite, WithBleedDPS: 100, WithPoisonDPS: 100, CombinedAvgToMonsterLife: 10 }).map(([id, value]) => ({ id, value })),
    main_skill: { skill_id: 'Fireball', hit_damage: [], combined_dps: 100, hit_dps: hit, dot_dps: 0 },
    item_errors: [], unsupported_modifiers: [], minions: [], breakdowns: {}, breakdown_descriptors: { TotalDotDPS: 'steps' }, ...extra,
  } as unknown as CalculateBuildResponse;
  const session = { calcParams: { main_socket_group: 0 }, socketGroups: groups, hasBuildContent: hasContent, calcMs: 77, dataVersion: '0.5.5.5' } as unknown as BuildSession;
  return renderToStaticMarkup(<UiProvider lang={lang}><TooltipProvider><ResultsRail route={route} session={session}
    view={{ calc, previous: null, stale: false }} lang={lang} onStatClick={() => {}} onNavigate={() => {}} onOpenImport={() => {}} pinned={[]} onTogglePin={() => {}} /></TooltipProvider></UiProvider>);
}

it.each([
  ['en-US', 'At 50% moving'], ['zh-CN', '移动时间占 50%'], ['zh-TW', '移動時間佔 50%'],
] as const)('shows Mountain’s Wake settings beside a missing rate in %s', (lang, note) => {
  const skill_id = 'TriggeredMountainsWakePlayer';
  const main_skill = { group_index: 0, active_skill_index: 1, skill_id, hit_damage: [], hit_dps: 0, dot_dps: 0, combined_dps: 0 };
  const unsupported_modifiers = [`${skill_id}: missing frequency of Crushing Pressure spent while moving, set moving time (%) or triggers per second in Configuration`];
  expect(render('skills', { lang, hit: 0, extra: { main_skill, unsupported_modifiers } })).toContain(note);
  expect(render('skills', { lang, hit: 0, extra: { main_skill } })).not.toContain(note);
});

it('explains energy-trigger mapping beside the enemy tier only for a confirmed trigger', () => {
  const energy_trigger = { maximum_energy: 100, source: 'SparkPlayer', at_own_rate: false, missing_source: null } as NonNullable<CalculateBuildResponse['energy_trigger']>;
  const html = render('config', { quantity: 1, withIgnite: 100, lang: 'en-US', extra: { energy_trigger, main_skill: { group_index: 0, active_skill_index: 2, skill_id: 'CometPlayer', hit_damage: [], hit_dps: 10, dot_dps: 0, combined_dps: 10 } }, groups: [{ enabled: true, gems: [{ skill_id: 'MetaCastOnCritPlayer', level: 16, quality: 0 }, { skill_id: 'CometPlayer', level: 16, quality: 0 }] }, { enabled: true, gems: [{ skill_id: 'SparkPlayer', level: 16, quality: 0 }] }] });
  expect(html).toContain('Mapping is calculated against one normal monster (power 1); clearing packs fills energy faster');
  expect(render('config')).not.toContain('clearing packs');
});

it.each([
  ['en-US', 'Trigger rate is 0 (average hit is still calculated). Set Dodge rolls per second in Configuration to calculate Energy triggers.'],
  ['zh-CN', '触发频率为 0（平均击中伤害仍会计算）。请在配置设置每秒闪避翻滚次数，以计算能量触发。'],
  ['zh-TW', '觸發頻率為 0（仍會計算平均擊中傷害）。請在「設定」頁設定每秒閃避翻滾次數，以計算能量觸發。'],
] as const)('surfaces the missing energy source hint when a meta trigger lacks an event source in %s', (lang, note) => {
  const energy_trigger = { maximum_energy: 100, source: null, at_own_rate: false, missing_source: 'EnergyNeedsDodgeRolls' } as NonNullable<CalculateBuildResponse['energy_trigger']>;
  const html = render('skills', { lang, extra: { energy_trigger } });
  expect(html).toContain(note);
  expect(html).not.toContain('clearing packs');
});

it.each([
  ['en-US', 'DPS is shown as 0. Average hit is still calculated.'],
  ['zh-CN', 'DPS 显示为 0。平均击中伤害仍会计算。'],
  ['zh-TW', 'DPS 顯示為 0。仍會計算平均擊中傷害。'],
] as const)('explains an unmodelled meta trigger beside the rail DPS in %s', (lang, note) => {
  const html = render('skills', { lang, hit: 0, extra: {
    main_skill: { group_index: 0, active_skill_index: 2, skill_id: 'CometPlayer', hit_damage: [], combined_dps: 0, hit_dps: 0, dot_dps: 0 },
    unmodelled_meta_trigger: { meta_gem_id: 'MetaCastOnDodgePlayer', host_skill_id: 'CometPlayer' },
  } });
  const hero = html.match(/<div class="rail-hero"[^]*?<\/small><\/div>/)![0];
  expect(hero).toContain('>0</strong>');
  expect(hero).toContain(note);
  expect(hero).not.toContain('MetaCastOnDodgePlayer');
  expect(render('skills', { lang })).not.toContain(note);
});

it.each([
  ['en-US', 'Hit DPS', 'Combined DPS'],
  ['zh-CN', '击中 DPS', '综合 DPS'],
  ['zh-TW', '擊中 DPS', '綜合 DPS'],
] as const)('shows one distinct Hit DPS detail and a Combined DPS headline in %s', (lang, hit, combined) => {
  const html = render('overview', { quantity: 1, withIgnite: 100, hasContent: true, dot: 0, lang, hit: 80 });
  expect(html.match(new RegExp(`class="rail-label">${hit}</span>`, 'g'))).toHaveLength(1);
  expect(html).toMatch(new RegExp(`data-stat="TotalDPS"><span class="rail-label">${hit}</span><span class="rail-value"[^>]*>80</span>`));
  expect(html).toContain(`<span class="rail-hero-label">${combined}</span>`);
});

it('hides the duplicate attention link on Overview and names destinations elsewhere', () => {
  expect(render('overview')).not.toContain('class="rail-health"');
  expect(render('skills')).toContain('View in Overview');
  expect(render('overview')).toContain('Skill values (Calculations)');
});

it('keeps result section folds at the compact sidebar heading level', () => {
  const html = render('overview');
  expect(html).toMatch(/<h3 class="rail-title"><button[^>]*data-disclosure-level="small"[^>]*aria-expanded="false"/);
  expect(html).not.toContain('data-disclosure-level="group"');
});

it('hides neutral quantity and duplicate ailment totals while preserving distinct values', () => {
  const html = render('overview');
  expect(html).not.toContain('Quantity Multiplier');
  expect(html).not.toContain('DPS including Ignite');
  expect(html).not.toContain('DPS including Bleed');
  expect(html).not.toContain('DPS including Poison');
  expect(html).toContain('Critical damage bonus');
  expect(html).toContain('+636%');
  expect(html).toContain('Enemy life dealt per hit');
  expect(render('overview', { quantity: 2, withIgnite: 150 })).toContain('Quantity Multiplier');
  expect(render('overview', { quantity: 2, withIgnite: 150 })).toContain('DPS including Ignite');
});

it('leads a summoner build with one minion\'s hit DPS and keeps the player\'s own damage secondary', () => {
  const stats = Object.entries({ CombinedDPS: 0, TotalDPS: 0, ActiveMinionLimit: 7, MainMinionDPS: 5307.37 }).map(([id, value]) => ({ id, value, category: 'Offence' }));
  const minion = { index: 0, name: 'Wolf Companion', minion_id: 'wolf', summoned_by: 'WolfPackPlayer', skill_id: 'Bite', dps: 5307.37,
    life: 2261.7, armour: 974, evasion: 209, energy_shield: 0, stats: {}, breakdowns: {}, breakdown_descriptors: { TotalDPS: 'steps', Life: 'steps' } };
  const calc = { stats, main_skill: { skill_id: 'WolfPackPlayer', group_index: 0, active_skill_index: 1, hit_damage: [], combined_dps: 0, hit_dps: 0, dot_dps: 0 },
    item_errors: [], unsupported_modifiers: [], minions: [minion], main_minion_index: 0, breakdowns: {}, breakdown_descriptors: {},
  } as unknown as CalculateBuildResponse;
  const session = { calcParams: { main_socket_group: 0 }, socketGroups: [{ gems: [] }], calcMs: 77, dataVersion: '0.5.5.5' } as unknown as BuildSession;
  const html = renderToStaticMarkup(<UiProvider lang="en-US"><TooltipProvider><ResultsRail route="skills" session={session}
    view={{ calc, previous: null, stale: false }} lang="en-US" onStatClick={() => {}} onNavigate={() => {}} onOpenImport={() => {}} pinned={[]} onTogglePin={() => {}} /></TooltipProvider></UiProvider>);
  expect(html).toContain('<span class="rail-hero-label">Minion hit DPS</span>');
  expect(html).toMatch(/class="rail-hero-value is-link"[^>]*>[^<]*5,307/);
  expect(html).toContain('<span class="rail-hero-note">Wolf Companion · per minion · limit 7</span>');
  // The player's zero is not shown as the build's damage. The selector names the skill and group;
  // its damage shows once, in the headline below it.
  expect(html).not.toContain('Combined DPS');
  expect(html).not.toContain('Your own combined DPS');
  expect(html.match(/5,307/g)).toHaveLength(1);
  expect(html).toMatch(/data-slot="select-value"[^>]*>[^<]*· Group 1/);
  expect(html).toContain('Minion · Wolf Companion');
  // The summoning skill's own offence group would read as the minion's.
  expect(html).not.toContain('Offence</button>');
  expect(html).toContain('Skill mechanics</button>');
});

it('shows core defences before folded details, with no repeated equivalent rows', () => {
  const html = render('overview');
  const essential = html.match(/class="rail-section rail-essentials"[\s\S]*?<\/section>/)![0];
  for (const label of ['Effective HP', 'Life', 'Fire Res.', 'Cold resistance', 'Lightning Res.', 'Chaos Res.', 'Unreserved Spirit']) expect(essential).toContain(label);
  expect(html).not.toContain('>Hit DPS<');
  expect(html).not.toContain('>Spirit<');
  expect(html.indexOf('rail-essentials')).toBeLessThan(html.indexOf('Offence</button>'));
  expect(html).toMatch(/aria-expanded="false"[^>]*>[^]*?Offence<\/button>/);
});
it('loads existing fold preferences, including an explicitly expanded rail', () => {
  vi.stubGlobal('localStorage', { getItem: () => '[]' });
  const html = render('overview');
  expect(html).not.toContain('data-folded');
  vi.stubGlobal('localStorage', { getItem: () => '["Offence","Defence"]' });
  expect(render('overview')).toMatch(/data-folded="true"[^]*?aria-expanded="false"[^]*?Offence/);
});
it('gives a first visit an import/create entry without blank-character stats', () => {
  const html = render('overview', { quantity: 1, withIgnite: 100, hasContent: false });
  expect(html).toContain('Import or create a build');
  expect(html).not.toContain('rail-row');
  expect(html).not.toContain('Life');
});

it('keeps total DoT DPS and its inspector action in folded Offence, distinct from skill-only DoT', () => {
  const html = render('overview', { quantity: 1, withIgnite: 100, hasContent: true, dot: 40 });
  const offence = html.match(/<section[^>]*data-folded="true"[^>]*>\s*<h3[^>]*>[\s\S]*?Offence[\s\S]*?<\/section>/)![0];
  expect(offence).toContain('aria-expanded="false"');
  expect(statLabel('en-US', 'TotalDotDPS')).toBe('Total DoT DPS');
  expect(offence).toContain('class="rail-row is-link" data-stat="TotalDotDPS"');
  expect(offence).toContain('>DoT DPS</span><span class="rail-value">40<');
  expect(offence).toContain('>Skill DoT DPS</span><span class="rail-value">17<');
  expect(render('overview')).not.toContain('data-stat="TotalDotDPS"');
});

it('shows max cap on uncapped resistances and uncapped total in parentheses on capped resistances', () => {
  const html = render('overview', {
    extra: {
      stats: Object.entries({
        CombinedDPS: 100, TotalDPS: 100, Life: 1000, TotalEHP: 5000, SpiritUnreserved: 10,
        FireResist: 73, FireResistMax: 75, FireResistOverCap: 0,
        ColdResist: 80, ColdResistMax: 80, ColdResistOverCap: 9,
        LightningResist: 75, LightningResistMax: 75, LightningResistOverCap: 3,
        ChaosResist: 52, ChaosResistMax: 75, ChaosResistOverCap: 0,
      }).map(([id, value]) => ({ id, value })),
    } as Partial<CalculateBuildResponse>,
  });
  expect(html).toContain('73% / 75%');
  expect(html).toContain('80% (89%)');
  expect(html).toContain('75% (78%)');
  expect(html).toContain('52% / 75%');
});

it('shows an active-effect selector in the sidebar when the calculated group has multiple active effects', () => {
  const html = render('overview', {
    groups: [{
      enabled: true,
      main_active_skill: 2,
      gems: [
        { skill_id: 'SquireCompanionPlayer', level: 20, quality: 0 },
        { skill_id: 'ShatteringPalmPlayer', level: 21, quality: 20 },
      ],
    }],
  });
  expect(html).toContain('aria-label="Active effect"');
  expect(html).toContain('2 · Shattering Palm');
});
