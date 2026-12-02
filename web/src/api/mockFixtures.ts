/** Synthetic API responses for standalone UI development and component tests. */

import type {
  AttributionResponse,
  Breakdown,
  BuildJson,
  CalculateBuildResponse,
  ConfigOption,
  DetailKind,
  GemCatalogEntry,
  MinionCatalog,
  PassiveNode,
  PassiveTreeMeta,
  SkillMetricsResponse,
} from './types';

// ---------------------------------------------------------------------------
// decode_build_json: a small invented "Adept" build.
// ---------------------------------------------------------------------------

const MOCK_ITEM_TEXT = [
  'Rarity: RARE',
  'Sample Wrap',
  'Padded Vest',
  'Item Level: 60',
  'Implicits: 0',
  '+45 to maximum Life',
  '+20% to Fire Resistance',
].join('\n');

const MOCK_WEAPON_TEXT = [
  'Rarity: RARE',
  'Sample Channel',
  'Training Rod',
  'Item Level: 60',
  'Implicits: 0',
  'Adds 10 to 20 Lightning Damage to Spells',
].join('\n');

export const mockDecodeBuild: BuildJson = {
  character: { level: 90, class_name: 'Adept', ascendancy_name: 'Channeler' },
  tree: {
    allocated_nodes: [100, 101, 102, 103, 200, 201, 300],
    tree_version: '0_5',
    attribute_choices: {},
  },
  items: {
    equipped: [
      { slot: 'weapon1', text: MOCK_WEAPON_TEXT },
      { slot: 'bodyarmour', text: MOCK_ITEM_TEXT },
    ],
    jewels: [],
    socket_jewels: [],
    flasks: [{
      slot: 'Flask 1', active: true,
      text: ['Rarity: MAGIC', 'Sample Flask of Warmth', 'Training Flask', 'Item Level: 40', 'Implicits: 0',
        '+20% to Fire Resistance during Effect'].join('\n'),
    }],
    limbs: [],
  },
  socket_groups: [
    {
      slot: null, enabled: true, source: null, active_skill_id: 'ArcBoltPlayer',
      gems: [
        { skill_id: 'ArcBoltPlayer', level: 20, quality: 0 },
        { skill_id: 'FocusSupportPlayer', level: 20, quality: 0 },
      ],
    },
    {
      slot: null, enabled: true, source: null, active_skill_id: 'SummonClockworkHoundPlayer',
      gems: [{ skill_id: 'SummonClockworkHoundPlayer', level: 18, quality: 0 }],
    },
    {
      slot: null, enabled: true, source: null, active_skill_id: 'StormHeraldPlayer',
      gems: [{ skill_id: 'StormHeraldPlayer', level: 15, quality: 0 }],
    },
  ],
  main_socket_group: 0,
  config_inputs: { conditionEnemyShocked: true },
  notes: null,
  loadouts: [{ config: null, item: null, name: 'Default', skill: null, tree: 1 }],
  active_loadout: 0,
};

// ---------------------------------------------------------------------------
// calculate_build_json: invented results coherent with the build above.
// ---------------------------------------------------------------------------

