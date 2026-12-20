import type { ReactNode } from 'react';
import type { ItemAugmentInfo } from '../../api/types';
import { bindT, type Lang } from '../../lib/i18n';
import { upgradeT } from '../../lib/upgradeText';
import {
  MAX_DISPLAY_SOCKETS,
  resolveItemArt,
  resolveUiFrame,
  type ArtManifest,
  type ItemSpriteFrame,
} from '../../lib/artAtlas';
import { ArtSprite } from '../shared/ArtSprite';
import { usePanelActive } from '../shared/UiContext';
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '../ui/tooltip';
import './poe2ItemFrame.css';

export interface SocketSlotView {
  index: number;
  label: string;
  runeName?: string;
  displayName?: string;
  emptyLabel?: string;
  effects?: readonly string[];
  hint?: string;
  interactive?: boolean;
  disabled?: boolean;
  onSelect?: () => void;
}

export function buildSocketSlotViews({
  augmentInfo,
  lang,
  runeOptions,
  emptyRuneChoice,
  disabled,
  onSelect,
}: {
  augmentInfo: ItemAugmentInfo;
  lang: Lang;
  runeOptions: readonly { value: string; label: string; effects: readonly string[] }[];
  emptyRuneChoice: { value: string; label: string; effects: readonly string[] };
  disabled: boolean;
  onSelect: (index: number) => void;
}): SocketSlotView[] {
  const tt = bindT(lang);
  const socketWord = upgradeT(lang, 'augmentSocket');
  const readOnlyHint = !augmentInfo.editable
    ? upgradeT(lang, augmentInfo.reason === 'unknown_base'
      ? 'unknownBase'
      : augmentInfo.reason === 'invalid_sockets' ? 'augmentInvalid' : 'augmentReadOnly')
    : undefined;
  return Array.from({ length: augmentInfo.sockets }, (_, index): SocketSlotView => {
    const equipped = augmentInfo.runes[index] ?? '';
    const choice = runeOptions.find(option => option.value === equipped)
      ?? { ...emptyRuneChoice, value: equipped, label: equipped || emptyRuneChoice.label };
    return {
      index,
      label: `${socketWord} ${index + 1}`,
      runeName: equipped || undefined,
      displayName: equipped ? choice.label : undefined,
      emptyLabel: emptyRuneChoice.label,
      effects: choice.effects.length > 0 ? choice.effects : undefined,
      hint: augmentInfo.editable
        ? tt(equipped ? 'items.socketClickEdit' : 'items.socketClickInsert')
        : readOnlyHint,
      interactive: augmentInfo.editable,
      disabled: disabled || !augmentInfo.editable,
      onSelect: () => onSelect(index),
    };
  });
}

function uiRarityKey(rarity: string): 'normal' | 'magic' | 'rare' | 'unique' | 'relic' | 'gem' {
  if (rarity === 'magic' || rarity === 'rare' || rarity === 'unique' || rarity === 'relic' || rarity === 'gem') {
    return rarity;
  }
  return 'normal';
}

/**
 * PoE2 in-game 3-slice ornamental item header bar (left cap + stretched center + right cap)
 * with optional Vaal / Desecrated / Fractured corner emblems.
 * Gracefully falls back to styled CSS metal banding when the art manifest is absent.
 */
