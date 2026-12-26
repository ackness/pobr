import { useEffect, useState } from "react";
import {
  MonitorIcon,
  MoonIcon,
  RotateCcwIcon,
  Settings2Icon,
  SunIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";
import { useTheme } from "../../theme/ThemeProvider";
import {
  THEME_DENSITIES,
  THEME_FONT_SIZES,
  THEME_PRESETS,
  THEME_RADII,
  type ThemeDensity,
  type ThemeFontSize,
  type ThemeMode,
  type ThemePreset,
  type ThemeRadius,
} from "../../theme/theme";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "../../components/ui/Dialog";
import {
  Field,
  FieldDescription,
  FieldLabel,
  Input,
} from "../../components/ui/Field";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "../../components/ui/SegmentedControl";
import { Separator } from "../../components/ui/Separator";

const PRESET_SWATCHES: Record<ThemePreset, string> = {
  "slate-amber": "bg-[oklch(0.76_0.145_72)]",
  zinc: "bg-[oklch(0.78_0_0)]",
  "emerald-studio": "bg-[oklch(0.73_0.155_162)]",
};

export function ThemeSettingsDialog() {
  const { t } = useI18n();
  const {
    settings,
    setMode,
    setPreset,
    setDensity,
    setRadius,
    setFontSize,
    setAccentHue,
    resetTheme,
  } = useTheme();
  const { apiBase, setApiBase, refreshHealth } = useBuild();
  const [endpointDraft, setEndpointDraft] = useState(apiBase);
  const [endpointNotice, setEndpointNotice] = useState<string | null>(null);

  useEffect(() => {
    setEndpointDraft(apiBase);
  }, [apiBase]);

  const handleSaveEndpoint = async () => {
    setApiBase(endpointDraft);
    setEndpointNotice(t("settings.apiSaved"));
    await refreshHealth(endpointDraft);
  };

  return (
    <Dialog>
      <DialogTrigger
        render={
          <Button variant="outline" size="icon" aria-label={t("topbar.settings")} />
        }
      >
        <Settings2Icon className="size-4" aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="space-y-4">
        <div className="flex items-start justify-between gap-3">
          <div>
            <DialogTitle>{t("settings.title")}</DialogTitle>
            <DialogDescription>{t("settings.description")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("settings.close")} />
        </div>

        <Separator />

        <div className="space-y-4">
          <Field>
            <FieldLabel>{t("settings.mode")}</FieldLabel>
            <SegmentedControl
              value={settings.mode}
              onValueChange={(value) => {
                if (value) setMode(value as ThemeMode);
              }}
            >
              <SegmentedControlIndicator />
              <SegmentedControlItem value="dark">
                <MoonIcon className="size-3.5" aria-hidden="true" />
                {t("settings.mode.dark")}
              </SegmentedControlItem>
              <SegmentedControlItem value="light">
                <SunIcon className="size-3.5" aria-hidden="true" />
                {t("settings.mode.light")}
              </SegmentedControlItem>
              <SegmentedControlItem value="system">
                <MonitorIcon className="size-3.5" aria-hidden="true" />
                {t("settings.mode.system")}
              </SegmentedControlItem>
            </SegmentedControl>
          </Field>

          <fieldset className="border-0 p-0 m-0 space-y-1.5">
            <legend className="text-xs font-medium text-fg-subtle mb-1">
              {t("settings.preset")}
            </legend>
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
              {THEME_PRESETS.map((preset) => {
                const selected = settings.preset === preset;
                return (
                  <button
                    key={preset}
                    type="button"
                    aria-pressed={selected}
                    onClick={() => setPreset(preset)}
                    className={
                      selected
                        ? "text-left p-2.5 rounded-app border border-primary bg-accent text-accent-fg cursor-pointer transition-colors"
                        : "text-left p-2.5 rounded-app border border-border bg-surface-raised text-fg hover:border-border-strong cursor-pointer transition-colors"
                    }
                  >
                    <div className="flex items-center gap-2">
                      <span
                        aria-hidden="true"
                        className={`size-3 rounded-full border border-border-strong shrink-0 ${PRESET_SWATCHES[preset]}`}
                      />
                      <span className="text-xs font-semibold truncate">
                        {t(`settings.preset.${preset}`)}
                      </span>
                    </div>
                    <p className="text-[11px] text-muted m-0 mt-1 leading-snug">
                      {t(`settings.preset.${preset}.desc`)}
                    </p>
                  </button>
                );
              })}
            </div>
          </fieldset>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <Field>
              <FieldLabel>{t("settings.density")}</FieldLabel>
              <SegmentedControl
                value={settings.density}
                onValueChange={(value) => {
                  if (value) setDensity(value as ThemeDensity);
                }}
              >
                <SegmentedControlIndicator />
                {THEME_DENSITIES.map((d) => (
                  <SegmentedControlItem key={d} value={d}>
                    {t(`settings.density.${d}`)}
                  </SegmentedControlItem>
                ))}
              </SegmentedControl>
            </Field>

            <Field>
              <FieldLabel>{t("settings.radius")}</FieldLabel>
              <SegmentedControl
                value={settings.radius}
                onValueChange={(value) => {
                  if (value) setRadius(value as ThemeRadius);
                }}
              >
                <SegmentedControlIndicator />
                {THEME_RADII.map((r) => (
                  <SegmentedControlItem key={r} value={r}>
                    {t(`settings.radius.${r}`)}
                  </SegmentedControlItem>
                ))}
              </SegmentedControl>
            </Field>
          </div>

          <Field>
            <FieldLabel>{t("settings.fontSize")}</FieldLabel>
            <SegmentedControl
              value={settings.fontSize}
              onValueChange={(value) => {
                if (value) setFontSize(value as ThemeFontSize);
              }}
            >
              <SegmentedControlIndicator />
              {THEME_FONT_SIZES.map((sz) => (
                <SegmentedControlItem key={sz} value={sz}>
                  {t(`settings.fontSize.${sz}`)}
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
          </Field>

          <Field>
            <div className="flex items-center justify-between gap-2">
              <FieldLabel>{t("settings.accentHue")}</FieldLabel>
              <div className="flex items-center gap-2">
                <span className="text-[11px] text-muted tabular-nums">
                  {settings.accentHue === null
                    ? t("settings.accentHuePreset")
                    : t("settings.accentHueValue", { hue: settings.accentHue })}
                </span>
                {settings.accentHue !== null && (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => setAccentHue(null)}
                  >
                    {t("settings.resetAccent")}
                  </Button>
                )}
              </div>
            </div>
            <input
              type="range"
              min={0}
              max={360}
              step={1}
              aria-label={t("settings.accentHue")}
              value={settings.accentHue ?? 72}
              onChange={(event) => setAccentHue(Number(event.target.value))}
              className="accent-range"
            />
          </Field>

          <Separator />

          <Field>
            <FieldLabel>{t("settings.apiBase")}</FieldLabel>
            <div className="flex items-center gap-2">
              <Input
                value={endpointDraft}
                onValueChange={(val) => {
                  setEndpointDraft(val);
                  setEndpointNotice(null);
                }}
                placeholder="http://127.0.0.1:8787"
                spellCheck={false}
              />
              <Button variant="secondary" onClick={handleSaveEndpoint}>
                {t("settings.apiSave")}
              </Button>
            </div>
            <FieldDescription>{t("settings.apiBaseHint")}</FieldDescription>
            {endpointNotice && (
              <p
                role="status"
                aria-live="polite"
                className="text-[11px] text-positive m-0"
              >
                {endpointNotice}
              </p>
            )}
          </Field>
        </div>

        <Separator />

        <div className="flex items-center justify-between gap-2">
          <Button variant="ghost" size="sm" onClick={resetTheme}>
            <RotateCcwIcon className="size-3.5" aria-hidden="true" />
            {t("settings.resetAll")}
          </Button>
          <DialogClose render={<Button variant="primary" />}>
            {t("settings.close")}
          </DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}
