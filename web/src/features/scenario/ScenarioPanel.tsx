import { useState } from "react";
import {
  CheckIcon,
  GitCompareIcon,
  PlusIcon,
  Trash2Icon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import {
  CONDITION_KEYS,
  SLOT_KINDS,
  type BuildPatch,
  type ConditionKey,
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
import { Field, FieldLabel, Input } from "../../components/ui/Field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../components/ui/Select";
import { Switch } from "../../components/ui/Switch";

type EditablePatchOp =
  | "allocate_passive"
  | "deallocate_passive"
  | "equip_base"
  | "unequip_base"
  | "set_condition"
  | "set_scenario_var";

const PATCH_OPS: readonly EditablePatchOp[] = [
  "equip_base",
  "unequip_base",
  "allocate_passive",
  "deallocate_passive",
  "set_condition",
  "set_scenario_var",
];

function describePatch(patch: BuildPatch): string {
  switch (patch.op) {
    case "allocate_passive":
      return `allocate_passive(${patch.graph_id})`;
    case "deallocate_passive":
      return `deallocate_passive(${patch.graph_id})`;
    case "equip_base":
      return `equip_base(${patch.slot}, ${patch.base_id})`;
    case "unequip_base":
      return `unequip_base(${patch.slot})`;
    case "set_condition":
      return `set_condition(${patch.condition} = ${patch.active})`;
    case "set_scenario_var":
      return `set_scenario_var(${patch.var} = ${patch.value})`;
    default:
      return patch.op;
  }
}

export function ScenarioPanel() {
  const { t } = useI18n();
  const {
    build,
    updatePoolStats,
    setCondition,
    whatIfPatches,
    addWhatIfPatch,
    removeWhatIfPatch,
    clearWhatIfPatches,
    applyWhatIfToBaseline,
    whatIfReport,
    whatIfLoading,
    whatIfError,
    runWhatIf,
  } = useBuild();

  const [patchOp, setPatchOp] = useState<EditablePatchOp>("allocate_passive");
  const [patchSlot, setPatchSlot] = useState<SlotKind>("weapon_main");
  const [patchCondition, setPatchCondition] =
    useState<ConditionKey>("on_full_life");
  const [patchValue, setPatchValue] = useState("12450");
  const [patchNum, setPatchNum] = useState("1");
  const [patchActive, setPatchActive] = useState(true);

  const conditions = build.scenario?.conditions ?? [];
  const activeConditionSet = new Set<ConditionKey>(conditions);

  const handleStagePatch = () => {
    const trimmed = patchValue.trim();
    if (patchOp === "allocate_passive" || patchOp === "deallocate_passive") {
      const graphId = Number(trimmed);
      if (!Number.isInteger(graphId) || graphId < 0) return;
      addWhatIfPatch({ op: patchOp, graph_id: graphId });
    } else if (patchOp === "equip_base") {
      if (!trimmed) return;
      addWhatIfPatch({ op: "equip_base", slot: patchSlot, base_id: trimmed });
    } else if (patchOp === "unequip_base") {
      addWhatIfPatch({ op: "unequip_base", slot: patchSlot });
    } else if (patchOp === "set_condition") {
      addWhatIfPatch({
        op: "set_condition",
        condition: patchCondition,
        active: patchActive,
      });
    } else if (patchOp === "set_scenario_var") {
      const numeric = Number(patchNum);
      if (!trimmed || !Number.isFinite(numeric)) return;
      addWhatIfPatch({ op: "set_scenario_var", var: trimmed, value: numeric });
    }
  };

  const numberField = (
    label: string,
    value: number,
    onCommit: (next: number) => void,
  ) => (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Input
        type="number"
        value={String(value)}
        onValueChange={(raw) => {
          const parsed = Number(raw);
          if (Number.isFinite(parsed) && parsed >= 0) {
            onCommit(parsed);
          }
        }}
        className="font-mono tabular-nums"
      />
    </Field>
  );

  return (
    <div className="space-y-[var(--space-gap)]">
      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("scenario.title")}</CardTitle>
            <CardDescription>{t("scenario.description")}</CardDescription>
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid grid-cols-2 sm:grid-cols-3 gap-3">
            {numberField(t("scenario.level"), build.level, (v) =>
              updatePoolStats({ level: Math.round(v) }),
            )}
            {numberField(t("scenario.baseLife"), build.base_life, (v) =>
              updatePoolStats({ base_life: v }),
            )}
            {numberField(t("scenario.baseMana"), build.base_mana, (v) =>
              updatePoolStats({ base_mana: v }),
            )}
            {numberField(t("scenario.baseEs"), build.base_es, (v) =>
              updatePoolStats({ base_es: v }),
            )}
            {numberField(
              t("scenario.enemyLevel"),
              build.scenario?.enemy_level ?? 80,
              (v) => updatePoolStats({ enemy_level: Math.round(v) }),
            )}
            {numberField(
              t("scenario.enemyArmour"),
              build.scenario?.enemy_armour ?? 0,
              (v) => updatePoolStats({ enemy_armour: v }),
            )}
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-medium text-muted">
                {t("scenario.conditions")}
              </span>
              <span className="text-[11px] font-mono tabular-nums text-muted">
                {conditions.length} / {CONDITION_KEYS.length}
              </span>
            </div>
            <div
              role="group"
              aria-label={t("scenario.conditions")}
              className="flex flex-wrap gap-1.5"
            >
              {CONDITION_KEYS.map((cond) => {
                const isActive = activeConditionSet.has(cond);
                return (
                  <button
                    key={cond}
                    type="button"
                    aria-pressed={isActive}
                    onClick={() => setCondition(cond, !isActive)}
                    className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-app-sm text-xs font-medium transition-colors cursor-pointer border ${
                      isActive
                        ? "bg-primary/15 text-primary border-primary/40"
                        : "bg-bg text-muted border-border hover:text-fg hover:border-border-strong"
                    }`}
                  >
                    {isActive && (
                      <CheckIcon className="size-3 shrink-0" aria-hidden="true" />
                    )}
                    {t(`cond.${cond}` as TranslationKey)}
                  </button>
                );
              })}
            </div>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div>
            <CardTitle>{t("scenario.whatIfTitle")}</CardTitle>
            <CardDescription>{t("scenario.whatIfDesc")}</CardDescription>
          </div>
          {whatIfPatches.length > 0 && (
            <Badge variant="primary" className="tabular-nums">
              {whatIfPatches.length}
            </Badge>
          )}
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="p-3 rounded-app-sm bg-bg border border-border space-y-3">
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <Field>
                <FieldLabel>{t("scenario.patchOp")}</FieldLabel>
                <Select
                  items={PATCH_OPS.map((op) => ({
                    value: op,
                    label: t(`scenario.op.${op}` as TranslationKey),
                  }))}
                  value={patchOp}
                  onValueChange={(value) => {
                    if (value) setPatchOp(value as EditablePatchOp);
                  }}
                >
                  <SelectTrigger className="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {PATCH_OPS.map((op) => (
                      <SelectItem key={op} value={op}>
                        {t(`scenario.op.${op}` as TranslationKey)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>

              {(patchOp === "equip_base" || patchOp === "unequip_base") && (
                <Field>
                  <FieldLabel>{t("items.slotLabel")}</FieldLabel>
                  <Select
                    items={SLOT_KINDS.map((s) => ({
                      value: s,
                      label: t(`slot.${s}` as TranslationKey),
                    }))}
                    value={patchSlot}
                    onValueChange={(value) => {
                      if (value) setPatchSlot(value as SlotKind);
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
              )}
            </div>

            {patchOp !== "unequip_base" && (
              <div className="grid grid-cols-1 sm:grid-cols-[minmax(0,1fr)_auto] gap-3 items-end">
                {patchOp === "set_condition" ? (
                  <Field>
                    <FieldLabel>{t("scenario.conditions")}</FieldLabel>
                    <Select
                      items={CONDITION_KEYS.map((c) => ({
                        value: c,
                        label: t(`cond.${c}` as TranslationKey),
                      }))}
                      value={patchCondition}
                      onValueChange={(value) => {
                        if (value) setPatchCondition(value as ConditionKey);
                      }}
                    >
                      <SelectTrigger className="w-full">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {CONDITION_KEYS.map((c) => (
                          <SelectItem key={c} value={c}>
                            {t(`cond.${c}` as TranslationKey)}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </Field>
                ) : (
                  <Field>
                    <FieldLabel>{t("scenario.patchValue")}</FieldLabel>
                    <Input
                      value={patchValue}
                      onValueChange={setPatchValue}
                      className="font-mono"
                      spellCheck={false}
                    />
                  </Field>
                )}
                {patchOp === "set_condition" && (
                  <Field className="flex-row items-center gap-2 h-[var(--control-h)]">
                    <Switch
                      checked={patchActive}
                      onCheckedChange={setPatchActive}
                    />
                    <FieldLabel>{t("scenario.patchActive")}</FieldLabel>
                  </Field>
                )}
                {patchOp === "set_scenario_var" && (
                  <Field className="w-28">
                    <FieldLabel>{t("scenario.patchVarValue")}</FieldLabel>
                    <Input
                      type="number"
                      value={patchNum}
                      onValueChange={setPatchNum}
                      className="font-mono tabular-nums"
                    />
                  </Field>
                )}
              </div>
            )}

            <div className="flex flex-wrap justify-between gap-2">
              <Button variant="secondary" onClick={handleStagePatch}>
                <PlusIcon className="size-3.5" aria-hidden="true" />
                {t("scenario.stagePatch")}
              </Button>
              <div className="flex flex-wrap gap-2">
                {whatIfPatches.length > 0 && (
                  <>
                    <Button variant="ghost" onClick={clearWhatIfPatches}>
                      {t("scenario.clearPatches")}
                    </Button>
                    <Button variant="outline" onClick={applyWhatIfToBaseline}>
                      <CheckIcon className="size-3.5" aria-hidden="true" />
                      {t("scenario.applyToBaseline")}
                    </Button>
                  </>
                )}
                <Button
                  variant="primary"
                  disabled={whatIfPatches.length === 0 || whatIfLoading}
                  onClick={runWhatIf}
                  pendingAnnouncement={t("scenario.simulating")}
                >
                  <GitCompareIcon className="size-3.5" aria-hidden="true" />
                  {whatIfLoading
                    ? t("scenario.simulating")
                    : t("scenario.simulate")}
                </Button>
              </div>
            </div>
          </div>

          {whatIfPatches.length === 0 ? (
            <p className="text-xs text-muted m-0">{t("scenario.noPatches")}</p>
          ) : (
            <ul className="m-0 p-0 list-none space-y-1.5">
              {whatIfPatches.map((patch, idx) => (
                <li
                  key={`${patch.op}-${idx}`}
                  className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-app-sm border border-border bg-surface-raised text-xs font-mono"
                >
                  <span className="truncate">{describePatch(patch)}</span>
                  <button
                    type="button"
                    aria-label={t("scenario.removePatchAria", {
                      index: idx + 1,
                    })}
                    onClick={() => removeWhatIfPatch(idx)}
                    className="text-muted hover:text-negative cursor-pointer"
                  >
                    <Trash2Icon className="size-3.5" aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          )}

          {whatIfError && (
            <div
              role="alert"
              className="p-2.5 rounded-app-sm border border-negative/40 bg-negative-bg text-negative text-xs"
            >
              <strong>{t("scenario.whatIfError")}:</strong> {whatIfError}
            </div>
          )}

          {whatIfReport && (
            <div className="space-y-2">
              {!whatIfReport.complete && (
                <div
                  role="status"
                  className="p-2.5 rounded-app-sm border border-warning/40 bg-warning-bg text-warning text-xs"
                >
                  <strong>{t("plan.incomplete")}:</strong>{" "}
                  {t("results.unsupportedHeading", {
                    count: whatIfReport.coverage_gate.unsupported.length,
                  })}
                </div>
              )}
              <div className="overflow-x-auto rounded-app-sm border border-border">
              <table className="w-full border-collapse text-xs">
                <thead className="bg-surface-raised text-muted">
                  <tr className="border-b border-border text-left">
                    <th className="py-2 px-2.5 font-medium">{t("scenario.colMetric")}</th>
                    <th className="py-2 px-2.5 font-medium text-right">{t("scenario.colBefore")}</th>
                    <th className="py-2 px-2.5 font-medium text-right">{t("scenario.colAfter")}</th>
                    <th className="py-2 px-2.5 font-medium text-right">{t("scenario.colDelta")}</th>
                    <th className="py-2 px-2.5 font-medium text-right">{t("scenario.colPct")}</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border bg-surface">
                  {whatIfReport.deltas.map((row) => {
                    const pos = row.delta > 1e-6;
                    const neg = row.delta < -1e-6;
                    return (
                      <tr key={row.metric} className="h-[var(--row-h)]">
                        <td className="px-2.5 text-fg-subtle">
                          {t(`metric.${row.metric as MetricId}` as TranslationKey)}
                        </td>
                        <td className="px-2.5 text-right font-mono tabular-nums text-muted">
                          {formatMetricValue(row.metric, row.before)}
                        </td>
                        <td className="px-2.5 text-right font-mono tabular-nums text-fg">
                          {formatMetricValue(row.metric, row.after)}
                        </td>
                        <td
                          className={
                            pos
                              ? "px-2.5 text-right font-mono tabular-nums text-positive font-medium"
                              : neg
                                ? "px-2.5 text-right font-mono tabular-nums text-negative font-medium"
                                : "px-2.5 text-right font-mono tabular-nums text-muted"
                          }
                        >
                          {formatDelta(row.delta)}
                        </td>
                        <td
                          className={
                            pos
                              ? "px-2.5 text-right font-mono tabular-nums text-positive"
                              : neg
                                ? "px-2.5 text-right font-mono tabular-nums text-negative"
                                : "px-2.5 text-right font-mono tabular-nums text-muted"
                          }
                        >
                          {formatPct(row.pct_change)}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
              </div>
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
