import { useEffect, useState } from "react";
import { CheckIcon, CopyIcon, DownloadIcon, RotateCcwIcon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import type { BuildSpec } from "../../engine/types";
import { useI18n } from "../../i18n";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../../components/ui/Card";
import { Field, FieldLabel, Textarea } from "../../components/ui/Field";

function isValidBuildSpec(value: unknown): value is BuildSpec {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const obj = value as Record<string, unknown>;
  return (
    typeof obj.level === "number" &&
    typeof obj.base_life === "number" &&
    typeof obj.base_mana === "number" &&
    typeof obj.base_es === "number"
  );
}

export function RawBuildPanel() {
  const { t } = useI18n();
  const { build, replaceBuild } = useBuild();
  const [draft, setDraft] = useState(() => JSON.stringify(build, null, 2));
  const [parseError, setParseError] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    setDraft(JSON.stringify(build, null, 2));
    setParseError(null);
  }, [build]);

  const handleDraftChange = (next: string) => {
    setDraft(next);
    setStatusMessage(null);
    try {
      const parsed: unknown = JSON.parse(next);
      setParseError(
        isValidBuildSpec(parsed)
          ? null
          : "Requires numeric level, base_life, base_mana, base_es",
      );
    } catch (err) {
      setParseError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleApply = () => {
    try {
      const parsed: unknown = JSON.parse(draft);
      if (!isValidBuildSpec(parsed)) {
        setParseError(
          "Requires numeric level, base_life, base_mana, base_es",
        );
        return;
      }
      replaceBuild(parsed);
      setParseError(null);
      setStatusMessage(t("json.applied"));
    } catch (err) {
      setParseError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(draft);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // clipboard API unavailable
    }
  };

  const handleDownload = () => {
    const blob = new Blob([draft], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = `pobr-build-lv${build.level}.json`;
    link.click();
    URL.revokeObjectURL(url);
  };

  return (
    <Card>
      <CardHeader>
        <div>
          <CardTitle>{t("json.title")}</CardTitle>
          <CardDescription>{t("json.description")}</CardDescription>
        </div>
        <Badge variant={parseError ? "negative" : "positive"}>
          {parseError ? t("json.invalid", { error: "syntax" }) : t("json.valid")}
        </Badge>
      </CardHeader>
      <CardContent className="space-y-3">
        <Field invalid={parseError ? true : undefined}>
          <FieldLabel>{t("json.label")}</FieldLabel>
          <Textarea
            rows={18}
            value={draft}
            onValueChange={handleDraftChange}
            spellCheck={false}
          />
        </Field>

        <div aria-live="polite" className="min-h-4 text-xs">
          {parseError && (
            <p className="text-negative m-0 font-mono">
              {t("json.invalid", { error: parseError })}
            </p>
          )}
          {!parseError && statusMessage && (
            <p className="text-positive m-0">{statusMessage}</p>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap gap-2">
            <Button variant="secondary" onClick={handleCopy}>
              {copied ? (
                <CheckIcon className="size-3.5" aria-hidden="true" />
              ) : (
                <CopyIcon className="size-3.5" aria-hidden="true" />
              )}
              {copied ? t("json.copied") : t("json.copy")}
            </Button>
            <Button variant="outline" onClick={handleDownload}>
              <DownloadIcon className="size-3.5" aria-hidden="true" />
              {t("json.download")}
            </Button>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button
              variant="ghost"
              onClick={() => {
                setDraft(JSON.stringify(build, null, 2));
                setParseError(null);
                setStatusMessage(null);
              }}
            >
              <RotateCcwIcon className="size-3.5" aria-hidden="true" />
              {t("json.reset")}
            </Button>
            <Button
              variant="primary"
              disabled={Boolean(parseError)}
              onClick={handleApply}
            >
              {t("json.apply")}
            </Button>
          </div>
        </div>
      </CardContent>
    </Card>
  );
}
