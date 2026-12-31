import { AlertTriangleIcon } from "lucide-react";
import type { RefundJewelImpactEntry } from "../../engine/jewelRadius";
import { useI18n, type TranslationKey } from "../../i18n";

function impactKey(impact: RefundJewelImpactEntry): TranslationKey {
  if (impact.socketRemoved) return "tree.refundJewelImpactSocket";
  if (impact.radiusShrunk) return "tree.refundJewelImpactShrink";
  return "tree.refundJewelImpactLine";
}

export function RefundJewelImpactList({
  impacts,
  variant = "inline",
  className = "",
}: {
  impacts: readonly RefundJewelImpactEntry[];
  variant?: "box" | "section" | "inline";
  className?: string;
}) {
  const { t } = useI18n();
  if (!impacts.length) return null;

  if (variant === "inline") {
    return (
      <span
        className={`flex flex-wrap items-center gap-1 text-[0.6875rem] text-warning tabular-nums ${className}`}
      >
        <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
        {impacts.map((impact) => (
          <span key={impact.socketId}>
            {t(impactKey(impact), {
              name: impact.jewelName,
              count: impact.droppedNodeIds.length,
            })}
          </span>
        ))}
      </span>
    );
  }

  const wrapperClass =
    variant === "box"
      ? `rounded-app-sm border border-warning/40 bg-warning-bg/35 p-2 space-y-0.5 text-[0.6875rem] text-warning ${className}`
      : `pt-1.5 border-t border-warning/35 space-y-0.5 text-[0.6875rem] text-warning ${className}`;

  return (
    <div className={wrapperClass}>
      <div className="flex items-center gap-1 font-semibold">
        <AlertTriangleIcon className="size-3 shrink-0" aria-hidden="true" />
        <span>{t("tree.refundJewelImpactTitle")}</span>
      </div>
      {impacts.map((impact) => (
        <div key={impact.socketId} className="tabular-nums">
          {t(impactKey(impact), {
            name: impact.jewelName,
            count: impact.droppedNodeIds.length,
          })}
        </div>
      ))}
    </div>
  );
}
