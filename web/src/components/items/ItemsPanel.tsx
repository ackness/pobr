import { searchMatcher } from '../../lib/searchMatch';
import { useSearchAliases } from '../../hooks/useSearchAliases';
import { DisclosureChevron } from '../shared/DisclosureChevron';
import { replaceUtility } from '../../lib/utilityItems';
import { ItemAffixEditor } from '../affixes/ItemAffixEditor';
import { AppButton, AppInput } from '../shared/controls';
import { useAppDialogs } from '../shared/AppDialogs';
import { useSessionAction } from '../shared/useSessionAction';
import { UniqueCatalog } from './UniqueCatalog';
import { uniqueT } from '../../lib/uniqueCatalogText';
import { ItemCrafter, EquippedItemCrafter, useEquippedItemDraft } from './ItemCrafter';
import { craftT } from '../../lib/itemCraftingText';
import { WeaponSetControl } from '../shared/WeaponSetControl';
import { SlotSymbol } from '../shared/SlotSymbol';
import { PageHeader } from '../shared/PageHeader';
import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react';
import { Eye, EyeOff } from 'lucide-react';
import type { MinionOutput, SlotItemInput } from '../../api/types';
import type { BuildSession, LibraryItem } from '../../hooks/useBuildSession';
import {
  cleanLine,
  itemLines,
  rarityOf,
  useItemDisplayNames,
} from '../../hooks/useLocalizedLines';
import { bindT, slotLabel, statNameLabel, type Lang } from '../../lib/i18n';
import { upgradeT } from '../../lib/upgradeText';
import { tradeAnalysisText } from '../../lib/tradeAnalysisText';
import { charmSlotCap, COIN_SLOTS, coinSlotsFor, DOLL_SLOTS, isSquireSlot, LIMB_SLOTS, SQUIRE_SKILL_ID, squireBaseSlot, squireSlotsFor, utilitySlotsFor } from '../../lib/equipmentSlots';
import { otherWeaponSets } from '../../lib/weaponSets';
import { ItemFit } from './ItemFit';
import { fitEquipment, type EquipmentFit } from '../../lib/equipmentFitting';
import { useCancellableJob } from '../../app/jobs/useCancellableJob';
import { ItemContribution } from './ItemContribution';
import { CopyButton } from '../shared/CopyButton';
import { NoteEditor } from '../shared/NoteEditor';
import { AppSelect } from '../shared/AppSelect';
import { RuneSocketPicker } from './RuneSocketPicker';
import { useSlotAugments } from './useSlotAugments';
import { ItemOptimizer } from './ItemOptimizer';
import { PaperDoll } from './PaperDoll';
import { ItemDisplay } from './ItemDisplay';
import { ItemArtFrame } from './Poe2ItemFrame';
import { EquipmentHoverCard } from './EquipmentHoverCard';
import { ArtSprite } from '../shared/ArtSprite';
import { resolveSkillIcon, useArtManifest, useResolvedItemVisual, useResolvedItemVisuals } from '../../lib/artAtlas';
import { readPreference, uiStorageKey, writePreference } from '../../lib/sessionStorage';
import { useUi } from '../shared/UiContext';
import { usePreview } from '../shared/PreviewContext';
import { formatStat, formatStatValue } from '../../lib/statDisplay';
import { statColor } from '../../app/inspector/statId';
import { resistanceDetailSuffix } from '../../app/railStats';
import './items.css';

interface Props {
  onUpgrade?: (slot:string) => void;
  initialSlot?: string | null;
  session: BuildSession;
  lang: Lang;
}

// Line extraction and translation utilities live in `hooks/useLocalizedLines` (shared with tree jewel selector).

/** Compact item row / PoE2 library card (shared by item library and jewel list). */
function ItemRow({
  text,
  name,
  lang,
  slotTag,
  open,
  cardMode = false,
  hideDisplay = false,
  onToggle,
  actions,
  hover,
  children,
  source,
}: {
  text: string;
  name: string;
  lang: Lang;
  /** Preview handlers; event props add no attributes to the markup. */
  hover?: { onEnter: (event: { currentTarget: Element }) => void; onLeave: () => void };
  slotTag?: string;
  source?: string;
  open: boolean;
  cardMode?: boolean;
  hideDisplay?: boolean;
  onToggle: () => void;
  actions?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <article className={`library-row${cardMode ? ' library-card' : ''} rarity-${rarityOf(text)}`} onMouseEnter={hover?.onEnter} onMouseLeave={hover?.onLeave} onFocus={hover?.onEnter} onBlur={hover?.onLeave}>
      <header className="library-row-head">
        <AppButton className="library-row-toggle disclosure" data-disclosure-level="group" aria-expanded={open} onClick={onToggle}>
          <DisclosureChevron className="row-caret" />
          {!cardMode && <ItemRowArt text={text} />}
          <span className="item-name">{name}</span>
          {slotTag && <span className="library-row-slot">{slotTag}</span>}
        </AppButton>
        <span className="item-actions" role="group" aria-label={bindT(lang)('lib.actions')}>{actions}</span>
      </header>
      {source && <p className="library-source">{source}</p>}
      {open && (
        <div className="library-row-body">
          {children}
          {!hideDisplay && <ItemDisplay text={text} lang={lang} />}
        </div>
      )}
    </article>
  );
}