export const mockCalculateResponse: CalculateBuildResponse = {
  stats: [
    { id: 'TotalDPS', value: 1284.5, category: 'Offence' },
    { id: 'CombinedDPS', value: 1340.5, category: 'Offence' },
    { id: 'TotalDotDPS', value: 56, category: 'DotDamage' },
    { id: 'TotalHitAvg', value: 642.25, category: 'HitDamage' },
    { id: 'CritChance', value: 22.35, category: 'Offence' },
    { id: 'CritMultiplier', value: 150, category: 'Offence' },
    { id: 'ActionRate', value: 2, category: 'SkillMechanics' },
    { id: 'IgniteDPS', value: 56, category: 'DotDamage' },
    { id: 'Life', value: 1693.2, category: 'Resource' },
    { id: 'Mana', value: 812.4, category: 'Resource' },
    { id: 'EnergyShield', value: 1024, category: 'Resource' },
    { id: 'Armour', value: 1560, category: 'Defence' },
    { id: 'Evasion', value: 890, category: 'Defence' },
    { id: 'FireResist', value: 75, category: 'Resistance' },
    { id: 'FireResistTotal', value: 115, category: 'Resistance' },
    { id: 'FireResistMax', value: 75, category: 'Resistance' },
    { id: 'FireResistOverCap', value: 40, category: 'Resistance' },
    { id: 'ColdResist', value: 60, category: 'Resistance' },
    { id: 'LightningResist', value: 75, category: 'Resistance' },
    { id: 'ChaosResist', value: -20, category: 'Resistance' },
    { id: 'TotalEHP', value: 5230, category: 'Mitigation' },
    { id: 'Str', value: 120, category: 'Requirement' },
    { id: 'Dex', value: 95, category: 'Requirement' },
    { id: 'Int', value: 210, category: 'Requirement' },
  ],
  unsupported_modifiers: [],
  breakdowns: {},
  item_errors: [],
  main_skill: {
    group_index: 0,
    active_skill_index: 1,
    skill_id: 'ArcBoltPlayer',
    hit_damage: [
      { damage_type: 'Physical', min: 0, max: 0, avg: 0 },
      { damage_type: 'Lightning', min: 428.5, max: 642.7, avg: 535.6 },
      { damage_type: 'Fire', min: 85.7, max: 127.6, avg: 106.65 },
    ],
    hit_dps: 1284.5,
    dot_dps: 56,
    combined_dps: 1340.5,
  },
  main_minion_index: null,
  minions: [{
    index: 0,
    minion_id: 'mock_clockwork_hound',
    name: 'Clockwork Hound',
    summoned_by: 'SummonClockworkHoundPlayer',
    skill_id: 'ClockworkBitePlayer',
    level: 18,
    dps: 300,
    life: 9876,
    armour: 500,
    energy_shield: 0,
    evasion: 240,
    stats: { TotalDPS: 300, Life: 9876 },
    breakdowns: {},
  }],
  tree_effects: {
    class_starts: { adept: 100, wanderer: 400 },
    allocation_grants: [],
    nodes: {},
    conquered: [],
    unresolved: [],
    rings: [],
    warnings: [],
  },
};

// ---------------------------------------------------------------------------
// stat_details: a few invented breakdowns returned when details are opened.
// ---------------------------------------------------------------------------

export const mockIgniteBreakdown = {
  kind: 'steps',
  base_total: 0,
  inc_total: 0,
  more_total: 1,
  mods: [],
  formula: {
    steps: [
      { op: 'ailment_source', operand: 280, result: 280 },
      { op: 'per_second', operand: 20, result: 56 },
      { op: 'active_stacks', operand: 1, result: 56 },
    ],
    value: 56,
  },
  ailment: {
    source_hit: 280,
    source_crit: 420,
    damage_roll: 50,
    crit_share: 0,
    apply_chance: 25,
    hit_chance: 100,
    duration: 2,
    hits_per_second: 2,
    stacks: 1,
    max_stacks: 1,
    source: [{ damage_type: 'Fire', hit: 280, crit: 420 }],
    base_duration: 2,
    enemy_duration: 1,
    rate: 1,
    chance_mods: [],
    duration_mods: [],
    effect_mods: [],
    rate_mods: [],
  },
} satisfies Breakdown;

const lifeBreakdown: Breakdown = {
  kind: 'steps',
  base_total: 1245,
  inc_total: 36,
  more_total: 1,
  mods: [
    { mod_type: 'BASE', value: 45, active: true, source_text: '+45 to maximum Life', origin_kind: 'Item', origin_id: 'item.bodyarmour', slot: 'bodyarmour' },
    { mod_type: 'BASE', value: 1200, active: true, source_text: null, origin_kind: 'CharacterBase', origin_id: null, slot: null },
    { mod_type: 'INC', value: 20, active: true, source_text: '20% increased maximum Life', origin_kind: 'PassiveNode', origin_id: 'node.102', slot: null },
    { mod_type: 'INC', value: 16, active: true, source_text: '16% increased maximum Life', origin_kind: 'PassiveNode', origin_id: 'node.103', slot: null },
  ],
  formula: {
    steps: [
      { op: 'base', operand: 1245, result: 1245 },
      { op: 'increased', operand: 36, result: 1693.2 },
    ],
    value: 1693.2,
  },
};

