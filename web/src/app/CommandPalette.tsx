import { searchMatcher } from '../lib/searchMatch';
import { useChineseScriptVersion } from '../hooks/useChineseScriptVersion';
import { useMemo, useRef, useState } from 'react';
import { CornerDownLeft } from 'lucide-react';
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandGroupLabel,
  CommandInput,
  CommandItem,
  CommandList,
  type CommandData,
} from '../components/ui/command';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '../components/ui/dialog';
import type { BuildSession } from '../hooks/useBuildSession';
import { useSkillCatalog } from '../hooks/useSkillName';
import { bindT, type Lang } from '../lib/i18n';
import { activeSkillEffects } from '../lib/skillSelection';
import { skillDisplayName } from '../lib/skillNames';
import { paletteStats } from './paletteStats';
import type { SettledCalc } from './motion/useSettledCalc';
import type { Route } from './routes';
import { matchingTiers } from './paletteTiers';
import { pageNames } from './text';
import { SHORTCUT_ROUTES } from './shortcuts';

export interface PaletteProps {
  open: boolean; onOpenChange: (open: boolean) => void; session: BuildSession; view: SettledCalc; lang: Lang;
  pageLabel: (route: Route) => string; onNavigate: (route: Route) => void; onInspect: (id: string) => void;
  onOpenImport: () => void; onSettings: () => void; onToggleTheme: () => void; themeLabel: string;
}

interface PaletteEntry { key: string; label: string; hint?: string; action: () => void }
interface PaletteGroup { id: string; heading: string; items: PaletteEntry[] }

