import type { ReactNode } from 'react';
import {
  resolveUiFrame,
  type ArtManifest,
  type ItemSpriteFrame,
} from '../../lib/artAtlas';
import { ArtSprite } from '../shared/ArtSprite';
import './poe2ItemFrame.css';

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

/** PoE2 in-game rune socket pips (filled client texture vs recessed empty ring) overlaid on item artwork. */
export function Poe2RuneSockets({
  manifest,
  sockets,
  filled,
  corrupted = false,
  compact = false,
}: {
  manifest: ArtManifest | null;
  sockets: number;
  filled: number;
  corrupted?: boolean;
  compact?: boolean;
}) {
  if (sockets <= 0) return null;
  const count = Math.min(sockets, 6);
  const filledFrame =
    resolveUiFrame(manifest, corrupted ? 'rune_socket_corrupted' : 'rune_socket_filled')
    ?? resolveUiFrame(manifest, 'rune_socket_filled');

  return (
    <span className={`poe2-sockets${compact ? ' is-compact' : ''}`} aria-hidden="true">
      {Array.from({ length: count }, (_, idx) => {
        const isFilled = idx < filled;
        return (
          <span key={idx} className={`poe2-socket-pip${isFilled ? ' is-filled' : ' is-empty'}${corrupted ? ' is-corrupted' : ''}`}>
            {isFilled && filledFrame ? <ArtSprite manifest={manifest} frame={filledFrame} className="poe2-socket-img" /> : null}
          </span>
        );
      })}
    </span>
  );
}

/**
 * Recessed PoE2 inventory grid plate displaying an item/jewel/rune's 2D WebP sprite
 * with rarity backlight and optional overlaid rune socket pips.
 */
export function ItemArtFrame({
  manifest,
  frame,
  rarity = 'normal',
  size = 'thumb',
  sockets = 0,
  filledSockets = 0,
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
  corrupted?: boolean;
  lazy?: boolean;
  className?: string;
}) {
  if (!manifest || !frame) return null;
  return (
    <span
      className={`poe2-item-plate poe2-plate-${size} rarity-${rarity}${corrupted ? ' is-corrupted' : ''}${className ? ` ${className}` : ''}`}
      data-grid={`${frame.gw}x${frame.gh}`}
      aria-hidden="true"
    >
      <ArtSprite manifest={manifest} frame={frame} lazy={lazy} className="poe2-item-sprite" />
      {sockets > 0 && (
        <Poe2RuneSockets
          manifest={manifest}
          sockets={sockets}
          filled={filledSockets}
          corrupted={corrupted}
          compact={size !== 'showcase'}
        />
      )}
    </span>
  );
}
