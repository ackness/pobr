import { useId, useState } from 'react';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useItemDisplayNames } from '../../hooks/useLocalizedLines';
import { useHeadlineDamage } from '../../hooks/useMainMinion';
import type { EquipmentFit } from '../../lib/equipmentFitting';
import { bindT, slotLabel, statNameLabel, type Lang } from '../../lib/i18n';
import { upgradeT } from '../../lib/upgradeText';
import { craftT } from '../../lib/itemCraftingText';
import { formatSignedNumber } from '../../lib/statDisplay';
import { ItemAffixEditor } from '../affixes/ItemAffixEditor';
import { AppButton } from '../shared/controls';
import { UnincludedModifiers } from '../shared/UnincludedModifiers';
import { ItemDisplay } from './ItemDisplay';
import { SwapGainCard } from './SwapGainCard';

export function fitError(reason: string, lang: Lang) {
  if (reason === 'unknown-required-level') return craftT(lang, 'unknownRequirement');
  if (reason === 'no-compatible-slot') return bindT(lang)('items.noFit');
  if (reason === 'weapon-type') return bindT(lang)('items.weaponFit');
  if (reason === 'weapon-pair-unverified') return bindT(lang)('items.weaponPairUnverified');
  const keys = { 'wrong-slot': 'wrongSlot', 'item-level': 'itemLevel', 'unknown-base': 'unknownBase',
    'invalid-item': 'invalidItem', 'unidentified-item': 'unidentified', 'augment-limit': 'augmentLimit', 'invalid-augments': 'augmentInvalid' } as const;
  return Object.hasOwn(keys, reason) ? upgradeT(lang, keys[reason as keyof typeof keys]) : reason;
}

/** A temporary part of the current item's details, never a separate workspace. */
export function ItemFit({ session, lang, input, onCompare, onReset, report, pending, error, onApply, onClose, preferred, nameOf }: {
  session: BuildSession; lang: Lang; input: string | null; onCompare: (text: string) => void; onReset: () => void;
  report: EquipmentFit | null; pending: boolean; error: string | null; onApply: (slot: string, text: string) => void;
  onClose: () => void; preferred: string | null; nameOf: (slot: string) => string | null;
}) {
  const tt = bindT(lang), id = useId();
  const [text, setText] = useState(input ?? '');
  const [choice, setChoice] = useState<string | null>(null);
  const damage = useHeadlineDamage(session.calc, lang);
  const [candidateName] = useItemDisplayNames([report?.text], lang);
  const rows = report?.positions ?? [];
  const selected = rows.find(row => row.slot === choice) ?? rows.find(row => row.slot === preferred) ?? rows[0];
  const change = (value: string) => { setText(value); setChoice(null); onReset(); };
  const delta = (row: typeof rows[number], stat: string) => {
    const a = report?.before.find(s => s.id === stat)?.value, b = row.after.find(s => s.id === stat)?.value;
    return typeof a === 'number' && typeof b === 'number' ? formatSignedNumber(b - a) : '—';
  };
  return <section className="item-fit" aria-label={tt('items.tryOn')}
    onKeyDown={event => { if (event.key === 'Escape' && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) { event.stopPropagation(); onClose(); } }}>
    {input !== null && <div className="item-editor">
      <label htmlFor={id}>{upgradeT(lang, 'itemText')}</label>
      <ItemAffixEditor id={id} rows={4} autoFocus value={text} lang={lang} label={upgradeT(lang, 'itemText')}
        placeholder={upgradeT(lang, 'pastePlaceholder')} onChange={change} onItemPaste={onCompare} />
    </div>}
    {pending && <p className="items-hint" role="status">{upgradeT(lang, 'comparingPositions')}</p>}
    {error && <p className="calc-error" role="alert">{fitError(error, lang)}</p>}
    {report && selected && <>
      <p className="fit-caption"><strong>{tt('items.trying', { name: candidateName || report.text.split('\n')[1] || '' })}</strong> · {tt('items.notEquipped')}</p>
      {rows.length > 1 ? <div className="fit-targets" role="group" aria-label={upgradeT(lang, 'chooseReplacement')}>
        {rows.map(row => <AppButton key={row.slot} aria-pressed={row.slot === selected.slot} onClick={() => setChoice(row.slot)}>
          <span>{slotLabel(lang, row.slot)} · {nameOf(row.slot) ?? tt('items.empty')}</span>
          <small>{row.charmLimit !== undefined ? tt('items.charmOverLimitShort', { limit: row.charmLimit })
            : row.unchecked ? tt('items.utilityUnselectedShort')
            : `${damage.label} ${delta(row, damage.stat)} · ${statNameLabel(lang, 'TotalEHP')} ${delta(row, 'TotalEHP')}`}</small>
        </AppButton>)}
      </div> : <p className="items-hint">{slotLabel(lang, selected.slot)} · {nameOf(selected.slot) ?? tt('items.empty')}</p>}
      {report.rejected?.map(row => <p key={row.slot} className="items-hint">{slotLabel(lang, row.slot)} · {fitError(row.reason, lang)}</p>)}
      {selected.charmLimit !== undefined && <p className="items-hint">{tt(selected.outsidePack ? 'items.charmOutsidePack' : 'items.charmOverLimit', { slot: slotLabel(lang, selected.slot), limit: selected.charmLimit })}</p>}
      {selected.unchecked && <p className="items-hint">{tt(selected.slot.startsWith('Flask ') ? 'items.flaskUnselected' : 'items.utilityUnselected', { slot: slotLabel(lang, selected.slot) })}</p>}
      <SwapGainCard before={report.before} after={selected.after} lang={lang} damage={damage} />
      {input !== null && <details><summary className="disclosure">{upgradeT(lang, 'parsedItem')}</summary><ItemDisplay text={report.text} lang={lang} /></details>}
      {selected.limitWarning && <p className="items-hint">{upgradeT(lang, 'augmentUnverified')}</p>}
      {!!selected.unsupported.length && <details><summary className="disclosure">{upgradeT(lang, 'incomplete')}</summary><UnincludedModifiers lines={selected.unsupported} lang={lang} /></details>}
    </>}
    <div className="item-editor-actions">
      {report && selected ? <AppButton className="button-primary" disabled={session.busy} onClick={() => onApply(selected.slot, report.text)}>
        {tt(selected.charmLimit !== undefined || (selected.unchecked && selected.slot.startsWith('Charm ')) ? 'items.placeAt' : 'items.equipAt', { slot: slotLabel(lang, selected.slot) })}</AppButton>
        : input !== null && <AppButton disabled={!text.trim() || pending || session.busy} onClick={() => onCompare(text)}>{tt('items.tryOn')}</AppButton>}
      <AppButton onClick={onClose}>{tt('common.cancel')}</AppButton>
    </div>
  </section>;
}
