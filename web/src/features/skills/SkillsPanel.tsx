import { useState } from "react";
import { PlusIcon, SparklesIcon, Trash2Icon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import {
  SAMPLE_SUPPORT_CANDIDATES,
  buildSupportSpec,
} from "../../engine/presets";
import type { MetricId, SupportSpec } from "../../engine/types";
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
import { Field, FieldLabel, Input } from "../../components/ui/Field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../components/ui/Select";
import { PlanReportTable } from "../shared/PlanReportTable";

const SUPPORT_PLAN_METRICS: readonly MetricId[] = [
  "combined_dps",
  "combined_aps",
  "main_hand_avg_hit",
  "ignite_dps",
  "poison_dps",
];

export function SkillsPanel() {
  const { t } = useI18n();
  const {
    build,
    addSupport,
    removeSupport,
    updateSkillMultipliers,
    planReports,
    planLoading,
    planErrors,
    runPlan,
  } = useBuild();

  const [supportId, setSupportId] = useState("");
  const [statId, setStatId] = useState("support_attack_damage_+%_final");
  const [statValue, setStatValue] = useState("25");
  const [targetMetric, setTargetMetric] = useState<MetricId>("combined_dps");

  const supports = build.supports ?? [];
  const supportReport = planReports.supports;
  const isRanking = Boolean(planLoading.supports);
  const planError = planErrors.supports;

  const handleAddSupport = (e: React.FormEvent) => {
    e.preventDefault();
    const cleanId = supportId.trim();
    if (!cleanId) return;
    const numericValue = Number(statValue);
    const slots =
      statId.trim() && Number.isFinite(numericValue)
        ? [{ stat_id: statId.trim(), value: numericValue, is_local: false }]
        : [];
    addSupport(buildSupportSpec(cleanId, slots));
    setSupportId("");
  };

  const handleRankSupports = async () => {
    await runPlan({
      kind: "supports",
      candidates: [...SAMPLE_SUPPORT_CANDIDATES],
      metric: targetMetric,
      top_k: 10,
    });
  };

  const handleApplyCandidate = (candidateId: string) => {
    const found: SupportSpec | undefined = SAMPLE_SUPPORT_CANDIDATES.find(
      (s) => s.id === candidateId,
    );
    if (found) {
      addSupport(found);
    } else {
      addSupport(buildSupportSpec(candidateId, []));
    }
  };

  return (
    <div className="space-y-4">
      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("skills.title")}</CardTitle>
            <CardDescription>{t("skills.description")}</CardDescription>
          </div>
          <Badge variant="neutral">{supports.length}</Badge>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <Field>
              <FieldLabel htmlFor="skill-damage-mult">
                {t("skills.damageMultiplier")}
              </FieldLabel>
              <Input
                id="skill-damage-mult"
                type="number"
                step="0.05"
                min="0"
                value={String(build.skill_base_multiplier ?? 1)}
                onChange={(e) => {
                  const val = Number(e.target.value);
                  if (Number.isFinite(val)) {
                    updateSkillMultipliers({ skill_base_multiplier: val });
                  }
                }}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="skill-speed-mult">
                {t("skills.attackSpeedMultiplier")}
              </FieldLabel>
              <Input
                id="skill-speed-mult"
                type="number"
                step="0.05"
                min="0"
                value={String(build.skill_attack_speed_multiplier ?? 1)}
                onChange={(e) => {
                  const val = Number(e.target.value);
                  if (Number.isFinite(val)) {
                    updateSkillMultipliers({
                      skill_attack_speed_multiplier: val,
                    });
                  }
                }}
              />
            </Field>
          </div>

          <div className="space-y-2">
            <div className="text-xs font-medium text-fg-subtle">
              {t("skills.supportsTitle")}
            </div>
            {supports.length === 0 ? (
              <p className="text-xs text-muted m-0 py-2">
                {t("skills.supportsEmpty")}
              </p>
            ) : (
              <ul className="m-0 p-0 list-none divide-y divide-border rounded-app-sm border border-border bg-surface">
                {supports.map((sup) => (
                  <li
                    key={sup.id}
                    className="flex items-center justify-between gap-3 px-3 py-2 text-xs"
                  >
                    <div className="min-w-0">
                      <div className="font-medium text-fg truncate">
                        {sup.id}
                      </div>
                      {Array.isArray(sup.packet?.slots) &&
                        sup.packet.slots.length > 0 && (
                          <div className="font-mono text-[11px] text-muted truncate">
                            {sup.packet.slots
                              .map((st) => `${st.stat_id}: ${st.value}`)
                              .join(", ")}
                          </div>
                        )}
                    </div>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => removeSupport(sup.id)}
                      aria-label={`${t("skills.remove")} ${sup.id}`}
                    >
                      <Trash2Icon className="size-3.5" aria-hidden="true" />
                      <span>{t("skills.remove")}</span>
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </div>

          <form
            onSubmit={handleAddSupport}
            className="grid grid-cols-1 sm:grid-cols-[1fr_1.4fr_5.5rem_auto] gap-2 items-end pt-2 border-t border-border"
          >
            <Field>
              <FieldLabel htmlFor="new-support-id">
                {t("skills.supportIdLabel")}
              </FieldLabel>
              <Input
                id="new-support-id"
                value={supportId}
                onChange={(e) => setSupportId(e.target.value)}
                placeholder={t("skills.supportIdPlaceholder")}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="new-support-stat">
                {t("skills.statIdLabel")}
              </FieldLabel>
              <Input
                id="new-support-stat"
                value={statId}
                onChange={(e) => setStatId(e.target.value)}
                placeholder={t("skills.statIdPlaceholder")}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="new-support-value">
                {t("skills.statValueLabel")}
              </FieldLabel>
              <Input
                id="new-support-value"
                type="number"
                value={statValue}
                onChange={(e) => setStatValue(e.target.value)}
              />
            </Field>
            <Button type="submit" variant="secondary">
              <PlusIcon className="size-3.5" aria-hidden="true" />
              {t("skills.addAction")}
            </Button>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("skills.plannerTitle")}</CardTitle>
            <CardDescription>{t("skills.plannerDesc")}</CardDescription>
          </div>
        </CardHeader>
        <CardContent className="space-y-3">
          <div className="flex flex-wrap items-end gap-2">
            <Field className="min-w-[12rem]">
              <FieldLabel>{t("items.targetMetric")}</FieldLabel>
              <Select
                items={SUPPORT_PLAN_METRICS.map((id) => ({
                  value: id,
                  label: t(`metric.${id}`),
                }))}
                value={targetMetric}
                onValueChange={(value) => {
                  if (value) setTargetMetric(value as MetricId);
                }}
              >
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {SUPPORT_PLAN_METRICS.map((id) => (
                    <SelectItem key={id} value={id}>
                      {t(`metric.${id}`)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Button
              onClick={handleRankSupports}
              disabled={isRanking}
              pendingAnnouncement={t("skills.ranking")}
            >
              <SparklesIcon className="size-3.5" aria-hidden="true" />
              {isRanking ? t("skills.ranking") : t("skills.rankAction")}
            </Button>
          </div>

          {planError && (
            <div
              role="alert"
              className="p-2.5 rounded-app-sm border border-negative/40 bg-negative-bg text-negative text-xs"
            >
              <span className="font-semibold">{t("skills.planError")}: </span>
              {planError}
            </div>
          )}

          {supportReport && (
            <PlanReportTable
              report={supportReport}
              applyLabel={t("skills.applySupport")}
              onApply={handleApplyCandidate}
            />
          )}
        </CardContent>
      </Card>
    </div>
  );
}
