import { useState } from "react";
import { ListOrderedIcon, PlusIcon, XIcon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { SAMPLE_PASSIVE_CANDIDATES } from "../../engine/presets";
import { METRIC_IDS, type MetricId } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../../components/ui/Card";
import {
  Field,
  FieldLabel,
  Input,
  Textarea,
} from "../../components/ui/Field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../components/ui/Select";
import { PlanReportTable } from "../shared/PlanReportTable";

function parsePassiveIds(raw: string): number[] {
  return raw
    .split(/[\s,]+/)
    .map((token) => Number(token.trim()))
    .filter((num) => Number.isInteger(num) && num >= 0);
}

export function PassivesPanel() {
  const { t } = useI18n();
  const {
    build,
    addPassives,
    removePassive,
    planReports,
    planLoading,
    planErrors,
    runPlan,
  } = useBuild();

  const [addInput, setAddInput] = useState("");
  const [planMetric, setPlanMetric] = useState<MetricId>("combined_dps");
  const [candidatesText, setCandidatesText] = useState(
    SAMPLE_PASSIVE_CANDIDATES.join(", "),
  );

  const allocated = build.allocated_passives ?? [];
  const report = planReports.passives;
  const isPlanning = Boolean(planLoading.passives);
  const planError = planErrors.passives;

  const handleAdd = () => {
    const ids = parsePassiveIds(addInput);
    if (ids.length === 0) return;
    addPassives(ids);
    setAddInput("");
  };

  const handlePlan = async () => {
    const candidates = parsePassiveIds(candidatesText);
    if (candidates.length === 0) return;
    await runPlan({
      kind: "passives",
      candidates,
      metric: planMetric,
      top_k: 12,
    });
  };

  return (
    <div className="space-y-[var(--space-gap)]">
      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("passives.title")}</CardTitle>
            <CardDescription>{t("passives.description")}</CardDescription>
          </div>
          <Badge variant="neutral" className="tabular-nums">
            {t("passives.count", { count: allocated.length })}
          </Badge>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="flex flex-col sm:flex-row gap-2 items-stretch sm:items-end">
            <Field className="flex-1">
              <FieldLabel>{t("passives.addLabel")}</FieldLabel>
              <Input
                value={addInput}
                onValueChange={setAddInput}
                placeholder={t("passives.addPlaceholder")}
                className="font-mono"
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    handleAdd();
                  }
                }}
              />
            </Field>
            <Button variant="primary" onClick={handleAdd}>
              <PlusIcon className="size-3.5" aria-hidden="true" />
              {t("passives.addAction")}
            </Button>
          </div>

          {allocated.length === 0 ? (
            <p className="text-xs text-muted m-0 py-3 border border-dashed border-border rounded-app-sm text-center">
              {t("passives.empty")}
            </p>
          ) : (
            <ul className="m-0 p-0 list-none flex flex-wrap gap-1.5">
              {allocated.map((id) => (
                <li
                  key={id}
                  className="inline-flex items-center gap-1 rounded-app-sm border border-border-strong bg-surface-raised pl-2.5 pr-1 py-1 text-xs font-mono text-fg tabular-nums"
                >
                  <span>{id}</span>
                  <button
                    type="button"
                    aria-label={t("passives.removeAria", { id })}
                    onClick={() => removePassive(id)}
                    className="inline-flex items-center justify-center size-5 rounded-app-sm text-muted hover:text-negative hover:bg-negative-bg cursor-pointer transition-colors"
                  >
                    <XIcon className="size-3" aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("passives.plannerTitle")}</CardTitle>
            <CardDescription>{t("passives.plannerDesc")}</CardDescription>
          </div>
          <Button
            variant="ghost"
            size="sm"
            onClick={() =>
              setCandidatesText(SAMPLE_PASSIVE_CANDIDATES.join(", "))
            }
          >
            {t("passives.fillDefaults")}
          </Button>
        </CardHeader>
        <CardContent className="space-y-3">
          <div className="grid grid-cols-1 sm:grid-cols-[14rem_minmax(0,1fr)] gap-3 items-start">
            <Field>
              <FieldLabel>{t("items.targetMetric")}</FieldLabel>
              <Select
                items={METRIC_IDS.map((m) => ({
                  value: m,
                  label: t(`metric.${m}` as TranslationKey),
                }))}
                value={planMetric}
                onValueChange={(value) => {
                  if (value) setPlanMetric(value as MetricId);
                }}
              >
                <SelectTrigger className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {METRIC_IDS.map((m) => (
                    <SelectItem key={m} value={m}>
                      {t(`metric.${m}` as TranslationKey)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel>{t("passives.candidatesLabel")}</FieldLabel>
              <Textarea
                rows={2}
                value={candidatesText}
                onValueChange={setCandidatesText}
                spellCheck={false}
              />
            </Field>
          </div>

          <div className="flex justify-end">
            <Button
              variant="primary"
              onClick={handlePlan}
              disabled={isPlanning}
              pendingAnnouncement={t("items.ranking")}
            >
              <ListOrderedIcon className="size-3.5" aria-hidden="true" />
              {isPlanning ? t("items.ranking") : t("passives.rankAction")}
            </Button>
          </div>

          {planError && (
            <div
              role="alert"
              className="p-2.5 rounded-app-sm border border-negative/40 bg-negative-bg text-negative text-xs"
            >
              <strong>{t("passives.planError")}:</strong> {planError}
            </div>
          )}

          {report && (
            <PlanReportTable
              report={report}
              applyLabel={t("passives.allocate")}
              onApply={(candidate) => {
                const parsed = Number(candidate);
                if (Number.isInteger(parsed) && parsed >= 0) {
                  addPassives([parsed]);
                }
              }}
            />
          )}
        </CardContent>
      </Card>
    </div>
  );
}
