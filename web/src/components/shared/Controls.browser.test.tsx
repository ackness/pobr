import { useEffect, useRef, useState } from 'react';
import { describe, expect, it } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-react';
import type { GemCatalogEntry } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import type { Lang } from '../../lib/i18n';
import { GemPicker } from '../skills/GemPicker';
import '../skills/skills.css';
import { AppDialogsProvider, useAppDialogs } from './AppDialogs';
import { AppSelect } from './AppSelect';
import { UiProvider } from './UiContext';
import { AppButton, AppInput, AppSelectControl, AppTextarea } from './controls';
import { useSessionAction } from './useSessionAction';

const entries: GemCatalogEntry[] = [
  { skill_id: 'fire', name: 'Fireball', name_zh_cn: '火球', name_zh_tw: '火球', colour: 'int', tags: ['Spell', 'Projectile'] },
  { skill_id: 'ice', name: 'Ice Nova', name_zh_cn: '冰霜新星', name_zh_tw: '冰霜新星', colour: 'int', tags: ['Spell'] },
  { skill_id: 'lightning', name: 'Spark', name_zh_cn: '电球', name_zh_tw: '電球', colour: 'int', tags: ['Spell'] },
].map(entry => ({ ...entry, is_support: false, is_lineage: false, is_unique_only: false, active_effect_ids: [entry.skill_id] })) as GemCatalogEntry[];

function Fixture({ lang = 'en-US' }: { lang?: Lang }) {
  const [scope, setScope] = useState('stage-a');
  const [revision, setRevision] = useState(0);
  const [result, setResult] = useState('idle');
  useEffect(() => {
    const change = () => setScope(value => value === 'stage-a' ? 'stage-b' : 'stage-a');
    const edit = () => setRevision(value => value + 1);
    document.addEventListener('fixture-stage', change);
    document.addEventListener('fixture-edit', edit);
    return () => { document.removeEventListener('fixture-stage', change); document.removeEventListener('fixture-edit', edit); };
  }, []);
  return <div className="shell-root">
    <UiProvider lang={lang}><AppDialogsProvider scope={scope}>
      <Controls lang={lang} revision={revision} report={setResult} />
      <output aria-label="Result">{result}</output>
      <span aria-label="Stage">{scope}</span>
    </AppDialogsProvider></UiProvider>
  </div>;
}

function Controls({ lang, revision, report }: { lang: Lang; revision: number; report: (value: string) => void }) {
  const dialogs = useAppDialogs(lang);
  const capture = useSessionAction({ stateVersion: revision } as BuildSession);
  const [selected, setSelected] = useState('');
  const [choice, setChoice] = useState('a');
  const [checked, setChecked] = useState(false);
  const [gem, setGem] = useState('none');
  const file = useRef<HTMLInputElement>(null);
  const text = useRef<HTMLTextAreaElement>(null);
  return <main style={{ padding: 24, display: 'grid', gap: 16, maxWidth: 700 }}>
    <AppButton onClick={async () => { const valid = capture(); const yes = await dialogs.confirm('Remove this item?'); report(yes && valid() ? 'removed' : 'cancelled'); }}>Remove</AppButton>
    <AppButton onClick={async () => { const value = await dialogs.prompt('Loadout name', 'Original'); report(value ?? 'cancelled'); }}>Rename</AppButton>
    <AppButton title="Delete the gem" aria-label="Delete the gem">×</AppButton>
    <label>Enabled<AppInput id="enabled" type="checkbox" name="enabled" checked={checked}
      onChange={event => { setChecked(event.target.checked); report(`${event.currentTarget instanceof HTMLInputElement}:${event.currentTarget.id}:${event.currentTarget.checked}`); }} /></label>
    <form onSubmit={event => { event.preventDefault(); report(String(new FormData(event.currentTarget).get('slot'))); }}>
      <label>Slot
      <AppSelectControl id="slot" name="slot" value={selected} onChange={event => { setSelected(event.target.value); report(`${event.currentTarget instanceof HTMLSelectElement}:${event.currentTarget.value}`); }}>
        <option value="">None</option><optgroup label="Gear"><option value="ring">Ring</option><option value="shield" disabled>Shield</option></optgroup>
      </AppSelectControl></label>
      <AppButton type="submit">Submit slot</AppButton>
    </form>
    <AppSelect ariaLabel="Choice" value={choice} onChange={setChoice} options={[{ value: 'a', label: 'Alpha' }, { value: 'b', label: 'Beta', hint: 'Second option' }]} />
    <AppInput type="file" ref={file} hidden aria-label="File" onChange={event => report(event.target.files?.[0]?.name ?? 'empty')} />
    <AppButton onClick={() => file.current?.click()}>Choose file</AppButton>
    <AppTextarea ref={text} aria-label="Notes" />
    <AppButton onClick={() => text.current?.focus()}>Focus notes</AppButton>
    <GemPicker entries={entries} placeholder="Find a gem" disabled={false} lang={lang} onPick={setGem} />
    <output aria-label="Gem">{gem}</output>
  </main>;
}

