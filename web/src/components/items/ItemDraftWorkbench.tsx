import { useEffect, useState } from 'react';
import { getBackend } from '../../api/backend';
import type { ItemLineJson } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { rarityOf } from '../../hooks/useLocalizedLines';
import { bindT, type Lang } from '../../lib/i18n';
import { AppButton } from '../shared/controls';
import { useSessionAction } from '../shared/useSessionAction';
import { resolveDamageObjective } from '../../lib/mainMinion';
import { craftT } from '../../lib/itemCraftingText';
import type { TradeBase, TradeCatalog } from '../../lib/tradeOptimizer';
import { ItemReplacementCheck } from '../trade/ItemReplacementCheck';
import { CraftingAffixEditor } from '../affixes/CraftingAffixEditor';
import '../trade/trade.css';

const objective = { stat: 'TotalDPS', secondaryStat: 'TotalEHP', constraints: [] };

/** Canonical drafts remain local until the existing preview explicitly applies a variant. */
export function ItemDraftWorkbench({ initialText, base, catalog, session, lang, editable = true, preferredSlot, onJewelDraft, onApplied }: {
  initialText: string; base: TradeBase; catalog: TradeCatalog; session: BuildSession; lang: Lang; editable?: boolean;
  preferredSlot?: string | null;
  onJewelDraft?: (text: string) => void;
  onApplied?: () => void;
}) {
  const [draft, setDraft] = useState<{ text: string; lines: ItemLineJson[] } | null>(null);
  const [input, setInput] = useState({ text: initialText, revision: 0 });
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState(false);
  const [staging, setStaging] = useState(false);
  const [stageError, setStageError] = useState(false);
  const captureAction = useSessionAction(session);
  const [jewelSockets, setJewelSockets] = useState<number[] | null>(null);
  useEffect(() => {
    let cancelled = false;
    setDraft(null); setError(false);
    getBackend().then(async backend => {
      await backend.normalizeItemDraft(input.text);
      const text = input.text;
      const lines = await backend.classifyItemLines(text);
      if (!cancelled) { setDraft({ text, lines }); setDirty(false); }
    }).catch(() => { if (!cancelled) setError(true); });
    return () => { cancelled = true; };
  }, [input]);
  const needsPositions = !onJewelDraft;
  useEffect(() => {
    let cancelled = false;
    setJewelSockets(null);
    if (!needsPositions) return;
    getBackend().then(backend => backend.loadPassiveTree()).then(nodes => {
      if (!cancelled) setJewelSockets(nodes.filter(node => node.kind === 'jewel_socket').map(node => node.skill));
    }).catch(() => { if (!cancelled) setJewelSockets([]); });
    return () => { cancelled = true; };
  }, [session.dataVersion, needsPositions]);
  if (error) return <p role="alert">{craftT(lang, 'error')}</p>;
  if (!draft || (needsPositions && !jewelSockets)) return <p role="status">{craftT(lang, 'loading')}</p>;
  const compare = async (text: string) => {
    if (!onJewelDraft) {
      setInput(previous => ({ text, revision: previous.revision + 1 }));
      return;
    }
    const current = captureAction();
    setStaging(true); setStageError(false);
    try {
      await (await getBackend()).normalizeItemDraft(text);
      if (current()) onJewelDraft(text);
    } catch { if (current()) setStageError(true); }
    finally { setStaging(false); }
  };
  return <div className="item-draft-workbench">
    {editable && rarityOf(draft.text) !== 'normal' && <CraftingAffixEditor key={draft.text}
      text={draft.text} lines={draft.lines} base={base} catalog={catalog} characterLevel={100} lang={lang}
      disabled={session.busy || staging} initiallyOpen compareLabel={onJewelDraft ? bindT(lang)('tree.useJewelDraft') : craftT(lang, 'compareEquipped')}
      onCompare={compare} onDirtyChange={setDirty} />}
    {stageError && <p role="alert">{craftT(lang, 'error')}</p>}
    {editable && rarityOf(draft.text) === 'normal' && <p>{craftT(lang, 'normalHint')}</p>}
    {onJewelDraft && rarityOf(draft.text) === 'normal' && <AppButton disabled={session.busy} onClick={() => onJewelDraft(draft.text)}>{bindT(lang)('tree.useJewelDraft')}</AppButton>}
    {!dirty && jewelSockets && !onJewelDraft && <ItemReplacementCheck key={draft.text} session={session} lang={lang} active={true}
      objective={resolveDamageObjective(objective, session.calc)} catalog={catalog} jewelSockets={jewelSockets} goalLabel="" onEditGoal={() => {}}
      initialItemText={draft.text} candidate={{ kind: base.category === 'jewel' ? 'jewel' : 'item' }} preferredSlot={preferredSlot} onApplied={onApplied} />}
  </div>;
}
