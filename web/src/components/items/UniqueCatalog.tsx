import { charmSlotCap, DOLL_SLOTS, squireSlotsFor, utilitySlotsFor } from '../../lib/equipmentSlots';
import { allEquippedItems } from '../../lib/weaponSets';
import { normalizedSearchFields } from '../../lib/searchMatch';
import { useEntryTranslations, useSearchAliases } from '../../hooks/useSearchAliases';
import { useChineseScriptVersion } from '../../hooks/useChineseScriptVersion';
import { colon } from '../../app/text';
import { AppButton, AppInput } from '../shared/controls';
import { useEffect, useMemo, useRef, useState } from 'react';
import { getBackend } from '../../api/backend';
import type { UniqueDraft, UniqueEntry, UniqueSelection } from '../../api/uniques';
import type { CraftingMetadata } from '../../api/itemCrafting';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useLocalizedLines, useLocalizedNames } from '../../hooks/useLocalizedLines';
import { lineText } from '../../lib/continuedLines';
import { bindT, slotLabel, type Lang } from '../../lib/i18n';
import { itemClassName, itemClassLabel, itemNameLabel } from '../../lib/itemCrafting';
import { craftT } from '../../lib/itemCraftingText';
import { basesForSlot, loadTradeCatalog, type TradeCatalog } from '../../lib/tradeOptimizer';
import { resolvedUniqueRolls, defaultUniqueSelection, filterUniques, importedUniques, selectUniqueVersion, uniqueGroups, uniqueOptions, uniquePreviewCatalog, uniqueRolls, type CatalogUnique } from '../../lib/uniqueCatalog';
import { uniqueT } from '../../lib/uniqueCatalogText';
import { AppSelect } from '../shared/AppSelect';
import { AppRange } from '../shared/AppRange';
import { ItemDraftWorkbench } from './ItemDraftWorkbench';
import { ItemArtFrame } from './Poe2ItemFrame';
import { resolveItemArt, useArtManifest } from '../../lib/artAtlas';
import './itemCrafter.css';


