import { AppButton, AppInput } from '../shared/controls';
import { useEffect, useMemo, useState } from 'react';
import { getBackend } from '../../api/backend';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useLocalizedLines, useLocalizedNames } from '../../hooks/useLocalizedLines';
import { shownLines } from '../../lib/continuedLines';
import type { Lang } from '../../lib/i18n';
import { baseDraftText, craftBaseDisplayName, craftingCatalog, defaultCraftClass, itemClassName, itemClassLabel, itemNameLabel, type CraftCatalog } from '../../lib/itemCrafting';
import { declaredRequiredLevels, itemHasTitle, itemRarity } from '../../lib/itemClipboard';
import { craftT } from '../../lib/itemCraftingText';
import { loadTradeCatalog } from '../../lib/tradeOptimizer';
import { AppSelect } from '../shared/AppSelect';
import { ItemDraftWorkbench } from './ItemDraftWorkbench';
import './itemCrafter.css';

interface EquippedItemDraft {
  source: string;
  text: string;
  catalog: CraftCatalog;
  base: CraftCatalog['bases'][number] | undefined;
}

function withRequirement(catalog: CraftCatalog, base: CraftCatalog['bases'][number] | undefined, level: number) {
  if (!base || base.requirement_known !== false || !Number.isInteger(level) || level < 1 || level > 100) {
    return { base, catalog };
  }
  const resolved = { ...base, level, requirement_known: true };
  return { base: resolved, catalog: { ...catalog, bases: catalog.bases.map(b => b === base ? resolved : b) } };
}

/** Resolve only the item header, preserving every property and modifier line. */
function craftingHeader(text: string, catalog: CraftCatalog) {
  const lines = text.split('\n');
  const rarityIndex = lines.findIndex(line => itemRarity(line));
  if (rarityIndex < 0) return;
  const rarity = itemRarity(lines[rarityIndex]);
  const headers = lines.flatMap((line, index) => index > rarityIndex && line.trim() ? [index] : []);
  const index = headers[itemHasTitle(rarity) ? 1 : 0];
  if (index === undefined) return;
  const name = lines[index].trim();
  const base = catalog.bases.find(base => base.name === name)
    ?? (rarity === 'MAGIC' ? [...catalog.bases].sort((a, b) => b.name.length - a.name.length).find(base =>
      name.endsWith(` ${base.name}`) || name.startsWith(`${base.name} of `)
      || name.includes(` ${base.name} of `)) : undefined);
  if (!base) return;
  if (name === base.name) return { text, base };
  // Only strip the affixes from a decorated magic name for the strict draft parser.
  lines[index] = lines[index].replace(name, () => base.name);
  return { text: lines.join('\n'), base };
}

/** Prepare the selected item before enabling its crafter entry. */
export function useEquippedItemDraft(text: string | undefined) {
  const [loaded, setLoaded] = useState<EquippedItemDraft | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    setLoaded(null);
    setFailed(null);
    if (!text) return;
    Promise.all([getBackend().then(async backend => ({ backend, game: await backend.itemCraftingCatalog() })),
      loadTradeCatalog()]).then(async ([{ backend, game }, display]) => {
      if (cancelled) return;
      const catalog = craftingCatalog(game, display);
      const originalHeader = craftingHeader(text, catalog);
      // oxlint-disable-next-line no-control-regex -- checks whether item text is strictly 7-bit ASCII
      if (!originalHeader && !/[^\x00-\x7F]/.test(text)) {
        setLoaded({ source: text, text, catalog, base: undefined });
        return;
      }
      const input = originalHeader?.text ?? text;
      const normalized = await backend.normalizeItemDraft(input);
      const base = originalHeader?.base ?? craftingHeader(normalized, catalog)?.base;
      if (!cancelled) setLoaded({ source: text, text: input,
        ...withRequirement(catalog, base, Math.max(...declaredRequiredLevels(input), ...declaredRequiredLevels(normalized))) });
    }).catch(() => { if (!cancelled) setFailed(text); });
    return () => { cancelled = true; };
  }, [text]);
  return { draft: loaded?.source === text ? loaded : null, error: !!text && failed === text };
}

/** Edit a copy of the equipped item; the workbench previews changes before applying them. */
export function EquippedItemCrafter({ draft, session, lang, preferredSlot }: { draft: EquippedItemDraft; session: BuildSession; lang: Lang; preferredSlot?: string | null }) {
  if (!draft.base) return <p className="items-hint">{craftT(lang, 'editUnavailable')}</p>;
  return <section className="item-crafter ui-card" aria-label={craftT(lang, 'craft')}>
    <ItemDraftWorkbench initialText={draft.text} base={draft.base} catalog={draft.catalog} session={session} lang={lang} preferredSlot={preferredSlot} />
  </section>;
}

