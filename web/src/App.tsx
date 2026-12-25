import { BuildProvider } from "./engine/BuildProvider";
import { I18nProvider, useI18n } from "./i18n";
import { ThemeProvider } from "./theme/ThemeProvider";
import { Tabs, TabsPanel } from "./components/ui/Tabs";
import { TopBar } from "./features/header/TopBar";
import { ItemsPanel } from "./features/items/ItemsPanel";
import { RawBuildPanel } from "./features/json/RawBuildPanel";
import { OverviewPanel } from "./features/overview/OverviewPanel";
import { PassivesPanel } from "./features/passives/PassivesPanel";
import { ResultsRail } from "./features/results/ResultsRail";
import { ScenarioPanel } from "./features/scenario/ScenarioPanel";
import { SkillsPanel } from "./features/skills/SkillsPanel";

function WorkbenchShell() {
  const { t } = useI18n();

  return (
    <Tabs defaultValue="overview" className="min-h-screen bg-bg text-fg flex flex-col">
      <a
        href="#workspace-main"
        className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 focus:px-3 focus:py-2 focus:rounded-app-sm focus:bg-primary focus:text-primary-fg focus:text-xs focus:font-semibold"
      >
        {t("app.skipToMain")}
      </a>

      <TopBar />

      <main
        id="workspace-main"
        className="flex-1 w-full max-w-[1480px] mx-auto px-4 py-4 grid grid-cols-1 lg:grid-cols-[18.5rem_minmax(0,1fr)] gap-5 items-start"
      >
        <ResultsRail />

        <div className="min-w-0">
          <TabsPanel value="overview">
            <OverviewPanel />
          </TabsPanel>
          <TabsPanel value="skills">
            <SkillsPanel />
          </TabsPanel>
          <TabsPanel value="items">
            <ItemsPanel />
          </TabsPanel>
          <TabsPanel value="passives">
            <PassivesPanel />
          </TabsPanel>
          <TabsPanel value="scenario">
            <ScenarioPanel />
          </TabsPanel>
          <TabsPanel value="json">
            <RawBuildPanel />
          </TabsPanel>
        </div>
      </main>
    </Tabs>
  );
}

export function App() {
  return (
    <ThemeProvider>
      <I18nProvider>
        <BuildProvider>
          <WorkbenchShell />
        </BuildProvider>
      </I18nProvider>
    </ThemeProvider>
  );
}
