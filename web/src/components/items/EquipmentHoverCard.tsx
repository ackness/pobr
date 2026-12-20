import { useEffect, useState } from 'react';
import { EyeOff, Pencil, SlidersHorizontal, X } from 'lucide-react';
import type { BuildSession } from '../../hooks/useBuildSession';
import { bindT, slotLabel, type Lang } from '../../lib/i18n';
import { upgradeT } from '../../lib/upgradeText';
import { ItemAffixEditor } from '../affixes/ItemAffixEditor';
import { AppButton, AppInput } from '../shared/controls';
import { Popover, PopoverContent, PopoverTitle } from '../ui/popover';
import { ItemDisplay } from './ItemDisplay';
import { RuneSocketPicker } from './RuneSocketPicker';
import { useSlotAugments } from './useSlotAugments';

interface Props {
  slot: string | null;
  anchor: HTMLElement | null;
  text: string | undefined;
  selectedSlot: string | null;
  isEquipment: boolean;
  isUtility: boolean;
  session: BuildSession;
  lang: Lang;
  onEquip: (slot: string, text: string | null) => void;
  onSelectSlot: (slot: string) => void;
  onClose: () => void;
  onDisableHoverPreview: () => void;
  onPointerEnter: () => void;
  onPointerLeave: () => void;
  onPinnedChange: (pinned: boolean) => void;
}

