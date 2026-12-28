import { useState } from "react";
import { CheckIcon, CopyIcon, TerminalIcon } from "lucide-react";
import { useI18n } from "../../i18n";
import { Button } from "../ui/Button";

const script = "https://raw.githubusercontent.com/ackness/pobr/master/install.sh";
const command = `curl -fsSL ${script} | bash`;

export function CliInstall() {
  const { t } = useI18n();
  const [status, setStatus] = useState<"copied" | "manual">();

  async function copy() {
    try {
      await navigator.clipboard.writeText(command);
      setStatus("copied");
    } catch {
      setStatus("manual");
    }
  }

  return (
    <section className="min-w-0 space-y-2 text-xs">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <h2 className="flex items-center gap-1.5 font-semibold">
          <TerminalIcon className="size-4 text-primary" aria-hidden="true" />
          {t("cli.install")}
        </h2>
        <span className="text-muted">Linux · macOS</span>
        <a className="ml-auto text-primary hover:underline" href={import.meta.env.DEV ? script : "/install-cli.sh"} download>
          {t("cli.script")}
        </a>
      </div>
      <div className="flex items-center gap-2 rounded-app border border-border bg-bg p-2 pl-3">
        <code dir="ltr" className="min-w-0 grow select-all break-all text-left font-mono leading-relaxed">
          {command}
        </code>
        <Button size="icon" className="shrink-0 hover:text-primary" title={t("cli.copy")} aria-label={t("cli.copy")} onClick={copy}>
          {status === "copied" ? <CheckIcon className="size-4 text-positive" /> : <CopyIcon className="size-4" />}
        </Button>
      </div>
      <p role="status" className="text-muted">
        {status === "manual" ? t("cli.manual") : status === "copied" ? t("cli.copied") : t("cli.hint")}
      </p>
    </section>
  );
}