export function Poe2HeaderFrame({
  manifest,
  rarity,
  doubleLine,
  emblems,
  children,
}: {
  manifest: ArtManifest | null;
  rarity: string;
  doubleLine: boolean;
  emblems?: { desecrated?: boolean; mutated?: boolean; fractured?: boolean };
  children: ReactNode;
}) {
  const key = uiRarityKey(rarity);
  const prefix =
    (key === 'normal' || key === 'magic') && doubleLine
      ? `header_${key}_double`
      : `header_${key}`;
  const left = resolveUiFrame(manifest, `${prefix}_left`) ?? resolveUiFrame(manifest, `header_${key}_left`);
  const middle = resolveUiFrame(manifest, `${prefix}_middle`) ?? resolveUiFrame(manifest, `header_${key}_middle`);
  const right = resolveUiFrame(manifest, `${prefix}_right`) ?? resolveUiFrame(manifest, `header_${key}_right`);
  const hasArt = Boolean(manifest && left && middle && right);

  const activeEmblems: string[] = [];
  if (emblems?.desecrated) activeEmblems.push('emblem_desecrated');
  if (emblems?.mutated) activeEmblems.push('emblem_vaal');
  if (emblems?.fractured) activeEmblems.push('emblem_fractured');
  const leftEmblem = activeEmblems[0] ? resolveUiFrame(manifest, activeEmblems[0]) : null;
  const rightEmblem = (activeEmblems[1] ?? activeEmblems[0])
    ? resolveUiFrame(manifest, activeEmblems[1] ?? activeEmblems[0])
    : null;

  return (
    <div
      className={`poe2-header-bar${doubleLine ? ' is-double' : ' is-single'}${hasArt ? ' has-art' : ''}`}
      data-rarity={key}
    >
      {hasArt && left && middle && right && (
        <div className="poe2-header-slices" aria-hidden="true">
          <ArtSprite
            manifest={manifest}
            frame={left}
            fill={false}
            className="poe2-header-cap poe2-header-left"
            style={{ aspectRatio: `${left.w} / ${left.h}` }}
            preserveAspectRatio="none"
          />
          <ArtSprite
            manifest={manifest}
            frame={middle}
            fill={false}
            className="poe2-header-mid"
            preserveAspectRatio="none"
          />
          <ArtSprite
            manifest={manifest}
            frame={right}
            fill={false}
            className="poe2-header-cap poe2-header-right"
            style={{ aspectRatio: `${right.w} / ${right.h}` }}
            preserveAspectRatio="none"
          />
        </div>
      )}
      {leftEmblem && (
        <ArtSprite manifest={manifest} frame={leftEmblem} fill={false} className="poe2-header-emblem poe2-header-emblem-left" />
      )}
      <div className="poe2-header-content">{children}</div>
      {rightEmblem && (
        <ArtSprite manifest={manifest} frame={rightEmblem} fill={false} className="poe2-header-emblem poe2-header-emblem-right" />
      )}
    </div>
  );
}

/** PoE2 in-game rarity-tinted ornamental divider bar between tooltip sections. */
export function Poe2Separator({ manifest, rarity }: { manifest: ArtManifest | null; rarity: string }) {
  const key = uiRarityKey(rarity);
  const frame = resolveUiFrame(manifest, `sep_${key}`);
  return (
    <div className={`poe2-separator${frame ? ' has-art' : ''}`} aria-hidden="true">
      {frame ? <ArtSprite manifest={manifest} frame={frame} className="poe2-separator-img" preserveAspectRatio="none" /> : null}
    </div>
  );
}

export function SocketTooltipBody({
  manifest,
  runeArt,
  slotLabel,
  title,
  isFilled,
  effects,
  hint,
}: {
  manifest: ArtManifest | null;
  runeArt: ItemSpriteFrame | null;
  slotLabel: string;
  title: string;
  isFilled: boolean;
  effects?: readonly string[];
  hint?: string;
}) {
  return (
    <>
      <div className="poe2-socket-tooltip-head">
        {runeArt && (
          <span className="poe2-socket-tooltip-icon" aria-hidden="true">
            <ArtSprite manifest={manifest} frame={runeArt} className="size-full" />
          </span>
        )}
        <div className="poe2-socket-tooltip-titles">
          <span className="poe2-socket-tooltip-slot">{slotLabel}</span>
          <strong className={isFilled ? 'poe2-socket-tooltip-name' : 'poe2-socket-tooltip-empty'}>
            {title}
          </strong>
        </div>
      </div>
      {effects && effects.length > 0 && (
        <ul className="poe2-socket-tooltip-effects">
          {effects.map((effect, effectIdx) => (
            <li key={effectIdx}>{effect}</li>
          ))}
        </ul>
      )}
      {hint && <span className="poe2-socket-tooltip-hint">{hint}</span>}
    </>
  );
}

