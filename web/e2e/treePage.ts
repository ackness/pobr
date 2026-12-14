import { readFileSync } from 'node:fs';
import { deflateSync, inflateSync } from 'node:zlib';
import { dataFile } from './gameData';
import { waitForPageTransition } from './navigation';
import { expect, test, type Browser, type Locator, type Page } from '@playwright/test';

/**
 * The shell's pickers are UI SDK selects: the trigger is a button with role combobox, and the choices
 * are role=option entries in a portal. Open the trigger and pick the entry by its visible text.
 */
export async function choose(page: Page, trigger: Locator, option: string | RegExp) {
  await trigger.click();
  await page.getByRole('option', { name: option, exact: typeof option === 'string' }).click();
  await expect(page.getByRole('listbox')).toHaveCount(0);
}

/** The comparison pickers label stages "<BD name> / <stage name>". */
export const compareStageA = (page: Page) => page.getByRole('combobox', { name: 'A: Before', exact: true });
export const compareStageB = (page: Page) => page.getByRole('combobox', { name: 'B: After', exact: true });
export const compareTab = (page: Page, name: string) => page.getByRole('tab', { name: new RegExp(`^${name}`) });

/** The BD library page: open its Export section (collapsed by default), generate the share code and return it. */
export async function generateShareCode(page: Page): Promise<string> {
  await page.locator('.shell-builds-button').click();
  await waitForPageTransition(page);
  const exportSection = page.locator('details.bd-export');
  if (!await exportSection.evaluate(element => (element as HTMLDetailsElement).open)) await exportSection.locator(':scope > summary').click();
  await page.getByRole('button', { name: 'Generate PoB code for this stage', exact: true }).click();
  const code = page.getByRole('textbox', { name: 'Share Code', exact: true });
  await expect(code).not.toHaveValue('');
  return code.inputValue();
}

const LANGUAGE_LABEL = { 'en-US': 'English', 'zh-TW': '繁體中文', 'zh-CN': '简体中文' } as const;
/** Switch the interface language through the Settings sheet ("Appearance & language"). */
export async function setLanguage(page: Page, lang: keyof typeof LANGUAGE_LABEL) {
  if (await page.evaluate(() => document.documentElement.lang) === lang) return;
  await page.locator('.shell-settings-button').click();
  await page.locator('#shell-language').click();
  await page.getByRole('option', { name: LANGUAGE_LABEL[lang], exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('lang', lang);
  await page.locator('.shell-settings').getByRole('button', { name: /^(Close|关闭|關閉)$/ }).click();
  await expect(page.locator('.shell-settings')).toHaveCount(0);
}

/**
 * A second, independent browser context for comparing a pointer-driven edit with a keyboard-driven one.
 * `browser.newContext` does not inherit the project's storage state, so pass it on: it carries the
 * language the specs rely on (`pobr-lang=en-US`).
 */
export function newControlContext(browser: Browser, viewport?: { width: number; height: number }) {
  const use = test.info().project.use;
  return browser.newContext({ baseURL: use.baseURL, storageState: use.storageState as never, ...(viewport ? { viewport } : {}) });
}

const CURRENT_TREE_META: { version?: string } = JSON.parse(readFileSync(dataFile('base/passive_tree_meta.json'), 'utf8'));
const CURRENT_TREE_NODES = new Set<number>(
  (JSON.parse(readFileSync(dataFile('base/passive_tree.json'), 'utf8')) as { skill: number }[]).map(node => node.skill),
);

/** Adapt a committed historical PoB build code to the active patch's tree version and surviving nodes. */
export function currentTreeCode(code: string, level?: number): string {
  let xml = inflateSync(Buffer.from(code.trim(), 'base64url')).toString('utf8');
  const filterList = (raw: string) => raw.split(',').map(s => s.trim()).filter(s => s && CURRENT_TREE_NODES.has(Number(s))).join(',');
  xml = xml.replace(/(<Spec\b[^>]*\bnodes=")([^"]*)(")/g, (_, a, list, b) => `${a}${filterList(list)}${b}`);
  xml = xml.replace(/(<WeaponSet[12]\b[^>]*\bnodes=")([^"]*)(")/g, (_, a, list, b) => `${a}${filterList(list)}${b}`);
  xml = xml.replace(/(<Spec\b[^>]*\btreeVersion=")[^"]*(")/g, `$1${CURRENT_TREE_META.version ?? '1_0'}$2`);
  if (level !== undefined) xml = xml.replace(/(<Build\b[^>]*\blevel=")[^"]*(")/, `$1${level}$2`);
  return deflateSync(xml).toString('base64url');
}
