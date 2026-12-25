import {
  ActivityIcon,
  AlertTriangleIcon,
  BracesIcon,
  HammerIcon,
  LayoutDashboardIcon,
  NetworkIcon,
  RefreshCwIcon,
  ShieldIcon,
  SlidersHorizontalIcon,
  SparklesIcon,
} from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { BUILD_PRESETS } from "../../engine/presets";
import { useI18n } from "../../i18n";
import { LOCALES, LOCALE_LABELS, type Locale } from "../../i18n/types";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../components/ui/Select";
import {
  TabsList,
  TabsTab,
  TabsTabIcon,
} from "../../components/ui/Tabs";
import { ImportBuildDialog } from "../import/ImportBuildDialog";
import { ThemeSettingsDialog } from "../settings/ThemeSettingsDialog";

export function TopBar() {
  const { t, locale, setLocale } = useI18n();
  const {
    activePresetId,
    importSummary,
    loadPreset,
    healthState,
    evalLoading,
    runEval,
    refreshHealth,
  } = useBuild();

  return (
    <header className="sticky top-0 z-20 border-b border-border bg-surface/95 backdrop-blur-sm">
      <div className="max-w-[1480px] mx-auto px-4 min-h-12 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="flex items-center gap-2">
            <span
              aria-hidden="true"
              className="size-7 rounded-app-sm bg-primary text-primary-fg inline-flex items-center justify-center shrink-0"
            >
              <HammerIcon className="size-3.5" />
            </span>
            <h1 className="text-sm font-semibold tracking-[-0.015em] text-fg m-0">
              {t("app.title")}
            </h1>
          </div>

          {importSummary ? (
            <Badge variant="primary" className="hidden sm:inline-flex">
              {importSummary.class_name}
              {importSummary.ascendancy_name
                ? ` · ${importSummary.ascendancy_name}`
                : ""}
            </Badge>
          ) : (
            <div className="hidden md:flex items-center" aria-live="polite">
              {healthState.status === "online" ? (
                <Badge variant="positive" title={healthState.info.runtime}>
                  <ActivityIcon className="size-3" aria-hidden="true" />
                  <span>{t("topbar.engineOnline")}</span>
                </Badge>
              ) : healthState.status === "checking" ? (
                <Badge variant="neutral">
                  <ActivityIcon className="size-3" aria-hidden="true" />
                  <span>{t("topbar.engineChecking")}</span>
                </Badge>
              ) : (
                <Badge variant="negative" title={healthState.error}>
                  <AlertTriangleIcon className="size-3" aria-hidden="true" />
                  <span>{t("topbar.engineOffline")}</span>
                </Badge>
              )}
            </div>
          )}
        </div>

        <nav className="overflow-x-auto order-3 xl:order-2 w-full xl:w-auto -mb-px">
          <TabsList
            aria-label={t("nav.workspaceLabel")}
            className="bg-transparent border-0 p-0 gap-1 rounded-none"
          >
            <TabsTab
              value="overview"
              className="rounded-none border-b-2 border-transparent data-[selected]:border-primary data-[selected]:bg-transparent data-[selected]:shadow-none px-3 py-2.5 text-xs font-medium"
            >
              <TabsTabIcon>
                <LayoutDashboardIcon className="size-3.5" aria-hidden="true" />
              </TabsTabIcon>
              {t("nav.overview")}
            </TabsTab>
            <TabsTab
              value="skills"
              className="rounded-none border-b-2 border-transparent data-[selected]:border-primary data-[selected]:bg-transparent data-[selected]:shadow-none px-3 py-2.5 text-xs font-medium"
            >
              <TabsTabIcon>
                <SparklesIcon className="size-3.5" aria-hidden="true" />
              </TabsTabIcon>
              {t("nav.skills")}
            </TabsTab>
            <TabsTab
              value="items"
              className="rounded-none border-b-2 border-transparent data-[selected]:border-primary data-[selected]:bg-transparent data-[selected]:shadow-none px-3 py-2.5 text-xs font-medium"
            >
              <TabsTabIcon>
                <ShieldIcon className="size-3.5" aria-hidden="true" />
              </TabsTabIcon>
              {t("nav.items")}
            </TabsTab>
            <TabsTab
              value="passives"
              className="rounded-none border-b-2 border-transparent data-[selected]:border-primary data-[selected]:bg-transparent data-[selected]:shadow-none px-3 py-2.5 text-xs font-medium"
            >
              <TabsTabIcon>
                <NetworkIcon className="size-3.5" aria-hidden="true" />
              </TabsTabIcon>
              {t("nav.passives")}
            </TabsTab>
            <TabsTab
              value="scenario"
              className="rounded-none border-b-2 border-transparent data-[selected]:border-primary data-[selected]:bg-transparent data-[selected]:shadow-none px-3 py-2.5 text-xs font-medium"
            >
              <TabsTabIcon>
                <SlidersHorizontalIcon className="size-3.5" aria-hidden="true" />
              </TabsTabIcon>
              {t("nav.scenario")}
            </TabsTab>
            <TabsTab
              value="json"
              className="rounded-none border-b-2 border-transparent data-[selected]:border-primary data-[selected]:bg-transparent data-[selected]:shadow-none px-3 py-2.5 text-xs font-medium"
            >
              <TabsTabIcon>
                <BracesIcon className="size-3.5" aria-hidden="true" />
              </TabsTabIcon>
              {t("nav.json")}
            </TabsTab>
          </TabsList>
        </nav>

        <div className="flex items-center gap-1.5 order-2 xl:order-3">
          <Select
            items={BUILD_PRESETS.map((p) => ({
              value: p.id,
              label: t(p.labelKey),
            }))}
            value={activePresetId}
            onValueChange={(value) => {
              if (value) loadPreset(value);
            }}
          >
            <SelectTrigger
              aria-label={t("topbar.presetLabel")}
              className="w-40 max-w-[40vw] hidden sm:inline-flex"
            >
              <SelectValue placeholder={t("topbar.preset")} />
            </SelectTrigger>
            <SelectContent>
              {BUILD_PRESETS.map((preset) => (
                <SelectItem key={preset.id} value={preset.id}>
                  {t(preset.labelKey)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          <ImportBuildDialog />

          <Button
            variant="secondary"
            size="sm"
            onClick={async () => {
              await Promise.all([refreshHealth(), runEval()]);
            }}
            pendingAnnouncement={t("topbar.refreshing")}
          >
            <RefreshCwIcon
              className={
                evalLoading ? "size-3.5 animate-spin" : "size-3.5"
              }
              aria-hidden="true"
            />
            <span className="hidden sm:inline">{t("topbar.refresh")}</span>
          </Button>

          <Select
            items={LOCALES.map((code) => ({
              value: code,
              label: LOCALE_LABELS[code],
            }))}
            value={locale}
            onValueChange={(value) => {
              if (value) setLocale(value as Locale);
            }}
          >
            <SelectTrigger
              aria-label={t("topbar.localeLabel")}
              className="min-w-[5.5rem]"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {LOCALES.map((code) => (
                <SelectItem key={code} value={code}>
                  {LOCALE_LABELS[code]}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          <ThemeSettingsDialog />
        </div>
      </div>
    </header>
  );
}
