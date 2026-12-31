import { useRef, useState } from "react";
import { FileUpIcon, LoaderCircleIcon, UploadIcon } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";

export function CompareImportBox({
  onImported,
  onClose,
}: {
  onImported: (targetId: string) => void;
  onClose?: () => void;
}) {
  const { t } = useI18n();
  const { importBuildForCompare, translateName, notify } = useBuild();
  const [draft, setDraft] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const picker = useRef<HTMLInputElement>(null);

  async function submit(input: string | File) {
    if (pending || (typeof input === "string" && !input.trim())) return;
    setPending(true);
    setError("");
    try {
      const { buildId, stageId, title } = await importBuildForCompare(input);
      setDraft("");
      notify(t("compare.importSuccess", { name: translateName(title) }), "positive");
      onImported(`${buildId}:${stageId}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setPending(false);
    }
  }

  return (
    <section
      aria-busy={pending}
      className="surface-card p-[var(--space-panel)] space-y-3 text-left"
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes("Files")) e.preventDefault();
      }}
      onDrop={(e) => {
        if (!e.dataTransfer.files.length) return;
        e.preventDefault();
        if (e.dataTransfer.files.length === 1) void submit(e.dataTransfer.files[0]!);
        else setError(t("library.oneFile"));
      }}
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="space-y-0.5 min-w-0">
          <h2 className="text-sm font-semibold text-fg">{t("compare.importHeading")}</h2>
          <p className="text-xs text-muted leading-relaxed">{t("compare.importDesc")}</p>
        </div>
        {onClose && (
          <Button size="sm" variant="ghost" onClick={onClose}>
            {t("compare.importHide")}
          </Button>
        )}
      </div>

      <Textarea
        rows={3}
        value={draft}
        disabled={pending}
        aria-label={t("compare.importHeading")}
        placeholder={t("compare.importPlaceholder")}
        spellCheck={false}
        onValueChange={setDraft}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !e.nativeEvent.isComposing) {
            e.preventDefault();
            void submit(draft);
          }
        }}
      />

      {error && (
        <p role="alert" className="text-xs text-negative wrap-anywhere">
          {t("import.error")} · {error}
        </p>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="primary"
          size="sm"
          disabled={pending || !draft.trim()}
          onClick={() => void submit(draft)}
        >
          {pending ? (
            <LoaderCircleIcon className="size-3.5 motion-safe:animate-spin" aria-hidden="true" />
          ) : (
            <UploadIcon className="size-3.5" aria-hidden="true" />
          )}
          {pending ? t("import.importing") : t("compare.importAction")}
        </Button>

        <input
          ref={picker}
          type="file"
          accept=".build,.json,.txt,application/json,text/plain"
          hidden
          onChange={({ currentTarget: input }) => {
            if (input.files?.[0]) void submit(input.files[0]);
            input.value = "";
          }}
        />
        <Button
          variant="outline"
          size="sm"
          disabled={pending}
          onClick={() => picker.current?.click()}
        >
          <FileUpIcon className="size-3.5" aria-hidden="true" />
          {t("library.importFromFile")}
        </Button>
      </div>
    </section>
  );
}
