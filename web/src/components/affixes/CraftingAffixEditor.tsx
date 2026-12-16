import { compileSearchTerms, matchesSearchTerms, normalizedSearchFields } from '../../lib/searchMatch';
import { useEntryTranslations, useSearchAliases } from '../../hooks/useSearchAliases';
import { useChineseScriptVersion } from '../../hooks/useChineseScriptVersion';
import { AppButton, AppInput } from '../shared/controls';
import { Toggle, ToggleGroup } from '../ui/toggle';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { ItemLineJson } from '../../api/types';
import { bindT, type Lang } from '../../lib/i18n';
import { lineText, shownLines } from '../../lib/continuedLines';
import type { TradeBase, TradeCatalog } from '../../lib/tradeOptimizer';
import { useLocalizedLines } from '../../hooks/useLocalizedLines';
import { affixRequiredLevel, affixRollLines, affixTier, availableAffixes, buildAffixItem, createAffixDraft, editableAffixPool, validateAffixDraft, type AffixDraft } from '../../lib/marketAffixEditor';
import { affixT } from '../../lib/marketAffixText';
import { AppSelect } from '../shared/AppSelect';
import { AppRange } from '../shared/AppRange';
import './craftingAffixEditor.css';
const EMPTY_LINES: string[] = [];