/** ⌘K: jump to a page, open the calculation behind any stat, switch the main skill or the enemy, or run an action. */
export function CommandPalette({ open, onOpenChange, session, view, lang, pageLabel, onNavigate, onInspect, onOpenImport, onSettings, onToggleTheme, themeLabel }: PaletteProps) {
  const tt = bindT(lang);
  const catalog = useSkillCatalog();
  const scriptVersion = useChineseScriptVersion();
  const [query, setQuery] = useState('');
  const [prevOpen, setPrevOpen] = useState(open);
  const skipFinalFocus = useRef(false);
  if (open !== prevOpen) {
    setPrevOpen(open);
    if (open) {
      skipFinalFocus.current = false;
      setQuery('');
    }
  }
  const q = query.trim().toLowerCase();
  const match = searchMatcher(q);
  const run = (action: () => void) => () => { skipFinalFocus.current = true; onOpenChange(false); action(); };

  const stats = useMemo(() => { void scriptVersion; return paletteStats(view.calc, q, lang); }, [q, view.calc, lang, scriptVersion]);

  const seenSkills = new Set<string>();
  const skills = session.socketGroups.map((group, index) => {
    const effect = activeSkillEffects(group, catalog)[(group.main_active_skill ?? 1) - 1];
    const identity = effect?.skillId ?? JSON.stringify(group.gems);
    return { identity, index, enabled: group.enabled, label: `${index + 1}. ${effect ? skillDisplayName(effect.skillId, lang, catalog) : '—'}` };
  }).sort((a, b) => Number(b.enabled) - Number(a.enabled)).filter(skill => { if (seenSkills.has(skill.identity)) return false; seenSkills.add(skill.identity); return match(skill.label, skill.identity, skillDisplayName(skill.identity, 'en-US', catalog), skillDisplayName(skill.identity, 'zh-CN', catalog)); });
  const pages = [...SHORTCUT_ROUTES, 'build' as Route].map((route, index) => ({ route, label: pageLabel(route), key: index < SHORTCUT_ROUTES.length ? String(index + 1) : '' })).filter(page => match(page.label, page.route, page.route === 'overview' || page.route === 'build' ? pageNames('zh-CN')[page.route] : bindT('zh-CN')(`tab.${page.route}`)));
  const tiers = matchingTiers(query, lang);
  const actions = [
    { id: 'undo', label: tt('palette.undo'), run: () => { if (session.canUndo) session.undoEdit(); } },
    { id: 'redo', label: tt('shell.redo'), run: () => { if (session.canRedo) session.redoEdit(); } },
    { id: 'import', label: tt('palette.importAction'), run: onOpenImport },
    { id: 'theme', label: themeLabel, run: onToggleTheme },
    { id: 'settings', label: tt('settings.title'), run: onSettings },
  ].filter(action => match(action.label));

  const groups: PaletteGroup[] = [
    { id: 'pages', heading: tt('palette.pages'), items: pages.map(page => ({ key: `page:${page.route}`, label: page.label, hint: page.key || undefined, action: () => onNavigate(page.route) })) },
    { id: 'values', heading: tt('palette.values'), items: stats.map(stat => ({ key: `stat:${stat.id}`, label: stat.label, hint: stat.value, action: () => onInspect(stat.id) })) },
    { id: 'skills', heading: tt('sidebar.mainSkill'), items: skills.map(skill => ({ key: `skill:${skill.index}`, label: skill.label, action: () => session.updateParams({ main_socket_group: skill.index }) })) },
    { id: 'tiers', heading: tt('compare.enemy'), items: tiers.map(entry => ({ key: `tier:${entry.tier}`, label: entry.label, action: () => session.updateParams({ enemy_tier: entry.tier }) })) },
    { id: 'actions', heading: tt('palette.actions'), items: actions.map(action => ({ key: `action:${action.id}`, label: action.label, action: action.run })) },
  ].filter(group => group.items.length > 0);

  const entryByKey = new Map(groups.flatMap(group => group.items).map(entry => [entry.key, entry]));
  const commandItems: CommandData = groups.map(group => ({
    type: 'group',
    label: group.heading,
    items: group.items.map(entry => ({ value: entry.key, label: entry.label })),
  }));

  return <Dialog open={open} onOpenChange={onOpenChange} onOpenChangeComplete={next => { if (!next) skipFinalFocus.current = false; }}>
    <DialogContent showCloseButton={false} className="shell-palette" aria-describedby="shell-palette-hint" finalFocus={skipFinalFocus.current ? 'none' : undefined}>
      <DialogTitle className="sr-only">{tt('palette.title')}</DialogTitle>
      <DialogDescription id="shell-palette-hint" className="sr-only">{tt('palette.description')}</DialogDescription>
      <Command
        className="palette-root"
        items={commandItems}
        filter={false}
        autoHighlight
        loop
        query={query}
        onQueryChange={(next, details) => {
          if (details.reason === 'escape-key') {
            details.cancel();
            onOpenChange(false);
            return;
          }
          setQuery(next);
        }}
        onAction={value => {
          const entry = entryByKey.get(value);
          if (entry) run(entry.action)();
        }}
      >
        <CommandInput
          className="palette-input"
          aria-label={tt('palette.title')}
          autoFocus
          placeholder={tt('palette.placeholder')}
        />
        <CommandEmpty className="palette-empty">{tt('palette.empty')}</CommandEmpty>
        <CommandList className="palette-list" aria-label={tt('palette.title')}>
          {groups.map(group => (
            <CommandGroup key={group.id}>
              <CommandGroupLabel className="palette-group-heading">{group.heading}</CommandGroupLabel>
              {group.items.map(entry => (
                <CommandItem
                  key={entry.key}
                  value={entry.key}
                  label={entry.label}
                  data-command={entry.key}
                  className="palette-item"
                >
                  <span>{entry.label}</span>
                  {entry.hint ? <kbd>{entry.hint}</kbd> : null}
                </CommandItem>
              ))}
            </CommandGroup>
          ))}
        </CommandList>
        <footer className="palette-foot"><span><kbd>↑</kbd><kbd>↓</kbd>{tt('palette.move')}</span><span><kbd><CornerDownLeft /></kbd>{tt('palette.select')}</span><span><kbd>Esc</kbd>{tt('common.close')}</span></footer>
      </Command>
    </DialogContent>
  </Dialog>;
}

/** `?`: every shortcut on one screen. */
export function ShortcutsDialog({ open, onOpenChange, lang, pageLabel }: { open: boolean; onOpenChange: (open: boolean) => void; lang: Lang; pageLabel: (route: Route) => string }) {
  const tt = bindT(lang);
  const rows: [string, string][] = [
    ['⌘ K / Ctrl K', tt('palette.searchShortcut')],
    ...SHORTCUT_ROUTES.map((route, index): [string, string] => [String(index + 1), pageLabel(route)]),
    ['[', tt('palette.railShortcut')],
    ['Esc', tt('palette.inspectorShortcut')],
    ['?', tt('palette.helpShortcut')],
  ];
  return <Dialog open={open} onOpenChange={onOpenChange}>
    <DialogContent className="shell-shortcuts">
      <DialogTitle>{tt('palette.shortcutsTitle')}</DialogTitle>
      <DialogDescription className="sr-only">{tt('palette.shortcutsHint')}</DialogDescription>
      <dl>{rows.map(([keys, label]) => <div key={keys + label}><dt><kbd>{keys}</kbd></dt><dd>{label}</dd></div>)}</dl>
    </DialogContent>
  </Dialog>;
}
