import { beforeEach, describe, expect, it } from 'vitest';
import { commands, page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import App from '../../app/App';

const STORAGE_KEY = 'pobr-v2-tree-side-width';
const handle = () => page.getByRole('separator', { name: /^(Resize sidebar|调整侧栏宽度)$/ });
const toRem = (px: number) => px / parseFloat(getComputedStyle(document.documentElement).fontSize);
const sideRem = () => toRem(document.querySelector('#tree-side')!.getBoundingClientRect().width);
const rect = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
const overlaps = (a: DOMRect, b: DOMRect) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

async function openTree(lang: 'en-US' | 'zh-CN' = 'en-US') {
  localStorage.setItem('pobr-v2-preferences', JSON.stringify({ lang, theme: 'dark' }));
  history.replaceState(null, '', '/tree');
  const screen = await render(<App />);
  await expect.poll(() => document.querySelector('.tree-canvas svg')).not.toBeNull();
  await expect.poll(() => document.querySelectorAll('.shell-save-state[data-busy]').length).toBe(0);
  return screen;
}

async function dragHandle(dx: number) {
  const box = handle().element().getBoundingClientRect();
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  await commands.mouse({ kind: 'move', x, y });
  await commands.mouse({ kind: 'down' });
  await commands.mouse({ kind: 'move', x: x + dx / 2, y, steps: 4 });
  await commands.mouse({ kind: 'move', x: x + dx, y, steps: 4 });
  await commands.mouse({ kind: 'up' });
}

describe('TreePanel sidebar resize', () => {
  beforeEach(async () => {
    await page.viewport(1440, 900);
  });

  it('dragging the edge resizes the column within its limits, and keys and double-click follow', async () => {
    await openTree();
    const grip = handle();
    await expect.element(grip).toHaveAttribute('aria-valuenow', '27');
    await expect.element(grip).toHaveAttribute('aria-controls', 'tree-side');
    expect(sideRem()).toBeCloseTo(27, 0);

    await dragHandle(-80);
    const wider = sideRem();
    expect(wider).toBeGreaterThan(31);
    expect(wider).toBeLessThan(33);
    await expect.element(grip).toHaveAttribute('aria-valuenow', String(Math.round(wider * 10) / 10));
    expect(document.querySelector('.tree-panel')?.hasAttribute('data-resizing')).toBe(false);

    // At 1440px the 48% share of the panel is the wider limit, and the handle reports it.
    await dragHandle(-2000);
    const widest = Number(grip.element().getAttribute('aria-valuemax'));
    expect(widest).toBeLessThan(44);
    expect(widest).toBeGreaterThan(wider);
    expect(sideRem()).toBeCloseTo(widest, 1);
    await expect.element(grip).toHaveAttribute('aria-valuenow', String(widest));

    await dragHandle(3000);
    expect(sideRem()).toBeCloseTo(22, 1);
    await expect.element(grip).toHaveAttribute('aria-valuenow', '22');

    (grip.element() as HTMLElement).focus();
    await userEvent.keyboard('{ArrowLeft}');
    await expect.element(grip).toHaveAttribute('aria-valuenow', '23');
    await userEvent.keyboard('{Shift>}{ArrowLeft}{/Shift}');
    await expect.element(grip).toHaveAttribute('aria-valuenow', '27');
    await userEvent.keyboard('{ArrowRight}');
    await expect.element(grip).toHaveAttribute('aria-valuenow', '26');
    await userEvent.keyboard('{End}');
    await expect.element(grip).toHaveAttribute('aria-valuenow', String(widest));
    await userEvent.keyboard('{Home}');
    await expect.element(grip).toHaveAttribute('aria-valuenow', '22');
    expect(sideRem()).toBeCloseTo(22, 1);

    await grip.dblClick();
    await expect.element(grip).toHaveAttribute('aria-valuenow', '27');
    expect(sideRem()).toBeCloseTo(27, 1);
  });

  it('the tree keeps its size while the column is dragged and fits the canvas once on release', async () => {
    await openTree();
    const start = rect('.tree-canvas svg');
    const grip = handle();
    const grab = grip.element().getBoundingClientRect();
    const x = grab.x + grab.width / 2;
    const y = grab.y + grab.height / 2;
    await commands.mouse({ kind: 'move', x, y });
    await commands.mouse({ kind: 'down' });
    await expect.poll(() => document.querySelector('.tree-panel')?.hasAttribute('data-resizing')).toBe(true);
    await commands.mouse({ kind: 'move', x: x - 120, y, steps: 6 });
    expect(sideRem()).toBeGreaterThan(33);
    const during = rect('.tree-canvas svg');
    expect([during.width, during.height]).toEqual([start.width, start.height]);
    expect(rect('.tree-canvas').width).toBe(start.width);
    expect(getSelection()?.toString() ?? '').toBe('');

    await commands.mouse({ kind: 'up' });
    await expect.poll(() => document.querySelector('.tree-panel')?.hasAttribute('data-resizing')).toBe(false);
    await expect.element(grip).toHaveFocus();
    await expect.poll(() => rect('.tree-canvas svg').width).toBeLessThan(start.width - 100);
    const canvasBox = rect('.tree-canvas');
    const end = rect('.tree-canvas svg');
    expect(end.width).toBeCloseTo(canvasBox.width, 0);
    expect(end.height).toBeCloseTo(canvasBox.height, 0);
    expect((document.querySelector('.tree-canvas') as HTMLElement).style.width).toBe('');
  });

  it('closing the column mid-drag releases the pin', async () => {
    await openTree();
    const start = rect('.tree-canvas svg');
    const grab = handle().element().getBoundingClientRect();
    await commands.mouse({ kind: 'move', x: grab.x + grab.width / 2, y: grab.y + grab.height / 2 });
    await commands.mouse({ kind: 'down' });
    await commands.mouse({ kind: 'move', x: grab.x - 200, y: grab.y + grab.height / 2, steps: 4 });
    (page.getByRole('button', { name: 'Attributes & planning' }).element() as HTMLElement).focus();
    await userEvent.keyboard('{Enter}');
    await expect.poll(() => document.querySelector('.tree-panel')?.hasAttribute('data-resizing')).toBe(false);
    await commands.mouse({ kind: 'up' });
    await expect.poll(() => rect('.tree-canvas svg').width).toBeGreaterThan(start.width);
    expect((document.querySelector('.tree-canvas') as HTMLElement).style.width).toBe('');
  });

  it('a cancelled pointer drag releases the pin and restores the width', async () => {
    await openTree();
    const start = rect('.tree-canvas svg');
    const grip = handle();
    const grab = grip.element().getBoundingClientRect();
    await commands.mouse({ kind: 'move', x: grab.x + grab.width / 2, y: grab.y + grab.height / 2 });
    await commands.mouse({ kind: 'down' });
    await commands.mouse({ kind: 'move', x: grab.x - 150, y: grab.y + grab.height / 2, steps: 4 });
    await new Promise(resolve => requestAnimationFrame(() => resolve(null)));
    expect(sideRem()).toBeGreaterThan(30);
    grip.element().dispatchEvent(new PointerEvent('pointercancel', { pointerId: 1, pointerType: 'mouse', bubbles: true }));
    await expect.poll(() => document.querySelector('.tree-panel')?.hasAttribute('data-resizing')).toBe(false);
    expect((document.querySelector('.tree-canvas') as HTMLElement).style.width).toBe('');
    expect(sideRem()).toBeCloseTo(27, 1);
    await expect.element(grip).toHaveAttribute('aria-valuenow', '27');
    await expect.poll(() => rect('.tree-canvas svg').width).toBe(start.width);
    await commands.mouse({ kind: 'up' });
  });

  it('a drag that returns to its start, or a plain click, leaves the width and storage alone', async () => {
    await openTree();
    const grip = handle();
    const grab = grip.element().getBoundingClientRect();
    const x = grab.x + grab.width / 2;
    const y = grab.y + grab.height / 2;
    await commands.mouse({ kind: 'move', x, y });
    await commands.mouse({ kind: 'down' });
    await commands.mouse({ kind: 'move', x: x - 200, y, steps: 4 });
    await new Promise(resolve => requestAnimationFrame(() => resolve(null)));
    await commands.mouse({ kind: 'move', x, y, steps: 4 });
    await commands.mouse({ kind: 'up' });
    await expect.poll(() => document.querySelector('.tree-panel')?.hasAttribute('data-resizing')).toBe(false);
    await expect.element(grip).toHaveAttribute('aria-valuenow', '27');
    expect(sideRem()).toBeCloseTo(27, 1);
    await commands.mouse({ kind: 'click', x, y });
    expect(sideRem()).toBeCloseTo(27, 1);
    expect(localStorage.getItem(STORAGE_KEY)).toBeNull();
  });

  it('the width is remembered, ignores bad stored values, and the handle goes with the closed column', async () => {
    const first = await openTree();
    expect(localStorage.getItem(STORAGE_KEY)).toBeNull();
    (handle().element() as HTMLElement).focus();
    await userEvent.keyboard('{Shift>}{ArrowLeft}{/Shift}');
    expect(localStorage.getItem(STORAGE_KEY)).toBe('31');

    await first.unmount();
    const second = await openTree();
    await expect.element(handle()).toHaveAttribute('aria-valuenow', '31');
    expect(sideRem()).toBeCloseTo(31, 1);

    await page.getByRole('button', { name: 'Attributes & planning' }).click();
    await expect.element(page.elementLocator(document.querySelector('#tree-side')!)).not.toBeVisible();
    await expect.element(handle()).not.toBeInTheDocument();

    localStorage.setItem(STORAGE_KEY, 'wide');
    await second.unmount();
    await openTree();
    await expect.element(handle()).toHaveAttribute('aria-valuenow', '27');
  });

  for (const lang of ['en-US', 'zh-CN'] as const) {
    it(`the top bar stays clear of the ascendancy hint at a narrow canvas (${lang})`, async () => {
      await openTree(lang);
      await expect.poll(() => document.querySelector('.asc-hint')).not.toBeNull();
      for (const widen of [false, true]) {
        if (widen) {
          (handle().element() as HTMLElement).focus();
          await userEvent.keyboard('{End}');
          await expect.poll(() => rect('.tree-canvas').width).toBeLessThan(680);
        }
        // ResizeObserver updates --tree-top-bar-bottom after layout settles.
        await expect.poll(() => {
          const barBox = rect('.tree-bar-top');
          const hintBox = rect('.asc-hint');
          return !overlaps(barBox, hintBox) && !overlaps(rect('.tree-side-toggle'), hintBox)
            && Math.abs((hintBox.y - (barBox.y + barBox.height)) - 8) <= 0.5;
        }).toBe(true);
      }
    });
  }

  it('the stacked 390px layout has no resize handle and shows the canvas above the view bar (zh-CN)', async () => {
    await page.viewport(390, 844);
    await openTree('zh-CN');
    expect(document.querySelectorAll('.tree-side-resize')).toHaveLength(1);
    await expect.element(page.elementLocator(document.querySelector('.tree-side-resize')!)).not.toBeVisible();
    await expect.element(page.elementLocator(document.querySelector('#tree-side')!)).toBeVisible();
    const canvas = rect('.tree-canvas');
    const viewBar = rect('.tree-bar-view');
    expect(canvas.y + canvas.height).toBeLessThanOrEqual(viewBar.y + 1);
  });
});
