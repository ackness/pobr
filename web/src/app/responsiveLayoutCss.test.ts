import { readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const readCss = (name: string) => readFileSync(fileURLToPath(new URL(`./${name}`, import.meta.url)), 'utf8');

describe('responsive layout CSS invariants', () => {
  it('declares shell-page inline-size containment on .shell-main so page container queries stay live', () => {
    const styles = readCss('styles.css');
    expect(styles).toMatch(/\.shell-main\s*\{[^}]*container:\s*shell-page\s*\/\s*inline-size/);
  });

  it('places short-viewport chrome compression after desktop container padding and excludes full-bleed tree', () => {
    const styles = readCss('styles.css');
    const shortViewport = styles.indexOf('@media (max-height: 820px)');
    const ultrawidePadding = styles.indexOf('@container shell-container (min-width: 130rem)');
    expect(shortViewport).toBeGreaterThan(ultrawidePadding);
    expect(styles.slice(shortViewport)).toMatch(/\.shell-main:not\(\.shell-page-tree\)\s*\{[^}]*padding-top:/);
  });

  it('inherits --tree-top-bar-bottom on both .asc-hint and .tree-edit-error so wrapped bars never overlap alerts', () => {
    const tree = readCss('pages-tree.css');
    const match = /([^{}]*--tree-top-bar-bottom:\s*inherit;[^}]*)/.exec(tree);
    expect(match).not.toBeNull();
    const ruleStart = tree.lastIndexOf('\n', match!.index - 1);
    const rule = tree.slice(ruleStart, match!.index + match![0].length);
    expect(rule).toContain('.asc-hint');
    expect(rule).toContain('.tree-edit-error');
  });

  it('lays out flasks and charms in the PoE2 bottom tray without mid-word character breaks on paper-doll labels', () => {
    const pages = readCss('pages.css');
    expect(pages).toMatch(/\.utility-row\.doll-utility\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1\.05fr\)\s+repeat\(3,\s*minmax\(0,\s*1fr\)\)\s+minmax\(0,\s*1\.05fr\)[^}]*grid-template-rows:\s*7\.15rem/);
    expect(pages).toMatch(/\.paper-doll\.doll-figure\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1\.05fr\)\s+minmax\(0,\s*\.95fr\)\s+minmax\(0,\s*1\.45fr\)/);
    expect(pages).toMatch(/\.squire-doll\s*\{[^}]*grid-template-columns:\s*repeat\(3,\s*minmax\(0,\s*1fr\)\)/);
    expect(pages).not.toMatch(/\.doll-item-(?:name|base)\s*\{[^}]*overflow-wrap:\s*anywhere/);
  });

  it('keeps the super-ultrawide three-column skills split above the 2560px workspace contract', () => {
    const skills = readCss('pages-skills.css');
    const blocks: { minRem: number; body: string }[] = [];
    const pattern = /@container\s+skills-page\s*\(\s*min-width:\s*(\d+)rem\s*\)\s*\{/g;
    for (let match = pattern.exec(skills); match; match = pattern.exec(skills)) {
      let depth = 1;
      let end = pattern.lastIndex;
      while (depth > 0 && end < skills.length) {
        if (skills[end] === '{') depth += 1;
        else if (skills[end] === '}') depth -= 1;
        end += 1;
      }
      blocks.push({ minRem: Number(match[1]), body: skills.slice(pattern.lastIndex, end - 1) });
    }
    const split = blocks.find(block => block.body.includes('.skill-support-section'));
    expect(split).toBeDefined();
    // At 2560px the skills content column caps at 132rem; the 3-column split must start strictly wider.
    expect(split!.minRem).toBeGreaterThan(132);
  });

  it('caps multi-column config option tracks at 48rem on wide and ultrawide containers', () => {
    const config = readCss('pages-config.css');
    expect(config).toMatch(/\.config-grid\s*\{\s*grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*48rem\)\)/);
    expect(config).toMatch(/\.config-grid\s*\{\s*grid-template-columns:\s*repeat\(3,\s*minmax\(0,\s*48rem\)\)/);
  });

  it('keeps compact overview KPI buttons aligned and scaled with their dd container', () => {
    const modes = readCss('display-modes.css');
    expect(modes).toMatch(/\[data-display-mode='compact'\]\s+\.ov-figure\s+dd\s+button\s*\{[^}]*font-size:\s*inherit;[^}]*text-align:\s*right;/);
    expect(modes).not.toMatch(/\[data-display-mode\]\s*:is\([^)]*\.up-title[^)]*\)/);
  });

  it('aligns config option rows in a grid with inline help when collapsed and full-width help when expanded', () => {
    const config = readCss('pages-config.css');
    const modes = readCss('display-modes.css');
    expect(config).toMatch(/\.config-option-row\s*\{[^}]*display:\s*grid;\s*grid-template-columns:\s*minmax\(0,\s*1fr\)\s+minmax\(7rem,\s*11rem\)\s+1\.75rem\s+minmax\(3rem,\s*auto\);/);
    expect(config).toMatch(/\.config-option-help\[open\]\s*\{[^}]*grid-column:\s*1\s*\/\s*-1;\s*grid-row:\s*2;/);
    expect(modes).toMatch(/\[data-display-mode='compact'\]\s+\.config-page\s+\.config-option-row\s*\{[^}]*grid-template-columns:/);
    expect(modes).toMatch(/\[data-display-mode='game'\]\s+\.config-page\s+\.config-option-row\s*>\s*\.config-option-help\s*\{[^}]*grid-column:\s*1\s*\/\s*-1;\s*grid-row:\s*2;/);
  });

  it('uses bottom dividers on trade position lists and resets overview resistance margin on narrow pages', () => {
    const trade = readCss('pages-trade.css');
    const styles = readCss('styles.css');
    expect(trade).toMatch(/\.trade-position\s*\{[^}]*border-bottom:\s*1px solid var\(--border\);/);
    expect(trade).not.toMatch(/\.trade-position:nth-child\(2\)/);
    expect(styles).toMatch(/@container\s+shell-page\s*\(max-width:\s*34rem\)\s*\{[^}]*\.ov-resistances\s*\{[^}]*margin-top:\s*0;/);
  });

  it('adapts narrow tree sidebar forms via @container tree-sidebar and avoids non-standard font weights', () => {
    const tree = readCss('pages-tree.css');
    expect(tree).toMatch(/@container\s+tree-sidebar\s*\(max-width:\s*23rem\)/);

    const appDir = fileURLToPath(new URL('.', import.meta.url));
    for (const file of readdirSync(appDir).filter(name => name.endsWith('.css'))) {
      const css = readCss(file);
      expect(css, `${file} should use standard font-weight steps`).not.toMatch(/font-weight:\s*(?:450|520|550|560|620|650|750)\b/);
    }
  });
});
