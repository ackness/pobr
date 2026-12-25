import { useState } from "react";
import { ListOrderedIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { SAMPLE_BASE_CANDIDATES, shortBaseName } from "../../engine/presets";
import {
  METRIC_IDS,
  SLOT_KINDS,
  type MetricId,
  type SlotKind,
} from "../../engine/types";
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

export function ItemsPanel() {
  const { t } = useI18n();
  const {
    build,
    setEquippedBase,
    removeEquippedBase,
    planReports,
    planLoading,
    planErrors,
    runPlan,
  } = useBuild();

  const [slot, setSlot] = useState<SlotKind>("weapon_main");
  const [baseId, setBaseId] = useState<string>(
    SAMPLE_BASE_CANDIDATES.weapon_main[0],
  );
  const [planSlot, setPlanSlot] = useState<SlotKind>("weapon_main");
  const [planMetric, setPlanMetric] = useState<MetricId>("combined_dps");
  const [candidatesText, setCandidatesText] = useState<string>(
    SAMPLE_BASE_CANDIDATES.weapon_main.join("\n"),
  );

  const equipped = build.equipped_bases ?? [];
  const report = planReports.bases;
  const isPlanning = Boolean(planLoading.bases);
  const planError = planErrors.bases;

  const handleEquip = () => {
    const clean = baseId.trim();
    if (!clean) return;
    setEquippedBase(slot, clean);
  };

  const handlePlan = async () => {
    const candidates = candidatesText
      .split(/[\n,]+/)
      .map((entry) => entry.trim())
      .filter(Boolean);
    if (candidates.length === 0) return;
    await runPlan({
      kind: "bases",
      slot: planSlot,
      candidates,
      metric: planMetric,
      top_k: 10,
    });
  };

  return (
    <div className="space-y-[var(--space-gap)]">
      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("items.title")}</CardTitle>
            <CardDescription>{t("items.description")}</CardDescription>
          </div>
          <Badge variant="neutral" className="tabular-nums">
            {equipped.length}
          </Badge>
        </CardHeader>
        <CardContent className="space-y-4">
          {equipped.length === 0 ? (
            <p className="text-xs text-muted m-0 py-3 border border-dashed border-border rounded-app-sm text-center">
              {t("items.empty")}
            </p>
          ) : (
            <div className="overflow-x-auto rounded-app-sm border border-border">
              <table className="w-full border-collapse text-xs">
                <thead className="bg-surface-raised text-muted">
                  <tr className="border-b border-border text-left">
                    <th className="py-2 px-3 font-medium">{t("items.colSlot")}</th>
                    <th className="py-2 px-3 font-medium">{t("items.colBaseId")}</th>
                    <th className="py-2 px-3 font-medium text-right">{t("items.colActions")}</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border bg-surface">
                  {equipped.map(([equippedSlot, id]) => (
                    <tr
                      key={`${equippedSlot}:${id}`}
                      className="h-[var(--row-h)] hover:bg-surface-raised/60 transition-colors"
                    >
                      <td className="px-3 whitespace-nowrap">
                        <Badge variant="primary">
                          {t(`slot.${equippedSlot}` as TranslationKey)}
                        </Badge>
                      </td>
                      <td className="px-3">
                        <div className="font-medium text-fg">
                          {shortBaseName(id)}
                        </div>
                        <div className="font-mono text-[11px] text-muted break-all">
                          {id}
                        </div>
                      </td>
                      <td className="px-3 text-right whitespace-nowrap">
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => removeEquippedBase(equippedSlot)}
                        >
                          <Trash2Icon className="size-3.5" aria-hidden="true" />
                          {t("items.remove")}
                        </Button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          <div className="p-3 rounded-app-sm bg-bg border border-border space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-xs font-medium text-fg-subtle">
                {t("items.addTitle")}
              </span>
              <div className="flex flex-wrap gap-1.5">
                {SAMPLE_BASE_CANDIDATES[slot].slice(0, 3).map((sample) => (
                  <Button
                    key={sample}
                    variant="ghost"
                    size="sm"
                    onClick={() => setBaseId(sample)}
                  >
                    {shortBaseName(sample)}
                  </Button>
                ))}
              </div>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-[10rem_minmax(0,1fr)_auto] gap-2 items-end">
              <Field>
                <FieldLabel>{t("items.slotLabel")}</FieldLabel>
                <Select
                  items={SLOT_KINDS.map((s) => ({
                    value: s,
                    label: t(`slot.${s}` as TranslationKey),
                  }))}
                  value={slot}
                  onValueChange={(value) => {
                    if (value) {
                      const nextSlot = value as SlotKind;
                      setSlot(nextSlot);
                      setBaseId(SAMPLE_BASE_CANDIDATES[nextSlot][0]);
                    }
                  }}
                >
                  <SelectTrigger className="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {SLOT_KINDS.map((s) => (
                      <SelectItem key={s} value={s}>
                        {t(`slot.${s}` as TranslationKey)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel>{t("items.baseIdLabel")}</FieldLabel>
                <Input
                  value={baseId}
                  onValueChange={setBaseId}
                  placeholder={t("items.baseIdPlaceholder")}
                  spellCheck={false}
                  className="font-mono"
                />
              </Field>
              <Button variant="primary" onClick={handleEquip}>
                <PlusIcon className="size-3.5" aria-hidden="true" />
                {t("items.equipAction")}
              </Button>
            </div>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("items.plannerTitle")}</CardTitle>
            <CardDescription>{t("items.plannerDesc")}</CardDescription>
          </div>
          <Button
            variant="ghost"
            size="sm"
            onClick={() =>
              setCandidatesText(SAMPLE_BASE_CANDIDATES[planSlot].join("\n"))
            }
          >
            {t("items.fillDefaults")}
          </Button>
        </CardHeader>
        <CardContent className="space-y-3">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <Field>
              <FieldLabel>{t("items.slotLabel")}</FieldLabel>
              <Select
                items={SLOT_KINDS.map((s) => ({
                  value: s,
                  label: t(`slot.${s}` as TranslationKey),
                }))}
                value={planSlot}
                onValueChange={(value) => {
                  if (value) {
                    const nextSlot = value as SlotKind;
                    setPlanSlot(nextSlot);
                    setCandidatesText(
                      SAMPLE_BASE_CANDIDATES[nextSlot].join("\n"),
                    );
                  }
                }}
              >
                <SelectTrigger className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {SLOT_KINDS.map((s) => (
                    <SelectItem key={s} value={s}>
                      {t(`slot.${s}` as TranslationKey)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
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
          </div>

          <Field>
            <FieldLabel>{t("items.candidatesLabel")}</FieldLabel>
            <Textarea
              rows={4}
              value={candidatesText}
              onValueChange={setCandidatesText}
              spellCheck={false}
            />
          </Field>

          <div className="flex items-center justify-end">
            <Button
              variant="primary"
              onClick={handlePlan}
              disabled={isPlanning}
              pendingAnnouncement={t("items.ranking")}
            >
              <ListOrderedIcon className="size-3.5" aria-hidden="true" />
              {isPlanning ? t("items.ranking") : t("items.rankAction")}
            </Button>
          </div>

          {planError && (
            <div
              role="alert"
              className="p-2.5 rounded-app-sm border border-negative/40 bg-negative-bg text-negative text-xs"
            >
              <strong>{t("items.planError")}:</strong> {planError}
            </div>
          )}

          {report && (
            <PlanReportTable
              report={report}
              applyLabel={t("plan.equip")}
              onApply={(candidate) => setEquippedBase(planSlot, candidate)}
              formatCandidate={shortBaseName}
            />
          )}
        </CardContent>
      </Card>
    </div>
  );
}
