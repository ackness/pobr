import type { ReactNode } from 'react';

/** Body positions laid out in PoE2's proportional equipment grid (8x7 inventory units). */
const BODY_SLOTS = ['weapon1', 'helmet', 'weapon2', 'amulet', 'ring1', 'bodyarmour', 'ring2', 'gloves', 'belt', 'boots'] as const;

interface Props {
  /** Renders the button for one slot; the page owns selection, names and drafts. */
  slot: (id: string) => ReactNode;
  /** Optional compact control strip above the equipment grid (e.g. hover preview toggle). */
  toolbar?: ReactNode;
  utilitySlots: readonly string[];
  /** Prospero's Coin slots: shown on demand when unlocked or occupied. */
  coinSlots?: readonly string[];
  /** Summon Squire equipment slots: shown on demand when Knight/Squire is active or occupied. */
  squireSlots?: readonly string[];
  /** Optional header badge/icon and live stat panel for the dedicated Summon Squire window. */
  squireHeader?: ReactNode;
  squireStats?: ReactNode;
  limbSlots: readonly string[];
  /** Limbs are an ascendancy feature: they stay folded away until the build has one. */
  limbsInUse: boolean;
  labels: { body: string; utility: string; coins?: string; squire?: string; squireHint?: string; limbs: string; limbsHint: string };
}

/** PoE2 proportional equipment screen: body grid, integrated flask/charm tray, coins, dedicated Summon Squire panel, and limbs. */
export function PaperDoll({ slot, toolbar, utilitySlots, coinSlots, squireSlots, squireHeader, squireStats, limbSlots, limbsInUse, labels }: Props) {
  return <div className="doll">
    {toolbar && <div className="doll-toolbar">{toolbar}</div>}
    <div className="paper-doll doll-figure" role="group" aria-label={labels.body}>
      {BODY_SLOTS.map(id => <div key={id} className="doll-cell" data-slot={id}>{slot(id)}</div>)}
    </div>
    <div className="doll-group" role="group" aria-label={labels.utility}>
      <span className="doll-group-title" aria-hidden="true">{labels.utility}</span>
      <div className="utility-row doll-utility">{utilitySlots.map(id => <div key={id} className="doll-utility-cell" data-slot={id.toLowerCase().replace(/\s+/g, '')}>{slot(id)}</div>)}</div>
    </div>
    {coinSlots && coinSlots.length > 0 && (
      <div className="doll-group" role="group" aria-label={labels.coins}>
        <span className="doll-group-title" aria-hidden="true">{labels.coins}</span>
        <div className="utility-row limb-row">{coinSlots.map(id => slot(id))}</div>
      </div>
    )}
    {squireSlots && squireSlots.length > 0 && (
      <section className="doll-group squire-panel" aria-label={labels.squire}>
        <header className="squire-panel-head">
          {squireHeader ?? <span className="doll-group-title">{labels.squire}</span>}
        </header>
        {labels.squireHint && <p className="items-hint squire-panel-hint">{labels.squireHint}</p>}
        <div className="squire-doll" role="group" aria-label={labels.squire}>
          {squireSlots.map(id => <div key={id} className="doll-cell" data-slot={id}>{slot(id)}</div>)}
        </div>
        {squireStats}
      </section>
    )}
    <details className="doll-limbs" open={limbsInUse}>
      <summary className="disclosure">{labels.limbs}</summary>
      <p className="items-hint">{labels.limbsHint}</p>
      <div className="utility-row limb-row" role="group" aria-label={labels.limbs}>{limbSlots.map(id => slot(id))}</div>
    </details>
  </div>;
}
