import { DataVersionNotice } from './DataVersionNotice';
import { ensureChineseScript } from '../lib/scriptFallback.mjs';
import { useChineseScriptVersion } from '../hooks/useChineseScriptVersion';
import { buildDisplayName, stageDisplayName } from '../lib/workspaceNames';
import { Activity, Fragment, lazy, Suspense, useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type MouseEvent } from 'react';
import { LayoutDashboard, Library, Network, Gem, Swords, TrendingUp, Calculator, SlidersHorizontal, Columns2, Settings2, Menu, Undo2, Redo2, PanelRightOpen, PanelLeftClose, PanelLeftOpen, Search, Check, LoaderCircle, Download, BookmarkPlus } from 'lucide-react';
import { useBuildSession, type SyncNotice } from '../hooks/useBuildSession';
import { UpgradeGoalProvider } from '../hooks/useUpgradeGoal';
import { UiProvider, PanelActivity } from '../components/shared/UiContext';
import { AppDialogsProvider } from '../components/shared/AppDialogs';
import { AppSelectControl } from '../components/shared/controls';
import { BrandMark } from '../components/shared/BrandMark';
import { TooltipProvider } from '../components/ui/tooltip';
import { Button } from '../components/ui/button';
import { Button as ButtonPrimitive } from '@ui-sdk/react/button';
import { Skeleton } from '../components/ui/skeleton';
import { Sheet, SheetContent, SheetHeader, SheetTitle, SheetDescription } from '../components/ui/sheet';
import { ItemsPanel } from '../components/items/ItemsPanel';
import { hasEquippedSource, type EquipmentSource } from '../lib/equipmentSlots';
import { SkillsPanel } from '../components/skills/SkillsPanel';
import { ConfigPanel } from '../components/config/ConfigPanel';
import { bindT, bootErrorLabel, bootMessageLabel, messages, t, type Lang } from '../lib/i18n';
import { buildImportErrorMessage } from '../api/import';
import { LEGACY_STORAGE, STORAGE, readPreference, uiStorageKey, writePreference } from '../lib/sessionStorage';
import { initializeStorage } from './storage';
import { DEFAULT_PREFERENCES, PREFERENCES_KEY, readPreferences, pageDisplayMode, type Preferences } from './preferences';
import { NAV_GROUPS, readRoute, routePath, type Route } from './routes';
import { pageNames } from './text';
import { Settings } from './Settings';
import { TopbarAction, TopbarHint } from './TopbarHint';
import { ImportReviewNotice } from './ImportReviewNotice';
import { advanceImportReview, type ImportReview } from './importReview';
import { useImportFocus } from './useImportFocus';
import { calculationVersion } from './calculationVersion';
import { ResultsRail } from './ResultsRail';
import { useSettledCalc } from './motion/useSettledCalc';
import { withViewTransition } from './motion/viewTransition';
import { Overview } from './Overview';
import { BuildPage } from './BuildPage';
import { CommandPalette, ShortcutsDialog } from './CommandPalette';
import { GlobalPaste } from './GlobalPaste';
import { PreviewProvider } from './preview/PreviewProvider';
import { NavigateContext } from './pages/navigate';
import { ChangeBar } from './preview/ChangeBar';
import { isTyping, shortcutAction } from './shortcuts';
import { useActiveJobCount } from './jobs/activeJobs';
import { useShellRems } from './useShellRems';
import { usePinnedStats } from './pinned';
import { BackupDownload, download } from './BackupDownload';
import { PageErrorBoundary } from './PageErrorBoundary';

const ComparePanel = lazy(() => import('../components/compare/ComparePanel').then(m => ({ default: m.ComparePanel })));
const TradePanel = lazy(() => import('../components/trade/TradePanel').then(m => ({ default: m.TradePanel })));
const CalcsPanel = lazy(() => import('../components/calcs/CalcsPanel').then(m => ({ default: m.CalcsPanel })));
const Inspector = lazy(() => import('./inspector/Inspector'));
const TreePanel = lazy(() => import('../components/tree/TreePanel').then(m => ({ default: m.TreePanel })));
/** What a tab says after it followed a change another tab made to the library. */
// GitHub's mark; lucide no longer ships brand icons.
function GitHubMark() {
  return <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" focusable="false"><path d="M12 .5a12 12 0 0 0-3.79 23.39c.6.11.82-.26.82-.58v-2.24c-3.34.73-4.04-1.42-4.04-1.42-.55-1.39-1.34-1.76-1.34-1.76-1.09-.75.08-.73.08-.73 1.21.08 1.85 1.24 1.85 1.24 1.07 1.84 2.81 1.31 3.5 1 .11-.78.42-1.31.76-1.61-2.67-.3-5.47-1.34-5.47-5.93 0-1.31.47-2.38 1.24-3.22-.12-.31-.54-1.52.12-3.17 0 0 1.01-.32 3.3 1.23A11.5 11.5 0 0 1 12 6.3c1.02 0 2.04.14 3 .4 2.29-1.55 3.3-1.23 3.3-1.23.66 1.65.24 2.86.12 3.17.77.84 1.23 1.91 1.23 3.22 0 4.6-2.8 5.63-5.48 5.93.43.38.82 1.12.82 2.25v3.27c0 .32.22.7.83.58A12 12 0 0 0 12 .5Z" /></svg>;
}