export function UniqueCatalog({ session, lang, selectedSlot, onJewelDraft }: {
  session: BuildSession; lang: Lang; selectedSlot?: string | null; onJewelDraft?: (text: string) => void;
}) {
  const t = (key: Parameters<typeof uniqueT>[1]) => uniqueT(lang, key);
  const manifest = useArtManifest();
  const scriptVersion = useChineseScriptVersion();
  const [source, setSource] = useState<{ entries: UniqueEntry[]; catalog?: TradeCatalog; game: CraftingMetadata } | null>(null);
  const [error, setError] = useState(false);
  const [query, setQuery] = useState('');
  const [itemClass, setItemClass] = useState('');
  // Null follows slot inspection; any catalogue interaction pins the filter.
  const [slot, setSlot] = useState<string | null>(null);
  const cap = charmSlotCap(session.calc?.stats);
  const squireSlots = useMemo(() => squireSlotsFor(session.allocatedNodes, session.socketGroups, session.squireItems ?? []), [session.allocatedNodes, session.socketGroups, session.squireItems]);
  const slots = useMemo(() => [...DOLL_SLOTS, ...squireSlots, ...utilitySlotsFor(cap, session.flasks), 'Jewel@catalogue'], [cap, squireSlots, session.flasks]);
  const currentSlot = slot ?? (selectedSlot && slots.includes(selectedSlot) ? selectedSlot : '');
  const [picked, setPicked] = useState<number | string | null>(null);
  const [installed, setInstalled] = useState<{ entry: CatalogUnique; scope: BuildSession['calculationScope']; revision: number }>();
  const jewelsOnly = !!onJewelDraft;
  useEffect(() => {
    let cancelled = false;
    getBackend().then(async backend => {
      const [entries, catalog, game] = await Promise.all([
        backend.uniqueCatalog(), jewelsOnly ? undefined : loadTradeCatalog(), backend.itemCraftingCatalog(),
      ]);
      if (!cancelled) setSource({ entries: jewelsOnly ? entries.filter(e => e.item_type === 'jewel') : entries,
        catalog: catalog && uniquePreviewCatalog(entries, catalog, game), game });
    }).catch(() => { if (!cancelled) setError(true); });
    return () => { cancelled = true; };
  }, [jewelsOnly]);
  const data = useMemo(() => {
    if (!source) return null;
    const texts = [...allEquippedItems(session),
      ...(session.squireItems ?? []),
      ...(session.flasks ?? []), ...(session.limbs ?? []), ...(session.jewels ?? []),
      ...(session.library?.items ?? [])].map(item => item.text);
    const entries = [...importedUniques(texts, source.game, jewelsOnly), ...source.entries];
    // Saving a copy must not replace the preview catalog and invalidate an
    // already calculated comparison. Only the list of search results changes.
    return { entries, catalog: source.catalog };
  }, [source, jewelsOnly, session.items, session.squireItems, session.weaponSwap, session.flasks, session.limbs, session.jewels, session.library?.items]);
  const baseNames = useMemo(() => [...new Set(data?.entries.flatMap(entry => entry.bases.map(base => base.name)) ?? [])], [data]);
  const baseIndex = useMemo(() => new Map(baseNames.map((name, index) => [name, index])), [baseNames]);
  const baseRequests = useMemo(() => baseNames.map(name => ({ kind: 'base' as const, name })), [baseNames]);
  const bases = useLocalizedNames(baseRequests, lang);
  const baseLabel = (name: string) => itemNameLabel(name, bases[baseIndex.get(name) ?? -1], lang);
  const entryNames = useMemo(() => data?.entries.map(entry => entry.name) ?? [], [data]);
  const entryIndex = useMemo(() => new Map(data?.entries.map((entry, index) => [entry.id, index]) ?? []), [data]);
  const names = useLocalizedLines(entryNames, lang);
  const lineLabels = useMemo(() => [...new Set(data?.entries.flatMap(entry => entry.raw.split('\n').map(line => line.replace(/\{[^}]*\}/g, ''))) ?? [])], [data]);
  const entries = useMemo(() => lineLabels.map(line => [line]), [lineLabels]);
  const translatedLines = useEntryTranslations(entries, lang);
  const alt = useSearchAliases(entries, query, lang);
  const localized = useMemo(() => {
    const lines = new Map(lineLabels.map((line, index) => [line, [lineText(line, translatedLines[index]), alt[index]].join(' ')]));
    return new Map(data?.entries.map((entry, i) => [entry.id, `${names[i]}\n${entry.bases.map(base => bases[baseIndex.get(base.name) ?? -1]).join('\n')}\n${entry.raw.split('\n').map(line => lines.get(line.replace(/\{[^}]*\}/g, '')) ?? '').join('\n')}`]) ?? []);
  }, [data, names, lineLabels, translatedLines, bases, baseIndex, alt]);
  const searchIndex = useMemo(() => {
    void scriptVersion;
    return new Map(data?.entries.map(entry => [entry.id, normalizedSearchFields(entry.name, entry.raw, localized.get(entry.id))]) ?? []);
  }, [data, localized, scriptVersion]);
  const classes = useMemo(() => [...new Set(data?.entries.flatMap(entry => entry.bases.map(base => base.item_class)) ?? [])].sort(), [data]);
  const classRequests = useMemo(() => classes.map(name => ({ kind: 'itemClass' as const, name: itemClassName(name) })), [classes]);
  const classNames = useLocalizedNames(classRequests, lang);
  const slotsByBase = useMemo(() => {
    const map = new Map<string, string[]>();
    if (data?.catalog) for (const slot of slots) for (const base of basesForSlot(data.catalog, slot)) {
      const matched = map.get(base.name) ?? [];
      map.set(base.name, [...matched, slot]);
    }
    return map;
  }, [data, slots]);
  const results: CatalogUnique[] = useMemo(() => { void scriptVersion; return data ? filterUniques(data.entries, query, itemClass, currentSlot, data.catalog, localized, searchIndex) : []; }, [data, query, itemClass, currentSlot, localized, searchIndex, scriptVersion]);
  // Applying a rune change can remove the original text from the list of
  // local copies. Keep the workbench with its undo receipt for that edit.
  const entry = results.find(entry => (entry.imported?.text ?? entry.id) === picked)
    ?? (installed && installed.scope === session.calculationScope && installed.revision === session.stateVersion
      && installed.entry.imported?.text === picked ? installed.entry : undefined);
  if (error) return <p role="alert">{t('error')}</p>;
  if (!data) return <p role="status">{craftT(lang, 'loading')}</p>;
  return <section className="item-crafter unique-catalogue ui-card" aria-label={t('title')}>
    {!jewelsOnly && <p>{t('hint')}</p>}
    <div className="item-crafter-fields">
      <label>{t('search')}<AppInput type="search" aria-label={t('search')} value={query} onChange={event => { setSlot(currentSlot); setQuery(event.target.value); setPicked(null); }} /></label>
      {!jewelsOnly && <label>{t('itemClass')}<AppSelect ariaLabel={t('itemClass')} value={itemClass}
        options={[{ value: '', label: t('allClasses') }, ...classes.map((value, i) => ({ value, label: itemClassLabel(value, classNames[i], lang) }))]}
        onChange={value => { setSlot(currentSlot); setItemClass(value); setPicked(null); }} /></label>}
      {!jewelsOnly && <label>{t('slot')}<AppSelect ariaLabel={t('slot')} value={currentSlot}
        options={[{ value: '', label: t('allSlots') }, ...slots.map(value => ({ value, label: value.startsWith('Jewel@') ? t('jewel') : slotLabel(lang, value) }))]}
        onChange={value => { setSlot(value); setPicked(null); }} /></label>}
    </div>
    <p>{t('matches')}{colon(lang)}{results.length}</p>
    <div className="unique-results" role="group" aria-label={t('choose')}>
      {results.map(result => {
        const frame = resolveItemArt(manifest, { uniqueName: result.name, baseName: result.bases[0]?.name });
        return <AppButton key={result.id} className="unique-result" aria-pressed={entry === result}
          onClick={() => { setSlot(currentSlot); setPicked(result.imported?.text ?? result.id); }}>
          {frame && <ItemArtFrame manifest={manifest} frame={frame} rarity="unique" size="mini" lazy className="unique-result-art" />}
          <span className="unique-result-text">
            <strong>{itemNameLabel(result.name, names[entryIndex.get(result.id) ?? -1], lang)}</strong>
            {result.imported && <small>{t('imported')}</small>}
            <span>{result.bases.map(base => baseLabel(base.name)).join(' / ')}</span>
            {!jewelsOnly && <small>{[...new Set(result.bases.flatMap(base => slotsByBase.get(base.name) ?? []))]
              .map(slot => slot.startsWith('Jewel@') ? t('jewel') : slotLabel(lang, slot)).join(' · ') || t('slotUnknown')}</small>}
          </span>
        </AppButton>;
      })}
    </div>
    {!results.length && <p>{t('empty')}</p>}
    {entry?.imported
      ? <ImportedUnique key={entry.imported.text} name={entry.bases[0].name} item={entry.imported} catalog={data.catalog}
          preferredSlot={currentSlot || undefined}
          onApplied={() => setInstalled({ entry, scope: session.calculationScope, revision: session.stateVersion + 1 })}
          session={session} lang={lang} onJewelDraft={onJewelDraft} />
      : entry && <UniqueItem key={entry.id} entry={entry} catalog={data.catalog} preferredSlot={currentSlot || undefined} session={session} lang={lang} onJewelDraft={onJewelDraft} />}
  </section>;
}

