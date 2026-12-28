import { useRef, useState } from "react";
import { FileUpIcon, UploadIcon } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";

export function BuildImport({ stage }: { stage?: string }) {
  const { t } = useI18n();
  const { importBuildCode, notify, setActiveRoute } = useBuild();
  const [mode, setMode] = useState<"new" | "replace">("new");
  const [draft, setDraft] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const picker = useRef<HTMLInputElement>(null);

  async function submit(input: File | string) {
    if (pending || (typeof input === "string" && !input.trim())) return;
    setPending(true);
    setError("");
    try {
      await importBuildCode(input, mode);
      setDraft("");
      notify(t("topbar.pasteDetectedBuild"), "positive");
      setActiveRoute("overview");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setPending(false);
    }
  }

  return (
    <section
      aria-busy={pending}
      className="surface-card p-[var(--space-panel)] space-y-3.5 text-left focus-within:outline focus-within:outline-1 focus-within:outline-primary/60 transition-[outline-color]"
      onDragOver={(e) => { if (e.dataTransfer.types.includes("Files")) e.preventDefault(); }}
      onDrop={(e) => {
        if (!e.dataTransfer.files.length) return;
        e.preventDefault();
        if (e.dataTransfer.files.length === 1) void submit(e.dataTransfer.files[0]);
        else setError(t("library.oneFile"));
      }}
    >
      {stage && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-fg">{t("library.importHeading")}</h2>
          <div className="flex flex-wrap gap-1" role="group" aria-label={t("library.importModeLabel")}>
            {(["new", "replace"] as const).map((value) => (
              <Button key={value} size="sm" disabled={pending} aria-pressed={mode === value}
                variant={mode === value ? "secondary" : "ghost"} onClick={() => setMode(value)}>
                {value === "new" ? t("library.importModeNew") : t("library.importModeReplace", { stage })}
              </Button>
            ))}
          </div>
        </div>
      )}
      <Textarea
        id="pob2-import-textarea" rows={stage ? 4 : 3} value={draft} disabled={pending}
        aria-label={t("library.importHeading")} placeholder={t("library.importPlaceholder")}
        spellCheck={false} onValueChange={setDraft}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !e.nativeEvent.isComposing) {
            e.preventDefault();
            void submit(draft);
          }
        }}
      />
      {error && <p role="alert" className="text-xs text-negative wrap-anywhere">{t("import.error")} · {error}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="primary" disabled={pending || !draft.trim()} onClick={() => void submit(draft)}>
          <UploadIcon className="size-3.5" aria-hidden="true" />
          {pending ? t("import.importing") : t("library.importAction")}
        </Button>
        <input ref={picker} type="file" accept=".build,.json,.txt,application/json,text/plain" hidden
          onChange={({ currentTarget: input }) => {
            if (input.files?.[0]) void submit(input.files[0]);
            input.value = "";
          }} />
        <Button variant="outline" disabled={pending} onClick={() => picker.current?.click()}>
          <FileUpIcon className="size-3.5" aria-hidden="true" />
          {t("library.importFromFile")}
        </Button>
        <span className="hidden sm:block ml-auto text-xs text-muted">{t("library.dropHint")}</span>
      </div>
      {stage && <p className="text-xs text-muted leading-relaxed">{t("library.importHint")}</p>}
    </section>
  );
}