export function EquipmentHoverCard({
  slot,
  anchor,
  text,
  selectedSlot,
  isEquipment,
  isUtility,
  session,
  lang,
  onEquip,
  onSelectSlot,
  onClose,
  onDisableHoverPreview,
  onPointerEnter,
  onPointerLeave,
  onPinnedChange,
}: Props) {
  const tt = bindT(lang);
  const open = Boolean(slot && anchor && text);
  const [editingSlot, setEditingSlot] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [openSocket, setOpenSocket] = useState<number | null>(null);

  const editing = Boolean(slot && editingSlot === slot);
  const {
    augmentInfo,
    showAugments,
    runeBusy,
    visibleRuneError,
    runeOptions,
    emptyRuneChoice,
    socketRuneOptions,
    socketItems,
    resocketRune,
    setSocketCount,
  } = useSlotAugments({
    slot: open ? slot : null,
    text: open ? text : undefined,
    enabled: open && isEquipment,
    editing,
    session,
    lang,
    onReforged: onEquip,
    onSelectSocket: setOpenSocket,
  });

  const pinned = editing || openSocket !== null || runeBusy;

  useEffect(() => {
    onPinnedChange(pinned);
  }, [pinned, onPinnedChange]);

  useEffect(() => {
    if (!open) {
      setEditingSlot(null);
      setOpenSocket(null);
    }
  }, [open, slot]);

  if (!open || !slot || !text) return null;

  const activeSocketChoice = openSocket !== null && augmentInfo
    ? (() => {
        const equipped = augmentInfo.runes[openSocket] ?? '';
        return runeOptions.find(option => option.value === equipped)
          ?? { ...emptyRuneChoice, value: equipped, label: equipped || emptyRuneChoice.label };
      })()
    : null;

  return (
    <>
      <Popover
        open={open}
        modal={false}
        dismissible={!pinned}
        onOpenChange={(next) => {
          if (!next && !pinned) onClose();
        }}
      >
        <PopoverContent
          anchor={anchor}
          side="right"
          align="start"
          sideOffset={10}
          collisionPadding={12}
          initialFocus="none"
          finalFocus="none"
          className="equipment-hover-popover"
          onPointerEnter={onPointerEnter}
          onPointerLeave={onPointerLeave}
        >
          <header className="equipment-hover-head">
            <PopoverTitle className="equipment-hover-title">
              <span>{slotLabel(lang, slot)}</span>
            </PopoverTitle>
            <div className="equipment-hover-actions">
              {!editing && (
                <AppButton
                  disabled={session.busy}
                  onClick={() => {
                    setDraft(text);
                    setEditingSlot(slot);
                  }}
                >
                  <Pencil className="size-3.5" aria-hidden="true" />
                  {tt('items.edit')}
                </AppButton>
              )}
              {slot !== selectedSlot && (
                <AppButton
                  onClick={() => {
                    onSelectSlot(slot);
                    onClose();
                  }}
                >
                  <SlidersHorizontal className="size-3.5" aria-hidden="true" />
                  {tt('items.openDetail')}
                </AppButton>
              )}
              <AppButton
                className="equipment-hover-icon-btn"
                title={tt('items.disableHoverPreview')}
                aria-label={tt('items.disableHoverPreview')}
                onClick={onDisableHoverPreview}
              >
                <EyeOff className="size-3.5" aria-hidden="true" />
              </AppButton>
              <AppButton
                className="equipment-hover-icon-btn"
                title={tt('common.close')}
                aria-label={tt('common.close')}
                onClick={() => {
                  setEditingSlot(null);
                  setOpenSocket(null);
                  onClose();
                }}
              >
                <X className="size-3.5" aria-hidden="true" />
              </AppButton>
            </div>
          </header>

          <div className="equipment-hover-body">
            {isUtility && (
              <label className="equipment-hover-utility-toggle">
                <AppInput
                  type="checkbox"
                  checked={session.flasks.find(item => item.slot === slot)?.active ?? true}
                  disabled={session.busy}
                  onChange={(event) => session.setFlasks(
                    session.flasks.map(item => (item.slot === slot ? { ...item, active: event.target.checked } : item)),
                  )}
                />
                {tt('items.utilitySelected')}
              </label>
            )}

            {editing ? (
              <div className="equipment-hover-editor">
                <ItemAffixEditor
                  key={`hover:${slot}:${text}`}
                  rows={8}
                  value={draft}
                  lang={lang}
                  label={lang === 'en-US' ? `${slot} item text` : `${slotLabel(lang, slot)} · ${tt('items.editLines')}`}
                  onChange={setDraft}
                />
                <div className="item-editor-actions">
                  <AppButton
                    className="button-primary"
                    disabled={session.busy || !draft.trim()}
                    onClick={() => {
                      onEquip(slot, draft);
                      setEditingSlot(null);
                    }}
                  >
                    {tt('items.apply')}
                  </AppButton>
                  <AppButton onClick={() => setEditingSlot(null)}>{tt('items.cancel')}</AppButton>
                </div>
              </div>
            ) : (
              <>
                {showAugments && augmentInfo && augmentInfo.editable && (
                  <div className="equipment-hover-sockets-bar" role="group" aria-label={upgradeT(lang, 'augmentTitle')}>
                    <span className="equipment-hover-sockets-summary">
                      {upgradeT(lang, 'augmentTitle')} · {augmentInfo.sockets}/{augmentInfo.max_sockets}
                    </span>
                    {augmentInfo.sockets === 0 ? (
                      <AppButton
                        disabled={session.busy || runeBusy || augmentInfo.max_sockets <= 0}
                        onClick={() => setSocketCount(1)}
                      >
                        {tt('items.addSockets')}
                      </AppButton>
                    ) : (
                      <span className="socket-count-controls">
                        <AppButton
                          disabled={session.busy || runeBusy}
                          title={tt('items.socketRemove')}
                          aria-label={tt('items.socketRemove')}
                          onClick={() => setSocketCount(augmentInfo.sockets - 1)}
                        >
                          {tt('items.removeSocketLabel')}
                        </AppButton>
                        <AppButton
                          disabled={session.busy || runeBusy || augmentInfo.sockets >= augmentInfo.max_sockets}
                          title={tt('items.socketAdd')}
                          aria-label={tt('items.socketAdd')}
                          onClick={() => setSocketCount(augmentInfo.sockets + 1)}
                        >
                          {tt('items.addSocketLabel')}
                        </AppButton>
                      </span>
                    )}
                  </div>
                )}
                {visibleRuneError && <p className="calc-error" role="alert">{visibleRuneError}</p>}
                <ItemDisplay text={text} lang={lang} socketItems={socketItems} />
              </>
            )}
          </div>
        </PopoverContent>
      </Popover>

      {openSocket !== null && augmentInfo && activeSocketChoice && (
        <RuneSocketPicker
          key={`hover-socket:${slot}:${text}:${openSocket}`}
          lang={lang}
          socket={`${upgradeT(lang, 'augmentSocket')} ${openSocket + 1}`}
          destination={`${slotLabel(lang, slot)} · ${upgradeT(lang, 'augmentSocket')} ${openSocket + 1}`}
          current={activeSocketChoice}
          options={socketRuneOptions[openSocket] ?? [emptyRuneChoice]}
          disabled={session.busy || runeBusy || !augmentInfo.editable}
          open
          showTrigger={false}
          onOpenChange={(next) => {
            if (!next) setOpenSocket(null);
          }}
          onApply={(value) => resocketRune(openSocket, value)}
        />
      )}
    </>
  );
}