function ImportedUnique({ name, item, catalog, preferredSlot, session, lang, onJewelDraft, onApplied }: {
  name: string; item: NonNullable<CatalogUnique['imported']>; catalog?: TradeCatalog;
  preferredSlot?: string | null;
  onApplied: () => void;
  session: BuildSession; lang: Lang; onJewelDraft?: (text: string) => void;
}) {
  const { level } = item;
  const preview = useMemo(() => level && catalog ? { ...catalog,
    bases: catalog.bases.map(b => b.name === name ? { ...b, level: Math.max(b.level, level), requirement_known: true } : b),
  } : catalog, [catalog, name, level]);
  const base = preview?.bases.find(b => b.name === name);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const active = useRef(true);
  useEffect(() => { active.current = true; return () => { active.current = false; }; }, []);
  const selectJewel = async () => {
    setFailed(false);
    setBusy(true);
    try {
      await (await getBackend()).normalizeItemDraft(item.text);
      if (active.current) onJewelDraft?.(item.text);
    } catch { if (active.current) setFailed(true); }
    finally { if (active.current) setBusy(false); }
  };
  return <>
    <p>{uniqueT(lang, 'importedHint')}</p>
    {onJewelDraft
      ? <>
        <pre>{item.text.replace(/^\s*Unique ID:.*$/gmi, '')}</pre>
        <AppButton disabled={busy || session.busy} onClick={() => void selectJewel()}>{bindT(lang)('tree.useJewelDraft')}</AppButton>
        {failed && <p role="alert">{uniqueT(lang, 'error')}</p>}
      </>
      : preview && base
        ? <ItemDraftWorkbench initialText={item.text} base={base} catalog={preview} session={session} lang={lang} editable={false} preferredSlot={preferredSlot} onApplied={onApplied} />
        : <p>{uniqueT(lang, 'unavailable')}</p>}
  </>;
}

