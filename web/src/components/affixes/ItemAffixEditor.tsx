import { useEffect, useState, type Ref } from 'react';
import { getBackend } from '../../api/backend';
import { linesToTranslate, localizedLines, translateLineBatch } from '../../hooks/useLocalizedLines';
import { craftT } from '../../lib/itemCraftingText';
import { itemBaseRequest } from '../../lib/itemLineLocalization.mjs';
import { bindT, type Lang } from '../../lib/i18n';
import { editedProperty, editSourceText, isFracturedLine, isItemModifier, itemEditRows, renderEditRows, sourceRecords, writeItemEdits } from '../../lib/itemTextEdit';
import { AppButton, AppInput, AppTextarea } from '../shared/controls';
import { Toggle, ToggleGroup } from '../ui/toggle';
import './itemAffixEditor.css';

export interface ItemAffixEditorProps {
  value: string;
  lang: Lang;
  label: string;
  rows?: number;
  id?: string;
  autoFocus?: boolean;
  sourceRef?: Ref<HTMLTextAreaElement>;
  /** Replaces the whole draft on paste when the caller provides a clipboard workflow. */
  onItemPaste?: (text: string) => void;
  placeholder?: string;
  onChange: (value: string) => void;
}

/** Edits are applied to the original source. Freeze the row model while typing, including during IME composition. */
export function ItemAffixEditor(props: ItemAffixEditorProps) {
  const { value, lang, label, onChange } = props;
  const tt = bindT(lang);
  const [mode, setMode] = useState<'rows' | 'source'>(() => value.trim() && lang !== 'en-US' ? 'rows' : 'source');
  const [base, setBase] = useState(value);
  const [revision, setRevision] = useState(0);
  // The last value this editor produced or adopted; a parent echoing our own edit keeps the row model.
  const [seen, setSeen] = useState({ value, lang });
  if (value !== seen.value || lang !== seen.lang) {
    setSeen({ value, lang });
    setBase(value);
    setRevision(revision + 1);
  }
  const change = (next: string) => { setSeen({ value: next, lang }); onChange(next); };
  return <div className="item-text-editor" role="group" aria-label={label}>
    <ToggleGroup className="segmented segmented--sm" aria-label={tt('items.editMode')}
      value={[mode]} deselectable={false}
      onValueChange={([next]) => {
        if (next !== 'rows' && next !== 'source') return;
        if (mode === next) return;
        setBase(value); setRevision(revision + 1); setMode(next);
      }}>
      {(['rows', 'source'] as const).map(option => <Toggle key={option} value={option}
        disabled={option === 'rows' && !value.trim() && mode !== 'rows'}>
        {tt(option === 'rows' ? 'items.editLines' : 'common.originalText')}
      </Toggle>)}
    </ToggleGroup>
    {mode === 'source' ? <AppTextarea rows={props.rows ?? 8} id={props.id} ref={props.sourceRef} autoFocus={props.autoFocus} spellCheck={false} aria-label={label} value={value}
      onPaste={event => {
        const box = event.currentTarget;
        if (!props.onItemPaste && (box.selectionStart !== 0 || box.selectionEnd !== box.value.length)) return;
        const pasted = event.clipboardData.getData('text/plain');
        if (!pasted) return;
        event.preventDefault();
        change(pasted);
        props.onItemPaste?.(pasted);
      }}
      placeholder={props.placeholder} onChange={event => change(editSourceText(value, event.target.value))} />
      : <ItemFields key={revision} base={base} lang={lang} onChange={change} />}
  </div>;
}