describe('Shared controls and GemPicker', () => {
  it('scoped dialogs, native form events and refs', async () => {
    await page.viewport(1280, 900);
    await render(<Fixture />);
    const result = page.getByLabelText('Result');
    await page.getByRole('button', { name: 'Remove', exact: true }).click();
    const confirm = page.getByRole('alertdialog');
    await expect.element(confirm).toBeVisible();
    expect(getComputedStyle(confirm.element()).position).toBe('fixed');
    await expect.element(confirm.getByRole('button', { name: 'Cancel', exact: true })).toHaveFocus();
    await userEvent.keyboard('{Escape}');
    await expect.element(result).toHaveTextContent('cancelled');
    await expect.element(page.getByRole('button', { name: 'Remove', exact: true })).toHaveFocus();

    await page.getByRole('button', { name: 'Remove', exact: true }).click();
    document.dispatchEvent(new Event('fixture-stage'));
    await expect.element(confirm).not.toBeInTheDocument();
    await expect.element(result).toHaveTextContent('cancelled');

    await page.getByRole('button', { name: 'Remove', exact: true }).click();
    document.dispatchEvent(new Event('fixture-edit'));
    await confirm.getByRole('button', { name: 'Confirm', exact: true }).click();
    await expect.element(result).toHaveTextContent('cancelled');

    await page.getByRole('button', { name: 'Remove', exact: true }).click();
    await confirm.getByRole('button', { name: 'Confirm', exact: true }).click();
    await expect.element(result).toHaveTextContent('removed');

    await page.getByRole('button', { name: 'Rename', exact: true }).click();
    const prompt = page.getByRole('dialog');
    await expect.element(prompt.getByRole('textbox')).toHaveFocus();
    await expect.element(prompt.getByRole('textbox')).toHaveValue('Original');
    await prompt.getByRole('textbox').fill('New name');
    await userEvent.keyboard('{Enter}');
    await expect.element(result).toHaveTextContent('New name');

    await page.getByLabelText('Enabled', { exact: true }).click();
    await expect.element(result).toHaveTextContent('true:enabled:true');
    await page.getByRole('combobox', { name: 'Slot', exact: true }).click();
    await page.getByRole('option', { name: 'Ring', exact: true }).click();
    await expect.element(result).toHaveTextContent('true:ring');
    await page.getByRole('button', { name: 'Submit slot' }).click();
    await expect.element(result).toHaveTextContent('ring');

    const choice = page.getByRole('combobox', { name: 'Choice' });
    (choice.element() as HTMLElement).focus();
    await userEvent.keyboard('{Enter}');
    await page.getByRole('option', { name: /Beta/ }).click();
    await expect.element(choice).toHaveTextContent('Beta');
    await expect.element(choice).toHaveFocus();

    await page.getByRole('button', { name: 'Focus notes' }).click();
    await expect.element(page.getByRole('textbox', { name: 'Notes' })).toHaveFocus();

    const fileInput = page.getByLabelText('File', { exact: true }).element() as HTMLInputElement;
    const transfer = new DataTransfer();
    transfer.items.add(new File(['{}'], 'build.json', { type: 'application/json' }));
    fileInput.files = transfer.files;
    fileInput.dispatchEvent(new Event('change', { bubbles: true }));
    await expect.element(result).toHaveTextContent('build.json');
    expect(document.querySelectorAll('[title]')).toHaveLength(0);
  });

  for (const lang of ['en-US', 'zh-CN', 'zh-TW'] as const) {
    it(`gem picker preserves multilingual search, IME and keyboard (${lang})`, async () => {
      await page.viewport(390, 844);
      await render(<Fixture lang={lang} />);
      const input = page.getByRole('combobox', { name: 'Find a gem' });
      const gem = page.getByLabelText('Gem', { exact: true });

      await input.fill('Fireball');
      const popover = document.querySelector('.gem-picker-popover')!;
      await expect.element(page.elementLocator(popover)).toBeVisible();
      expect(popover.getBoundingClientRect().width).toBeLessThanOrEqual(390);
      expect(document.querySelectorAll('[role="option"]')).toHaveLength(1);

      input.element().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', isComposing: true, bubbles: true }));
      await expect.element(gem).toHaveTextContent('none');
      await userEvent.keyboard('{Enter}');
      await expect.element(gem).toHaveTextContent('fire');
      await expect.element(input).toHaveFocus();
      await expect.element(input).toHaveValue('');

      await input.fill('电球');
      await expect.poll(() => document.querySelectorAll('[role="option"]').length).toBe(1);
      await input.fill('電球');
      await expect.poll(() => document.querySelectorAll('[role="option"]').length).toBe(1);
      await userEvent.keyboard('{Enter}');
      await expect.element(gem).toHaveTextContent('lightning');

      // Home returns to the first localized name: 冰霜新星 in zh-CN, Fireball/火球 otherwise,
      // and a stationary cursor parked over another option does not hijack keyboard navigation.
      await userEvent.keyboard('{ArrowDown}');
      await expect.element(input).toHaveAttribute('aria-expanded', 'true');
      const option = (index: number) => page.getByRole('option').nth(index);
      await expect.element(option(0)).toHaveAttribute('aria-selected', 'true');
      await userEvent.keyboard('{ArrowDown}');
      await expect.element(option(1)).toHaveAttribute('aria-selected', 'true');
      await option(2).hover();
      await expect.element(option(2)).toHaveAttribute('aria-selected', 'true');
      await userEvent.keyboard('{Home}');
      await expect.element(option(0)).toHaveAttribute('aria-selected', 'true');
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      await expect.element(option(0)).toHaveAttribute('aria-selected', 'true');
      expect(input.element().getAttribute('aria-activedescendant')).toBe(option(0).element().id);
      await userEvent.keyboard('{Enter}');
      await expect.element(gem).toHaveTextContent(lang === 'zh-CN' ? 'ice' : 'fire');

      await input.fill('Ice');
      await page.getByRole('option').click();
      await expect.element(input).toHaveFocus();
      await expect.element(gem).toHaveTextContent('ice');
    });
  }
});
