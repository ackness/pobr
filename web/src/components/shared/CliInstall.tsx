import { useState } from "react";
import { CheckIcon, CopyIcon, TerminalIcon } from "lucide-react";
import { useI18n } from "../../i18n";
import { Button } from "../ui/Button";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "../ui/SegmentedControl";

const SCRIPT_URL = "https://raw.githubusercontent.com/ackness/pobr/master/install.sh";
const CHANNELS = ["stable", "beta", "dev"] as const;

export type CliChannel = (typeof CHANNELS)[number];

export function cliInstallCommand(channel: CliChannel): string {
  return channel === "stable"
    ? `curl -fsSL ${SCRIPT_URL} | bash`
    : `curl -fsSL ${SCRIPT_URL} | bash -s -- --channel ${channel}`;
}

export function CliInstall() {
  const { t } = useI18n();
  const [channel, setChannel] = useState<CliChannel>("stable");
  const [status, setStatus] = useState<"copied" | "manual">();
  const command = cliInstallCommand(channel);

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
        <a className="ml-auto text-primary hover:underline" href={import.meta.env.DEV ? SCRIPT_URL : "/install-cli.sh"} download>
          {t("cli.script")}
        </a>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <SegmentedControl
          aria-label={t("cli.channelLabel")}
          data-size="sm"
          value={channel}
          onValueChange={(value) => {
            if (!value) return;
            setChannel(value as CliChannel);
            setStatus(undefined);
          }}
        >
          <SegmentedControlIndicator />
          {CHANNELS.map((option) => (
            <SegmentedControlItem key={option} value={option}>
              {t(`cli.channel.${option}`)}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>
      <div className="flex items-center gap-2 rounded-app border border-border bg-bg p-2 pl-3">
        <code dir="ltr" className="min-w-0 grow select-all overflow-x-auto whitespace-nowrap text-left font-mono leading-relaxed">
          {command}
        </code>
        <Button size="icon" className="shrink-0 hover:text-primary" title={t("cli.copy")} aria-label={t("cli.copy")} onClick={copy}>
          {status === "copied" ? <CheckIcon className="size-4 text-positive" /> : <CopyIcon className="size-4" />}
        </Button>
      </div>
      <p role="status" className="text-muted">
        {status === "manual" ? t("cli.manual") : status === "copied" ? t("cli.copied") : t(`cli.hint.${channel}`)}
      </p>
    </section>
  );
}
