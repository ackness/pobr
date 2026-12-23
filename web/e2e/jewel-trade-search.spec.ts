import { expect, test, type Page } from '@playwright/test';
import { readDataJson } from './gameData';
import type { PassiveNode } from '../src/api/types';
import { buildPassiveGraph, shortestAllocationPath } from '../src/lib/passiveGraph';
import { goTo, openMarketSettings } from './upgradesPage';

const read = <T = any>(name: string) => readDataJson<T>(`${name}.json`);
const nodes: PassiveNode[] = read('base/passive_tree');
const jewelCatalog = read('overlay/passive_jewels');
const starts = new Set<string>(Object.values(jewelCatalog.class_starts));
const root = nodes.find(node => node.id === jewelCatalog.class_starts.witch)!.skill;
const graph = buildPassiveGraph(nodes.filter(node => !node.ascendancy_id && (!starts.has(node.id) || node.skill === root)));
const sockets = nodes.filter(node => node.kind === 'jewel_socket' && node.id.startsWith('jewel_slot'));
const distance = (a: PassiveNode, b: PassiveNode) => Math.hypot((a.x ?? 0) - (b.x ?? 0), (a.y ?? 0) - (b.y ?? 0));
const socket = sockets.sort((a, b) => shortestAllocationPath(graph, new Set(), root, a.skill).length - shortestAllocationPath(graph, new Set(), root, b.skill).length)[0];
const socketPath = shortestAllocationPath(graph, new Set(), root, socket.skill);
// Allocate a few Small & Notable nodes within Small radius (840) of the socket so Against the Darkness produces real gains.
const nearbyAllocated = nodes
  .filter(node => !node.ascendancy_id && node.skill !== socket.skill && (node.kind === 'normal' || node.kind === 'notable') && distance(node, socket) <= 840)
  .slice(0, 4)
  .map(node => node.skill);
const allocatedNodes = [...new Set([...socketPath, ...nearbyAllocated])];

const FIRE_RING_1 = `Rarity: RARE
Ember Loop
Ruby Ring
Implicits: 1
+25% to Fire Resistance
+60 to maximum Life
+35% to Fire Resistance`;

const FIRE_RING_2 = `Rarity: RARE
Ash Band
Ruby Ring
Implicits: 1
+22% to Fire Resistance
+55 to maximum Life
+32% to Fire Resistance`;

const searchQuery = (href: string) => JSON.parse(new URL(href).searchParams.get('q')!);

async function openJewelUpgrades(page: Page) {
  const errors: string[] = [];
  page.on('pageerror', err => errors.push(`pageerror: ${err.message}`));
  page.on('console', msg => { if (msg.type() === 'error') errors.push(`console.error: ${msg.text()}`); });

  await page.route('**/api/trade/leagues?realm=*', route => route.fulfill({ json: { leagues: ['Standard'] } }));
  await page.addInitScript(({ allocated, items }) => {
    localStorage.setItem('pobr-v2-build-state', JSON.stringify({
      version: 1,
      notes: '',
      state: {
        pobCode: null,
        character: { level: 85, class_name: 'Witch', ascendancy_name: '' },
        allocatedNodes: allocated,
        attributeChoices: {},
        socketGroups: [
          { enabled: true, main_active_skill: 1, gems: [{ skill_id: 'FireballPlayer', level: 16, quality: 0 }] },
          { enabled: true, main_active_skill: 1, gems: [{ skill_id: 'ManifestWeaponPlayer', level: 16, quality: 0 }] },
        ],
        items,
        flasks: [],
        jewels: [],
        annotations: {},
        params: { config_inputs: {}, main_socket_group: 0 },
      },
    }));
  }, {
    allocated: allocatedNodes,
    items: [
      { slot: 'ring1', text: FIRE_RING_1 },
      { slot: 'ring2', text: FIRE_RING_2 },
    ],
  });

  await page.goto('/build');
  await expect(page.getByRole('heading', { name: 'Character', exact: true })).toBeVisible({ timeout: 90_000 });
  await goTo(page, 'Upgrades');
  const jewelPosition = page.locator(`.trade-position[data-slot-id="Jewel@${socket.skill}"]`);
  await expect(jewelPosition).toBeVisible({ timeout: 30_000 });
  await jewelPosition.click();
  await expect(jewelPosition).toHaveAttribute('aria-pressed', 'true');
  return errors;
}

