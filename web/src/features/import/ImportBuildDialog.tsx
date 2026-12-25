import { useState } from "react";
import { DownloadIcon, LoaderCircleIcon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import type { ImportSummary } from "../../engine/types";
import { useI18n } from "../../i18n";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "../../components/ui/Dialog";
import { Field, FieldLabel } from "../../components/ui/Field";

export function ImportBuildDialog() {
  const { t } = useI18n();
  const { importBuildCode } = useBuild();
  const [open, setOpen] = useState(false);
  const [code, setCode] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [summary, setSummary] = useState<ImportSummary | null>(null);

  const handleImport = async () => {
    const trimmed = code.trim();
    if (!trimmed) return;
    setLoading(true);
    setError(null);
    try {
      const result = await importBuildCode(trimmed);
      setSummary(result.summary);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger
        render={<Button variant="secondary" size="sm" />}
      >
        <DownloadIcon className="size-3.5" aria-hidden="true" />
        <span>{t("import.button")}</span>
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="max-w-lg">
        <div className="flex items-start justify-between gap-3">
          <div>
            <DialogTitle>{t("import.title")}</DialogTitle>
            <DialogDescription>{t("import.description")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        <div className="space-y-3 mt-3">
          <Field>
            <FieldLabel htmlFor="pob2-import-code">
              {t("import.codeLabel")}
            </FieldLabel>
            <textarea
              id="pob2-import-code"
              rows={5}
              value={code}
              onChange={(e) => setCode(e.target.value)}
              placeholder={t("import.codePlaceholder")}
              className="w-full rounded-app-sm border border-border bg-bg px-3 py-2 text-xs font-mono text-fg placeholder:text-muted focus:outline-none focus:ring-2 focus:ring-primary/50"
            />
          </Field>

          {error && (
            <div
              role="alert"
              className="p-2.5 rounded-app-sm border border-negative/40 bg-negative-bg text-negative text-xs break-words"
            >
              <span className="font-semibold">{t("import.error")}: </span>
              {error}
            </div>
          )}

          {summary && (
            <div className="rounded-app-sm border border-border bg-surface-raised p-3 space-y-2 text-xs">
              <div className="font-semibold text-fg">
                {t("import.summaryTitle")}
              </div>
              <dl className="m-0 grid grid-cols-2 gap-x-4 gap-y-1.5">
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">{t("import.classLabel")}</dt>
                  <dd className="m-0 text-fg font-medium">{summary.class_name}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">{t("import.ascendancyLabel")}</dt>
                  <dd className="m-0 text-fg font-medium">
                    {summary.ascendancy_name}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">{t("import.levelLabel")}</dt>
                  <dd className="m-0 font-mono tabular-nums text-fg">
                    {summary.level}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">{t("import.mainSkillLabel")}</dt>
                  <dd className="m-0 text-fg font-medium truncate">
                    {summary.main_skill}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">{t("import.passivesLabel")}</dt>
                  <dd className="m-0 font-mono tabular-nums text-fg">
                    {summary.passive_count}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">{t("import.basesLabel")}</dt>
                  <dd className="m-0 font-mono tabular-nums text-fg">
                    {summary.equipped_bases_count}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">{t("import.packetsLabel")}</dt>
                  <dd className="m-0 font-mono tabular-nums text-fg">
                    {summary.decoded_item_packets}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">{t("import.unmatchedLabel")}</dt>
                  <dd className="m-0 font-mono tabular-nums text-fg">
                    {summary.unmatched_item_lines}
                  </dd>
                </div>
              </dl>
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-2">
            <DialogClose render={<Button variant="outline" size="sm" />}>
              {t("import.close")}
            </DialogClose>
            <Button
              size="sm"
              onClick={handleImport}
              disabled={loading || !code.trim()}
            >
              {loading && (
                <LoaderCircleIcon
                  className="size-3.5 animate-spin"
                  aria-hidden="true"
                />
              )}
              {loading ? t("import.importing") : t("import.submit")}
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