/** Draft edits are local to the candidate; only the caller can run or apply a comparison. */
export function CraftingAffixEditor({ text, base, lines, catalog, characterLevel, lang, disabled, onCompare, onDirtyChange, initiallyOpen = false, compareLabel }: {
  text: string; base: TradeBase; lines: ItemLineJson[]; catalog: TradeCatalog; characterLevel: number; lang: Lang; disabled: boolean;
  initiallyOpen?: boolean; compareLabel?: string;
  onCompare: (text: string) => void; onDirtyChange: (dirty: boolean) => void;
}) {
  const t = (key: Parameters<typeof affixT>[1]) => affixT(lang, key);
  const abyss = bindT(lang)('trade.source.desecrated');
  const scriptVersion = useChineseScriptVersion();
  const pool = useMemo(() => editableAffixPool(catalog, base), [catalog, base]);
  const labels = useMemo(() => [...new Set(pool.flatMap(mod => mod.lines))], [pool]);
  const labelEntries = useMemo(() => labels.map(line => [line]), [labels]);
  const translated = useEntryTranslations(labelEntries, lang);
  const aliases = useMemo(() => new Map(labels.map((line, index) => [line, lineText(line, translated[index])])), [labels, translated]);
  const tiers = useMemo(() => new Map(pool.map(mod => [mod.id, affixTier(mod, pool)])), [pool]);
  const initial = useMemo(() => createAffixDraft(text, base, lines, pool, aliases), [text, base, lines, pool, aliases]);
  const [draft, setDraft] = useState<AffixDraft | null>(null);
  const [query, setQuery] = useState('');
  const [kind, setKind] = useState<'prefix' | 'suffix'>('prefix');
  const [picked, setPicked] = useState('');
  const [replacing, setReplacing] = useState<string | undefined>();
  const current = draft ?? initial;
  const [error, setError] = useState('');
  const nextId = useRef(0);
  const selectedMods = current.rows.flatMap(row => pool.find(mod => mod.id === row.modId) ?? []);
  const issue = validateAffixDraft(current, pool, characterLevel);
  const modLines = useMemo(() => pool.map(mod => mod.lines), [pool]);
  const alternate = useSearchAliases(modLines, query, lang);
  const searchIndex = useMemo(() => {
    void scriptVersion;
    return new Map(pool.map((mod, i) => [mod.id, normalizedSearchFields(mod.id, mod.desecrated ? abyss : '', ...mod.lines, ...mod.lines.map(line => aliases.get(line)), alternate[i])]));
  }, [pool, aliases, alternate, scriptVersion, abyss]);
  const eligible = useMemo(() => availableAffixes(current, pool, characterLevel, replacing), [current, pool, characterLevel, replacing]);
  const options = useMemo(() => {
    void scriptVersion;
    const terms = compileSearchTerms(query);
    return eligible
      .filter(mod => mod.kind === kind && (!terms.length || matchesSearchTerms(searchIndex.get(mod.id) ?? '', terms)))
      .sort((a, b) => a.group.localeCompare(b.group) || b.level - a.level || a.id.localeCompare(b.id));
  }, [eligible, kind, query, searchIndex, scriptVersion]);
  const choice = options.find(mod => mod.id === picked);
  const selectedLines = useMemo(() => current.rows.flatMap(row => row.edited && row.modId
    ? affixRollLines(pool.find(mod => mod.id === row.modId)!, row.roll) : row.original), [current.rows, pool]);
  const displayed = useLocalizedLines(selectedLines, lang);
  const previewLines = useMemo(() => choice ? affixRollLines(choice) : EMPTY_LINES, [choice]);
  const preview = useLocalizedLines(previewLines, lang);
  const ranges = useLocalizedLines(choice?.roll_lines ?? EMPTY_LINES, lang);
  useEffect(() => () => onDirtyChange(false), [onDirtyChange]);
  const update = (value: AffixDraft) => { setDraft(value); setError(''); onDirtyChange(true); };
  let lineOffset = 0;
  const add = () => {
    if (!choice) return;
    const row = { key: replacing ?? `new-${++nextId.current}`, modId: choice.id,
      indices: current.rows.find(row => row.key === replacing)?.indices ?? [], original: [], roll: 0.5, edited: true };
    update({ ...current, rows: replacing ? current.rows.map(existing => existing.key === replacing ? row : existing) : [...current.rows, row] });
    setReplacing(undefined); setPicked('');
  };
  return <details className="replacement-affix-editor" open={initiallyOpen || undefined}>
    <summary className="disclosure" data-disclosure-level="group">{t('title')}</summary>
    <p className="affix-editor-hint">{t('hint')}</p>
    {current.locked ? <p className="affix-editor-warning">{t(current.locked)}</p> : !pool.length ? <p>{t('dataMissing')}</p> : <>
      <div className="affix-editor-meta"><label>{t('itemLevel')}<AppInput type="number" min="1" max="100" value={current.itemLevel ?? ''} disabled={disabled}
        onChange={event => update({ ...current, itemLevel: event.target.value === '' ? null : Number(event.target.value) })} /></label>
        {(['prefix', 'suffix'] as const).map(type => <span key={type}>{t(type)} <b>{selectedMods.filter(mod => mod.kind === type).length} / {current.limit}</b></span>)}
      </div>
      {current.itemLevel === null && <p className="affix-editor-warning">{t('missingLevel')}</p>}
      {current.rows.some(row => !row.modId) && <p className="affix-editor-warning">{t('unknown')}</p>}
      <div className="affix-editor-rows">{current.rows.map(row => {
        const mod = pool.find(candidate => candidate.id === row.modId);
        const length = row.edited && mod ? mod.lines.length : row.original.length;
        const lines = shownLines(selectedLines.slice(lineOffset, lineOffset + length), displayed.slice(lineOffset, lineOffset + length)); lineOffset += length;
        return <article className="affix-editor-row" key={row.key} data-affix-id={row.modId}>
          <div className="affix-editor-row-heading"><span>{mod?.desecrated && `${abyss} · `}{mod ? `${t(mod.kind)} · T${tiers.get(mod.id)}` : t('unresolved')}</span>
            <div><AppButton disabled={disabled || row.fractured} onClick={() => { setReplacing(row.key); if (mod) setKind(mod.kind); setPicked(''); }}>{t('replace')}</AppButton>
              <AppButton disabled={disabled || row.fractured} aria-label={`${t('remove')}: ${lines.join(' ')}`} onClick={() => { update({ ...current, rows: current.rows.filter(existing => existing.key !== row.key) }); if (replacing === row.key) setReplacing(undefined); }}>{t('remove')}</AppButton></div></div>
          {lines.map((line, index) => <p key={index}>{line}</p>)}
          {row.fractured && <p className="affix-editor-hint">{t('fractured')}</p>}
          {mod && !row.fractured && <div className="affix-editor-roll"><span>{row.edited ? `${t('range')} · ${Math.round(row.roll * 100)}%` : t('current')}</span>
            <ToggleGroup className="segmented segmented--sm" aria-label={t('range')}
              value={row.edited && ([0, 0.5, 1] as number[]).includes(row.roll) ? [String(row.roll)] : []}
              deselectable={false} disabled={disabled}
              onValueChange={([next]) => {
                if (next === undefined) return;
                const roll = Number(next);
                update({ ...current, rows: current.rows.map(existing => existing.key === row.key ? { ...existing, edited: true, roll } : existing) });
              }}>
              {([0, 0.5, 1] as const).map(roll => <Toggle key={roll} value={String(roll)}>{t(roll === 0 ? 'minimum' : roll === 1 ? 'maximum' : 'midpoint')}</Toggle>)}
            </ToggleGroup>
            {row.edited && <AppRange min={0} max={100} step={1} value={row.roll * 100} disabled={disabled} aria-label={`${t('range')}: ${mod.id}`}
              onValueChange={value => update({ ...current, rows: current.rows.map(existing => existing.key === row.key ? { ...existing, roll: value / 100 } : existing) })} />}
          </div>}
        </article>;
      })}</div>
      <div className="affix-editor-add">
        <ToggleGroup className="affix-editor-kind segmented segmented--sm" aria-label={t('choose')}
          value={[kind]} deselectable={false} disabled={disabled}
          onValueChange={([next]) => { if (next === 'prefix' || next === 'suffix') { setKind(next); setPicked(''); } }}>
          {(['prefix', 'suffix'] as const).map(type => <Toggle key={type} value={type}>{t(type)}</Toggle>)}
        </ToggleGroup>
        {replacing && <p>{t('replace')} <AppButton onClick={() => { setReplacing(undefined); setPicked(''); }}>{t('reset')}</AppButton></p>}
        <AppInput type="search" value={query} placeholder={t('search')} aria-label={t('search')} onChange={event => setQuery(event.target.value)} />
        <AppSelect value={choice?.id ?? ''} placeholder={t('choose')} ariaLabel={t('choose')} disabled={disabled || !options.length}
          options={options.map(mod => ({ value: mod.id, label: `${mod.desecrated ? abyss + ' · ' : ''}${mod.lines.map(line => aliases.get(line) ?? line).join(' / ')} · T${tiers.get(mod.id)}`,
            hint: `${t('itemLevel')} ${mod.level} · ${t('requirement')} ${Math.max(base.level, affixRequiredLevel(mod.level))}` }))} onChange={setPicked} />
        {!options.length && <p className="affix-editor-hint">{t('noOptions')}</p>}
        {!!preview.length && <div className="affix-editor-preview">{shownLines(choice?.roll_lines ?? [], ranges).map((line, index) => <p key={`range-${index}`}>{t('range')}: {line}</p>)}<small>{t('midpoint')}</small>{shownLines(previewLines, preview).map((line, index) => <p key={index}>{line}</p>)}</div>}
        <AppButton className="trade-primary" disabled={disabled || !choice} onClick={add}>{t(replacing ? 'replace' : 'add')}</AppButton>
      </div>
      <p className="affix-editor-hint">{t('estimate')}</p>
      {!!draft && issue && issue !== 'unknown' && <p className="affix-editor-warning">{t(issue as Parameters<typeof affixT>[1])}</p>}
      {error && <p role="alert" className="affix-editor-warning">{error}</p>}
      <div className="affix-editor-actions"><AppButton className="trade-primary" disabled={disabled || !draft || !!issue} onClick={() => {
        try { onCompare(buildAffixItem(current, pool, characterLevel)); } catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)); }
      }}>{compareLabel ?? t('compare')}</AppButton><AppButton disabled={!draft || disabled} onClick={() => { setDraft(null); setReplacing(undefined); setPicked(''); setError(''); onDirtyChange(false); }}>{t('reset')}</AppButton></div>
    </>}
  </details>;
}
