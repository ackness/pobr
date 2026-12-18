import { expect, test, type Page } from '@playwright/test';
import { messages } from '../src/lib/i18n';
import { EXTENDED } from './tags';
import { diagnosticScreenshot } from './screenshots';

test.use({ viewport: { width: 1440, height: 1000 } });

async function language(page: Page, label: string) {
  await page.locator('.shell-settings-button').click();
  await page.locator('#shell-language').click();
  await page.getByRole('option', { name: label, exact: true }).click();
  await page.locator('.shell-settings').getByRole('button', { name: /^(Close|关闭|關閉)$/ }).click();
}

async function openChineseTree(page: Page) {
  await page.addInitScript(() => {
    localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang: 'zh-CN', theme: 'dark', font: 'system', fontSize: 16, density: 'comfortable' }));
    localStorage.setItem('pobr-v2-build-state', JSON.stringify({ version: 1, notes: '', state: {
      pobCode: null, character: { level: 80, class_name: 'Witch', ascendancy_name: '' },
      allocatedNodes: [], attributeChoices: {},
      socketGroups: [{ enabled: true, gems: [{ skill_id: 'FireballPlayer', level: 16, quality: 0 }] }],
      items: [], flasks: [], limbs: [], jewels: [], annotations: {}, params: { config_inputs: {} },
    } }));
  });
  await page.goto('/tree');
  await expect(page.locator('.tree-canvas svg')).toBeVisible({ timeout: 90_000 });
}

for (const width of [1440, 390]) {
  test(`Chinese tree search locates and revisits a match without spending points at ${width}px`, width === 390 ? EXTENDED : {}, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.route('**/*', route => route.request().resourceType() === 'image' ? route.abort() : route.continue());
    await openChineseTree(page);
    const saved = () => page.evaluate(() => localStorage.getItem('pobr-v2-build-state'));
    const before = await saved();
    const input = page.getByRole('combobox', { name: '搜索节点…' });
    await input.fill('暴击');
    const list = page.getByRole('listbox', { name: '匹配的天赋节点' });
    const rows = list.getByRole('option');
    await expect(rows).toHaveCount(8);
    const third = rows.nth(2);
    await expect(third).toContainText('未加点');
    for (let i = 0; i < 3; i++) await input.press('ArrowDown');
    const selected = list.locator('[aria-selected="true"]');
    await expect(selected).toBeVisible();
    const { id, name } = await selected.evaluate(option => ({
      id: option.getAttribute('data-node-id'),
      name: option.querySelector('span')!.textContent!.trim(),
    }));
    expect(id).toBeTruthy();
    await input.press('Enter');
    await expect(list).toHaveCount(0);
    const details = page.locator('.tree-node-details');
    await expect(details).toHaveAttribute('data-skill-id', id!);
    await expect(details.getByRole('heading')).toHaveText(name);
    const marker = page.locator('.tree-located-node');
    await expect(marker).toHaveAttribute('data-node-id', id!);
    await expect(marker.locator('text')).toHaveText(name);
    await expect(marker.locator('circle')).toBeInViewport();
    const centerError = await page.locator(`circle[data-skill-id="${id}"]`).evaluate(circle => {
      const node = circle as SVGCircleElement;
      const view = node.ownerSVGElement!.viewBox.baseVal;
      return Math.hypot(view.x + view.width / 2 - node.cx.baseVal.value, view.y + view.height / 2 - node.cy.baseVal.value);
    });
    expect(centerError).toBeLessThan(0.1);
    for (const kind of ['start', 'keystone', 'jewel_socket']) {
      await expect(page.locator(`.landmark-${kind}`).first()).toBeAttached();
    }
    await diagnosticScreenshot(page, { path: test.info().outputPath(`tree-located-${width}.png`) });
    await details.getByRole('button', { name: '关闭详情' }).click();
    await expect(input).toBeFocused();
    await expect(input).toHaveValue('暴击');
    await expect(list.locator('[aria-selected="true"]')).toHaveAttribute('data-node-id', id!);
    const box = await list.boundingBox();
    expect(box!.x).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width).toBeLessThanOrEqual(width);
    await diagnosticScreenshot(page, { path: test.info().outputPath(`tree-search-${width}.png`) });
    const firstPage = await rows.first().getAttribute('data-node-id');
    const canvas = page.locator('.tree-canvas > svg');
    const blank = await canvas.evaluate(svg => {
      const rect = svg.getBoundingClientRect();
      for (let y = rect.height / 2; y < rect.height - 20; y += 14) {
        for (let x = 20; x < rect.width - 20; x += 14) {
          if (document.elementFromPoint(rect.left + x, rect.top + y) === svg) return { x, y };
        }
      }
      throw new Error('No visible empty canvas point');
    });
    await canvas.click({ position: blank });
    await expect(list).toHaveCount(0);
    await input.click();
    await expect(rows.first()).toHaveAttribute('data-node-id', firstPage!);
    await input.press('Escape');
    await expect(list).toHaveCount(0);
    await input.click();
    await expect(input).toHaveValue('暴击');
    await page.locator('.tree-search-paging button').last().click();
    await expect(rows.first()).not.toHaveAttribute('data-node-id', firstPage!);
    const another = await rows.first().getAttribute('data-node-id');
    await rows.first().click();
    await expect(details).toHaveAttribute('data-skill-id', another!);
    expect(await saved()).toBe(before);
  });
}