async function selectJewelMode(page: Page, value: string) {
  await page.getByRole('combobox', { name: 'Jewel type', exact: true }).click();
  await page.locator(`[role="option"][data-value="${value}"]`).click();
}

test('Pale Sovereign Demand counts equipped affinity tags, scores full-stack potential, and builds INTL + CN trade queries', async ({ page }) => {
  const errors = await openJewelUpgrades(page);
  await selectJewelMode(page, 'pale_sovereign');

  const workbench = page.locator('.jewel-workbench');
  await expect(workbench).toBeVisible();
  // Wait for all 19 Affinity tags to load from schema-30 WASM.
  const affinityPills = workbench.locator('.jewel-affinity-tags .jewel-chip');
  await expect(affinityPills).toHaveCount(19, { timeout: 30_000 });
  const firePill = affinityPills.filter({ hasText: /^Fire\s*\d+$/ });
  await expect(firePill.locator('b')).toHaveText('2');

  // Switch to Full stacks (3/5/7) and score all 97 Affinities through real WASM.
  await workbench.getByRole('button', { name: 'Full stacks (3/5/7)', exact: true }).click();
  await expect(workbench.locator('.jewel-candidate-row').nth(1)).toContainText(/[357]\/[357] unlocked/);

  await workbench.getByRole('button', { name: 'Score candidates for this build', exact: true }).click();
  await expect(workbench.getByRole('button', { name: 'Recalculate scores', exact: true })).toBeEnabled({ timeout: 90_000 });
  await expect(workbench.locator('.jewel-candidate-gain .trade-gain').first()).toBeVisible();

  const link = workbench.locator('.trade-market-link');
  await expect(link).toBeVisible();
  const intlHref = (await link.getAttribute('href'))!;
  const intlUrl = new URL(intlHref);
  expect(intlUrl.hostname).toBe('www.pathofexile.com');
  const intlPayload = searchQuery(intlHref);
  expect(intlPayload.query.name).toBe("Pale Sovereign's Demand");
  expect(intlPayload.query.type).toBe('Diamond');
  expect(intlPayload.query.stats[0].type).toBe('count');
  expect(intlPayload.sort).toEqual({ price: 'asc' });
  expect(intlPayload.query.stats[0].filters.length).toBeGreaterThan(0);
  for (const filter of intlPayload.query.stats[0].filters) {
    expect(filter.id).toMatch(/^explicit\.stat_(1867001943|3850797892|2541588780)\|\d+$/);
    expect(filter.value?.option).toBeUndefined();
  }

  // Switch server to CN and verify safe fallback (unique rarity + localized Diamond base + Affinity stat IDs).
  await openMarketSettings(page);
  await page.getByRole('combobox', { name: 'Server', exact: true }).click();
  await page.getByRole('option', { name: 'CN (Tencent)', exact: true }).click();
  await expect.poll(async () => {
    const href = await link.getAttribute('href');
    return href ? { host: new URL(href).hostname, type: searchQuery(href).query.type } : null;
  }).toEqual({ host: 'poe.game.qq.com', type: '宝钻' });
  const cnPayload = searchQuery((await link.getAttribute('href'))!);
  expect(cnPayload.query.filters.type_filters.filters.rarity.option).toBe('unique');
  expect(cnPayload.query.stats[0].filters[0].id).toMatch(/^explicit\.stat_(1867001943|3850797892|2541588780)\|\d+$/);

  expect(errors).toEqual([]);
});