function ItemFields({ base, lang, onChange }: { base: string; lang: Lang; onChange: (text: string) => void }) {
  const tt = bindT(lang);
  const [rows, setRows] = useState<Awaited<ReturnType<typeof renderEditRows>> | null>(null);
  const [edits, setEdits] = useState<Map<number, string | null>>(new Map());
  const [added, setAdded] = useState<string[]>([]);
  useEffect(() => {
    let active = true;
    getBackend().then(async backend => {
      const rows = itemEditRows(base, await backend.classifyItemLines(base));
      const fields = await renderEditRows(base, rows, async input => {
        if (lang === 'en-US') return input;
        const sent = linesToTranslate(input, lang);
        const values = await translateLineBatch(sent, lang, backend).catch(() => []);
        return localizedLines(input, lang, values);
      });
      // A base line is a base identity, not a modifier: name it like the rest of the UI does.
      const bases = fields.filter(row => row.line?.kind === 'base');
      if (lang !== 'en-US' && bases.length) {
        const names = await backend.translateNames(bases.map(row => itemBaseRequest(row.text, base)), lang).catch(() => []);
        bases.forEach((row, i) => { if (names[i]) row.display = names[i]; });
      }
      return fields;
    }).catch(() => itemEditRows(base, []).map(row => ({ ...row, display: row.text })))
      .then(result => { if (active) setRows(result); });
    return () => { active = false; };
  }, [base, lang]);
  if (!rows) return <p role="status">{tt('common.loading')}</p>;
  const records = sourceRecords(base);
  return <div className="item-edit-fields">
    {rows.map(row => {
      const line = row.line;
      const locked = isFracturedLine(line, records[row.start].body);
      const label = locked ? tt('itemDisplay.fractured')
        : line?.affix ? tt(line.affix === 'prefix' ? 'itemDisplay.prefix' : 'itemDisplay.suffix')
        : line?.kind === 'implicit' ? tt('itemDisplay.implicit') : line?.kind === 'rune' ? tt('itemDisplay.rune')
        : line && ['explicit', 'enchant'].includes(line.kind) ? tt('calcs.modifier') : tt('itemDisplay.details');
      if (edits.get(row.start) === null) return null;
      const initial = row.display;
      const value = edits.get(row.start) ?? initial;
      const property = line?.kind === 'struct' ? initial.match(/^([^:：]+[:：]\s*)(.*)$/) : null;
      const originalProperty = property ? records[row.start].body : undefined;
      const change = (next: string | null) => {
        const changed = new Map(edits);
        if (next === initial) changed.delete(row.start); else changed.set(row.start, next);
        setEdits(changed);
        onChange(writeItemEdits(base, rows, changed, added));
      };
      if (/^(?:Rarity|稀有度)\s*[:：]/i.test(row.text)) {
        return <div key={row.start} className="item-edit-field"><span>{craftT(lang, 'rarity')}</span>
          <strong>{initial.replace(/^[^:：]+[:：]\s*/, '')}</strong></div>;
      }
      const caption = property ? property[1].replace(/[:：]\s*$/, '') : line?.kind === 'base' ? craftT(lang, 'base') : label;
      const description = `${caption} · ${row.start + 1}`;
      const field = { 'aria-label': description, readOnly: locked, spellCheck: false, value: property ? value.replace(/^[^:：]+[:：][ \t]*/, '') : value,
        onChange: (event: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => {
          const next = event.target.value;
          change(property && originalProperty ? (next === property[2] ? initial : editedProperty(originalProperty, next)) : next);
        } };
      return <div key={row.start} className="item-edit-field"><span>{caption}{line?.tier ? ` · T${line.tier}` : ''}</span>
        {row.end - row.start > 1 || initial.includes('\n')
          ? <AppTextarea rows={Math.max(2, row.end - row.start)} {...field} /> : <AppInput {...field} />}
        {line?.kind === 'explicit' && isItemModifier(line) && <AppButton type="button" className="item-edit-remove" disabled={locked}
          aria-label={`${tt('items.removeLine')} · ${row.start + 1}`} title={tt('items.removeLine')} onClick={() => change(null)}>×</AppButton>}
      </div>;
    })}
    {added.map((value, i) => <label key={i} className="item-edit-field"><span>{tt('calcs.modifier')}</span>
      <AppInput autoFocus value={value} spellCheck={false}
        onChange={event => { const next = added.map((old, j) => i === j ? event.target.value : old); setAdded(next); onChange(writeItemEdits(base, rows, edits, next)); }} />
    </label>)}
    <AppButton type="button" onClick={() => setAdded([...added, ''])}>{tt('items.addModifier')}</AppButton>
  </div>;
}