const totalDpsBreakdown: Breakdown = {
  kind: 'steps',
  base_total: 0,
  inc_total: 0,
  more_total: 1,
  mods: [],
  formula: {
    steps: [
      { op: 'average_hit', operand: 642.25, result: 642.25 },
      { op: 'enemy_mitigation', operand: 0.8, result: 513.8 },
      { op: 'uses_per_second', operand: 2, result: 1027.6 },
      { op: 'chance_to_hit', operand: 100, result: 1027.6 },
      { op: 'dps_multiplier', operand: 1.25, result: 1284.5 },
    ],
    value: 1284.5,
  },
};

const fireResistBreakdown: Breakdown = {
  kind: 'steps',
  base_total: 115,
  inc_total: 0,
  more_total: 1,
  mods: [
    { mod_type: 'BASE', value: 20, active: true, source_text: '+20% to Fire Resistance', origin_kind: 'Item', origin_id: 'item.bodyarmour', slot: 'bodyarmour' },
    { mod_type: 'BASE', value: 20, active: true, source_text: '+20% to Fire Resistance during Effect', origin_kind: 'Flask', origin_id: 'flask.Flask 1', slot: 'Flask 1' },
    { mod_type: 'BASE', value: 75, active: true, source_text: null, origin_kind: 'CharacterBase', origin_id: null, slot: null },
  ],
  formula: {
    steps: [
      { op: 'base', operand: 115, result: 115 },
      { op: 'cap', operand: 75, result: 75 },
    ],
    value: 75,
  },
};

export const mockStatDetails: Record<string, Breakdown> = {
  Life: lifeBreakdown,
  TotalDPS: totalDpsBreakdown,
  FireResist: fireResistBreakdown,
  IgniteDPS: mockIgniteBreakdown,
};

export const mockBreakdownDescriptors: Record<string, DetailKind> = Object.fromEntries(
  Object.entries(mockStatDetails).map(([id, detail]) => [id, detail.kind ?? 'none']),
);

// ---------------------------------------------------------------------------
// skill_metrics_json / attribution_json.
// ---------------------------------------------------------------------------

export const mockSkillMetrics: SkillMetricsResponse = {
  skills: [
    {
      group_index: 0, active_skill_index: 1, skill_id: 'ArcBoltPlayer', status: 'calculated',
      metrics: { hit_dps: 1284.5, dot_dps: 56, combined_dps: 1340.5, average_hit: 642.25, action_rate: 2, mana_cost: 12, life_cost: 0, cooldown: 0 },
      unsupported_modifiers: [], error: null,
    },
    {
      group_index: 1, active_skill_index: 1, skill_id: 'SummonClockworkHoundPlayer', status: 'calculated',
      metrics: { hit_dps: 300, dot_dps: 0, combined_dps: 300, average_hit: 150, action_rate: 2, mana_cost: 0, life_cost: 0, cooldown: 0 },
      unsupported_modifiers: [], error: null,
    },
    {
      group_index: 2, active_skill_index: 1, skill_id: 'StormHeraldPlayer', status: 'calculated',
      metrics: { hit_dps: 0, dot_dps: 0, combined_dps: 0, average_hit: 0, action_rate: 1, mana_cost: 0, life_cost: 0, cooldown: 0 },
      unsupported_modifiers: [], error: null,
    },
  ],
  item_errors: [],
};

export const mockAttribution: AttributionResponse = {
  baseline: { EnergyShield: 1024, Life: 1693.2, TotalDPS: 1284.5, TotalEHP: 5230 },
  entries: [
    { kind: 'item', id: 'weapon1', deltas: { EnergyShield: 0, Life: 0, TotalDPS: 980.2, TotalEHP: 0 } },
    { kind: 'item', id: 'bodyarmour', deltas: { EnergyShield: 220, Life: 61.2, TotalDPS: 0, TotalEHP: 870.4 } },
    { kind: 'flask', id: 'Flask 1', deltas: { EnergyShield: 0, Life: 0, TotalDPS: 0, TotalEHP: 310.5 } },
  ],
};

// ---------------------------------------------------------------------------
// passive tree: two invented class starts and their neighbours.
// ---------------------------------------------------------------------------

const node = (skill: number, name: string, connections: number[], kind: PassiveNode['kind'], stats: string[], x: number, y: number): PassiveNode => ({
  id: `mock_${skill}`, skill, name, connections, kind, stats, group: skill, orbit: 1, orbit_index: 0, x, y,
});