test('Megalomaniac expands Squire/Minion keywords and builds Weighted + Required + Blocked trade queries', async ({ page }) => {
  const errors = await openJewelUpgrades(page);
  await selectJewelMode(page, 'megalomaniac');

  const workbench = page.locator('.jewel-workbench');
  const searchInput = workbench.getByRole('searchbox');
  await searchInput.fill('侍从');
  await expect(workbench.locator('.jewel-expanded-hint')).toContainText(/companion|minion|伙伴|召唤/i);

  const rows = workbench.locator('.jewel-candidate-row:not(.jewel-candidate-header)');
  await expect(rows.first()).toBeVisible();
  expect(await rows.count()).toBeGreaterThanOrEqual(3);

  // Switch to Weighted Sum, include first with custom weight 25, require second, block third.
  await workbench.getByRole('button', { name: 'Weighted Sum', exact: true }).click();
  await rows.nth(0).getByRole('button', { name: 'Include', exact: true }).click();
  await rows.nth(0).locator('.jewel-weight-input').fill('25');
  await rows.nth(1).getByRole('button', { name: 'Must', exact: true }).click();
  await rows.nth(2).getByRole('button', { name: 'Not', exact: true }).click();

  const href = (await workbench.locator('.trade-market-link').getAttribute('href'))!;
  const payload = searchQuery(href);
  expect(payload.query.name).toBe('Megalomaniac');
  expect(payload.query.type).toBe('Diamond');
  expect(payload.sort).toEqual({ 'statgroup.0': 'desc' });

  const weightGroup = payload.query.stats.find((g: { type: string }) => g.type === 'weight');
  const andGroup = payload.query.stats.find((g: { type: string }) => g.type === 'and');
  const notGroup = payload.query.stats.find((g: { type: string }) => g.type === 'not');
  expect(weightGroup?.filters).toHaveLength(1);
  expect(weightGroup.filters[0].id).toMatch(/^enchant\.stat_2954116742\|\d+$/);
  expect(weightGroup.filters[0].value.weight).toBe(25);
  expect(weightGroup.filters[0].value.option).toBeUndefined();
  expect(andGroup?.filters).toHaveLength(1);
  expect(andGroup.filters[0].id).toMatch(/^enchant\.stat_2954116742\|\d+$/);
  expect(notGroup?.filters).toHaveLength(1);
  expect(notGroup.filters[0].id).toMatch(/^enchant\.stat_2954116742\|\d+$/);

  expect(errors).toEqual([]);
});

test('Heart of the Well, Against the Darkness, and Base Jewel keyword workbench score cleanly with zero viewport overflow', async ({ page }) => {
  const errors = await openJewelUpgrades(page);
  const workbench = page.locator('.jewel-workbench');

  // 1. Heart of the Well
  await selectJewelMode(page, 'heart_of_the_well');
  await expect(workbench.locator('.jewel-matches-count')).toContainText('(66 total)');
  await workbench.getByRole('button', { name: 'Prefix', exact: true }).click();
  await expect(workbench.locator('.jewel-candidate-row:not(.jewel-candidate-header)').first()).toContainText('Prefix');
  await workbench.getByRole('button', { name: 'All', exact: true }).click();
  await workbench.getByRole('button', { name: 'Score candidates for this build', exact: true }).click();
  await expect(workbench.getByRole('button', { name: 'Recalculate scores', exact: true })).toBeEnabled({ timeout: 90_000 });
  const heartPayload = searchQuery((await workbench.locator('.trade-market-link').getAttribute('href'))!);
  expect(heartPayload.query.name).toBe('Heart of the Well');
  expect(heartPayload.query.type).toBe('Diamond');
  expect(heartPayload.query.stats[0].filters.length).toBeGreaterThan(0);

  // 2. Against the Darkness
  await selectJewelMode(page, 'against_the_darkness');
  await expect(workbench.locator('.jewel-matches-count')).toContainText('21 matching candidates (23 total)');
  await workbench.getByRole('button', { name: 'Score candidates for this build', exact: true }).click();
  await expect(workbench.getByRole('button', { name: 'Recalculate scores', exact: true })).toBeEnabled({ timeout: 90_000 });
  const atdPayload = searchQuery((await workbench.locator('.trade-market-link').getAttribute('href'))!);
  expect(atdPayload.query.name).toBe('Against the Darkness');
  expect(atdPayload.query.type).toBe('Time-Lost Diamond');
  expect(atdPayload.query.stats[0].filters.length).toBeGreaterThan(0);

  // 3. Base Jewel keyword workbench (with recommended build chips)
  await selectJewelMode(page, 'base');
  await expect(workbench).toBeVisible();
  await expect(workbench.locator('.jewel-chips-row')).toContainText(/Minion|Companion/i);
  await workbench.getByRole('searchbox').fill('minion');
  const baseRows = workbench.locator('.jewel-candidate-row:not(.jewel-candidate-header)');
  await expect(baseRows.first()).toBeVisible();
  await baseRows.first().getByRole('button', { name: 'Include', exact: true }).click();
  const baseHref = (await workbench.locator('.jewel-custom-market-link').getAttribute('href'))!;
  const basePayload = searchQuery(baseHref);
  expect(basePayload.query.filters.type_filters.filters.category.option).toBe('jewel');
  expect(basePayload.query.stats[0].filters.length).toBe(1);

  // 4. Desktop + mobile overflow verification
  for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
    await page.setViewportSize(viewport);
    expect(await page.locator('.trade-page').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  }

  expect(errors).toEqual([]);
});
