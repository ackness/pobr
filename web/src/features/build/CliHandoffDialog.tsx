import { CheckIcon, CopyIcon, DownloadIcon, TerminalIcon } from "lucide-react";
import { useState } from "react";
import { Button } from "../../components/ui/Button";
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
import { downloadJson } from "../../engine/workspaceStore";
import { useI18n } from "../../i18n";

export function CliHandoffDialog({ filename }: { filename: string }) {
  const { t } = useI18n();
  const { exportBuildDocument, notify } = useBuild();
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const docFile = `${filename}.doc.json`;

  const commands = [
    ["inspect", `pobr inspect -b @${docFile}`],
    ["diagnose", `pobr diagnose -b @${docFile} --deep`],
    ["tree", `pobr plan tree power -b @${docFile} --metric combined_dps`],
    ["skill", "pobr --skill list --compact"],
    ["stdio", "pobr serve --stdio"],
  ] as const;

  const copyCommand = async (id: string, cmd: string) => {
    try {
      await navigator.clipboard.writeText(cmd);
      setCopiedId(id);
      notify(t("library.cliCopied"), "positive");
      window.setTimeout(() => setCopiedId((prev) => (prev === id ? null : prev)), 1800);
    } catch {
      notify(t("cli.manual"), "info");
    }
  };

  return (
    <Dialog>
      <DialogTrigger
        render={
          <Button size="sm" variant="outline">
            <TerminalIcon className="size-3.5" aria-hidden="true" />
            {t("library.cliHandoff")}
          </Button>
        }
      />
      <DialogBackdrop />
      <DialogContent className="space-y-4 max-w-xl">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <DialogTitle>{t("library.cliHandoff")}</DialogTitle>
            <DialogDescription>{t("library.cliHandoffDesc")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        <div>
          <Button
            size="sm"
            variant="primary"
            onClick={() =>
              downloadJson(JSON.stringify(exportBuildDocument(), null, 2), docFile)
            }
          >
            <DownloadIcon className="size-3.5" aria-hidden="true" />
            {t("library.cliDownloadDoc")}
          </Button>
        </div>

        <div className="space-y-2">
          <div className="text-xs font-semibold text-fg">
            {t("library.cliCommandsHeading")}
          </div>
          <div className="space-y-1.5">
            {commands.map(([id, cmd]) => (
              <div
                key={id}
                className="flex items-center gap-2 rounded-app-sm border border-border bg-bg/70 px-2.5 py-1.5"
              >
                <code className="flex-1 min-w-0 text-[0.6875rem] font-mono text-fg truncate select-all">
                  {cmd}
                </code>
                <button
                  type="button"
                  onClick={() => void copyCommand(id, cmd)}
                  aria-label={`${t("cli.copy")} · ${id}`}
                  className="shrink-0 p-1 rounded-app-sm text-muted hover:text-primary hover:bg-surface-raised cursor-pointer"
                >
                  {copiedId === id ? (
                    <CheckIcon className="size-3.5 text-positive" aria-hidden="true" />
                  ) : (
                    <CopyIcon className="size-3.5" aria-hidden="true" />
                  )}
                </button>
              </div>
            ))}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
