import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vitest';
import type { GemCatalogEntry } from '../api/types';
import { createWorkspace, defaultStarterSession } from '../lib/buildWorkspace';
import { BuildStagePreview } from './BuildStagePreview';

const catalog = new Map<string, GemCatalogEntry>([
  ['SparkPlayer', {
    skill_id: 'SparkPlayer', name: 'Spark', name_zh_cn: '电球', name_zh_tw: '電球',
    colour: 'int', is_support: false, is_lineage: false, is_unique_only: false, active_effect_ids: ['SparkPlayer'], tags: [],
  }],
  ['FireballPlayer', {
    skill_id: 'FireballPlayer', name: 'Fireball', name_zh_cn: '火球', name_zh_tw: '火球',
    colour: 'int', is_support: false, is_lineage: false, is_unique_only: false, active_effect_ids: ['FireballPlayer'], tags: [],
  }],
]);

vi.mock('../hooks/useSkillName', () => ({ useSkillCatalog: () => catalog }));
vi.mock('../hooks/useLocalizedLines', async original => ({
  ...await original<typeof import('../hooks/useLocalizedLines')>(),
  useItemDisplayNames: (texts: (string | undefined)[]) => texts.map(text => text ?? ''),
}));

test('filters saved preview skills by weapon_set_mask for the stage active weapon set', () => {
  const saved = defaultStarterSession('Witch');
  saved.state.params.main_socket_group = undefined;
  saved.state.weaponSwap = {
    active: 2,
    alternate_items: [],
    third_items: [],
    exclusive_nodes: [[], []],
    third_exclusive_nodes: [],
  };
  saved.state.socketGroups = [
    { enabled: true, weapon_set: null, weapon_set_mask: [true, false, true], gems: [{ skill_id: 'SparkPlayer', level: 20, quality: 0 }] },
    { enabled: true, weapon_set: null, weapon_set_mask: [false, true, true], gems: [{ skill_id: 'FireballPlayer', level: 20, quality: 0 }] },
  ];
  const workspace = createWorkspace(saved);
  const build = workspace.builds[0];
  const stage = build.stages[0];

  const htmlSet2 = renderToStaticMarkup(
    <BuildStagePreview
      build={build}
      stage={stage}
      classNames={{ classes: {}, ascendancies: {} }}
      lang="en-US"
      current
      busy={false}
      onBrowse={vi.fn()}
      onOpen={vi.fn()}
    />,
  );
  expect(htmlSet2).toContain('Fireball');
  expect(htmlSet2).not.toContain('Spark');

  stage.saved.state.weaponSwap!.active = 3;
  const htmlSet3 = renderToStaticMarkup(
    <BuildStagePreview
      build={build}
      stage={stage}
      classNames={{ classes: {}, ascendancies: {} }}
      lang="en-US"
      current
      busy={false}
      onBrowse={vi.fn()}
      onOpen={vi.fn()}
    />,
  );
  expect(htmlSet3).toContain('Spark · Fireball');
});
