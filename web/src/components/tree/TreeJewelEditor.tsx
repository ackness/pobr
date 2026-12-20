import { useCallback, useEffect, useRef } from 'react';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useItemDisplayNames } from '../../hooks/useLocalizedLines';
import { bindT, type Lang } from '../../lib/i18n';
import { ItemAffixEditor } from '../affixes/ItemAffixEditor';
import { AppButton } from '../shared/controls';
import { AppSelect } from '../shared/AppSelect';
import { NoteEditor } from '../shared/NoteEditor';
import { JewelDraftSources } from './JewelDraftSources';
import { ItemArtFrame } from '../items/Poe2ItemFrame';
import { ArtSprite } from '../shared/ArtSprite';
import { resolveJewelSocketArt, useArtManifest, useResolvedItemVisual } from '../../lib/artAtlas';

const JEWEL_TEMPLATE = 'Rarity: RARE\nMy Jewel\nEmerald\n+50 to maximum Life';

export interface JewelEdit {
  socket: number;
  draft: string;
}

/** Jewel socket editor: draft textarea, library picker, notes and draft sources. */
export function TreeJewelEditor({ session, lang, jewelEdit, socketText, socketLabel, allocated, activeRef,
  onApply, onUnallocate, onClose, onJewelSearch, selectedSkill }: {
  session: BuildSession;
  lang: Lang;
  jewelEdit: JewelEdit;
  socketText: string;
  socketLabel?: string;
  allocated: boolean;
  activeRef: React.RefObject<JewelEdit | null>;
  onApply: (text: string, focusSkill: number | null) => void;
  onUnallocate: () => void;
  onClose: () => void;
  onJewelSearch?: (socket: number) => void;
  selectedSkill: number | null;
}) {
  const tt = bindT(lang);
  const manifest = useArtManifest();
  const previewText = jewelEdit.draft || socketText;
  const { visual: resolvedJewelVisual, frame: jewelItemArt } = useResolvedItemVisual(manifest, previewText);
  const jewelVisual = previewText ? resolvedJewelVisual : null;
  const jewelOrbArt = resolveJewelSocketArt(manifest, previewText);
  const jewelRef = useRef<HTMLDivElement>(null);
  const applyJewelRef = useRef<HTMLButtonElement>(null);
  const focusStagedJewel = useCallback(() => {
    (applyJewelRef.current?.disabled ? jewelRef.current : applyJewelRef.current)?.focus();
  }, []);
  useEffect(() => {
    jewelRef.current?.focus({ preventScroll: true });
    jewelRef.current?.scrollIntoView({ block: 'nearest' });
  }, [jewelEdit.socket]);

  const jewelDraftKey = `jewel:${jewelEdit.socket}`;
  const jewelLib = session.library.items.filter((i) => i.kind === 'jewel');
  const jewelNames = useItemDisplayNames(
    jewelLib.map((e) => e.text),
    lang,
  );

  return (
    <div className="jewel-editor" ref={jewelRef} tabIndex={-1} role="group" aria-label={tt('tree.jewel')}>
      <header className="item-detail-header">
        <span className="item-slot jewel-editor-slot-head">
          {jewelItemArt && jewelVisual ? (
            <ItemArtFrame manifest={manifest} frame={jewelItemArt} rarity={jewelVisual.rarity} size="mini" className="jewel-editor-art" />
          ) : jewelOrbArt ? (
            <ArtSprite manifest={manifest} frame={jewelOrbArt} className="jewel-editor-orb" />
          ) : null}
          {socketLabel ?? tt('tree.jewel')}
        </span>
        <span className="item-actions">
          <AppButton
            ref={applyJewelRef}
            disabled={session.busy || !allocated || jewelEdit.draft === socketText
              || (jewelEdit.draft !== '' && !jewelEdit.draft.trim())}
            onClick={() => onApply(jewelEdit.draft, jewelEdit.socket)}
          >
            {tt('items.apply')}
          </AppButton>
          {session.jewels.some((j) => j.socket_node === jewelEdit.socket) && (
            <AppButton
              className="skill-remove"
              disabled={session.busy}
              onClick={() => onApply('', selectedSkill ?? jewelEdit.socket)}
            >
              {tt('items.remove')}
            </AppButton>
          )}
          <AppButton
            disabled={session.busy}
            onClick={onUnallocate}
          >
            {tt('tree.unallocSocket')}
          </AppButton>
          <AppButton
            disabled={session.busy || !jewelEdit.draft.trim()}
            onClick={() => session.saveLibraryItem('jewel', jewelEdit.draft)}
          >
            {tt('lib.save')}
          </AppButton>
          <AppButton disabled={session.busy} onClick={() => onClose()}>{tt('items.cancel')}</AppButton>
        </span>
      </header>
      <p className="tree-hint">{tt('tree.jewelHint')}</p>
      <JewelDraftSources key={jewelEdit.socket} session={session} lang={lang}
        onDraft={text => {
          if (activeRef.current !== jewelEdit) return false;
          session.setEditorDraft(jewelDraftKey, text === socketText ? null : text);
          return true;
        }}
        onDraftReady={focusStagedJewel} />
      <NoteEditor
        value={session.annotations[`jewel:${jewelEdit.socket}`] ?? ''}
        onCommit={(text) => session.setAnnotation(`jewel:${jewelEdit.socket}`, text)}
        lang={lang}
      />
      {jewelLib.length > 0 && (
        <div className="jewel-library">
          {(() => {
            const value = jewelLib.find(entry => entry.text === jewelEdit.draft)?.id
              ?? (!jewelEdit.draft ? '' : jewelEdit.draft === socketText ? '__current' : '__draft');
            return (
              <AppSelect
                ariaLabel={tt('items.switcher')}
                value={value}
                disabled={session.busy}
                options={[
                  ...(value === '__draft' ? [{ value, label: tt('editor.draft') }] : []),
                  ...(socketText && !jewelLib.some((e) => e.text === socketText)
                    ? [{ value: '__current', label: tt('items.currentItem') }]
                    : []),
                  { value: '', label: tt('items.unequip') },
                  ...jewelLib.map((entry, i) => ({
                    value: entry.id,
                    label: jewelNames[i] || entry.name,
                  })),
                ]}
                onChange={(v) => {
                  const text = v === '__current' ? socketText : v === '' ? '' : jewelLib.find(entry => entry.id === v)?.text;
                  if (text !== undefined) session.setEditorDraft(jewelDraftKey, text === socketText ? null : text);
                }}
              />
            );
          })()}
        </div>
      )}
      {onJewelSearch && session.allocatedNodes.includes(jewelEdit.socket) && <AppButton
        onClick={() => onJewelSearch(jewelEdit.socket)}>{tt('trade.radiusJewel')}</AppButton>}
      <ItemAffixEditor key={jewelEdit.socket} rows={7} placeholder={JEWEL_TEMPLATE} value={jewelEdit.draft}
        lang={lang} label={tt('tree.jewel')} onChange={text => session.setEditorDraft(jewelDraftKey, text === socketText ? null : text)} />
    </div>
  );
}