/** PoE2 in-game rune sockets overlaid on item artwork; supports hover inspection and direct click-to-edit. */
export function Poe2RuneSockets({
  manifest,
  sockets,
  filled,
  runeNames,
  socketItems,
  corrupted = false,
  compact = false,
}: {
  manifest: ArtManifest | null;
  sockets: number;
  filled: number;
  runeNames?: readonly string[];
  socketItems?: readonly SocketSlotView[];
  corrupted?: boolean;
  compact?: boolean;
}) {
  const active = usePanelActive();
  const count = Math.min(Math.max(sockets, socketItems?.length ?? 0), MAX_DISPLAY_SOCKETS);
  if (count <= 0) return null;
  const filledFrame =
    resolveUiFrame(manifest, corrupted ? 'rune_socket_corrupted' : 'rune_socket_filled')
    ?? resolveUiFrame(manifest, 'rune_socket_filled');
  const hasInteractive = Boolean(socketItems?.length);

  return (
    <span
      className={`poe2-sockets${compact ? ' is-compact' : ''}${count >= 4 ? ' is-dense' : ''}${hasInteractive ? ' has-socket-ui' : ''}`}
      aria-hidden={hasInteractive ? undefined : 'true'}
    >
      {Array.from({ length: count }, (_, idx) => {
        const item = socketItems?.[idx];
        const runeName = item ? (item.runeName ?? '') : (runeNames?.[idx] ?? '');
        const isFilled = item ? Boolean(runeName) : (Boolean(runeName) || idx < filled);
        const runeArt = runeName ? resolveItemArt(manifest, { name: runeName }) : null;
        const pipClass = `poe2-socket-pip${isFilled ? ' is-filled' : ' is-empty'}${runeArt ? ' has-rune-art' : ''}${corrupted ? ' is-corrupted' : ''}${item?.interactive ? ' is-interactive' : ''}`;
        const inner = isFilled
          ? (runeArt
            ? <ArtSprite manifest={manifest} frame={runeArt} className="poe2-socket-rune-art" />
            : (filledFrame ? <ArtSprite manifest={manifest} frame={filledFrame} className="poe2-socket-img" /> : null))
          : (item?.interactive && !item.disabled ? <span className="poe2-socket-plus" aria-hidden="true">+</span> : null);

        if (!item) {
          return <span key={idx} className={pipClass}>{inner}</span>;
        }

        const title = item.displayName || item.runeName || item.emptyLabel || '';
        const ariaLabel = title ? `${item.label}: ${title}` : item.label;
        const trigger = item.interactive ? (
          <button
            type="button"
            className={pipClass}
            disabled={item.disabled}
            aria-label={ariaLabel}
            onClick={(event) => {
              event.stopPropagation();
              item.onSelect?.();
            }}
          >
            {inner}
          </button>
        ) : (
          <span className={pipClass} tabIndex={0} role="img" aria-label={ariaLabel}>
            {inner}
          </span>
        );

        if (!active) return <span key={idx}>{trigger}</span>;

        return (
          <TooltipProvider key={idx} delayDuration={120}>
            <Tooltip>
              <TooltipTrigger render={trigger} />
              <TooltipContent className="poe2-socket-tooltip" side="top" sideOffset={6}>
                <SocketTooltipBody
                  manifest={manifest}
                  runeArt={runeArt}
                  slotLabel={item.label}
                  title={title}
                  isFilled={isFilled}
                  effects={item.effects}
                  hint={item.hint}
                />
              </TooltipContent>
            </Tooltip>
          </TooltipProvider>
        );
      })}
    </span>
  );
}

/**
 * Recessed PoE2 inventory grid plate displaying an item/jewel/rune's 2D WebP sprite
 * with rarity backlight and optional overlaid rune sockets.
 */
export function ItemArtFrame({
  manifest,
  frame,
  rarity = 'normal',
  size = 'thumb',
  sockets = 0,
  filledSockets = 0,
  runeNames,
  socketItems,
  corrupted = false,
  lazy = false,
  className = '',
}: {
  manifest: ArtManifest | null;
  frame: ItemSpriteFrame | null;
  rarity?: string;
  size?: 'mini' | 'thumb' | 'slot' | 'showcase';
  sockets?: number;
  filledSockets?: number;
  runeNames?: readonly string[];
  socketItems?: readonly SocketSlotView[];
  corrupted?: boolean;
  lazy?: boolean;
  className?: string;
}) {
  if (!manifest || !frame) return null;
  const totalSockets = Math.max(sockets, socketItems?.length ?? 0);
  const hasInteractiveSockets = Boolean(socketItems?.length);
  return (
    <span
      className={`poe2-item-plate poe2-plate-${size} rarity-${rarity}${corrupted ? ' is-corrupted' : ''}${className ? ` ${className}` : ''}`}
      data-grid={`${frame.gw}x${frame.gh}`}
      aria-hidden={hasInteractiveSockets ? undefined : 'true'}
    >
      <ArtSprite manifest={manifest} frame={frame} lazy={lazy} className="poe2-item-sprite" />
      {totalSockets > 0 && (
        <Poe2RuneSockets
          manifest={manifest}
          sockets={totalSockets}
          filled={filledSockets}
          runeNames={runeNames}
          socketItems={socketItems}
          corrupted={corrupted}
          compact={size !== 'showcase'}
        />
      )}
    </span>
  );
}