function syncMessage(kind: SyncNotice['kind'], tt: ReturnType<typeof bindT>) {
  switch (kind) {
    case 'current-updated': return tt('shell.syncCurrentUpdated');
    case 'current-removed': return tt('shell.syncCurrentRemoved');
    case 'conflict': return tt('shell.syncConflict');
    default: return tt('shell.syncWorkspace');
  }
}

const RAIL_HIDDEN_KEY = uiStorageKey('pobr-rail-hidden');
const IS_APPLE_PLATFORM = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
const shortcutKey = IS_APPLE_PLATFORM ? '⌘' : 'Ctrl';
const icons = { overview: LayoutDashboard, build: Library, tree: Network, skills: Gem, items: Swords, trade: TrendingUp, calcs: Calculator, config: SlidersHorizontal, compare: Columns2 };

function usePreferences() {
  const [preferences, setPreferences] = useState<Preferences>(() => {
    try { return readPreferences(localStorage); } catch { return DEFAULT_PREFERENCES; }
  });
  const [saveError, setSaveError] = useState(false);
  const update = (next: Preferences) => {
    setPreferences(next);
    try { localStorage.setItem(PREFERENCES_KEY, JSON.stringify(next)); setSaveError(false); } catch { setSaveError(true); }
  };
  useEffect(() => {
    const root = document.documentElement;
    const query = matchMedia('(prefers-color-scheme: dark)');
    const apply = () => root.classList.toggle('dark', preferences.theme === 'dark' || preferences.theme === 'system' && query.matches);
    apply(); query.addEventListener('change', apply);
    root.lang = preferences.lang; root.dataset.font = preferences.font; root.dataset.density = preferences.density;
    root.style.fontSize = `${preferences.fontSize}px`;
    return () => query.removeEventListener('change', apply);
  }, [preferences]);
  return { preferences, update, saveError };
}

export default function App() {
  useChineseScriptVersion();
  const { preferences, update, saveError } = usePreferences();
  useEffect(() => {
    // A failed converter download only leaves the fallback in the other script; it is retried on next use.
    if (preferences.lang !== 'en-US') void ensureChineseScript(preferences.lang).catch(() => {});
  }, [preferences.lang]);
  const [migration] = useState(() => {
    try { return { result: initializeStorage(localStorage), error: '' }; }
    catch (error) { return { result: '', error: error instanceof Error ? error.message : String(error) }; }
  });
  return <UiProvider lang={preferences.lang} displayMode={preferences.displayMode}><TooltipProvider><UpgradeGoalProvider>
    {migration.error ? <Recovery lang={preferences.lang} error={migration.error} /> : <Workspace preferences={preferences} onPreferences={update} preferencesFailed={saveError} />}
  </UpgradeGoalProvider></TooltipProvider></UiProvider>;
}

function Recovery({ lang, error }: { lang: Lang; error: string }) {
  const raw = readPreference(STORAGE.workspace) ?? readPreference(LEGACY_STORAGE.workspace);
  return <div className="shell-boot" role="alert"><BrandMark className="shell-brand-mark" detailed /><h1>{t(lang, 'shell.recoveryTitle')}</h1><p>{t(lang, 'shell.recoveryDetail')}</p><pre>{bootErrorLabel(lang, error)}</pre>
    {raw && <Button onClick={() => download(raw, 'pobr-recovery.json')}><Download />{t(lang, 'shell.downloadOriginalSave')}</Button>}</div>;
}