export const mockTree: PassiveNode[] = [
  node(100, 'ADEPT', [101, 200], 'normal', [], 0, 0),
  node(101, 'Training', [100, 102], 'normal', ['+10 to Intelligence'], 0, -80),
  node(102, 'Vitality', [101, 103], 'notable', ['20% increased maximum Life'], 0, -160),
  node(103, 'Hardiness', [102], 'normal', ['16% increased maximum Life'], 80, -200),
  node(200, 'Channeling', [100, 201], 'normal', ['+10 to Dexterity'], 120, 40),
  node(201, 'Quickstep', [200, 300], 'notable', ['+5 to Dexterity'], 220, 80),
  node(300, 'Gemcutters Socket', [201], 'jewel_socket', [], 320, 120),
  // A second class start, disconnected from the Adept cluster as in a real tree.
  node(400, 'WANDERER', [401], 'normal', [], 900, 500),
  node(401, 'Wayfaring', [400], 'normal', ['+10 to Strength'], 980, 540),
];

export const mockTreeMeta: PassiveTreeMeta = {
  tree: 'Default',
  classes: [
    { name: 'Adept', base_str: 11, base_dex: 11, base_int: 11, ascendancies: [{ id: 'Adept1', name: 'Channeler' }] },
    { name: 'Wanderer', base_str: 14, base_dex: 10, base_int: 5 },
  ],
};

// ---------------------------------------------------------------------------
// gem / minion catalogs: fictional gems (English names are invented; the
// Chinese strings are this test data's own translations).
// ---------------------------------------------------------------------------

const gem = (
  skill_id: string, name: string, zh_cn: string, zh_tw: string,
  colour: GemCatalogEntry['colour'], is_support: boolean, tags: string[],
): GemCatalogEntry => ({
  skill_id, name, name_zh_cn: zh_cn, name_zh_tw: zh_tw, colour,
  is_support, is_lineage: false, is_unique_only: false,
  active_effect_ids: is_support ? [] : [skill_id], effect_forms: [], additional_skill_ids: [], tags,
});

export const mockGemCatalog: GemCatalogEntry[] = [
  gem('ArcBoltPlayer', 'Arc Bolt', '弧光电弹', '弧光電彈', 'int', false, ['Lightning', 'Projectile', 'Spell']),
  gem('FocusSupportPlayer', 'Resonant Focus of Lightning Attunement', '雷鸣共振聚能', '雷鳴共振聚能', 'int', true, ['Spell']),
  gem('SummonClockworkHoundPlayer', 'Summon Clockwork Hound', '召唤发条猎犬', '召喚發條獵犬', 'str', false, ['Minion']),
  gem('ClockworkBitePlayer', 'Clockwork Bite', '发条撕咬', '發條撕咬', 'str', false, ['Attack', 'Minion']),
  gem('StormHeraldPlayer', 'Storm Herald', '风暴先驱', '風暴先驅', 'int', false, ['Aura', 'Lightning']),
];

export const mockMinionCatalog: MinionCatalog = {
  monsters: [{
    id: 'mock_clockwork_hound', monster_variety_id: 'MockClockworkHound', name: 'Clockwork Hound',
    beast: false, spectre: false,
    skills: [{ index: 1, skill_id: 'ClockworkBitePlayer', name: 'Clockwork Bite' }],
  }],
  summoners: [{ skill_id: 'SummonClockworkHoundPlayer', choice: null, minion_ids: ['mock_clockwork_hound'] }],
};

// ---------------------------------------------------------------------------
// config_options: a small invented catalog covering the common input types.
// `conditionEnemyShocked` / `conditionEnemyIgnited` are engine contract config
// ids so the mock build's saved inputs stay meaningful.
// ---------------------------------------------------------------------------

export const mockConfigOptions: ConfigOption[] = [
  { var: 'conditionEnemyShocked', input_type: 'check', section: 'For Effective DPS', label: 'Is the enemy Shocked?' },
  { var: 'conditionEnemyIgnited', input_type: 'check', section: 'For Effective DPS', label: 'Is the enemy Ignited?' },
  { var: 'multiplierNearbyEnemies', input_type: 'count', section: 'Combat', label: '# of nearby Enemies:', default: { state_number: 1 } },
  { var: 'mockSampleChoice', input_type: 'list', section: 'General', label: 'Sample choice:', default: { index: 1 },
    list_options: [{ value: 'none', label: 'None' }, { value: 'sample', label: 'Sample bonus' }] },
];
