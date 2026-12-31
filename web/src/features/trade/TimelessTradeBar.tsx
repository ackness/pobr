import { SparklesIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Input, NativeSelect } from "../../components/ui/Field";
import {
  TIMELESS_FAMILIES,
  timelessTradeFilterId,
  type TimelessFamily,
} from "../../engine/timeless";
import { useI18n } from "../../i18n";

type Locale = ReturnType<typeof useI18n>["locale"];

export interface TimelessSearchSelection {
  family: "" | TimelessFamily;
  conquerorId: number;
  seed: string;
}

export function formatTimelessSelectionLabel(
  selection: TimelessSearchSelection,
  locale: Locale,
): string | null {
  if (!selection.family) return null;
  const spec = TIMELESS_FAMILIES[selection.family];
  const pick = (item: { en: string; cn: string; tw: string }) =>
    locale === "zh-CN" ? item.cn : locale === "zh-TW" ? item.tw : item.en;
  const conq = spec.conquerors.find((c) => c.id === selection.conquerorId);
  const base = conq ? `${pick(spec)} · ${pick(conq)}` : pick(spec);
  const trimmed = selection.seed.trim();
  return trimmed ? `${base} #${trimmed}` : base;
}

export function isTimelessSeedInvalid(selection: TimelessSearchSelection): boolean {
  if (!selection.family) return false;
  const trimmed = selection.seed.trim();
  if (!trimmed) return false;
  const spec = TIMELESS_FAMILIES[selection.family];
  const parsed = Number(trimmed);
  return !Number.isInteger(parsed) || parsed < spec.minSeed || parsed > spec.maxSeed;
}

export function resolveTimelessSearchFilter(
  selection: TimelessSearchSelection,
): { id: string; seed?: number } | null {
  if (!selection.family || isTimelessSeedInvalid(selection)) return null;
  const filterId = timelessTradeFilterId(selection.family, selection.conquerorId);
  if (!filterId) return null;
  const trimmed = selection.seed.trim();
  return trimmed ? { id: filterId, seed: Number(trimmed) } : { id: filterId };
}

export function TimelessTradeBar({
  value,
  onChange,
}: {
  value: TimelessSearchSelection;
  onChange: (next: TimelessSearchSelection) => void;
}) {
  const { t, locale } = useI18n();
  const spec = value.family ? TIMELESS_FAMILIES[value.family] : null;
  const seedInvalid = isTimelessSeedInvalid(value);

  const labelFor = (item: { en: string; cn: string; tw: string }) =>
    locale === "zh-CN" ? item.cn : locale === "zh-TW" ? item.tw : item.en;

  return (
    <div className="border-t border-border/70 pt-5 space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <SparklesIcon className="size-3.5 text-primary" aria-hidden="true" />
        <span className="font-medium text-fg">{t("tradePage.timelessHeading")}</span>
        <Badge variant="outline">{t("tradePage.timelessMetadataOnly")}</Badge>
      </div>
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
        <label className="flex flex-col gap-1.5">
          <span className="text-[0.6875rem] text-muted">{t("tradePage.timelessFamily")}</span>
          <NativeSelect
            aria-label={t("tradePage.timelessFamily")}
            value={value.family}
            onValueChange={(next) => {
              const fam = next as "" | TimelessFamily;
              onChange({
                family: fam,
                conquerorId: fam ? TIMELESS_FAMILIES[fam].conquerors[0]!.id : 1,
                seed: "",
              });
            }}
            className="w-full"
          >
            <option value="">{t("tradePage.timelessOff")}</option>
            <option value="heroic_tragedy">{labelFor(TIMELESS_FAMILIES.heroic_tragedy)}</option>
            <option value="undying_hate">{labelFor(TIMELESS_FAMILIES.undying_hate)}</option>
          </NativeSelect>
        </label>

        {spec && (
          <>
            <label className="flex flex-col gap-1.5">
              <span className="text-[0.6875rem] text-muted">{t("tradePage.timelessConqueror")}</span>
              <NativeSelect
                aria-label={t("tradePage.timelessConqueror")}
                value={String(value.conquerorId)}
                onValueChange={(v) => onChange({ ...value, conquerorId: Number(v) })}
                className="w-full"
              >
                {spec.conquerors.map((c) => (
                  <option key={c.id} value={String(c.id)}>
                    {labelFor(c)}
                  </option>
                ))}
              </NativeSelect>
            </label>
            <label className="flex flex-col gap-1.5">
              <span className="text-[0.6875rem] text-muted">
                {t("tradePage.timelessSeed", { min: spec.minSeed, max: spec.maxSeed })}
              </span>
              <Input
                type="number"
                min={spec.minSeed}
                max={spec.maxSeed}
                aria-label={t("tradePage.timelessSeed", { min: spec.minSeed, max: spec.maxSeed })}
                placeholder={`${spec.minSeed}–${spec.maxSeed}`}
                value={value.seed}
                onValueChange={(seed) => onChange({ ...value, seed })}
              />
            </label>
          </>
        )}
      </div>
      {seedInvalid && spec && (
        <p role="alert" className="text-[0.6875rem] text-negative">
          {t("tradePage.timelessSeedInvalid", { min: spec.minSeed, max: spec.maxSeed })}
        </p>
      )}
      <p className="text-[0.6875rem] text-muted">{t("tradePage.timelessHonestNote")}</p>
    </div>
  );
}