test('known passive names and Chinese search preserve raw IDs, build state and evaluated scores', async ({ page }) => {
  await openChineseTree(page);
  const saved = () => page.evaluate(() => JSON.parse(localStorage.getItem('pobr-v2-build-state')!).state);
  const before = await saved();
  const report = page.locator('.node-power');
  const reportText = messages('zh-CN', 'nodePower');
  const evaluate = report.getByRole('button', { name: reportText.run, exact: true });
  await expect(report).toHaveAttribute('open', '');
  await expect(report).toContainText(reportText.notStarted);
  const search = report.getByRole('searchbox');
  for (const [id, english, chinese] of [
    [6898, 'Relentless Vindicator', '无休仲裁者'],
    [28950, 'Devoted Protector', '献身卫士'],
  ] as const) {
    const row = report.locator(`[data-node-id="${id}"]`);
    for (const query of [chinese, english, String(id)]) {
      await search.fill(query);
      if (await row.count() === 0 || await row.getAttribute('data-status') !== 'ready') {
        await expect(evaluate).toBeEnabled();
        await evaluate.click();
      }
      await expect(row).toHaveAttribute('data-status', 'ready', { timeout: 60_000 });
      await expect(report.getByRole('status')).toHaveText(reportText.complete);
      await expect(row.getByRole('button', { name: chinese, exact: true })).toBeVisible();
      await expect(row.getByRole('button')).not.toContainText(`#${id}`);
    }
  }
  await search.fill('6898');
  const row = report.locator('[data-node-id="6898"]');
  await expect(row).toHaveAttribute('data-status', 'ready', { timeout: 60_000 });
  await expect(evaluate).toBeDisabled();
  const scores = async () => (await row.locator('.node-power-value, .node-power-route > summary').allTextContents())
    .map(value => value.match(/[+−-]?[\d,.]+/g));
  const values = await scores();
  await language(page, '繁體中文');
  // The international PassiveSkills.Name for templar_druid_notable1 has its own wording.
  const traditionalName = '無情護衛者';
  await expect(row.getByRole('button', { name: traditionalName, exact: true })).toBeVisible();
  await expect(row).toHaveAttribute('data-status', 'ready');
  expect(await scores()).toEqual(values);
  await search.fill(traditionalName);
  await row.getByRole('button', { name: traditionalName, exact: true }).click();
  await expect(page.locator('.tree-node-details')).toHaveAttribute('data-skill-id', '6898');
  await language(page, 'English');
  await search.fill('Relentless Vindicator');
  await expect(row.getByRole('button', { name: 'Relentless Vindicator', exact: true })).toBeVisible();
  await expect(row).toHaveAttribute('data-status', 'ready');
  await language(page, '简体中文');
  await page.locator('.tree-search input').fill('献身卫士');
  await expect(page.locator('circle.node-search-hit[data-skill-id="28950"]')).toHaveCount(1);
  await page.locator('.tree-search').getByRole('button', { name: '下一个', exact: true }).click();
  await expect(page.locator('.tree-node-details')).toHaveAttribute('data-skill-id', '28950');
  await expect(page.locator('.tree-node-details')).toContainText('献身卫士');
  expect(await saved()).toEqual(before);
});
