import { useRef, useState } from "react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/react/tooltip";
import type { ItemTerm } from "../../engine/itemHelp";
import { useI18n } from "../../i18n";

export function ItemTermHint({ entry, tag, children }: {
  entry: ItemTerm;
  tag?: string;
  children: string;
}) {
  const { t } = useI18n();
  const trigger = useRef<HTMLButtonElement>(null);
  const [card, setCard] = useState<Element | null>(null);
  const anchor = card ? {
    getBoundingClientRect() {
      const { x, width } = card.getBoundingClientRect();
      const { y, height } = (trigger.current ?? card).getBoundingClientRect();
      return new DOMRect(x, y, width, height);
    },
  } : undefined;
  return (
    <Tooltip toggleable delay={100} closeDelay={100} onOpenChange={(open) => {
      if (!open) return;
      const frame = trigger.current?.closest(".poe2-item-card");
      const bounds = frame?.getBoundingClientRect();
      setCard(frame && bounds && Math.max(bounds.left, window.innerWidth - bounds.right) >= 376 ? frame : null);
    }}>
      <TooltipTrigger ref={trigger} className="cursor-help text-inherit underline decoration-dotted decoration-current/70 underline-offset-[3px] hover:text-primary data-open:text-primary">
        {children}
      </TooltipTrigger>
      <TooltipContent
        anchor={anchor}
        side={card ? "left" : "top"}
        sideOffset={10}
        collisionPadding={12}
        className="surface-overlay w-[22rem] max-w-(--available-width) max-h-(--available-height) overflow-y-auto border border-border-strong bg-surface-overlay p-3 text-left text-xs leading-relaxed text-fg"
      >
        <div className="flex flex-wrap items-baseline justify-between gap-x-3">
          <strong className="text-sm text-primary">{entry.term}</strong>
          {tag ? <span className="text-fg-subtle">{t("items.affinityTag", { tag })}</span> : null}
        </div>
        <p className="mt-1.5 whitespace-pre-line text-fg-subtle">{entry.definition}</p>
        {entry.affinity ? (
          <ol className="mt-2 border-t border-border pt-1.5 space-y-1 list-none">
            {entry.affinity.bonuses.map((bonus, i) => (
              <li key={i + 1} className="flex gap-2">
                <span className="shrink-0 tabular-nums text-primary">
                  {t(i ? "items.affinityTier" : "items.affinityFirst", { count: i + 1 })}
                </span>
                <span>{bonus}</span>
              </li>
            ))}
          </ol>
        ) : null}
      </TooltipContent>
    </Tooltip>
  );
}