/** In-game style Summon Squire stat readout shown below the 6-slot Squire PaperDoll. */
function SquireStatsPanel({ minion, lang }: { minion: MinionOutput; lang: Lang }) {
  const tt = bindT(lang);
  const statEntries = useMemo(() => new Map<string, number | null>(Object.entries(minion.stats ?? {})), [minion.stats]);
  const statNum = (id: string) => {
    const val = statEntries.get(id);
    return typeof val === 'number' && Number.isFinite(val) ? val : null;
  };
  const fmtResist = (id: string) => {
    const val = statNum(id);
    if (val === null) return null;
    const suffix = resistanceDetailSuffix(id, val, statEntries, n => formatStat(id, n, lang));
    return `${formatStat(id, val, lang)}${suffix}`;
  };
  const vitals: Array<{ id: string; label: string; value: string; color?: string }> = [
    { id: 'TotalDPS', label: tt('sidebar.minionHitDps'), value: formatStatValue(minion.dps, 'float2', lang), color: 'var(--primary)' },
    { id: 'Life', label: statNameLabel(lang, 'Life'), value: formatStatValue(minion.life, 'int', lang), color: statColor('Life') },
    ...(minion.energy_shield > 0 ? [{ id: 'EnergyShield', label: statNameLabel(lang, 'EnergyShield'), value: formatStatValue(minion.energy_shield, 'int', lang), color: statColor('EnergyShield') }] : []),
    { id: 'Armour', label: statNameLabel(lang, 'Armour'), value: formatStatValue(minion.armour, 'int', lang) },
    { id: 'Evasion', label: statNameLabel(lang, 'Evasion'), value: formatStatValue(minion.evasion, 'int', lang) },
  ];
  const attrs = (['Str', 'Dex', 'Int'] as const)
    .map(id => ({ id, val: statNum(id) }))
    .filter((entry): entry is { id: 'Str' | 'Dex' | 'Int'; val: number } => entry.val !== null && entry.val > 0);
  const resists = (['FireResist', 'ColdResist', 'LightningResist', 'ChaosResist'] as const)
    .map(id => ({ id, text: fmtResist(id) }))
    .filter((entry): entry is { id: typeof entry.id; text: string } => entry.text !== null);
  const extras = (['LifeRegen', 'EnergyShieldRecharge', 'CritChance', 'Speed'] as const)
    .map(id => ({ id, val: statNum(id) }))
    .filter((entry): entry is { id: typeof entry.id; val: number } => entry.val !== null && entry.val > 0);

  return (
    <div className="squire-stats" aria-label={tt('items.squireStats')}>
      {attrs.length > 0 && (
        <dl className="squire-attr-strip">
          {attrs.map(({ id, val }) => (
            <div key={id}>
              <dt>{statNameLabel(lang, id)}</dt>
              <dd>{formatStatValue(val, 'int', lang)}</dd>
            </div>
          ))}
        </dl>
      )}
      <dl className="squire-stat-list">
        {vitals.map(row => (
          <div key={row.id}>
            <dt>{row.label}</dt>
            <dd style={row.color ? { color: row.color } : undefined}>{row.value}</dd>
          </div>
        ))}
        {resists.map(row => (
          <div key={row.id}>
            <dt>{statNameLabel(lang, row.id)}</dt>
            <dd style={{ color: statColor(row.id) }}>{row.text}</dd>
          </div>
        ))}
        {extras.map(row => (
          <div key={row.id}>
            <dt>{statNameLabel(lang, row.id)}</dt>
            <dd>{formatStat(row.id, row.val, lang)}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

function ItemRowArt({ text }: { text: string }) {
  const manifest = useArtManifest();
  const { visual, frame } = useResolvedItemVisual(manifest, text);
  if (!manifest || !frame) return null;
  return (
    <ItemArtFrame
      manifest={manifest}
      frame={frame}
      rarity={visual.rarity}
      size="mini"
      sockets={visual.sockets}
      filledSockets={visual.runes.length}
      runeNames={visual.runes}
      corrupted={visual.corrupted}
      lazy
      className="library-row-art"
    />
  );
}

const HOVER_PREVIEW_KEY = uiStorageKey('pobr-item-hover-preview');

const ITEM_TEMPLATE = 'Rarity: RARE\nNew Item\nSapphire Ring\n+50 to maximum Life';
const SQUIRE_TEMPLATES: Record<string, string> = {
  squire_weapon1: 'Rarity: RARE\nNew Item\nSpiked Club\n50% increased Physical Damage',
  squire_weapon2: 'Rarity: RARE\nNew Item\nSplintered Tower Shield\n+50 to maximum Life',
  squire_helmet: 'Rarity: RARE\nNew Item\nRusted Greathelm\n+50 to maximum Life',
  squire_bodyarmour: 'Rarity: RARE\nNew Item\nRusted Cuirass\n+50 to maximum Life',
  squire_gloves: 'Rarity: RARE\nNew Item\nStocky Mitts\n+50 to maximum Life',
  squire_boots: 'Rarity: RARE\nNew Item\nRough Greaves\n+50 to maximum Life',
};
const FLASK_TEMPLATE = 'Rarity: MAGIC\nUltimate Life Flask';
const CHARM_TEMPLATE = 'Rarity: MAGIC\nRuby Charm';

const isUtilitySlot = (slot: string) => slot.startsWith('Flask') || slot.startsWith('Charm');
const isLimbSlot = (slot: string) => LIMB_SLOTS.includes(slot);
const isCoinSlot = (slot: string) => (COIN_SLOTS as readonly string[]).includes(slot);
/** Equipment proper: the slots with rune sockets, crafting and market searches. */
const isEquipmentSlot = (slot: string) => !isUtilitySlot(slot) && !isLimbSlot(slot) && !isCoinSlot(slot);
const COIN_TEMPLATE = "Rarity: MAGIC\nProspero's Coin\nImplicits: 0";
const ARM_TEMPLATE = 'Rarity: NORMAL\nCombat Arm\nImplicits: 1\n6% increased Attack Speed';
const LEG_TEMPLATE = 'Rarity: NORMAL\nEvasive Leg\nImplicits: 1\n20% increased Evasion Rating';
const itemDraftKey = (slot: string, weaponSet: number) =>
  `item:${slot.startsWith('weapon') ? weaponSet : 0}:${slot}`;

function focusDetail(detail: HTMLDivElement | null) {
  if (!detail) return;
  detail.focus({ preventScroll: true });
  const header = detail.querySelector('header')!.getBoundingClientRect();
  const bounds = detail.closest('main')!.getBoundingClientRect();
  if (header.top < bounds.top || header.bottom > bounds.bottom) detail.scrollIntoView({ block: 'start' });
}

/** Items page: PoB2-style paper-doll layout; clicking a slot edits PoB text below and saving recalculates. */
export function ItemsPanel({ session, lang, onUpgrade, initialSlot }: Props) {
  const cap = charmSlotCap(session.calc?.stats);
  const utilitySlots = utilitySlotsFor(cap, session.flasks);
  const coinSlots = coinSlotsFor(session.allocatedNodes, session.items);
  const squireSlots = squireSlotsFor(session.allocatedNodes, session.socketGroups, session.squireItems ?? []);
  const allSlots = [...DOLL_SLOTS, ...coinSlots, ...squireSlots, ...utilitySlots, ...LIMB_SLOTS];
  // Slots pulse when their item changes after the page is up, never on the first render.
  const shown = useRef(false);
  useEffect(() => { shown.current = true; }, []);
  const [crafting, setCrafting] = useState(false);
  const [uniques, setUniques] = useState(false);
  const [craftingItem, setCraftingItem] = useState<{ slot: string; text: string } | null>(null);
  const tt = bindT(lang);
  const [selected, setSelected] = useState<string | null>(() => initialSlot !== undefined ? initialSlot : allSlots
    .find(slot => session.editorDrafts[itemDraftKey(slot, session.activeWeaponSet)] !== undefined) ?? null);
  const detailRef = useRef<HTMLDivElement>(null);
  const focusOnArrival = useRef(Boolean(initialSlot));
  useEffect(() => {
    if (!focusOnArrival.current) return;
    const frame = requestAnimationFrame(() => focusDetail(detailRef.current));
    return () => cancelAnimationFrame(frame);
  }, []);
  const [editingKey, setEditingKey] = useState<string | null>(null);
  const build = session.build;
  const items = session.items;
  /** The list a slot's item belongs to (equipment, flasks/charms, Squire gear, or limbs), each replaced whole. */
  const listOf = (slot: string): [SlotItemInput[], (list: SlotItemInput[]) => void] =>
    isUtilitySlot(slot) ? [session.flasks, session.setFlasks]
      : isLimbSlot(slot) ? [session.limbs, session.setLimbs]
        : isSquireSlot(slot) ? [session.squireItems ?? [], session.setSquireItems]
          : [items, session.setItems];
  const textOf = (slot: string) => listOf(slot)[0].find((item) => item.slot === slot)?.text;
  /** Puts `text` in `slot`, or empties it with `null`. */
  const equip = (slot: string, text: string | null) => {
    if (isUtilitySlot(slot)) {
      session.setFlasks(replaceUtility(session.flasks, slot, text));
      return;
    }
    const [list, setList] = listOf(slot);
    const rest = list.filter((item) => item.slot !== slot);
    setList(text === null ? rest : [...rest, { slot, text }]);
  };
  // Item display names `"Name·Base"` on slot buttons (batched for translation; localized in Chinese UI).
  const slotNames = useItemDisplayNames(allSlots.map((slot) => textOf(slot)), lang);
  const slotName = (slot: string) => slotNames[allSlots.indexOf(slot)] || null;
  const templateOf = (slot: string) =>
    SQUIRE_TEMPLATES[slot]
      ?? (slot.startsWith('Charm') ? CHARM_TEMPLATE : slot.startsWith('Flask') ? FLASK_TEMPLATE
        : isCoinSlot(slot) ? COIN_TEMPLATE
          : slot.startsWith('arm') ? ARM_TEMPLATE : slot.startsWith('leg') ? LEG_TEMPLATE : ITEM_TEMPLATE);
  const draftKey = selected ? itemDraftKey(selected, session.activeWeaponSet) : '';
  const savedDraft = session.editorDrafts[draftKey];
  const draft = savedDraft ?? (selected ? textOf(selected) ?? templateOf(selected) : '');
  const editing = editingKey === draftKey || savedDraft !== undefined;
  const setDraft = (text: string) => session.setEditorDraft(draftKey,
    text === (selected ? textOf(selected) ?? templateOf(selected) : '') ? null : text);
  const setEditing = (value: boolean) => {
    setEditingKey(value ? draftKey : null);
    if (!value) session.setEditorDraft(draftKey, null);
  };
  useEffect(() => { setEditingKey(null); }, [session.build, session.activeWeaponSet]);

  const select = (slot: string) => {
    endFit();
    setSelected(slot);
    requestAnimationFrame(() => focusDetail(detailRef.current));
    setEditingKey(!isSquireSlot(slot) && textOf(slot) === undefined ? itemDraftKey(slot, session.activeWeaponSet) : null);
  };
  const applyEdit = () => {
    if (!selected) return;
    equip(selected, draft);
    setEditing(false);
  };
  const removeItem = () => {
    if (!selected) return;
    equip(selected, null);
    setEditing(false);
  };

  /** Equip an item directly from the library into the active slot (PoB2-style dropdown swap). */
  const switchTo = (text: string) => {
    if (!selected) return;
    equip(selected, text);
    setDraft(text);
    setEditing(false);
  };

  const selectedText = selected ? textOf(selected) : undefined;
  const { draft: craftingDraft, error: craftingError } = useEquippedItemDraft(
    selected && isEquipmentSlot(selected) ? selectedText : undefined);

  /** Slot -> annotation key (separate `flask:` namespace avoids slot name collisions with equipment). */
  const noteKey = (slot: string) => `${isUtilitySlot(slot) ? 'flask' : 'item'}:${slot}`;
  const hasNote = (slot: string) => Boolean(session.annotations[noteKey(slot)]?.trim());

  const selectDetailSocketRef = useRef<(index: number) => void>(() => {});
  const onSelectDetailSocket = useCallback((index: number) => selectDetailSocketRef.current(index), []);
  const {
    augmentInfo,
    limitedAugments,
    showAugments,
    runeBusy,
    visibleRuneError,
    runeOptions,
    emptyRuneChoice,
    socketRuneOptions,
    socketItems: detailSocketItems,
    resocketRune,
    setSocketCount,
  } = useSlotAugments({
    slot: selected,
    text: selectedText,
    enabled: Boolean(selected && selectedText && isEquipmentSlot(selected)),
    editing,
    session,
    lang,
    onReforged: (slot, text) => {
      equip(slot, text);
      setDraft(text);
      setEditing(false);
    },
    onSelectSocket: onSelectDetailSocket,
  });

  // Slot swap candidates: collect library items with a matching slot, plus current-build gear for Squire slots.
  // Legacy entries lacking a recorded slot are skipped here (still usable via Try on); re-importing backfills slots.
  const candidates = selected
    ? session.library.items.filter(
        (i) => i.kind === 'item' && i.slot != null && slotCompatible(i.slot, selected),
      )
    : [];
  const candidateNames = useItemDisplayNames(
    candidates.map((c) => c.text),
    lang,
  );
  const [altSet, thirdSet] = otherWeaponSets(session.activeWeaponSet);
  const buildCandidates = selected && isSquireSlot(selected)
    ? (() => {
        const seen = new Set(candidates.map((c) => c.text));
        const out: { id: string; text: string; slot: string; set?: number }[] = [];
        const push = (list: readonly SlotItemInput[] | undefined, set?: number) => {
          for (const item of list ?? []) {
            if (!item.text.trim() || !slotCompatible(item.slot, selected) || seen.has(item.text)) continue;
            seen.add(item.text);
            out.push({ id: `__build:${set ?? 0}:${item.slot}:${out.length}`, text: item.text, slot: item.slot, set });
          }
        };
        push(session.items);
        push(session.weaponSwap?.alternate_items, altSet);
        push(session.weaponSwap?.third_items, thirdSet);
        return out;
      })()
    : [];
  const buildCandidateNames = useItemDisplayNames(
    buildCandidates.map((c) => c.text),
    lang,
  );
  const switcherValue =
    candidates.find((c) => c.text === selectedText)?.id
    ?? buildCandidates.find((c) => c.text === selectedText)?.id
    ?? (selectedText ? '__current' : '');

  const job = useCancellableJob<EquipmentFit>();
  const preview = usePreview();
  const [fitting, setFitting] = useState<{
    anchor: string;
    input: string | null;
    targets: readonly string[];
    source: BuildSession['currentRequest'];
    version: number;
    weapon: number;
  } | null>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  const liveFit = fitting && fitting.source === session.currentRequest && fitting.version === session.stateVersion && fitting.weapon === session.activeWeaponSet ? fitting : null;
  const endFit = (returnFocus = false) => {
    job.reset(); setFitting(null);
    if (returnFocus && trigger.current?.isConnected) trigger.current.focus({ preventScroll: true });
  };
  useEffect(() => { if (fitting && !liveFit) endFit(); }, [fitting, liveFit]);
  const runFit = (text: string, targets: readonly string[]) => {
    const request = session.currentRequest();
    if (!request || !session.calc || session.busy) return;
    const before = session.calc.stats;
    void job.start(({ signal }) => fitEquipment(request, before, text, targets, signal));
  };
  const openFit = (anchor: string, slot: string | null, opener: HTMLButtonElement, initial: string | null, libraryText?: string) => {
    job.reset(); trigger.current = opener; preview?.clear();
    if (anchor === 'slot') setCraftingItem(null);
    const targets = !slot || !allSlots.includes(slot) ? allSlots
      : allSlots.filter(candidate => squireBaseSlot(slot).startsWith('weapon') && anchor !== 'slot'
        ? squireBaseSlot(candidate).startsWith('weapon') : slotFamily(candidate) === slotFamily(slot));
    setFitting({ anchor, input: initial, targets, source: session.currentRequest, version: session.stateVersion, weapon: session.activeWeaponSet });
    if (libraryText) runFit(libraryText, targets);
  };
  const fitView = liveFit && <ItemFit key={liveFit.anchor} session={session} lang={lang} input={liveFit.input}
    onCompare={text => runFit(text, liveFit.targets)} onReset={job.reset} report={job.result} pending={job.running} error={job.error}
    preferred={selected} nameOf={slotName} onClose={() => endFit(true)} onApply={(slot, text) => {
      if (!liveFit || session.busy || job.running || !job.result?.positions.some(row => row.slot === slot) || job.result.text !== text) return;
      equip(slot, text);
      const appliedDraftKey = itemDraftKey(slot, session.activeWeaponSet);
      const appliedDraft = session.editorDrafts[appliedDraftKey];
      // Trying on a library item must not discard an unrelated, unsaved draft in the destination slot.
      if (liveFit.anchor === 'slot' && slot === selected && appliedDraft !== undefined && appliedDraft.trim() === text.trim()) {
        session.setEditorDraft(appliedDraftKey, null);
        setEditingKey(null);
      } else if (appliedDraft === undefined && editingKey === appliedDraftKey) {
        setEditingKey(null);
      }
      endFit(true);
    }} />;

  const openTool = (tool: 'crafting' | 'uniques') => {
    setCrafting(tool === 'crafting');
    setUniques(tool === 'uniques');
    requestAnimationFrame(() => {
      if (typeof document !== 'undefined') document.getElementById('items-heading')?.scrollIntoView?.({ block: 'start' });
    });
  };

  const artManifest = useArtManifest();
  const slotTexts = useMemo(() => allSlots.map(slot => textOf(slot)), [allSlots, items, session.flasks, session.limbs, session.squireItems]);
  const slotVisuals = useResolvedItemVisuals(artManifest, slotTexts);
  const slotVisualMap = useMemo(() => new Map(allSlots.map((slot, idx) => [slot, slotVisuals[idx]])), [allSlots, slotVisuals]);

  const [activeSocket, setActiveSocket] = useState<number | null>(null);
  selectDetailSocketRef.current = setActiveSocket;
  useEffect(() => { setActiveSocket(null); }, [selected, selectedText]);

  const [hoverPreview, setHoverPreview] = useState(() => readPreference(HOVER_PREVIEW_KEY) !== '0');
  const [hoverTarget, setHoverTarget] = useState<{ slot: string; anchor: HTMLElement } | null>(null);
  const hoverOpenTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const hoverCloseTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const hoverPinnedRef = useRef(false);
  const pointerSlotRef = useRef<{ slot: string; anchor: HTMLElement } | null>(null);
  const pointerInCardRef = useRef(false);
  const hoverTargetRef = useRef(hoverTarget);
  hoverTargetRef.current = hoverTarget;

  const clearHoverTimers = useCallback(() => {
    if (hoverOpenTimer.current !== null) { clearTimeout(hoverOpenTimer.current); hoverOpenTimer.current = null; }
    if (hoverCloseTimer.current !== null) { clearTimeout(hoverCloseTimer.current); hoverCloseTimer.current = null; }
  }, []);
  useEffect(() => clearHoverTimers, [clearHoverTimers]);

  const closeHoverCard = useCallback(() => {
    clearHoverTimers();
    hoverPinnedRef.current = false;
    pointerInCardRef.current = false;
    setHoverTarget(null);
  }, [clearHoverTimers]);

  const setHoverPreviewEnabled = useCallback((next: boolean) => {
    setHoverPreview(next);
    writePreference(HOVER_PREVIEW_KEY, next ? '1' : '0');
    if (!next) {
      pointerSlotRef.current = null;
      closeHoverCard();
    }
  }, [closeHoverCard]);

  const scheduleHoverOpen = useCallback((slot: string, anchor: HTMLElement) => {
    if (hoverPinnedRef.current) return;
    if (hoverCloseTimer.current !== null) { clearTimeout(hoverCloseTimer.current); hoverCloseTimer.current = null; }
    if (hoverOpenTimer.current !== null) { clearTimeout(hoverOpenTimer.current); hoverOpenTimer.current = null; }
    const delay = hoverTargetRef.current ? 90 : 200;
    hoverOpenTimer.current = setTimeout(() => {
      hoverOpenTimer.current = null;
      if (!hoverPinnedRef.current && anchor.isConnected) setHoverTarget({ slot, anchor });
    }, delay);
  }, []);

  const scheduleHoverClose = useCallback(() => {
    if (hoverOpenTimer.current !== null) { clearTimeout(hoverOpenTimer.current); hoverOpenTimer.current = null; }
    if (hoverPinnedRef.current) return;
    if (hoverCloseTimer.current !== null) clearTimeout(hoverCloseTimer.current);
    hoverCloseTimer.current = setTimeout(() => {
      hoverCloseTimer.current = null;
      if (!hoverPinnedRef.current) setHoverTarget(null);
    }, 220);
  }, []);

  const handleHoverPinnedChange = useCallback((pinned: boolean) => {
    const wasPinned = hoverPinnedRef.current;
    hoverPinnedRef.current = pinned;
    if (pinned) {
      if (hoverCloseTimer.current !== null) { clearTimeout(hoverCloseTimer.current); hoverCloseTimer.current = null; }
      return;
    }
    if (!wasPinned || pointerInCardRef.current) return;
    const hovered = pointerSlotRef.current;
    if (hovered && hovered.anchor.isConnected) {
      if (hovered.slot !== hoverTargetRef.current?.slot) scheduleHoverOpen(hovered.slot, hovered.anchor);
    } else if (hoverTargetRef.current) {
      scheduleHoverClose();
    }
  }, [scheduleHoverOpen, scheduleHoverClose]);

  const handleCardPointerEnter = useCallback(() => {
    pointerInCardRef.current = true;
    if (hoverCloseTimer.current !== null) { clearTimeout(hoverCloseTimer.current); hoverCloseTimer.current = null; }
  }, []);

  const handleCardPointerLeave = useCallback(() => {
    pointerInCardRef.current = false;
    scheduleHoverClose();
  }, [scheduleHoverClose]);

  const slotButton = (slot: string) => {
    const text = textOf(slot);
    const name = text ? slotName(slot) : null;
    const resolved = text ? slotVisualMap.get(slot) : null;
    const visual = resolved?.visual ?? null;
    const artFrame = resolved?.frame ?? null;
    const onPointerEnter = hoverPreview && text
      ? (event: ReactPointerEvent<HTMLButtonElement>) => {
          if (event.pointerType !== 'mouse') return;
          pointerSlotRef.current = { slot, anchor: event.currentTarget };
          scheduleHoverOpen(slot, event.currentTarget);
        }
      : undefined;
    const onPointerLeave = hoverPreview && text
      ? (event: ReactPointerEvent<HTMLButtonElement>) => {
          if (event.pointerType !== 'mouse') return;
          if (pointerSlotRef.current?.slot === slot) pointerSlotRef.current = null;
          scheduleHoverClose();
        }
      : undefined;
    return (
      <AppButton
        key={slot}
        className={`doll-slot${text ? ` rarity-${rarityOf(text)}` : ' doll-slot-empty'}${
          artFrame ? ' doll-slot-has-art' : ''
        }${visual?.corrupted ? ' is-corrupted' : ''}${
          selected === slot ? ' is-selected' : ''
        }`}
        onClick={() => {
          closeHoverCard();
          select(slot);
        }}
        onPointerEnter={onPointerEnter}
        onPointerLeave={onPointerLeave}
        aria-pressed={selected === slot}
      >
        {shown.current && text && <span key={text} className="doll-pulse" aria-hidden="true" />}
        <span className="doll-symbol"><SlotSymbol slot={slot} /></span>
        <span className="doll-slot-label">
          {slotLabel(lang, slot)}
          {hasNote(slot) && <span className="note-dot" aria-hidden />}
          {session.editorDrafts[itemDraftKey(slot, session.activeWeaponSet)] !== undefined && <>{' '}<span className="ui-badge">{tt('editor.draft')}</span></>}
        </span>
        {artFrame && visual && (
          <span className="doll-art-stage" aria-hidden="true">
            <ItemArtFrame
              manifest={artManifest}
              frame={artFrame}
              rarity={visual.rarity}
              size="slot"
              sockets={visual.sockets}
              filledSockets={visual.runes.length}
              runeNames={visual.runes}
              corrupted={visual.corrupted}
            />
          </span>
        )}
        {name ? (
          // The name joins a rare or unique item's own name and its base with a dot; the figure shows them on two lines.
          <span className="doll-caption">
            <span className="doll-item-name item-name">{name.split('·')[0]}</span>
            {name.includes('·') && <span className="doll-item-base">{name.split('·').slice(1).join(' · ')}</span>}
          </span>
        ) : (
          <span className="doll-empty">{tt('items.empty')}</span>
        )}
      </AppButton>
    );
  };

  const squireMinion = useMemo(
    () => session.calc?.minions?.find(m => m.summoned_by === SQUIRE_SKILL_ID || m.minion_id?.toLowerCase().includes('squire')) ?? null,
    [session.calc],
  );
  const squireIconFrame = useMemo(
    () => resolveSkillIcon(artManifest, SQUIRE_SKILL_ID),
    [artManifest],
  );
  const squireHeader = squireSlots.length > 0 ? (
    <div className="squire-panel-title">
      {squireIconFrame && (
        <span className="squire-panel-icon" aria-hidden="true">
          <ArtSprite manifest={artManifest} frame={squireIconFrame} className="size-full" />
        </span>
      )}
      <span className="doll-group-title">{tt('items.squire')}</span>
      {squireMinion && <span className="squire-level-badge">{tt('items.squireLevel', { level: squireMinion.level })}</span>}
    </div>
  ) : undefined;

  return (
    <section className="ui-page items-page" aria-labelledby="items-heading">
      <PageHeader id="items-heading" title={tt('items.title')} description={tt('ui.itemsHint')}>
        <WeaponSetControl session={session} lang={lang} />
        <AppButton aria-expanded={crafting} onClick={() => { setCrafting(value => !value); setUniques(false); }}>{craftT(lang, crafting ? 'close' : 'craft')}</AppButton>
        <AppButton aria-expanded={uniques} onClick={() => { setUniques(value => !value); setCrafting(false); }}>{uniqueT(lang, uniques ? 'close' : 'title')}</AppButton>
      </PageHeader>
      <p className="weapon-set-hint">{tt('weapons.hint')}</p>
      {uniques && <UniqueCatalog selectedSlot={selected} session={session} lang={lang} />}
      {crafting && <ItemCrafter selectedSlot={selected} session={session} lang={lang} />}
      <div className="items-workspace">
      <article className="items-equipped items-doll">
      <PaperDoll
        slot={slotButton}
        toolbar={
          <AppButton
            className="doll-hover-toggle"
            aria-pressed={hoverPreview}
            aria-label={tt('items.hoverPreview')}
            title={tt('items.hoverPreviewHint')}
            onClick={() => setHoverPreviewEnabled(!hoverPreview)}
          >
            {hoverPreview ? <Eye className="size-3.5" aria-hidden="true" /> : <EyeOff className="size-3.5" aria-hidden="true" />}
            {tt('items.hoverPreview')}
          </AppButton>
        }
        utilitySlots={utilitySlots}
        coinSlots={coinSlots}
        squireSlots={squireSlots}
        squireHeader={squireHeader}
        squireStats={squireMinion ? <SquireStatsPanel minion={squireMinion} lang={lang} /> : undefined}
        limbSlots={LIMB_SLOTS}
        limbsInUse={session.limbs.length > 0} labels={{ body: tt('items.title'), utility: tt('items.flasks'), coins: tt('items.coins'), squire: tt('items.squire'), squireHint: tt('items.squireHint'), limbs: tt('items.limbs'), limbsHint: tt('items.limbsHint') }} />
      {hoverTarget && hoverPreview && (
        <EquipmentHoverCard
          slot={hoverTarget.slot}
          anchor={hoverTarget.anchor}
          text={textOf(hoverTarget.slot)}
          selectedSlot={selected}
          isEquipment={isEquipmentSlot(hoverTarget.slot)}
          isUtility={isUtilitySlot(hoverTarget.slot)}
          session={session}
          lang={lang}
          onEquip={equip}
          onSelectSlot={select}
          onClose={closeHoverCard}
          onDisableHoverPreview={() => setHoverPreviewEnabled(false)}
          onPointerEnter={handleCardPointerEnter}
          onPointerLeave={handleCardPointerLeave}
          onPinnedChange={handleHoverPinnedChange}
        />
      )}
      </article>
      <div className="items-collection">
      {selected && (
        <div ref={detailRef} tabIndex={-1} role="region" aria-label={slotLabel(lang, selected)} className={`item-detail${selectedText ? ` rarity-${rarityOf(selectedText)}` : ''}`}>
          <header className="item-detail-header">
            <label className="item-position"><span className="item-slot">{tt('items.position')}</span>
              <AppSelect ariaLabel={tt('items.position')} value={selected}
                options={allSlots.map(slot => ({ value: slot, label: slotLabel(lang, slot) }))}
                onChange={select} />
            </label>
            {(candidates.length > 0 || buildCandidates.length > 0) && (
              <AppSelect
                ariaLabel={tt('items.switcher')}
                value={switcherValue}
                disabled={session.busy}
                options={[
                  ...(selectedText && !candidates.some((c) => c.text === selectedText) && !buildCandidates.some((c) => c.text === selectedText)
                    ? [{ value: '__current', label: tt('items.currentItem') }]
                    : []),
                  { value: '', label: tt('items.unequip') },
                  ...candidates.map((c, i) => ({ value: c.id, label: candidateNames[i] || c.name })),
                  ...buildCandidates.map((c, i) => ({
                    value: c.id,
                    label: tt(c.set ? 'items.squireFromSet' : 'items.squireFromBuild', {
                      name: buildCandidateNames[i] || itemLines(c.text)[0] || '',
                      slot: slotLabel(lang, c.slot),
                      ...(c.set ? { set: c.set } : {}),
                    }),
                  })),
                ]}
                onChange={(v) => {
                  if (v === '__current') return;
                  if (v === '') {
                    removeItem();
                    return;
                  }
                  const entry = candidates.find((c) => c.id === v) ?? buildCandidates.find((c) => c.id === v);
                  if (entry) switchTo(entry.text);
                }}
              />
            )}
            <span className="item-actions">
              <AppButton aria-expanded={liveFit?.anchor === 'slot'} disabled={session.busy || !session.calc}
                onClick={event => liveFit?.anchor === 'slot' ? endFit() : openFit('slot', selected, event.currentTarget, savedDraft ?? '')}>
                {tt('items.tryOn')}</AppButton>
              {onUpgrade && !isLimbSlot(selected) && !isCoinSlot(selected) && !isSquireSlot(selected) && <AppButton className="item-find-upgrade" onClick={() => onUpgrade(selected)}>{tradeAnalysisText(lang, 'findBetter')}</AppButton>}
              {(!editing || liveFit?.anchor === 'slot') && (
                <AppButton disabled={session.busy} onClick={() => { endFit(); setEditing(true); }}>
                  {selectedText ? tt('items.edit') : tt('items.add')}
                </AppButton>
              )}
              {selectedText && (
                <>
                  {isEquipmentSlot(selected) && <AppButton disabled={session.busy || !craftingDraft?.base}
                    aria-label={tt('items.editInCrafter')}
                    title={!craftingDraft?.base ? craftT(lang, craftingError ? 'error' : craftingDraft ? 'editUnavailable' : 'loading') : undefined}
                    aria-expanded={liveFit?.anchor !== 'slot' && craftingItem?.slot === selected && craftingItem.text === selectedText}
                    onClick={() => {
                      const opening = liveFit?.anchor === 'slot' || !(craftingItem?.slot === selected && craftingItem.text === selectedText);
                      endFit();
                      setCraftingItem(opening ? { slot: selected, text: selectedText } : null);
                    }}>
                    {tt('items.editInCrafter')}
                  </AppButton>}
                  <CopyButton text={selectedText} lang={lang} />
                  <AppButton
                    disabled={session.busy}
                    onClick={() => session.saveLibraryItem('item', selectedText, selected)}
                  >
                    {tt('lib.save')}
                  </AppButton>
                  <AppButton className="skill-remove" disabled={session.busy} onClick={removeItem}>
                    {tt('items.remove')}
                  </AppButton>
                </>
              )}
            </span>
          </header>
          {liveFit?.anchor === 'slot' ? fitView : <>
          {craftingItem?.slot === selected && craftingItem.text === selectedText && craftingDraft?.base && (
            <EquippedItemCrafter key={`${selected}:${selectedText}`} draft={craftingDraft} session={session} lang={lang} preferredSlot={selected} />
          )}
          {selectedText && isUtilitySlot(selected) && (
            <div className="flex flex-col gap-2">
              <label className="flex items-center gap-2">
                <AppInput type="checkbox" checked={session.flasks.find(item => item.slot === selected)?.active ?? true}
                  disabled={session.busy} aria-describedby="utility-selection-hint"
                  onChange={event => session.setFlasks(session.flasks.map(item => item.slot === selected
                    ? { ...item, active: event.target.checked } : item))} />
                {tt('items.utilitySelected')}
              </label>
              <p id="utility-selection-hint" className="items-hint">{utilitySlotsFor(cap).includes(selected)
                ? tt('items.utilitySelectionHint') : tt('items.charmOutsidePack', { limit: cap })}</p>
            </div>
          )}
          {editing ? (
            <div className="item-editor">
              <p className="items-hint">{tt('items.hint')}</p>
              <ItemAffixEditor key={draftKey} rows={10} value={draft} lang={lang}
                label={lang === 'en-US' ? `${selected} item text` : `${slotLabel(lang, selected)} · ${tt('items.editLines')}`} onChange={setDraft} />
              <div className="item-editor-actions">
                <AppButton className="button-primary" disabled={session.busy || !draft.trim()} onClick={applyEdit}>
                  {tt('items.apply')}
                </AppButton>
                <AppButton onClick={() => setEditing(false)}>{tt('items.cancel')}</AppButton>
              </div>
            </div>
          ) : selectedText ? (
            <>
              {showAugments && augmentInfo && (
                <div className="rune-editor" role="group" aria-label={upgradeT(lang, 'augmentTitle')}>
                  <span className="rune-editor-title">{upgradeT(lang, 'augmentTitle')}</span>
                  {Array.from({ length: augmentInfo.sockets }, (_, index) => {
                    const equipped = augmentInfo.runes[index] ?? '';
                    const label = `${upgradeT(lang, 'augmentSocket')} ${index + 1}`;
                    return <RuneSocketPicker key={`${draftKey}:${selectedText}:${index}`}
                      lang={lang} socket={label} destination={`${slotLabel(lang, selected)} · ${label}`}
                      current={runeOptions.find(option => option.value === equipped)
                        ?? { ...emptyRuneChoice, value: equipped, label: equipped || emptyRuneChoice.label }}
                      disabled={session.busy || runeBusy || !augmentInfo.editable}
                      options={socketRuneOptions[index] ?? [emptyRuneChoice]}
                      open={activeSocket === index}
                      onOpenChange={next => setActiveSocket(prev => next ? index : (prev === index ? null : prev))}
                      onApply={value => resocketRune(index, value)} />;
                  })}
                  {!augmentInfo.editable ? (
                    <p className="items-hint">{upgradeT(lang, augmentInfo.reason === 'unknown_base'
                      ? 'unknownBase' : augmentInfo.reason === 'invalid_sockets' ? 'augmentInvalid' : 'augmentReadOnly')}</p>
                  ) : augmentInfo.sockets === 0 ? (
                    <AppButton disabled={session.busy || runeBusy || augmentInfo.max_sockets <= 0} onClick={() => setSocketCount(1)}>
                      {tt('items.addSockets')}
                    </AppButton>
                  ) : (
                    <span className="socket-count-controls">
                      <AppButton
                        disabled={session.busy || runeBusy}
                        title={tt('items.socketRemove')}
                        aria-label={tt('items.socketRemove')}
                        onClick={() => setSocketCount(augmentInfo.sockets - 1)}
                      >{tt('items.removeSocketLabel')}</AppButton>
                      <AppButton
                        disabled={session.busy || runeBusy || augmentInfo.sockets >= augmentInfo.max_sockets}
                        title={tt('items.socketAdd')}
                        aria-label={tt('items.socketAdd')}
                        onClick={() => setSocketCount(augmentInfo.sockets + 1)}
                      >{tt('items.addSocketLabel')}</AppButton>
                    </span>
                  )}
                </div>
              )}
              {limitedAugments?.limitWarning && <p className="items-hint">{upgradeT(lang, 'augmentLimitUnknown')}</p>}
              {visibleRuneError && <p className="calc-error" role="alert">{visibleRuneError}</p>}
              <ItemDisplay text={selectedText} lang={lang} socketItems={detailSocketItems} />
              <NoteEditor
                value={session.annotations[noteKey(selected)] ?? ''}
                onCommit={(text) => session.setAnnotation(noteKey(selected), text)}
                lang={lang}
              />
            </>
          ) : isSquireSlot(selected) ? (
            <div className="squire-empty-actions">
              <p className="items-hint">{tt('items.squireEmptyHint')}</p>
              <div className="item-editor-actions">
                <AppButton className="button-primary" disabled={session.busy || !session.calc}
                  onClick={event => openFit('slot', selected, event.currentTarget, savedDraft ?? '')}>
                  {tt('items.pasteItem')}
                </AppButton>
                <AppButton onClick={() => openTool('uniques')}>{uniqueT(lang, 'title')}</AppButton>
                <AppButton onClick={() => openTool('crafting')}>{craftT(lang, 'craft')}</AppButton>
              </div>
            </div>
          ) : (
            <p className="item-empty-hint">{tt('items.empty')}</p>
          )}
          {selectedText && <ItemContribution session={session} slot={selected} lang={lang} />}
          {!isUtilitySlot(selected) && !isLimbSlot(selected) && !isSquireSlot(selected) && (
            <ItemOptimizer
              session={session}
              lang={lang}
              slot={selected}
              candidates={candidates}
              candidateNames={candidateNames}
              currentText={selectedText}
              onApply={(text) => (text === null ? removeItem() : switchTo(text))}
            />
          )}
          </>}
        </div>
      )}

      <article className="ui-card items-library">
        <h3 className="section-heading">{tt('lib.title')} <span className="ui-badge">{session.library.items.filter(item => item.kind === 'item').length}</span></h3>
        {!selected && <p id="library-slot-hint" className="items-hint">{tt('lib.selectSlotFirst')}</p>}
        <LibrarySection session={session} lang={lang} selectedSlot={selected} onEquip={switchTo}
          fitId={liveFit?.anchor} fitView={fitView} onCloseFit={() => endFit()}
          onTry={(entry, opener) => openFit(entry.id, entry.slot ?? null, opener, null, entry.text)} />
      </article>
      </div>
      </div>

      {build && build.items.jewels.length > 0 && (
        <>
          <h3 className="panel-subheading">{tt('items.jewels')}</h3>
          <JewelList texts={build.items.jewels} lang={lang} />
        </>
      )}
    </section>
  );
}

/** Jewel list (read-only from imported build; edit via sockets on the Tree page). */
function JewelList({ texts, lang }: { texts: string[]; lang: Lang }) {
  const [openIdx, setOpenIdx] = useState<number | null>(null);
  const names = useItemDisplayNames(texts, lang);
  return (
    <div className="library-list">
      {texts.map((text, i) => (
        <ItemRow
          key={i}
          text={text}
          name={names[i] || itemLines(text)[0] || ''}
          lang={lang}
          open={openIdx === i}
          onToggle={() => setOpenIdx(openIdx === i ? null : i)}
          actions={<CopyButton text={text} lang={lang} />}
        />
      ))}
    </div>
  );
}

/** Numbered rings share candidates; main hand and offhand remain distinct; Squire slots share their base equipment family. */
function slotFamily(slot: string): string {
  const normalized = squireBaseSlot(slot).toLowerCase();
  return /^(weapon|flask\s?)[12]$/.test(normalized) ? normalized : normalized.replace(/\s*\d+$/, '');
}

/** Whether an item recorded for `sourceSlot` can be offered directly for `targetSlot`. */
function slotCompatible(sourceSlot: string, targetSlot: string): boolean {
  if (slotFamily(sourceSlot) === slotFamily(targetSlot)) return true;
  return isSquireSlot(targetSlot)
    && squireBaseSlot(sourceSlot).startsWith('weapon')
    && squireBaseSlot(targetSlot).startsWith('weapon');
}

const CARD_PAGE_SIZE = 24;

/** Item library: saved gear and jewels; search/filter by selected slot, compare diffs, and equip in one click. */
function LibrarySection({
  session,
  lang,
  selectedSlot,
  onEquip, fitId, fitView, onTry, onCloseFit,
}: {
  session: BuildSession;
  lang: Lang;
  selectedSlot: string | null;
  onEquip: (text: string) => void;
  fitId?: string; fitView: ReactNode;
  onTry: (entry: LibraryItem, opener: HTMLButtonElement) => void; onCloseFit: () => void;
}) {
  const tt = bindT(lang);
  const { displayMode } = useUi();
  const isCardView = displayMode === 'game';
  const dialogs = useAppDialogs(lang);
  const captureAction = useSessionAction(session);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [collapsedIds, setCollapsedIds] = useState<ReadonlySet<string>>(() => new Set());
  const [editingEntry, setEditingEntry] = useState<{ id: string; draft: string } | null>(null);
  const [query, setQuery] = useState('');
  const [slotOnly, setSlotOnly] = useState(true);
  const [buildOnly, setBuildOnly] = useState(false);
  const all = useMemo(() => session.library.items.filter(i => i.kind === 'item'), [session.library.items]);
  // Translate `"Name·Base"` display names in batch so Chinese UI search matches both localized and English names.
  const names = useItemDisplayNames(
    all.map((i) => i.text),
    lang,
  );
  const displayNamesById = useMemo(
    () => new Map(all.map((entry, i) => [entry.id, names[i] || entry.name])),
    [all, names],
  );
  const buildNamesById = useMemo(
    () => new Map((session.workspace?.builds ?? []).map(build => [build.id, build.name])),
    [session.workspace?.builds],
  );
  const entries = useMemo(() => all.map(entry => entry.text.split('\n').map(cleanLine)), [all]);
  const alternate = useSearchAliases(entries, query);
  const match = searchMatcher(query);
  const items = all.filter((entry, i) => {
    if (buildOnly && (!entry.sourceBuild || entry.sourceBuild.id !== session.workspace?.activeBuild)) return false;
    // When "Selected slot only" is checked, hide legacy items lacking a recorded slot (unknown slot != matching slot).
    if (
      slotOnly &&
      selectedSlot &&
      (!entry.slot || !slotCompatible(entry.slot, selectedSlot))
    ) {
      return false;
    }
    return match(entry.text, entry.name, names[i], alternate[i]);
  });
  // Bound eager <ItemDisplay> card mounts in game mode; reset pagination when filter criteria change.
  const filterKey = `${query}\0${slotOnly ? selectedSlot ?? '' : ''}\0${buildOnly ? session.workspace?.activeBuild ?? '' : ''}`;
  const [cardPage, setCardPage] = useState<{ key: string; limit: number }>({ key: filterKey, limit: CARD_PAGE_SIZE });
  const visibleLimit = cardPage.key === filterKey ? cardPage.limit : CARD_PAGE_SIZE;
  const visibleItems = isCardView ? items.slice(0, visibleLimit) : items;

  const canUse = (entry: LibraryItem) => Boolean(selectedSlot && entry.slot && slotCompatible(entry.slot, selectedSlot));
  /** The current build with `entry` in the selected slot. */
  const withEntry = (entry: LibraryItem) => {
    const request = session.currentRequest();
    if (!request || !selectedSlot) return null;
    if (isUtilitySlot(selectedSlot)) return { ...request, flasks: replaceUtility(request.flasks ?? [], selectedSlot, entry.text) };
    const field = isLimbSlot(selectedSlot) ? 'limbs' : isSquireSlot(selectedSlot) ? 'squire_items' : 'items';
    const rest = (request[field] ?? []).filter((it) => it.slot !== selectedSlot);
    return { ...request, [field]: [...rest, { slot: selectedSlot, text: entry.text }] };
  };
  const preview = usePreview();
  const closeFitRef = useRef(onCloseFit);
  closeFitRef.current = onCloseFit;
  const fitVisible = Boolean(fitId && fitId !== 'slot' && visibleItems.some(entry => entry.id === fitId));
  useEffect(() => {
    if (fitId && fitId !== 'slot' && !fitVisible) closeFitRef.current();
  }, [fitId, fitVisible]);

  const equip = (entry: LibraryItem) => {
    if (!canUse(entry)) return;
    onEquip(entry.text);
    onCloseFit();
  };

  if (all.length === 0) return <p className="items-hint">{tt('lib.empty')}</p>;
  return (
    <>
      <div className="library-toolbar" role="group" aria-label={tt('lib.title')}>
        <AppInput
          type="search"
          className="library-search"
          placeholder={tt('lib.search')}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label={tt('lib.search')}
        />
        <label className="library-slot-filter"><AppInput type="checkbox" aria-label={tt('lib.thisBuild')} checked={buildOnly}
          onChange={event => setBuildOnly(event.target.checked)} />{tt('lib.thisBuild')}</label>
        {selectedSlot && (
          <label className="library-slot-filter">
            <AppInput
              type="checkbox"
              checked={slotOnly}
              onChange={(e) => setSlotOnly(e.target.checked)}
            />
            {tt('format.parenthetical', { label: tt('lib.filterSlot'), detail: slotLabel(lang, selectedSlot) })}
          </label>
        )}
      </div>
      {items.length === 0 && <p className="items-hint">{tt('lib.noMatch')}</p>}
    <div className="library-list" data-library-view={isCardView ? 'cards' : 'rows'}>
      {visibleItems.map((entry) => {
        const displayName = displayNamesById.get(entry.id) ?? entry.name;
        const confirmDelete = tt('lib.confirmDelete', { name: displayName });
        const isEditing = editingEntry?.id === entry.id;
        const isOpen = isEditing || fitId === entry.id || (isCardView ? !collapsedIds.has(entry.id) : expandedId === entry.id);
        return (
          <ItemRow
            key={entry.id}
            text={entry.text}
            name={displayName}
            lang={lang}
            cardMode={isCardView}
            hideDisplay={isEditing}
            source={entry.sourceBuild ? tt('lib.sourceBuild').replace('{name}', buildNamesById.get(entry.sourceBuild.id) || entry.sourceBuild.name || tt('lib.unnamedBuild')) : tt('lib.sourceUnknown')}
            slotTag={entry.slot ? slotLabel(lang, entry.slot) : undefined}
            hover={!isEditing && !fitId && preview && selectedSlot && canUse(entry) ? {
              onEnter: event => preview.show({ key: `${selectedSlot}:${entry.id}`, label: `${slotLabel(lang, selectedSlot)} ← ${displayName}`, request: () => withEntry(entry) }, event.currentTarget),
              onLeave: preview.clear,
            } : undefined}
            open={isOpen}
            onToggle={() => {
              if (fitId && fitId !== 'slot') onCloseFit();
              if (isEditing) setEditingEntry(null);
              if (isCardView) {
                setCollapsedIds(prev => {
                  const next = new Set(prev);
                  if (next.has(entry.id)) next.delete(entry.id);
                  else next.add(entry.id);
                  return next;
                });
              } else {
                setExpandedId(expandedId === entry.id ? null : entry.id);
              }
            }}
            actions={
              <>
                <AppButton
                  aria-expanded={isEditing}
                  disabled={session.busy}
                  onClick={() => {
                    if (fitId && fitId !== 'slot') onCloseFit();
                    if (isEditing) {
                      setEditingEntry(null);
                    } else {
                      setEditingEntry({ id: entry.id, draft: entry.text });
                      if (!isCardView) setExpandedId(entry.id);
                    }
                  }}
                >
                  {tt('lib.edit')}
                </AppButton>
                <CopyButton text={entry.text} lang={lang} />
                <AppButton disabled={session.busy || !session.calc}
                  aria-expanded={fitId === entry.id} onClick={event => {
                    if (isEditing) setEditingEntry(null);
                    if (fitId === entry.id) { onCloseFit(); return; }
                    setExpandedId(entry.id);
                    onTry(entry, event.currentTarget);
                  }}>{tt('items.tryOn')}</AppButton>
                {canUse(entry) && fitId !== entry.id && <AppButton disabled={session.busy} onClick={() => equip(entry)}>
                  {tt('lib.equip')}
                </AppButton>}
                <AppButton
                  title={tt('lib.delete')}
                  data-agent-confirm={confirmDelete}
                  onClick={async event => {
                    const valid = captureAction();
                    if (!await dialogs.confirm(confirmDelete, tt('lib.delete'), event.currentTarget) || !valid()) return;
                    if (fitId === entry.id) onCloseFit();
                    if (isEditing) setEditingEntry(null);
                    session.removeLibraryItem(entry.id);
                  }}
                >
                  {tt('lib.delete')}
                </AppButton>
              </>
            }
          >
            {fitId === entry.id && fitView}
            {isEditing && (
              <div className="item-editor library-item-editor">
                <div className="item-editor-actions">
                  <AppButton
                    className="button-primary"
                    disabled={session.busy || !editingEntry.draft.trim()}
                    onClick={() => {
                      session.updateLibraryItem(entry.id, editingEntry.draft);
                      setEditingEntry(null);
                    }}
                  >
                    {tt('lib.saveChanges')}
                  </AppButton>
                  <AppButton onClick={() => setEditingEntry(null)}>{tt('items.cancel')}</AppButton>
                </div>
                <ItemAffixEditor
                  key={entry.id}
                  rows={8}
                  value={editingEntry.draft}
                  lang={lang}
                  label={`${displayName} · ${tt('items.editLines')}`}
                  onChange={next => setEditingEntry(cur => cur && cur.id === entry.id ? { ...cur, draft: next } : cur)}
                />
              </div>
            )}
          </ItemRow>
        );
      })}
    </div>
      {isCardView && items.length > visibleItems.length && (
        <div className="library-more-row">
          <AppButton onClick={() => setCardPage({ key: filterKey, limit: visibleLimit + CARD_PAGE_SIZE })}>
            {tt('lib.showMore', { count: Math.min(CARD_PAGE_SIZE, items.length - visibleItems.length) })}
          </AppButton>
        </div>
      )}
    </>
  );
}
