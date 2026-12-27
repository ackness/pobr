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
        <div role="status" className="flex items-center gap-2 p-4 text-sm text-muted">
          <LoaderCircleIcon className="size-4 motion-safe:animate-spin" aria-hidden="true" />
          {name} · {t("overview.loadingSample")}
        </div>
      }>
        {children}
      </Suspense>
    </PanelBoundary>
  );
}
