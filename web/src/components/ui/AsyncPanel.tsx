import { Component, Suspense, type ReactNode } from "react";
import { LoaderCircleIcon } from "lucide-react";
import { useI18n } from "../../i18n";
import { Button } from "./Button";

class PanelBoundary extends Component<{ children: ReactNode; fallback: ReactNode }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? this.props.fallback : this.props.children;
  }
}

export function AsyncPanel({ name, children }: { name: string; children: ReactNode }) {
  const { t } = useI18n();
  return (
    <PanelBoundary fallback={
      <div role="alert" className="p-4 space-y-3 text-sm text-negative">
        <p>{t("app.panelError", { panel: name })}</p>
        <Button onClick={() => window.location.reload()}>{t("app.reload")}</Button>
      </div>
    }>
      <Suspense fallback={
        <div role="status" className="space-y-4 p-1">
          <div className="flex items-center gap-2 text-xs text-muted">
            <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin shrink-0" aria-hidden="true" />
            <span>{name} · {t("overview.loadingSample")}</span>
          </div>
          <div aria-hidden="true" className="space-y-3 motion-safe:animate-pulse">
            <div className="h-7 w-48 rounded-app-sm bg-surface-raised" />
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div className="h-24 rounded-app bg-surface-raised/70" />
              <div className="h-24 rounded-app bg-surface-raised/70" />
            </div>
            <div className="h-36 rounded-app bg-surface-raised/50" />
          </div>
        </div>
      }>
        {children}
      </Suspense>
    </PanelBoundary>
  );
}