export function ItemCrafter({ session, lang, selectedSlot, onJewelDraft }: {
  session: BuildSession; lang: Lang; selectedSlot?: string | null; onJewelDraft?: (text: string) => void;
}) {
  const t = (key: Parameters<typeof craftT>[1]) => craftT(lang, key);
  const [catalog, setCatalog] = useState<CraftCatalog | null>(null);
  const [error, setError] = useState(false);
  // Follow slot inspection only until the user edits or creates a draft.
  const [itemClass, setItemClass] = useState('');
  const [baseId, setBaseId] = useState('');
  const [rarity, setRarity] = useState<'NORMAL' | 'MAGIC' | 'RARE'>('RARE');
  const [itemLevel, setItemLevel] = useState(85);
  const [quality, setQuality] = useState(0);
  const [required, setRequired] = useState('');
  const [created, setCreated] = useState<{ text: string; id: number; slot?: string | null } | null>(null);
  const jewelsOnly = !!onJewelDraft;
  useEffect(() => {
    let cancelled = false;
    Promise.all([getBackend().then(backend => backend.itemCraftingCatalog()), loadTradeCatalog()])
      .then(([game, display]) => {
        if (!cancelled) setCatalog(craftingCatalog(game, display, jewelsOnly));
      })
      .catch(() => { if (!cancelled) setError(true); });
    return () => { cancelled = true; };
  }, [jewelsOnly]);
  const classes = useMemo(() => [...new Set(catalog?.bases.map(base => base.itemClass) ?? [])], [catalog]);
  const currentClass = itemClass || (catalog ? defaultCraftClass(catalog, selectedSlot, [...session.items, ...(session.squireItems ?? []), ...session.flasks, ...session.limbs].find(item => item.slot === selectedSlot)?.text) : '');
  const bases = useMemo(() => catalog?.bases.filter(base => base.itemClass === currentClass) ?? [], [catalog, currentClass]);
  const base = bases.find(base => base.id === baseId) ?? bases[0];
  const local = useMemo(() => catalog && withRequirement(catalog, base, Number(required)), [catalog, base, required]);
  const rarities = base?.affix_limit === 1 ? ['NORMAL', 'MAGIC'] as const : ['NORMAL', 'MAGIC', 'RARE'] as const;
  const chosenRarity = rarity === 'RARE' && base?.affix_limit === 1 ? 'MAGIC' : rarity;
  const names = useLocalizedNames(bases.map(base => ({ kind: 'base' as const, name: base.name })), lang);
  const classRequests = useMemo(() => classes.map(id => ({ kind: 'itemClass' as const, id, name: itemClassName(id, lang) })), [classes, lang]);
  const classNames = useLocalizedNames(classRequests, lang);
  const implicits = useLocalizedLines(base?.implicits ?? [], lang);
  const reset = () => { setItemClass(currentClass); setCreated(null); };
  if (error) return <p role="alert">{t('error')}</p>;
  if (!catalog || !local) return <p role="status">{t('loading')}</p>;
  const levelLabel = (b: CraftCatalog['bases'][number]) => b.requirement_known === false
    ? `${t('dropLevel')} ${b.dropLevel}` : `${t('requirement')} ${b.level}`;
  return <section className="item-crafter ui-card" aria-label={t('craft')}>
    <p>{t('hint')}</p>
    <div className="item-crafter-fields">
      {(!jewelsOnly || classes.length > 1) && <label>{t('itemClass')}<AppSelect ariaLabel={t('itemClass')} value={currentClass}
        options={classes.map((value, i) => ({ value, label: itemClassLabel(value, classNames[i], lang, true) }))}
        onChange={value => { reset(); setItemClass(value); setBaseId(''); setRequired(''); }} /></label>}
      <label>{t('base')}<AppSelect ariaLabel={t('base')} value={base?.id ?? ''}
        options={bases.map((base, i) => ({ value: base.id, label: itemNameLabel(base.name, craftBaseDisplayName(base, lang, names[i] ?? base.name), lang), hint: levelLabel(base) }))}
        onChange={value => { reset(); setBaseId(value); setRequired(''); }} /></label>
      {base?.requirement_known === false && <label>{t('manualRequirement')}<AppInput aria-label={t('manualRequirement')} type="number" min="1" max="100" value={required}
        onChange={event => { reset(); setRequired(event.target.value); }} /></label>}
      <label>{t('rarity')}<AppSelect ariaLabel={t('rarity')} value={chosenRarity}
        options={rarities.map(value => ({ value, label: t(value) }))}
        onChange={value => { reset(); setRarity(value as typeof rarity); }} /></label>
      <label>{t('itemLevel')}<AppInput aria-label={t('itemLevel')} type="number" min="1" max="100" value={itemLevel}
        onChange={event => { reset(); setItemLevel(Number(event.target.value)); }} /></label>
      <label>{t('quality')}<AppInput aria-label={t('quality')} type="number" min="0" max="20" value={quality}
        onChange={event => { reset(); setQuality(Number(event.target.value)); }} /></label>
    </div>
    {base && <div className="item-crafter-base"><p>{levelLabel(base)}</p>{shownLines(base.implicits ?? [], implicits).map((line, i) => <p key={i}>{line}</p>)}</div>}
    {!!base?.missingImplicits && <p className="trade-notice">{t('missingImplicits')} {base.missingImplicits}</p>}
    {!!catalog.missingMods && <p className="trade-notice">{t('missing')} {catalog.missingMods}</p>}
    <AppButton className="trade-primary" disabled={session.busy || !base || (required !== '' && local.base?.requirement_known === false)
      || !Number.isInteger(itemLevel) || itemLevel < 1 || itemLevel > 100
      || !Number.isInteger(quality) || quality < 0 || quality > 20}
      onClick={() => {
        setItemClass(currentClass);
        setCreated({ text: baseDraftText(local.base!, chosenRarity, itemLevel, quality), id: (created?.id ?? 0) + 1, slot: selectedSlot });
      }}>{t('create')}</AppButton>
    {created && local.base && <ItemDraftWorkbench key={created.id} initialText={created.text} base={local.base} catalog={local.catalog} session={session} lang={lang} preferredSlot={created.slot} onJewelDraft={onJewelDraft} />}
  </section>;
}
