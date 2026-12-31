import { useMemo, useState } from "react";
import { HistoryIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "../../components/ui/Dialog";
import { useBuild } from "../../engine/BuildProvider";
import { describeStageDelta } from "../../engine/workspaceStore";
import { useI18n, type TranslationKey } from "../../i18n";

const TIME_FORMATTER = new Intl.DateTimeFormat(undefined, {
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
});

export function HistoryTimelineDialog() {
  const { t } = useI18n();
  const { historyTimeline, historyIndex, jumpToHistory } = useBuild();
  const [open, setOpen] = useState(false);

  const items = useMemo(
    () =>
      historyTimeline.map((stage, idx) => {
        if (idx === 0) {
          return {
            idx,
            label: t("history.initial"),
            time: stage.updatedAt ? TIME_FORMATTER.format(stage.updatedAt) : "",
            passives: stage.build.allocated_passives?.length ?? 0,
          };
        }
        const delta = describeStageDelta(historyTimeline[idx - 1]!, stage);
        const key = `history.${delta.kind}` as TranslationKey;
        return {
          idx,
          label: delta.count !== undefined ? t(key, { count: delta.count }) : t(key),
          time: stage.updatedAt ? TIME_FORMATTER.format(stage.updatedAt) : "",
          passives: stage.build.allocated_passives?.length ?? 0,
        };
      }),
    [historyTimeline, t],
  );

  const hasHistory = historyTimeline.length > 1;

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger
        disabled={!hasHistory}
        title={t("history.title")}
        aria-label={t("history.title")}
        className="size-8 inline-flex items-center justify-center rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised disabled:opacity-35 disabled:pointer-events-none cursor-pointer transition-colors"
      >
        <HistoryIcon className="size-3.5" aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="max-w-md w-[92vw]">
        <div className="flex items-start justify-between gap-3">
          <div>
            <DialogTitle>{t("history.title")}</DialogTitle>
            <DialogDescription>{t("history.description")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        {!hasHistory ? (
          <p className="text-xs text-muted py-4">{t("history.empty")}</p>
        ) : (
          <ol className="mt-3 max-h-80 overflow-y-auto space-y-1 p-0 list-none">
            {[...items].reverse().map((item) => {
              const isCurrent = item.idx === historyIndex;
              const isFuture = item.idx > historyIndex;
              return (
                <li key={item.idx}>
                  <button
                    type="button"
                    aria-current={isCurrent ? "step" : undefined}
                    onClick={() => {
                      jumpToHistory(item.idx);
                      setOpen(false);
                    }}
                    className={`w-full text-left px-2.5 py-2 rounded-app-sm border text-xs flex items-center justify-between gap-2 transition-colors cursor-pointer ${
                      isCurrent
                        ? "border-primary/60 bg-primary/10 text-fg font-medium"
                        : isFuture
                          ? "border-border/50 bg-bg/30 text-muted hover:border-border hover:text-fg"
                          : "border-border/70 bg-surface/70 text-fg-subtle hover:border-primary/40 hover:text-fg"
                    }`}
                  >
                    <span className="truncate flex items-center gap-2 min-w-0">
                      <span className="text-[0.6875rem] font-mono text-muted w-5 shrink-0">
                        #{item.idx}
                      </span>
                      <span className="truncate">{item.label}</span>
                    </span>
                    <span className="flex items-center gap-1.5 shrink-0">
                      {isCurrent && <Badge variant="primary">{t("history.current")}</Badge>}
                      {item.time && (
                        <span className="text-[0.6875rem] tabular-nums text-muted">
                          {item.time}
                        </span>
                      )}
                    </span>
                  </button>
                </li>
              );
            })}
          </ol>
        )}
      </DialogContent>
    </Dialog>
  );
}