function UniqueItem({ entry, catalog, preferredSlot, session, lang, onJewelDraft }: {
  entry: UniqueEntry; catalog?: TradeCatalog; preferredSlot?: string | null; session: BuildSession; lang: Lang; onJewelDraft?: (text: string) => void;
}) {
  const t = (key: Parameters<typeof uniqueT>[1]) => uniqueT(lang, key);
  const [selection, setSelection] = useState<UniqueSelection>(() => defaultUniqueSelection(entry));
  const [draft, setDraft] = useState<{ value: UniqueDraft; revision: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<'error' | 'baseUnavailable' | null>(null);
  const [saved, setSaved] = useState(false);
  const alive = useRef(true);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  const { variants, versions } = uniqueOptions(entry);
  const variantLabels = useLocalizedLines(variants, lang), versionLabels = useLocalizedLines(versions, lang);
  const groups = uniqueGroups(entry, selection.version);
  const rolls = uniqueRolls(entry, selection);
  const labels = useLocalizedLines(rolls.map(line => line.text), lang);
  const selectionKey = JSON.stringify(selection);
  const [resolved, setResolved] = useState<{ key: string; text?: string } | null>(null);
  useEffect(() => {
    let cancelled = false;
    getBackend().then(backend => backend.uniqueItemDraft(selection)).then(value => {
      if (!cancelled) setResolved({ key: selectionKey, text: value.text });
    }).catch(() => { if (!cancelled) setResolved({ key: selectionKey }); });
    return () => { cancelled = true; };
    // The serialized selection includes every variant and roll.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectionKey]);
  const resolvedLines = resolved?.key === selectionKey && resolved.text ? resolvedUniqueRolls(rolls, resolved.text) : [];
  const resolvedLabels = useLocalizedLines(resolvedLines.map(line => line ?? ''), lang);
  const update = (value: UniqueSelection) => { setSelection(value); setDraft(null); setError(null); setSaved(false); };
  const prepare = async () => {
    setBusy(true); setError(null);
    try {
      const value = await (await getBackend()).uniqueItemDraft(selection);
      if (alive.current) {
        if (onJewelDraft) { onJewelDraft(value.text); return; }
        setDraft(previous => ({ value, revision: (previous?.revision ?? 0) + 1 }));
        setResolved({ key: selectionKey, text: value.text });
      }
    } catch (error) {
      if (alive.current) setError(String(error instanceof Error ? error.message : JSON.stringify(error)).includes('unique_base_unavailable') ? 'baseUnavailable' : 'error');
    } finally { if (alive.current) setBusy(false); }
  };
  const previewCatalog = useMemo(() => {
    if (!catalog || !draft || draft.value.required_level === null) return catalog;
    return { ...catalog, bases: catalog.bases.map(base => base.name === draft.value.base ? {
      ...base, level: Math.max(base.requirement_known === false ? 1 : base.level, draft.value.required_level ?? 1), requirement_known: true,
    } : base) };
  }, [catalog, draft]);
  const base = previewCatalog?.bases.find(base => base.name === draft?.value.base);
  const variantOptions = variants.map((_, i) => ({ value: String(i + 1), label: variantLabels[i] ?? variants[i] }));
  return <div className="unique-item">
    <fieldset disabled={busy || session.busy} className="unique-selection">
      <div className="item-crafter-fields">
        {!!versions.length && <label>{t('version')}<AppSelect ariaLabel={t('version')} value={String(selection.version)}
          options={versions.map((name, i) => ({ value: String(i + 1), label: versionLabels[i] ?? name }))}
          onChange={value => update(selectUniqueVersion(entry, selection, Number(value)))} /></label>}
        {!!variants.length && !groups.length && <label>{t('variant')}<AppSelect ariaLabel={t('variant')} value={String(selection.variant)} options={variantOptions}
          onChange={value => update({ ...selection, variant: Number(value) })} /></label>}
        {!groups.length && selection.alts.map((value, index) => <label key={index}>{t('alt')} {index + 1}
          <AppSelect ariaLabel={`${t('alt')} ${index + 1}`} value={String(value)} options={variantOptions}
            onChange={value => update({ ...selection, alts: selection.alts.map((current, i) => i === index ? Number(value) : current) })} /></label>)}
        {groups.map(group => <label key={group.id}>{t('group')} {group.id}<AppSelect ariaLabel={`${t('group')} ${group.id}`} value={String(selection.groups[group.id])}
          options={variantOptions.filter(option => group.choices.includes(Number(option.value)))}
          onChange={value => update({ ...selection, groups: { ...selection.groups, [group.id]: Number(value) } })} /></label>)}
      </div>
      {!!rolls.length && <div className="unique-rolls"><h4>{t('rolls')}</h4><div className="replacement-actions">
        {([0, .5, 1] as const).map(value => <AppButton key={value} onClick={() => update({ ...selection,
          rolls: { ...selection.rolls, ...Object.fromEntries(rolls.map(line => [line.index, value])) } })}>{t(value === 0 ? 'minimum' : value === 1 ? 'maximum' : 'middle')}</AppButton>)}
      </div>{rolls.map((line, i) => <label key={line.index} className="unique-roll"><span>{lineText(line.text, labels[i])}</span>
        <div><AppRange min={0} max={100} step={1} aria-label={`${t('roll')} ${i + 1}`} value={line.roll * 100} disabled={busy || session.busy}
          onValueChange={value => update({ ...selection, rolls: { ...selection.rolls, [line.index]: value / 100 } })} /></div><output>{Math.round(line.roll * 100)}%</output><p className="unique-roll-value">{resolvedLabels[i] || (resolved?.key !== selectionKey ? t('resolvingRoll') : t('rollUnavailable'))}</p>
      </label>)}</div>}
      <AppButton className="trade-primary" onClick={() => void prepare()}>{onJewelDraft && !busy
        ? bindT(lang)('tree.useJewelDraft') : t(busy ? 'preparing' : 'preview')}</AppButton>
    </fieldset>
    {error && <p role="alert">{t(error)}</p>}
    {draft && base && previewCatalog && <ItemDraftWorkbench key={draft.revision} initialText={draft.value.text} base={base} catalog={previewCatalog} session={session} lang={lang} editable={false} preferredSlot={preferredSlot} />}
    {draft && !base && <div><p>{t('unavailable')}</p><AppButton disabled={saved} onClick={() => {
      const targetSlot = entry.item_type === 'jewel' || !preferredSlot || preferredSlot.startsWith('Jewel@') ? undefined : preferredSlot;
      session.saveLibraryItem(entry.item_type === 'jewel' ? 'jewel' : 'item', draft.value.text, targetSlot); setSaved(true);
    }}>{saved && session.libraryStorageFailed ? bindT(lang)('lib.inMemory') : craftT(lang, saved ? 'saved' : 'save')}</AppButton></div>}
  </div>;
}
