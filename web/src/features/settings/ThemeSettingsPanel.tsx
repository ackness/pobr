import { useState, type ReactNode } from "react";
import {
  GlobeIcon,
  MonitorIcon,
  MoonIcon,
  PaletteIcon,
  RotateCcwIcon,
  SunIcon,
  TerminalIcon,
  WrenchIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { normalizeApiBase } from "../../engine/httpAdapter";
import {
  defaultRealmForLocale,
  isRealmPreference,
  REALM_IDS,
  REALMS,
} from "../../engine/realm";
import { useI18n } from "../../i18n";
import { LOCALES, type Locale } from "../../i18n/types";
import { useTheme } from "../../theme/ThemeProvider";
import { DEFAULT_THEME_SETTINGS, THEME_OPTIONS, type ThemeSettings } from "../../theme/theme";
import { CliInstall } from "../../components/shared/CliInstall";
import { Button } from "../../components/ui/Button";
import { DialogClose } from "../../components/ui/Dialog";
import { Field, FieldDescription, FieldLabel, Input } from "../../components/ui/Field";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "../../components/ui/SegmentedControl";
import { Switch } from "../../components/ui/Switch";

type SettingsSection = "general" | "appearance" | "cli" | "developer";

const modeIcons = { dark: MoonIcon, light: SunIcon, system: MonitorIcon };

const PRESET_SWATCHES: Record<ThemeSettings["preset"], string> = {
  "slate-amber": "bg-[oklch(0.76_0.145_72)]",
  zinc: "bg-[oklch(0.78_0_0)]",
  "emerald-studio": "bg-[oklch(0.73_0.155_162)]",
};

const NAV_ITEMS: readonly {
  id: SettingsSection;
  labelKey: "settings.tab.general" | "settings.tab.appearance" | "settings.tab.cli" | "settings.tab.developer";
  icon: typeof GlobeIcon;
}[] = [
  { id: "general", labelKey: "settings.tab.general", icon: GlobeIcon },
  { id: "appearance", labelKey: "settings.tab.appearance", icon: PaletteIcon },
  { id: "cli", labelKey: "settings.tab.cli", icon: TerminalIcon },
  { id: "developer", labelKey: "settings.tab.developer", icon: WrenchIcon },
];

export default function ThemeSettingsPanel() {
  const { locale, setLocale, t } = useI18n();
  const [settings, update] = useTheme();
  const {
    apiBase,
    setApiBase,
    engineLabel,
    healthState,
    defaultRealm,
    setDefaultRealm,
    developerMode,
    setDeveloperMode,
  } = useBuild();
  const [section, setSection] = useState<SettingsSection>("general");
  const [endpoint, setEndpoint] = useState(apiBase);
  const normalized = normalizeApiBase(endpoint);
  const localeDefaultRealmLabel = t(REALMS[defaultRealmForLocale(locale)].labelKey);

  function picker<K extends Exclude<keyof typeof THEME_OPTIONS, "preset">>(
    key: K,
    label: (option: ThemeSettings[K]) => ReactNode,
  ) {
    const options: readonly ThemeSettings[K][] = THEME_OPTIONS[key];
    return (
      <Field>
        <FieldLabel>{t(`settings.${key}`)}</FieldLabel>
        <SegmentedControl
          className={options.length === 4 ? "max-[27rem]:grid! max-[27rem]:grid-cols-2" : undefined}
          aria-label={t(`settings.${key}`)}
          value={settings[key]}
          onValueChange={(value) => { if (value) update({ [key]: value }); }}
        >
          <SegmentedControlIndicator />
          {options.map((option) => (
            <SegmentedControlItem key={option} value={option}>
              {label(option)}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </Field>
    );
  }

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      <div className="flex-1 min-h-0 flex flex-col sm:flex-row overflow-hidden">
        <nav
          aria-label={t("settings.navLabel")}
          role="tablist"
          className="shrink-0 flex sm:flex-col gap-1 p-2.5 sm:w-44 border-b sm:border-b-0 sm:border-r border-border/70 bg-surface-raised/30 overflow-x-auto"
        >
          {NAV_ITEMS.map(({ id, labelKey, icon: Icon }) => {
            const active = section === id;
            return (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => setSection(id)}
                className={
                  active
                    ? "flex items-center gap-2 rounded-app-sm px-2.5 py-2 text-xs font-medium text-fg bg-surface shadow-xs ring-1 ring-border whitespace-nowrap cursor-pointer transition-colors"
                    : "flex items-center gap-2 rounded-app-sm px-2.5 py-2 text-xs font-medium text-fg-subtle hover:text-fg hover:bg-surface-raised/70 whitespace-nowrap cursor-pointer transition-colors"
                }
              >
                <Icon className={active ? "size-3.5 text-primary shrink-0" : "size-3.5 text-muted shrink-0"} aria-hidden="true" />
                <span className="truncate">{t(labelKey)}</span>
                {id === "developer" && developerMode && (
                  <span
                    aria-hidden="true"
                    className="ml-auto size-1.5 rounded-full bg-warning shrink-0"
                  />
                )}
              </button>
            );
          })}
        </nav>

        <div
          role="tabpanel"
          className="flex-1 min-w-0 min-h-[20rem] sm:min-h-[23rem] max-h-[26rem] overflow-y-auto px-5 py-4 space-y-5"
        >
          {section === "general" && (
            <section className="space-y-4" aria-label={t("settings.languageAndRealm")}>
              <h3 className="text-xs font-semibold uppercase tracking-[0.06em] text-muted">
                {t("settings.languageAndRealm")}
              </h3>
              <Field>
                <FieldLabel>{t("settings.language")}</FieldLabel>
                <SegmentedControl
                  aria-label={t("settings.language")}
                  value={locale}
                  onValueChange={(value) => {
                    if (value && LOCALES.includes(value as Locale)) setLocale(value as Locale);
                  }}
                >
                  <SegmentedControlIndicator />
                  {LOCALES.map((loc) => (
                    <SegmentedControlItem key={loc} value={loc} lang={loc}>
                      {t(`settings.language.${loc}`)}
                    </SegmentedControlItem>
                  ))}
                </SegmentedControl>
              </Field>
              <Field>
                <FieldLabel>{t("settings.defaultRealm")}</FieldLabel>
                <SegmentedControl
                  aria-label={t("settings.defaultRealm")}
                  value={defaultRealm}
                  onValueChange={(value) => {
                    if (isRealmPreference(value)) setDefaultRealm(value);
                  }}
                >
                  <SegmentedControlIndicator />
                  <SegmentedControlItem value="auto">
                    {t("settings.defaultRealm.auto")}
                  </SegmentedControlItem>
                  {REALM_IDS.map((realmId) => (
                    <SegmentedControlItem key={realmId} value={realmId}>
                      {t(REALMS[realmId].labelKey)}
                    </SegmentedControlItem>
                  ))}
                </SegmentedControl>
                <FieldDescription>
                  {t("settings.defaultRealmHint", { realm: localeDefaultRealmLabel })}
                </FieldDescription>
              </Field>
            </section>
          )}

          {section === "appearance" && (
            <section className="space-y-4" aria-label={t("settings.tab.appearance")}>
              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                {picker("mode", (mode) => {
                  const Icon = modeIcons[mode];
                  return <><Icon className="size-3.5 max-sm:hidden" aria-hidden="true" />{t(`settings.mode.${mode}`)}</>;
                })}
                {picker("density", (v) => t(`settings.density.${v}`))}
              </div>

              <fieldset className="border-0 p-0 space-y-1.5">
                <legend className="text-xs font-medium text-fg-subtle mb-1">
                  {t("settings.preset")}
                </legend>
                <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                  {THEME_OPTIONS.preset.map((preset) => {
                    const selected = settings.preset === preset;
                    return (
                      <button
                        key={preset}
                        type="button"
                        aria-pressed={selected}
                        onClick={() => update({ preset, accentHue: null })}
                        className={
                          selected
                            ? "text-left self-stretch content-start p-2.5 rounded-app border border-primary bg-accent text-accent-fg cursor-pointer transition-colors"
                            : "text-left self-stretch content-start p-2.5 rounded-app border border-border bg-surface-raised text-fg hover:border-border-strong cursor-pointer transition-colors"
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
                        <p className={selected ? "text-[0.6875rem] text-accent-fg/80 mt-1 leading-snug" : "text-[0.6875rem] text-muted mt-1 leading-snug"}>
                          {t(`settings.preset.${preset}.desc`)}
                        </p>
                      </button>
                    );
                  })}
                </div>
              </fieldset>

              {picker("radius", (v) => t(`settings.radius.${v}`))}
              {picker("fontSize", (v) => t(`settings.fontSize.${v}`))}

              <Field>
                <div className="flex items-center justify-between flex-wrap gap-2">
                  <FieldLabel>{t("settings.accentHue")}</FieldLabel>
                  <div className="flex items-center gap-2 flex-wrap text-xs text-muted">
                    {settings.accentHue === null ? t("settings.accentHuePreset") : (
                      <>
                        {t("settings.accentHueValue", { hue: settings.accentHue })}
                        <Button variant="ghost" size="sm" onClick={() => update({ accentHue: null })}>
                          {t("settings.resetAccent")}
                        </Button>
                      </>
                    )}
                  </div>
                </div>
                <input
                  type="range"
                  min={0}
                  max={360}
                  aria-label={t("settings.accentHue")}
                  value={settings.accentHue ?? 72}
                  onChange={(e) => update({ accentHue: e.target.valueAsNumber })}
                  className="accent-range"
                />
              </Field>
            </section>
          )}

          {section === "cli" && (
            <section className="space-y-4" aria-label={t("settings.tab.cli")}>
              <CliInstall />
            </section>
          )}

          {section === "developer" && (
            <section className="space-y-4" aria-label={t("settings.developerHeading")}>
              <div className="flex items-start justify-between gap-4 rounded-app border border-border/80 bg-surface-raised/40 p-3.5">
                <div className="space-y-1 min-w-0">
                  <label
                    htmlFor="settings-developer-mode"
                    className="text-xs font-semibold text-fg block cursor-pointer"
                  >
                    {t("settings.developerMode")}
                  </label>
                  <p className="text-[0.75rem] text-muted leading-relaxed">
                    {t("settings.developerModeHint")}
                  </p>
                </div>
                <Switch
                  id="settings-developer-mode"
                  aria-label={t("settings.developerMode")}
                  checked={developerMode}
                  onCheckedChange={setDeveloperMode}
                />
              </div>

              {developerMode && (
                <Field>
                  <FieldLabel>{t("settings.apiBase")}</FieldLabel>
                  <form className="flex gap-2" onSubmit={(event) => {
                    event.preventDefault();
                    if (normalized === null) return;
                    setEndpoint(normalized);
                    setApiBase(normalized);
                  }}>
                    <Input
                      value={endpoint}
                      aria-invalid={normalized === null}
                      autoComplete="off"
                      onValueChange={setEndpoint}
                      placeholder="http://127.0.0.1:8787"
                      spellCheck={false}
                    />
                    <Button type="submit" disabled={normalized === null}>{t("settings.apiSave")}</Button>
                  </form>
                  <FieldDescription>{t(normalized === null ? "settings.apiInvalid" : "settings.apiBaseHint")}</FieldDescription>
                  {endpoint === apiBase && (
                    <p role="status" className="text-xs wrap-anywhere">
                      {healthState.status === "offline"
                        ? <span className="text-negative">{engineLabel} · {healthState.error}</span>
                        : engineLabel}
                    </p>
                  )}
                </Field>
              )}
            </section>
          )}
        </div>
      </div>

      <div className="flex items-center justify-between gap-2 px-5 py-3 border-t border-border/80 bg-surface-raised/35 shrink-0">
        {section === "appearance" ? (
          <Button variant="ghost" size="sm" onClick={() => update(DEFAULT_THEME_SETTINGS)}>
            <RotateCcwIcon className="size-3.5" aria-hidden="true" />
            {t("settings.resetAll")}
          </Button>
        ) : (
          <span />
        )}
        <DialogClose render={<Button variant="primary" />}>{t("settings.close")}</DialogClose>
      </div>
    </div>
  );
}
