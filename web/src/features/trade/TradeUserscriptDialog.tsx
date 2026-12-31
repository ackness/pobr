import { useEffect, useState } from "react";
import {
  CheckIcon,
  CopyIcon,
  DownloadIcon,
  ExternalLinkIcon,
  LoaderCircleIcon,
  PuzzleIcon,
  ShieldCheckIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/Dialog";
import { Textarea } from "../../components/ui/Field";
import type { RealmId } from "../../engine/realm";
import { useI18n } from "../../i18n";

const USERSCRIPT_PATH = "/userscripts/pobr-market-copy.user.js";
const USERSCRIPT_VERSION = "v0.2.0";

function marketSearchUrl(realm: RealmId): string {
  return realm === "cn"
    ? "https://poe.game.qq.com/trade2/search/poe2"
    : "https://www.pathofexile.com/trade2/search/poe2";
}

export function TradeUserscriptDialog({
  open,
  onOpenChange,
  realm,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  realm: RealmId;
}) {
  const { t } = useI18n();
  const [source, setSource] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState(false);
  const [copied, setCopied] = useState(false);
  const [showSource, setShowSource] = useState(false);

  useEffect(() => {
    if (!open) {
      setCopied(false);
      setLoadError(false);
    }
  }, [open]);

  async function ensureSource(): Promise<string | null> {
    if (source !== null) return source;
    setLoading(true);
    setLoadError(false);
    try {
      const res = await fetch(USERSCRIPT_PATH, { cache: "no-cache" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const text = await res.text();
      setSource(text);
      return text;
    } catch {
      setLoadError(true);
      return null;
    } finally {
      setLoading(false);
    }
  }

  async function handleCopy() {
    const text = await ensureSource();
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2400);
    } catch {
      setShowSource(true);
    }
  }

  async function handleToggleSource() {
    if (showSource) {
      setShowSource(false);
      return;
    }
    const text = await ensureSource();
    if (text) setShowSource(true);
  }

  const steps = [
    {
      num: 1,
      title: t("tradePage.scriptStep1Title"),
      body: (
        <span>
          {t("tradePage.scriptStep1Body")}{" "}
          <a
            href="https://www.tampermonkey.net/"
            target="_blank"
            rel="noreferrer"
            className="text-primary hover:underline"
          >
            Tampermonkey
          </a>
          {" / "}
          <a
            href="https://violentmonkey.github.io/"
            target="_blank"
            rel="noreferrer"
            className="text-primary hover:underline"
          >
            Violentmonkey
          </a>
        </span>
      ),
    },
    {
      num: 2,
      title: t("tradePage.scriptStep2Title"),
      body: t("tradePage.scriptStep2Body"),
    },
    {
      num: 3,
      title: t("tradePage.scriptStep3Title"),
      body: t("tradePage.scriptStep3Body"),
    },
  ];

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop className="fixed inset-0 bg-black/60 backdrop-blur-[2px] z-50" />
      <DialogContent className="fixed left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 z-50 w-[min(32rem,calc(100vw-1.5rem))] max-h-[86dvh] overflow-y-auto rounded-app border border-border bg-surface-overlay p-5 shadow-2xl space-y-4">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <PuzzleIcon className="size-4 text-primary shrink-0" aria-hidden="true" />
              <DialogTitle>{t("tradePage.scriptTitle")}</DialogTitle>
              <Badge variant="outline" className="tabular-nums">
                {USERSCRIPT_VERSION}
              </Badge>
            </div>
            <DialogDescription>{t("tradePage.scriptDesc")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <a
            href={USERSCRIPT_PATH}
            target="_blank"
            rel="noreferrer"
            className="inline-flex items-center justify-center gap-1.5 h-[var(--control-h)] px-3.5 rounded-app-sm border border-primary bg-primary text-primary-fg hover:brightness-105 text-xs font-semibold transition-all"
          >
            <DownloadIcon className="size-3.5" aria-hidden="true" />
            {t("tradePage.scriptInstall")}
          </a>
          <Button variant="outline" disabled={loading} onClick={() => void handleCopy()}>
            {loading ? (
              <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />
            ) : copied ? (
              <CheckIcon className="size-3.5 text-positive" aria-hidden="true" />
            ) : (
              <CopyIcon className="size-3.5" aria-hidden="true" />
            )}
            {t(copied ? "tradePage.scriptCopied" : "tradePage.scriptCopy")}
          </Button>
          <a
            href={marketSearchUrl(realm)}
            target="_blank"
            rel="noreferrer"
            className="ml-auto inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline"
          >
            {t("tradePage.scriptOpenMarket")}
            <ExternalLinkIcon className="size-3" aria-hidden="true" />
          </a>
        </div>

        {loadError && (
          <p role="alert" className="text-xs text-negative">
            {t("tradePage.scriptLoadError")}
          </p>
        )}

        <ol className="m-0 p-0 list-none border-t border-border/70 pt-3.5 space-y-3 text-xs">
          {steps.map(({ num, title, body }) => (
            <li key={num} className="flex items-start gap-2.5">
              <span className="mt-0.5 size-5 shrink-0 rounded-full border border-primary/40 bg-accent text-accent-fg font-semibold text-[0.6875rem] inline-flex items-center justify-center tabular-nums">
                {num}
              </span>
              <div className="min-w-0 space-y-0.5">
                <div className="font-medium text-fg">{title}</div>
                <div className="text-muted leading-relaxed">{body}</div>
              </div>
            </li>
          ))}
        </ol>

        <div className="border-t border-border/70 pt-3 space-y-2.5 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-muted">
              <ShieldCheckIcon className="size-3.5 text-positive shrink-0" aria-hidden="true" />
              {t("tradePage.scriptPrivacyShort")}
            </span>
            <Button size="sm" variant="ghost" onClick={() => void handleToggleSource()}>
              {t(showSource ? "tradePage.scriptHideSource" : "tradePage.scriptViewSource")}
            </Button>
          </div>

          {showSource && source !== null && (
            <Textarea
              rows={8}
              readOnly
              aria-label={t("tradePage.scriptTitle")}
              value={source}
              onValueChange={() => {}}
              onFocus={(e) => e.currentTarget.select()}
              className="text-[0.6875rem] bg-bg/80"
            />
          )}

          <details className="text-[0.6875rem] text-muted">
            <summary className="cursor-pointer font-medium text-fg-subtle hover:text-fg">
              {t("tradePage.scriptScopeSummary")}
            </summary>
            <p className="mt-1.5 leading-relaxed">{t("tradePage.scriptScopeDetail")}</p>
          </details>
        </div>
      </DialogContent>
    </Dialog>
  );
}