function Workspace({ preferences, onPreferences, preferencesFailed }: { preferences: Preferences; onPreferences: (next: Preferences) => void; preferencesFailed: boolean }) {
  const lang = preferences.lang;
  const tt = bindT(lang);
  const [route, setRoute] = useState(() => readRoute(location.pathname));
  const [menuOpen, setMenuOpen] = useState(false);
  const [statsOpen, setStatsOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const main = useRef<HTMLElement>(null);
  const [shellEl, setShellEl] = useState<HTMLElement | null>(null);
  const shellRems = useShellRems(shellEl);
  const skipInspectorRestore = useRef(false);
  const [inspect, setInspect] = useState<string | null>(null);
  const jobs = useActiveJobCount();
  const { pinned, toggle: togglePin } = usePinnedStats();
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [helpOpen, setHelpOpen] = useState(false);
  const [railHidden, setRailHidden] = useState(() => readPreference(RAIL_HIDDEN_KEY) === '1');
  const docked = shellRems >= (railHidden ? 88 : 104);
  const toggleRail = () => setRailHidden(hidden => { writePreference(RAIL_HIDDEN_KEY, hidden ? '0' : '1'); return !hidden; });
  const session = useBuildSession(route === 'config', lang);
  const activeBuild = session.workspace?.builds.find(build => build.id === session.workspace?.activeBuild);
  const stageKey = activeBuild ? `${activeBuild.id}:${activeBuild.activeStage}` : undefined;
  const view = useSettledCalc(session, stageKey);
  const [visited, setVisited] = useState<{ scope?: string; pages: Route[] }>(() => ({ scope: stageKey, pages: [route] }));
  const [calcsFocus, setCalcsFocus] = useState<{ id: string } | null>(null);
  const [upgradeFocus, setUpgradeFocus] = useState<{ slot: string; nonce: number; jewelType?: 'base' | 'radius' }>();
  const [equipmentVisit, setEquipmentVisit] = useState<{
    source: EquipmentSource; version: number; trigger: HTMLButtonElement; scrollTop: number;
  } | null>(null);
  const [skillFocus, setSkillFocus] = useState<{ group: number; nonce: number }>();
  const [spiritFocus, setSpiritFocus] = useState<number>();
  const [treeFocus, setTreeFocus] = useState<{ nonce: number; node?: number }>();
  const [importFocusRequest, setImportFocusRequest] = useState(0);
  const claimImportFocus = useImportFocus(route, importFocusRequest);
  const [notesFocusRequest, setNotesFocusRequest] = useState<number>();
  const [shareFocusRequest, setShareFocusRequest] = useState<number>();
  const [reviewStage, setReviewStage] = useState<ImportReview | null>(null);
  const focusImportedBuild = useRef(false);
  const [prevStage, setPrevStage] = useState(stageKey);
  const [prevRoute, setPrevRoute] = useState(route);
  const stageChanged = prevStage !== stageKey;
  // Retain planner state only within its owning stage; reset page focus/overlays synchronously on stage or route transitions.
  if (visited.scope !== stageKey || !visited.pages.includes(route)) {
    const pages = visited.scope === stageKey ? [...visited.pages, route] : [route];
    setVisited({ scope: stageKey, pages });
  }
  if (stageChanged) {
    setPrevStage(stageKey);
    setEquipmentVisit(null);
    setSpiritFocus(undefined); setCalcsFocus(null); setUpgradeFocus(undefined); setSkillFocus(undefined); setTreeFocus(undefined);
    setStatsOpen(false); setInspect(null); setNotesFocusRequest(undefined); setShareFocusRequest(undefined);
  }
  if (prevRoute !== route) {
    setPrevRoute(route);
    if (route !== 'items' && route !== 'overview') setEquipmentVisit(null);
    if (route !== 'build') { setNotesFocusRequest(undefined); setShareFocusRequest(undefined); }
    if (route === 'config') setReviewStage(null);
  }
  const nextReview = advanceImportReview(reviewStage, stageKey, session);
  if (nextReview !== reviewStage) setReviewStage(nextReview);
  useEffect(() => {
    const pop = () => { setRoute(readRoute(location.pathname)); setMenuOpen(false); setStatsOpen(false); };
    addEventListener('popstate', pop); return () => removeEventListener('popstate', pop);
  }, []);
  useEffect(() => { document.title = `${pageNames(lang)[route]} · PoBR`; }, [route, lang]);
  const restorePagePosition = useEffectEvent(() => {
    if (route === 'overview' && equipmentVisit) {
      main.current?.scrollTo(0, equipmentVisit.scrollTop);
      const target = equipmentVisit.trigger.isConnected ? equipmentVisit.trigger
        : main.current?.querySelector<HTMLButtonElement>('.ov-compute-actions button');
      target?.focus({ preventScroll: true });
      target?.scrollIntoView({ block: 'nearest' });
      setEquipmentVisit(null);
    } else main.current?.scrollTo(0, 0);
  });
  useLayoutEffect(() => { restorePagePosition(); }, [route]);
  useEffect(() => {
    if (route !== 'overview' || !focusImportedBuild.current || !stageKey || reviewStage?.scope !== stageKey) return;
    const heading = main.current?.querySelector<HTMLElement>('#ov-title[tabindex]');
    if (heading) { heading.focus({ preventScroll: true }); focusImportedBuild.current = false; }
  }, [route, stageKey, reviewStage?.scope]);
  const routeRef = useRef(route);
  routeRef.current = route;
  const navigate = useCallback((next: Route) => {
    const commit = () => { if (next !== routeRef.current) history.pushState(null, '', routePath(next)); setRoute(next); setMenuOpen(false); setStatsOpen(false); };
    if (next === routeRef.current) commit(); else withViewTransition(commit);
  }, []);
  const openImport = () => {
    setNotesFocusRequest(undefined); setShareFocusRequest(undefined);
    setImportFocusRequest(value => value + 1);
    navigate('build');
  };
  const openShare = () => {
    setNotesFocusRequest(undefined);
    setShareFocusRequest(value => (value ?? 0) + 1);
    navigate('build');
  };
  const onImported = () => {
    focusImportedBuild.current = true;
    setReviewStage({ scope: null });
    navigate('overview');
  };
  const openEquipment = (source: EquipmentSource, trigger: HTMLButtonElement) => {
    setEquipmentVisit({ source, version: session.stateVersion, trigger, scrollTop: main.current?.scrollTop ?? 0 });
    navigate('items');
  };
  let initialEquipmentSlot: string | null | undefined;
  if (equipmentVisit) {
    initialEquipmentSlot = equipmentVisit.version === session.stateVersion && hasEquippedSource(equipmentVisit.source, session)
      ? equipmentVisit.source.id : null;
  }
  const openPlanner = () => { setTreeFocus({ nonce: Date.now() }); navigate('tree'); };
  const openSupportPlanner = (group: number) => { setSkillFocus({ group, nonce: Date.now() }); navigate('skills'); };
  const focusStat = (id: string) => { setCalcsFocus({ id }); setInspect(null); navigate('calcs'); };
  /** A number opens the calculation behind it beside the page you are on; the skill overview is a page of its own. */
  const inspectStat = (id: string) => { if (id === 'skill-metrics') focusStat(id); else { setStatsOpen(false); setInspect(id); } };
  const dialogOpen = paletteOpen || helpOpen || settingsOpen || menuOpen || statsOpen || (!docked && inspect !== null);
  const onKeyRef = useRef<(event: KeyboardEvent) => void>(() => {});
  onKeyRef.current = (event: KeyboardEvent) => {
    // A page that used the key for itself (the tree's 1/2/3 on an attribute node) has marked it handled.
    if (event.defaultPrevented) return;
    const action = shortcutAction(event, isTyping(event.target));
    if (!action) return;
    if (action.type === 'palette') { event.preventDefault(); setPaletteOpen(open => !open); return; }
    if (dialogOpen) return;
    if (action.type === 'help') setHelpOpen(true);
    else if (action.type === 'rail') toggleRail();
    else if (action.type === 'close') setInspect(null);
    else if (action.type === 'undo') { event.preventDefault(); if (session.canUndo) session.undoEdit(); }
    else if (action.type === 'redo') { event.preventDefault(); if (session.canRedo) session.redoEdit(); }
    else navigate(action.route);
  };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => onKeyRef.current(event);
    addEventListener('keydown', onKey); return () => removeEventListener('keydown', onKey);
  }, []);
  const retained = (page: Route) => route === page || !stageChanged && visited.scope === stageKey && visited.pages.includes(page);
  if (session.bootError) return <Recovery lang={lang} error={session.bootError} />;
  if (session.bootMessage || !session.character) return <div className="shell-boot" role="status" aria-busy="true"><BrandMark className="shell-brand-mark" detailed /><h1>PoBR</h1><p>{session.bootMessage ? bootMessageLabel(lang, session.bootMessage) : t(lang, 'boot.initializing')}</p><Skeleton className="h-2 w-56" /></div>;
  const tabLabel = (page: Route) => page === 'overview' || page === 'build' ? pageNames(lang)[page] : t(lang, `tab.${page}`);
  const go = (page: Route) => (event: MouseEvent<HTMLElement>) => {
    if (event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault(); navigate(page);
  };
  const link = (page: Route, withIcon = false) => { const Icon = icons[page];
    return <ButtonPrimitive key={page} className="shell-tab" render={<a href={routePath(page)} aria-current={page === route ? 'page' : undefined} />} onClick={go(page)}>{withIcon && <Icon />}<span>{tabLabel(page)}</span></ButtonPrimitive>; };
  const tabs = (withIcons = false) => <nav className="shell-tabs" aria-label={t(lang, 'a11y.mainNavigation')}>
    {NAV_GROUPS.map((group, index) => <Fragment key={index}>{index > 0 && <span className="shell-tab-divider" aria-hidden="true" />}{group.map(page => link(page, withIcons))}</Fragment>)}
    {withIcons && <><span className="shell-tab-divider" aria-hidden="true" />{link('build', true)}</>}
  </nav>;
  const brand = <a className="shell-brand" href={routePath('overview')} onClick={go('overview')}><BrandMark className="shell-brand-mark" /><strong>PoBR</strong><span className="shell-brand-version" title={`v${__POBR_APP_VERSION__} · ${session.dataVersion}`}>v{__POBR_APP_VERSION__}</span></a>;
  const inspector = inspect && <PageErrorBoundary key={inspect} lang={lang} exportWorkspace={session.exportWorkspace}><Suspense fallback={<div className="insp" role="status"><Skeleton className="h-6 w-1/2" /><Skeleton className="mt-4 h-40 w-full" /></div>}>
    <Inspector session={session} view={view} lang={lang} id={inspect} onClose={() => setInspect(null)} onNavigate={() => { skipInspectorRestore.current = !docked; setInspect(null); }} onOpenCalcs={focusStat} pinned={pinned.includes(inspect)} onTogglePin={() => togglePin(inspect)} /></Suspense></PageErrorBoundary>;
  const panelLoading = <div role="status" className="shell-panel-loading"><Skeleton className="h-12 w-2/3" /><Skeleton className="h-64 w-full" /><p>{t(lang, 'ui.loadingPanel')}</p></div>;
  const saveFailed = session.storageFailed || session.libraryStorageFailed;
  const saveState = session.workspaceRecovery ? t(lang, 'shell.savingPaused') : saveFailed ? tt('shell.saveFailed') : session.busy ? tt('shell.calculating') : t(lang, 'shell.saved');
  const rail = <ResultsRail route={route} session={session} view={view} lang={lang} onStatClick={inspectStat} onNavigate={navigate} onOpenImport={openImport} pinned={pinned} onTogglePin={togglePin} />;
  const importNotice = route === 'overview' && reviewStage && reviewStage.scope === stageKey && <ImportReviewNotice route={route} lang={lang}
    summary={reviewStage.summary ?? { character: session.character, classNames: session.classNames, calc: null, failed: !!session.calcError, importSource: session.importSource, importWarnings: session.build?.import_warnings }}
    empty={!session.hasBuildContent && session.socketGroups.length === 0}
    modifierCount={view.calc?.unsupported_modifiers.length ?? 0}
    onDismiss={() => setReviewStage(null)} onReview={() => { setReviewStage(null); navigate('config'); }}
    onOpenItems={() => { setReviewStage(null); navigate('items'); }}
    onReviewNotes={() => { setReviewStage(null); setNotesFocusRequest(Date.now()); navigate('build'); }} />;
  return <AppDialogsProvider scope={stageKey}><PreviewProvider session={session} view={view} route={route}><NavigateContext value={navigate}><div className="shell-root" ref={setShellEl}>
    <a href="#shell-main" className="shell-skip-link">{t(lang, 'a11y.skipToContent')}</a>
    <header className="shell-topbar">
      <TopbarAction hint={t(lang, 'a11y.openMenu')} className="shell-menu-button" size="icon" variant="ghost" aria-label={t(lang, 'a11y.openMenu')} onClick={() => setMenuOpen(true)}><Menu /></TopbarAction>
      {brand}
      <div className="shell-crumb">
        <AppSelectControl aria-label={messages(lang, 'workspace').currentBuild} value={activeBuild?.id ?? ''} onChange={e => session.selectStage(e.target.value)}>{session.workspace?.builds.map((build, index) => <option key={build.id} value={build.id}>{buildDisplayName(build, index, lang)}</option>)}</AppSelectControl>
        <span className="shell-crumb-sep" aria-hidden="true">/</span>
        <AppSelectControl aria-label={tt('shell.currentStage')} value={activeBuild?.activeStage ?? ''} onChange={e => { if (activeBuild) session.selectStage(activeBuild.id, e.target.value); }}>{activeBuild?.stages.map((stage, index) => <option key={stage.id} value={stage.id}>{stageDisplayName(stage, index, lang)}</option>)}</AppSelectControl>
      </div>
      {tabs()}
      <div className="shell-topbar-actions">
        <TopbarAction hint={t(lang, 'shell.searchHint').replace('{key}', shortcutKey)} variant="ghost" size="sm" className="shell-palette-button" onClick={() => setPaletteOpen(true)}><Search /><span className="sr-only">{tt('palette.title')} </span><kbd>{IS_APPLE_PLATFORM ? '⌘K' : 'Ctrl K'}</kbd></TopbarAction>
        <TopbarAction hint={tt('tab.build')} variant="ghost" size="sm" className="shell-builds-button" aria-current={route === 'build' ? 'page' : undefined} onClick={() => navigate('build')}><Library /><span className="shell-quiet-label">{tt('tab.build')}</span></TopbarAction>
        <TopbarAction hint={t(lang, 'compare.saveBaseline')} aria-label={t(lang, 'compare.saveBaseline')} className="shell-baseline-button" variant="ghost" size="sm" disabled={session.busy} onClick={session.saveComparisonBaseline}><BookmarkPlus data-icon="inline-start" /><span className="shell-quiet-label">{t(lang, 'compare.saveBaseline')}</span></TopbarAction>
        <span className="shell-action-divider shell-action-divider-history" aria-hidden="true" />
        <TopbarHint hint={saveState}><span tabIndex={0} className={`shell-save-state${saveFailed ? ' is-error' : ''}`} role="status" data-busy={session.busy || undefined}>{session.busy ? <LoaderCircle className="animate-spin" /> : <Check />}<span className="shell-quiet-label">{saveState}</span></span></TopbarHint>
        <TopbarAction hint={`${t(lang, 'shell.undoHint').replace('{key}', shortcutKey)} · ${session.busy ? t(lang, 'shell.waitForCalculation') : !session.canUndo ? t(lang, 'shell.noUndo') : ''}`.replace(/ · $/, '')} className="shell-history-button" variant="ghost" size="icon" aria-label={tt('shell.undo')} disabled={!session.canUndo || session.busy} onClick={session.undoEdit}><Undo2 /></TopbarAction>
        <TopbarAction hint={`${t(lang, 'shell.redoHint').replace('{key}', shortcutKey)} · ${session.busy ? t(lang, 'shell.waitForCalculation') : !session.canRedo ? t(lang, 'shell.noRedo') : ''}`.replace(/ · $/, '')} className="shell-history-button" variant="ghost" size="icon" aria-label={tt('shell.redo')} disabled={!session.canRedo || session.busy} onClick={session.redoEdit}><Redo2 /></TopbarAction>
        <span className="shell-action-divider shell-action-divider-chrome" aria-hidden="true" />
        <TopbarAction hint={t(lang, 'shell.railHint')} className="shell-rail-toggle" variant="ghost" size="icon" aria-pressed={railHidden} aria-label={tt('shell.resultsPanel')} onClick={toggleRail}>{railHidden ? <PanelLeftOpen /> : <PanelLeftClose />}</TopbarAction>
        <TopbarAction hint={tt('shell.characterStats')} className="shell-stats-button" variant="ghost" size="icon" aria-label={tt('shell.characterStats')} onClick={() => setStatsOpen(true)}><PanelRightOpen /></TopbarAction>
        <TopbarHint hint={tt('shell.sourceLink')}><Button className="shell-source-button" variant="ghost" size="icon" render={<a href="https://github.com/ackness/pobr" target="_blank" rel="noopener noreferrer" aria-label={tt('shell.sourceLink')} title="GitHub" />}><GitHubMark /></Button></TopbarHint>
        <TopbarAction hint={t(lang, 'common.settings')} className="shell-settings-button" variant="ghost" size="icon" aria-label={t(lang, 'common.settings')} onClick={() => setSettingsOpen(true)}><Settings2 /></TopbarAction>
      </div>
      <div className="shell-progress" data-active={session.busy || jobs > 0 || undefined} aria-hidden="true" />
    </header>
    <div className="shell-body" data-rail={railHidden || undefined} data-inspector={docked && inspect ? '' : undefined}>
      <div className="shell-rail">{rail}</div>
      <main id="shell-main" tabIndex={-1} className={`shell-main shell-page-${route}`} data-display-mode={pageDisplayMode(preferences, route)} ref={main} key={stageKey}>
        <DataVersionNotice savedVersion={activeBuild?.stages.find(stage => stage.id === activeBuild.activeStage)?.saved.data_version} currentVersion={session.dataVersion} lang={lang} />
        {session.storageFailed && <div className="shell-alert" role="alert"><p>{t(lang, 'shell.storageUnavailable')}</p><BackupDownload lang={lang} exportWorkspace={session.exportWorkspace} /></div>}
        {session.libraryStorageFailed && <div className="shell-alert" role="alert">
          <p>{tt('shell.libraryStorageFailed')}</p>
          <Button onClick={session.retryLibrarySave}>{tt('common.retry')}</Button>
        </div>}
        {session.unsupportedTreeBackup && <div className="shell-alert" role="alert">
          <p>{tt('shell.unsupportedTreeBackup')}</p>
          {session.unsupportedTreeBackup !== session.workspaceRecovery && <Button onClick={() => download(session.unsupportedTreeBackup!, 'pobr-original-workspace.json')}>{tt('shell.downloadOriginalBackup')}</Button>}
        </div>}
        {session.workspaceRecovery && <div className="shell-alert" role="alert">
          <p>{t(lang, 'shell.workspaceRecovery')}</p>
          <Button onClick={() => download(session.workspaceRecovery!, 'pobr-original-workspace.json')}>{t(lang, 'shell.downloadOriginalBackup')}</Button>
          <BackupDownload lang={lang} exportWorkspace={session.exportWorkspace} />
        </div>}
        {preferencesFailed && <p className="shell-alert" role="alert">{tt('shell.preferencesFailed')}</p>}
        {session.syncNotice && <div className="shell-notice" role="status" data-sync={session.syncNotice.kind}><p>{syncMessage(session.syncNotice.kind, tt)}</p><Button variant="ghost" onClick={session.dismissSyncNotice}>{tt('shell.dismiss')}</Button></div>}
        {Object.keys(session.editorDrafts).length > 0 && <div className="shell-notice" role="status"><p>{t(lang, 'editor.draftHint')}</p><Button variant="outline" onClick={() => navigate('items')}>{t(lang, 'editor.reviewItems')}</Button><Button variant="outline" onClick={() => navigate('tree')}>{t(lang, 'editor.reviewJewels')}</Button></div>}
        {session.calcError && <div className="shell-alert" role="alert"><strong>{tt('shell.calculationUnavailable')}</strong><p>{session.calcError}</p></div>}
        {session.operationError && <div className="shell-alert" role="alert">{buildImportErrorMessage(session.operationError, lang)}</div>}
        <UiProvider lang={lang} displayMode={pageDisplayMode(preferences, route)}><div className="shell-page-content" data-page={route}>
          {(route === 'overview' || (route === 'items' && equipmentVisit)) && <Activity mode={route === 'overview' ? 'visible' : 'hidden'}>
            <PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><Overview session={session} view={view} lang={lang} navigate={navigate} focusStat={inspectStat}
              importNotice={importNotice} onImport={openImport} onShare={openShare} onPlanTree={openPlanner} onPlanSupports={openSupportPlanner} onOpenEquipment={openEquipment}
              onSpirit={() => { setSpiritFocus(Date.now()); navigate('skills'); }} /></PageErrorBoundary></Activity>}
          {route === 'build' && <PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><BuildPage session={session} lang={lang} claimImportFocus={claimImportFocus} notesFocusRequest={notesFocusRequest} shareFocusRequest={shareFocusRequest} onImported={onImported} /></PageErrorBoundary>}
          {route === 'items' && <PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><ItemsPanel session={session} lang={lang} initialSlot={initialEquipmentSlot} onUpgrade={slot => { setUpgradeFocus({ slot, nonce: Date.now() }); navigate('trade'); }} /></PageErrorBoundary>}
          {route === 'config' && <PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><ConfigPanel session={session} lang={lang} settledCalc={view.calc} /></PageErrorBoundary>}
          {/* Separate Suspense and error boundaries keep retained planners mounted when another page loads or fails. */}
            {route === 'calcs' && <PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><Suspense fallback={panelLoading}><CalcsPanel session={session} lang={lang} settledCalc={view.calc} focus={stageChanged ? null : calcsFocus} onFocusConsumed={() => setCalcsFocus(null)} /></Suspense></PageErrorBoundary>}
            {route === 'compare' && <PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><Suspense fallback={panelLoading}><ComparePanel key={`${session.comparisonRevision}:${session.workspace?.activeBuild}:${session.workspace?.builds.find(build => build.id === session.workspace?.activeBuild)?.activeStage}`} session={session} lang={lang} onShare={openShare} /></Suspense></PageErrorBoundary>}
            {retained('tree') && <div hidden={route !== 'tree'}><PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><PanelActivity active={route === 'tree'}><Suspense fallback={panelLoading}><TreePanel session={session} lang={lang} active={route === 'tree'} settledCalc={view.calc} focusPlanner={stageChanged ? undefined : treeFocus} onJewelSearch={socket => { setUpgradeFocus({ slot: `Jewel@${socket}`, nonce: Date.now(), jewelType: 'radius' }); navigate('trade'); }} /></Suspense></PanelActivity></PageErrorBoundary></div>}
            {retained('skills') && <div hidden={route !== 'skills'}><PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><PanelActivity active={route === 'skills'}><SkillsPanel session={session} lang={lang} active={route === 'skills'} onFullDps={() => focusStat('full-dps')} focusOptimizer={stageChanged ? undefined : skillFocus} focusSpirit={stageChanged ? undefined : spiritFocus} /></PanelActivity></PageErrorBoundary></div>}
            {retained('trade') && <div hidden={route !== 'trade'}><PageErrorBoundary lang={lang} exportWorkspace={session.exportWorkspace}><PanelActivity active={route === 'trade'}><Suspense fallback={panelLoading}><TradePanel session={session} lang={lang} active={route === 'trade'} focus={stageChanged ? undefined : upgradeFocus} onSkills={openSupportPlanner} onTree={node => { if (node === undefined) openPlanner(); else { setTreeFocus({ nonce: Date.now(), node }); navigate('tree'); } }} /></Suspense></PanelActivity></PageErrorBoundary></div>}
        </div></UiProvider>
      </main>
      <ChangeBar lang={lang} />
      {docked && inspector && <aside className="shell-inspector" aria-label={tt('inspector.title')}>{inspector}</aside>}
    </div>
    <Sheet open={!docked && inspect !== null} onOpenChange={open => { if (!open) setInspect(null); }} onOpenChangeComplete={open => { if (!open) skipInspectorRestore.current = false; }}><SheetContent className="shell-inspector-sheet" showCloseButton={false} finalFocus={skipInspectorRestore.current ? 'none' : undefined}><SheetHeader className="sr-only"><SheetTitle>{tt('inspector.title')}</SheetTitle><SheetDescription>{tt('inspector.description')}</SheetDescription></SheetHeader>{inspector}</SheetContent></Sheet>
    <CommandPalette open={paletteOpen} onOpenChange={setPaletteOpen} session={session} view={view} lang={lang} pageLabel={tabLabel} onNavigate={navigate} onOpenImport={openImport} onInspect={inspectStat} onSettings={() => setSettingsOpen(true)}
      onToggleTheme={() => onPreferences({ ...preferences, theme: document.documentElement.classList.contains('dark') ? 'light' : 'dark' })} themeLabel={document.documentElement.classList.contains('dark') ? tt('shell.lightTheme') : tt('shell.darkTheme')} />
    <ShortcutsDialog open={helpOpen} onOpenChange={setHelpOpen} lang={lang} pageLabel={tabLabel} />
    <GlobalPaste session={session} lang={lang} onImported={onImported} />
    <Sheet open={menuOpen} onOpenChange={setMenuOpen}><SheetContent side="left" className="shell-mobile-navigation"><SheetHeader className="sr-only"><SheetTitle>{t(lang, 'a11y.mainNavigation')}</SheetTitle><SheetDescription>{tt('shell.mobileNavigationHint')}</SheetDescription></SheetHeader>
      {brand}{tabs(true)}
      <div className="shell-nav-footer"><Button variant="ghost" onClick={() => { setMenuOpen(false); setSettingsOpen(true); }}><Settings2 />{tt('settings.title')}</Button></div>
    </SheetContent></Sheet>
    <Sheet open={statsOpen} onOpenChange={setStatsOpen}><SheetContent className="shell-stat-sheet"><SheetHeader><SheetTitle>{tt('shell.characterStats')}</SheetTitle><SheetDescription>{tt('shell.characterStatsHint')}</SheetDescription></SheetHeader>{rail}</SheetContent></Sheet>
    <Settings open={settingsOpen} onOpenChange={setSettingsOpen} preferences={preferences} onChange={onPreferences} version={calculationVersion(lang, view.calc?.provenance?.data_version ?? session.dataVersion, view.calc?.provenance?.engine_version, session.calcMs)} />
  </div></NavigateContext></PreviewProvider></AppDialogsProvider>;
}
