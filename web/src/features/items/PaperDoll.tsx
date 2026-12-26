import type { ReactNode } from "react";
import { PAPER_SLOTS, type PaperSlotId } from "../../engine/presets";
import { useI18n } from "../../i18n";

const BODY_SLOTS: readonly PaperSlotId[] = PAPER_SLOTS.filter(
  (s) => s.section === "body",
).map((s) => s.id);
const UTILITY_SLOTS: readonly PaperSlotId[] = PAPER_SLOTS.filter(
  (s) => s.section === "utility",
).map((s) => s.id);
const LIMB_SLOTS: readonly PaperSlotId[] = PAPER_SLOTS.filter(
  (s) => s.section === "limb",
).map((s) => s.id);

interface PaperDollProps {
  renderSlot: (id: PaperSlotId) => ReactNode;
  limbsInUse: boolean;
  toolbar?: ReactNode;
}

/** PoE2 proportional 8x7 equipment figure + flask/charm utility bar + optional limb slots. */
export function PaperDoll({ renderSlot, limbsInUse, toolbar }: PaperDollProps) {
  const { t } = useI18n();

  return (
    <div className="space-y-3">
      {toolbar ? (
        <div className="flex flex-wrap items-center justify-between gap-2">
          {toolbar}
        </div>
      ) : null}

      <div
        className="poe-paper-doll rounded-app border border-border bg-bg/80 p-2.5"
        role="group"
        aria-label={t("paper.body")}
      >
        {BODY_SLOTS.map((id) => (
          <div key={id} data-slot={id} className="min-w-0 min-h-0">
            {renderSlot(id)}
          </div>
        ))}
      </div>

      <div className="space-y-1.5" role="group" aria-label={t("paper.utility")}>
        <div className="text-[11px] font-medium text-fg-subtle">
          {t("paper.utility")}
        </div>
        <div className="grid grid-cols-5 gap-1.5">
          {UTILITY_SLOTS.map((id) => (
            <div key={id} data-slot={id} className="min-w-0 h-16">
              {renderSlot(id)}
            </div>
          ))}
        </div>
      </div>

      <details
        className="rounded-app-sm border border-border bg-bg/50 px-2.5 py-2"
        open={limbsInUse}
      >
        <summary className="text-xs font-medium text-fg-subtle cursor-pointer select-none">
          {t("paper.limbs")}
        </summary>
        <p className="text-[11px] text-muted m-0 mt-1 mb-2">
          {t("paper.limbsHint")}
        </p>
        <div className="grid grid-cols-4 gap-1.5" role="group" aria-label={t("paper.limbs")}>
          {LIMB_SLOTS.map((id) => (
            <div key={id} data-slot={id} className="min-w-0 h-16">
              {renderSlot(id)}
            </div>
          ))}
        </div>
      </details>
    </div>
  );
}
