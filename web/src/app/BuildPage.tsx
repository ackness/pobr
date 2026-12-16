import { useEffect, useRef, useState } from 'react';
import { Check, FileUp, MoreHorizontal, Plus, Trash2 } from 'lucide-react';
import { buildFileKind, buildImportErrorMessage, formatBuildImportError, MAX_IMPORT_FILE_BYTES, plannerExportWarning } from '../api/import';
import { formatApiError } from '../api/error';
import type { BuildPlannerExport } from '../api/types';
import { Button } from '../components/ui/button';
import { Toggle, ToggleGroup } from '../components/ui/toggle';
import { AppInput, AppSelectControl, AppTextarea } from '../components/shared/controls';
import { useAppDialogs } from '../components/shared/AppDialogs';
import { CopyButton } from '../components/shared/CopyButton';
import { useSessionAction } from '../components/shared/useSessionAction';
import type { BuildSession } from '../hooks/useBuildSession';
import { classDisplayName } from '../lib/nativeDisplayNames';
import { bindT, type Lang } from '../lib/i18n';
import { hasPobColorCodes, parsePobColorText } from '../lib/pobColors';
import { extractLocalizedImportNotes, formatImportWarnings } from '../lib/importNotes';
import { buildDisplayName, stageDisplayName } from '../lib/workspaceNames';
import { workspaceText } from '../lib/workspaceText';
import { classChangeMessage } from './classChange';
import { BuildStagePreview } from './BuildStagePreview';
import { download } from './BackupDownload';
import { DropdownMenu, DropdownMenuTrigger, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem } from '../components/ui/dropdown-menu';

type Destination = 'newBuild' | 'currentStage';
type Naming = 'newBuild' | 'copyStage' | 'renameBuild' | 'renameStage' | 'copyBuild';

const IMPORT_FORMATS_URL = 'https://github.com/ackness/pobr/blob/master/docs/import-formats.md';

export function BuildPage({ session, lang, onImported, claimImportFocus, notesFocusRequest, shareFocusRequest }: {
  session: BuildSession; lang: Lang; onImported: () => void; claimImportFocus: () => boolean;
  notesFocusRequest?: number; shareFocusRequest?: number;
}) {
  const tt = bindT(lang);
  const text = workspaceText(lang);
  const dialogs = useAppDialogs(lang);
  const captureAction = useSessionAction(session);
  const workspace = session.workspace;
  const build = workspace?.builds.find(entry => entry.id === workspace.activeBuild);
  const stage = build?.stages.find(entry => entry.id === build.activeStage);
  const hasPobSource = !!stage?.saved.state.pobCode;
  const hasImportedLoadouts = hasPobSource && session.loadouts.length > 0;
  const currentBuildName = buildDisplayName(build, workspace?.builds.indexOf(build!) ?? 0, lang);
  const currentStageName = stageDisplayName(stage, build?.stages.indexOf(stage!) ?? 0, lang);
  const character = session.character!;
  const classes = session.treeMeta?.classes ?? [];
  const ascendancies = classes.find(entry => entry.name === character.class_name)?.ascendancies ?? [];
  const className = (raw: string, kind?: 'classes' | 'ascendancies') => classDisplayName(session.classNames, raw, lang, kind);

  // Import
  const [destination, setDestination] = useState<Destination>('newBuild');
  const [code, setCode] = useState('');
  const codeRef = useRef<HTMLTextAreaElement>(null);
  const importRef = useRef<HTMLDetailsElement>(null);
  // Keep the entry layout stable while the user edits the starter stage.
  const [startsEmpty] = useState(session.isStarterWorkspace);
  const didEnter = useRef(false);
  const notesHeadingRef = useRef<HTMLHeadingElement>(null);
  const exportRef = useRef<HTMLDetailsElement>(null);
  const shareHeadingRef = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    const requested = claimImportFocus();
    const firstEntry = !didEnter.current;
    didEnter.current = true;
    if (notesFocusRequest || shareFocusRequest || !(requested || firstEntry && startsEmpty)) return;
    if (importRef.current) importRef.current.open = true;
    codeRef.current?.focus();
  }, [claimImportFocus, notesFocusRequest, shareFocusRequest, startsEmpty]);
  useEffect(() => {
    if (!notesFocusRequest && !shareFocusRequest) return;
    const frame = requestAnimationFrame(() => {
      if (shareFocusRequest && exportRef.current) {
        exportRef.current.open = true;
        shareHeadingRef.current?.focus();
      } else notesHeadingRef.current?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [notesFocusRequest, shareFocusRequest]);
  const [importing, setImporting] = useState(false);
  const [failure, setFailure] = useState<{ message: string; kind: 'code' | 'file' } | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const fileButtonRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (importing || !failure || !importRef.current) return;
    importRef.current.open = true;
    (failure.kind === 'code' ? codeRef : fileButtonRef).current?.focus();
  }, [importing, failure]);
  const confirmReplacement = async () => destination !== 'currentStage' || await dialogs.confirm(text.replaceConfirm);
  const doImport = async () => {
    if (!code.trim() || importing || session.busy) return;
    const current = captureAction();
    setImporting(true); setFailure(null);
    try {
      if (!await confirmReplacement() || !current()) return;
      if (await session.importCode(code.trim(), { destination, onError: message => setFailure({ message, kind: 'code' }) })) onImported();
    } finally { setImporting(false); }
  };
  const importFile = async (file: File) => {
    const current = captureAction();
    setFailure(null); setImporting(true);
    try {
      if (file.size > MAX_IMPORT_FILE_BYTES) {
        setFailure({ message: 'build.fileTooLarge', kind: 'file' });
        return;
      }
      const content = await file.text();
      if (!current()) return;
      const kind = buildFileKind(content);
      if (kind === 'workspace' && !await dialogs.confirm(text.backupConfirm)) return;
      const isSharedBuild = kind === 'session' && JSON.parse(content).format === 'pobr-build';
      if (kind !== 'workspace' && !isSharedBuild && !await confirmReplacement()) return;
      if (!current()) return;
      if (kind === 'external') {
        if (await session.importCode(content.trim(), { destination, name: file.name.replace(/\.[^.]+$/, ''),
          onError: message => setFailure({ message, kind: 'file' }) })) onImported();
      } else { await session.importSession(content, destination); onImported(); }
    } catch (error) { setFailure({ message: formatBuildImportError(error), kind: 'file' }); }
    finally { setImporting(false); }
  };
  const importError = failure && buildImportErrorMessage(failure.message, lang);
  const technicalError = failure && importError === failure.message;
  const importErrorText = failure?.kind === 'code' && buildFileKind(code) !== 'external' ? tt('build.importRecoveryFile')
    : technicalError ? tt(failure.kind === 'code' ? 'build.invalidCode' : 'build.invalidFile') : importError;

  // Naming a build or stage
  const [naming, setNaming] = useState<Naming | null>(null);
  const [name, setName] = useState('');
  const [targetBuildId, setTargetBuildId] = useState<string | undefined>();
  const nameInputRef = useRef<HTMLInputElement>(null);
  const menuTriggers = useRef(new Map<string, HTMLButtonElement>());
  const beginNaming = (kind: Naming, buildId?: string) => {
    const target = workspace?.builds.find(entry => entry.id === buildId);
    setTargetBuildId(buildId); setNaming(kind);
    setName(kind === 'copyBuild' ? tt('build.copyName').replace('{name}', buildDisplayName(target, workspace?.builds.indexOf(target!) ?? 0, lang)) : kind === 'renameBuild' ? target?.name ?? '' : kind === 'renameStage' ? stage?.name ?? '' : '');
  };
  const submitName = (event: React.FormEvent) => {
    event.preventDefault();
    if (!naming || !name.trim() || session.busy) return;
    if (naming === 'newBuild') session.createLocalBuild(name);
    else if (naming === 'copyStage') session.duplicateStage(name);
    else if (naming === 'copyBuild' && targetBuildId) session.duplicateBuild(targetBuildId, name);
    else session.renameWorkspace(naming === 'renameBuild' ? 'build' : 'stage', name, targetBuildId);
    setNaming(null);
  };
  const nameForm = (kinds: Naming[]) => naming && kinds.includes(naming) && <form className="bd-name-form" onSubmit={submitName}>
    <label>{naming === 'copyBuild' ? tt('build.copyBuild') : text[naming]}<AppInput ref={nameInputRef} autoFocus aria-label={text.name} value={name} maxLength={100} onChange={event => setName(event.target.value)}
      placeholder={naming === 'copyStage' ? `${text.start} / ${text.progress} / ${text.endgame}` : undefined} /></label>
    <Button type="submit" disabled={!name.trim() || session.busy}>{text.save}</Button>
    <Button type="button" variant="ghost" onClick={() => setNaming(null)}>{text.cancel}</Button>
  </form>;

  // Deleting a build or a stage: only while another one remains to open, and only after asking
  // (it is gone from this browser for good).
  // The button that was pressed goes away with what it deleted (and may be the last of its kind), so
  // focus moves to the heading of its section instead of falling to the page.
  const afterRemoving = (heading: string) => requestAnimationFrame(() => document.getElementById(heading)?.focus());
  const removeBuild = async (buildId: string) => {
    const target = workspace?.builds.find(entry => entry.id === buildId);
    if (!target || (workspace?.builds.length ?? 0) < 2 || session.busy || importing) return;
    const valid = captureAction();
    const message = text.deleteBuildConfirm
      .replace('{name}', buildDisplayName(target, workspace?.builds.indexOf(target) ?? 0, lang)).replace('{count}', String(target.stages.length));
    if (!await dialogs.confirm(message, undefined, menuTriggers.current.get(buildId)) || !valid()) return;
    session.removeBuild(buildId);
    afterRemoving('bd-library-title');
  };
  const removeStage = async () => {
    if (!build || !stage || build.stages.length < 2 || session.busy || importing) return;
    const valid = captureAction();
    if (!await dialogs.confirm(text.deleteStageConfirm.replace('{name}', currentStageName)) || !valid()) return;
    session.removeStage();
    afterRemoving('bd-stage-title');
  };

  // Loadouts that came with an imported PoB code
  const confirmLoadout = async () => !session.isDirty || await dialogs.confirm(tt('loadout.confirmDiscard'));
  const manageLoadout = async (op: 'duplicate' | 'rename' | 'remove') => {
    const valid = captureAction();
    if (!await confirmLoadout() || !valid()) return;
    if (op === 'remove') { if (await dialogs.confirm(tt('loadout.confirmRemove')) && valid()) void session.manageLoadout(op); return; }
    const current = session.loadouts[session.activeLoadout ?? 0]?.name ?? '';
    const next = await dialogs.prompt(tt('loadout.namePrompt'), op === 'rename' ? current : '');
    if (next?.trim() && valid()) void session.manageLoadout(op, next.trim());
  };

  // Export
  const [generating, setGenerating] = useState(false);
  const [shareError, setShareError] = useState<string | null>(null);
  const [share, setShare] = useState<{ code: string; source: BuildSession['exportCode'] } | null>(null);
  const shareCode = share?.source === session.exportCode ? share.code : null;
  const [planner, setPlanner] = useState<{ value: BuildPlannerExport; source: BuildSession['exportBuildFiles'] } | null>(null);
  const plannerFiles = planner?.source === session.exportBuildFiles ? planner.value : null;
  const generateCode = async () => {
    setShareError(null); setGenerating(true);
    try { setShare({ code: await session.exportCode(), source: session.exportCode }); } catch (error) { setShareError(formatApiError(error)); } finally { setGenerating(false); }
  };
  const exportPlanner = async (all: boolean) => {
    setGenerating(true); setShareError(null); setPlanner(null);
    try {
      const result = await session.exportBuildFiles(currentBuildName, all);
      setPlanner({ value: result, source: session.exportBuildFiles });
      if (!all && result.files.length === 1) download(result.files[0].content, result.files[0].filename);
    } catch (error) { setShareError(formatApiError(error)); } finally { setGenerating(false); }
  };

  const [preview, setPreview] = useState<{ buildId: string; stageId: string } | null>(null);
  const destinations: [Destination, string][] = [['newBuild', text.importNew], ['currentStage', text.importCurrent.replace('{stage}', currentStageName)]];
  const librarySection = <section className="bd-sec bd-library" aria-labelledby="bd-library-title">
      <div className="bd-sec-head"><h2 id="bd-library-title" tabIndex={-1}>{text.libraryTitle}</h2>
        <div className="bd-actions"><Button variant="ghost" size="sm" disabled={session.busy} onClick={() => beginNaming('newBuild')}><Plus />{text.newBuild}</Button></div></div>
      {nameForm(['newBuild', 'renameBuild', 'copyBuild'])}
      <ul className="bd-list" aria-label={text.libraryTitle}>
        {workspace?.builds.map((entry, index) => {
          const active = entry.stages.find(candidate => candidate.id === entry.activeStage)!;
          const state = active.saved.state.character;
          const current = entry.id === build?.id;
          const label = buildDisplayName(entry, index, lang);
          const roleLabel = className(state.ascendancy_name || state.class_name);
          const previewStage = preview?.buildId === entry.id && entry.stages.find(candidate => candidate.id === preview.stageId);
          const previewId = `bd-preview-${entry.id}`;
          return <li key={entry.id}><button className="bd-build-select" type="button" aria-pressed={current} disabled={session.busy} onClick={() => session.selectStage(entry.id)}>
            <span className="bd-row-mark">{current && <Check />}</span>
            <strong>{label}</strong>
            <span className="bd-row-meta">Lv{state.level}{roleLabel && roleLabel !== label ? ` ${roleLabel}` : ''} · {entry.stages.length} {text.stages}</span></button>
            <Button className="bd-preview-toggle" size="sm" variant="ghost" type="button"
              aria-label={tt('build.previewNamed', { name: label })} aria-expanded={!!previewStage} aria-controls={previewId}
              onClick={() => setPreview(previewStage ? null : { buildId: entry.id, stageId: active.id })}>{tt('build.preview')}</Button>
            <DropdownMenu><DropdownMenuTrigger render={<Button variant="ghost" size="icon" disabled={session.busy || importing}
              ref={element => { if (element) menuTriggers.current.set(entry.id, element); else menuTriggers.current.delete(entry.id); }}
              aria-label={tt('build.actions').replace('{name}', buildDisplayName(entry, index, lang))} />}><MoreHorizontal /></DropdownMenuTrigger>
              <DropdownMenuContent align="end" finalFocus={() => nameInputRef.current ?? menuTriggers.current.get(entry.id) ?? null}><DropdownMenuGroup>
                <DropdownMenuItem onSelect={() => beginNaming('renameBuild', entry.id)}>{text.renameBuild}</DropdownMenuItem>
                <DropdownMenuItem onSelect={() => beginNaming('copyBuild', entry.id)}>{tt('build.copyBuild')}</DropdownMenuItem>
                {(workspace?.builds.length ?? 0) > 1 && <DropdownMenuItem variant="destructive" onSelect={() => void removeBuild(entry.id)}>{text.deleteBuild}</DropdownMenuItem>}
              </DropdownMenuGroup></DropdownMenuContent>
            </DropdownMenu>
            <div className="bd-stage-preview" id={previewId} hidden={!previewStage}>
              {previewStage && <BuildStagePreview build={entry} stage={previewStage} lang={lang} classNames={session.classNames}
                current={current && previewStage.id === stage?.id} busy={session.busy || importing}
                onBrowse={stageId => setPreview({ buildId: entry.id, stageId })}
                onOpen={() => session.selectStage(entry.id, previewStage.id)} />}
            </div>
          </li>;
        })}
      </ul>
    </section>;

  const importSection = <details className="bd-sec bd-import" ref={importRef} open={startsEmpty}
    aria-labelledby="bd-import-title">
      <summary className="disclosure" data-disclosure-level="group"><h2 id="bd-import-title">{tt('build.importTitle')}</h2></summary>
      <AppTextarea ref={codeRef} className="import-code" rows={4} spellCheck={false} disabled={importing} value={code} placeholder={tt('build.importPlaceholder')} aria-label={tt('build.code')}
        aria-invalid={failure?.kind === 'code' || undefined} aria-describedby={`bd-paste-hint${failure?.kind === 'code' ? ' bd-import-error' : ''}`}
        onChange={event => { setCode(event.target.value); setFailure(null); }} />
      {importErrorText && <div className="bd-import-error">
        <p className="bd-error" id="bd-import-error" role="alert">{importErrorText}</p>
        {technicalError && <details><summary className="disclosure">{tt('build.importTechnicalDetails')}</summary><p className="bd-hint">{failure.message}</p></details>}
      </div>}
      <p className="bd-hint" id="bd-paste-hint">{tt('build.importHint')}</p>
      <div className="bd-import-actions">
        <Button className="import-submit" onClick={doImport} disabled={session.busy || importing || !code.trim()}>
          {tt(importing ? 'build.importing' : 'build.importButton')}</Button>
        <Button ref={fileButtonRef} variant="outline" aria-describedby={failure?.kind === 'file' ? 'bd-import-error' : undefined}
          onClick={() => fileRef.current?.click()} disabled={session.busy || importing}><FileUp />{tt('save.import')}</Button>
        <AppInput ref={fileRef} type="file" accept=".json,.build,.txt,application/json,text/plain" hidden aria-label={tt('save.import')}
          onChange={event => { const file = event.target.files?.[0]; if (file) void importFile(file); event.target.value = ''; }} />
        <ToggleGroup className="bd-segment segmented" aria-label={text.importDestination}
          value={[destination]} deselectable={false} disabled={importing || session.busy}
          onValueChange={([next]) => { if (next) setDestination(next); }}>
          <span>{text.importDestination}{tt('format.colonTight')}</span>
          {destinations.map(([value, label]) => <Toggle key={value} value={value}>{label}</Toggle>)}
        </ToggleGroup>
      </div>
      <details className="bd-import-formats">
        <summary className="disclosure">{tt('build.importHelp')}</summary>
        <p className="bd-hint">{text.importFileHint} <a href={IMPORT_FORMATS_URL} target="_blank" rel="noreferrer">{tt('build.supportedFormats')}</a></p>
      </details>
    </details>;

  return <section className="bd" aria-labelledby="build-heading">
    <header className="bd-head"><h1 id="build-heading">{text.title}</h1><p>{tt('ui.buildHint')}</p></header>
    <div className="bd-library-import">
      {startsEmpty ? <>{importSection}{librarySection}</> : <>{librarySection}{importSection}</>}
    </div>

    <section className="bd-sec" aria-labelledby="bd-stage-title">
      <div className="bd-sec-head"><div><h2 id="bd-stage-title" tabIndex={-1}>{text.stagesTitle}</h2><p className="bd-hint">{text.stageScope} <strong>{currentBuildName} / {currentStageName}</strong></p></div>
        <div className="bd-actions"><Button variant="ghost" size="sm" disabled={session.busy} onClick={() => beginNaming('copyStage')}>{text.copyStage}</Button>
          <Button variant="ghost" size="sm" disabled={session.busy} onClick={() => beginNaming('renameStage')}>{text.renameStage}</Button>
          {(build?.stages.length ?? 0) > 1 && <Button className="bd-danger" variant="ghost" size="sm" disabled={session.busy || importing} onClick={() => void removeStage()}><Trash2 />{text.deleteStage}</Button>}</div></div>
      {nameForm(['copyStage', 'renameStage'])}
      <ul className="bd-chips" aria-label={text.stagesTitle}>
        {build?.stages.map((entry, index) => <li key={entry.id}><button type="button" aria-pressed={entry.id === stage?.id} disabled={session.busy} onClick={() => session.selectStage(build.id, entry.id)}>
          {stageDisplayName(entry, index, lang)}<small>Lv{entry.saved.state.character.level} · {tt('build.savedNodes').replace('{count}', String(entry.saved.state.allocatedNodes.length))}</small></button></li>)}
      </ul>
      {hasPobSource && session.loadouts.length > 0 && <details className="bd-details"><summary className="disclosure" data-disclosure-level="group">{text.importedLoadouts}</summary>
        <p className="bd-hint">{text.importedLoadoutsHint}</p>
        <div className="bd-inline">
          <label>{tt('loadout.switch')}<AppSelectControl aria-label={tt('loadout.switch')} value={session.activeLoadout ?? ''} disabled={session.busy} onChange={async event => {
            const valid = captureAction(); const loadout = session.loadouts[Number(event.target.value)];
            if (loadout && await confirmLoadout() && valid()) void session.switchLoadout({ tree: loadout.tree, item: loadout.item, skill: loadout.skill, config: loadout.config });
          }}>{session.activeLoadout === null && <option value="">—</option>}{session.loadouts.map((loadout, index) => <option key={index} value={index}>{loadout.name}</option>)}</AppSelectControl></label>
          <Button variant="ghost" size="sm" disabled={session.busy} onClick={() => manageLoadout('duplicate')}>{tt('loadout.new')}</Button>
          <Button variant="ghost" size="sm" disabled={session.busy} onClick={() => manageLoadout('rename')}>{tt('loadout.rename')}</Button>
          {session.loadouts.length > 1 && <Button variant="ghost" size="sm" disabled={session.busy} onClick={() => manageLoadout('remove')}>{tt('loadout.remove')}</Button>}
        </div></details>}

      <h3 className="bd-subtitle">{tt('build.character')}</h3>
      <div className="bd-character">
        <label>{tt('build.class')}<AppSelectControl value={character.class_name} disabled={session.busy} onChange={async event => {
          const next = event.target.value; const current = captureAction();
          if (!character.class_name) { session.setCharacter({ class_name: next, ascendancy_name: '' }); return; }
          if (next === character.class_name) return;
          if (!await dialogs.confirm(classChangeMessage(session, lang, currentStageName, className(next, 'classes')), tt('build.changeAndClear'))) return;
          if (current()) session.newBuild(next, '');
        }}>{!character.class_name && <option value="">{tt('build.none')}</option>}{classes.map(entry => <option key={entry.name} value={entry.name}>{className(entry.name, 'classes')}</option>)}</AppSelectControl></label>
        <label>{tt('build.ascendancy')}<AppSelectControl value={character.ascendancy_name} disabled={session.busy || ascendancies.length === 0} onChange={event => session.setCharacter({ ascendancy_name: event.target.value })}>
          <option value="">{tt('build.none')}</option>{ascendancies.map(entry => <option key={entry.id} value={entry.name}>{className(entry.name, 'ascendancies')}</option>)}</AppSelectControl></label>
        <label className="bd-level">{tt('build.level')}<AppInput type="number" min={1} max={100} value={character.level} disabled={session.busy}
          onChange={event => { const level = Number(event.target.value); if (Number.isInteger(level) && level >= 1 && level <= 100) session.setCharacter({ level }); }} /></label>
      </div>
      <p className="bd-hint">{tt('build.newHint')}</p>

      <h3 className="bd-subtitle" id="bd-notes" ref={notesHeadingRef} tabIndex={-1}>{tt('tab.notes')}</h3>
      {(() => {
        const importNotes = session.build?.import_warnings?.length
          ? formatImportWarnings(session.build.import_warnings, lang)
          : extractLocalizedImportNotes(session.notes, lang);
        return importNotes.length > 0 ? (
          <div className="bd-import-notes" role="note" aria-label={tt('importNotes.title')}>
            <strong>{tt('importNotes.title')}</strong>
            <ul>{importNotes.map((line, index) => <li key={index}>{line}</li>)}</ul>
          </div>
        ) : null;
      })()}
      <AppTextarea className="notes-editor" rows={4} spellCheck={false} value={session.notes} placeholder={tt('notes.placeholder2')} aria-label={tt('tab.notes')} onChange={event => session.setNotes(event.target.value)} />
      {hasPobColorCodes(session.notes) && <div className="notes-preview" aria-label={tt('notes.preview')}><pre className="notes-preview-body">{parsePobColorText(session.notes).map((segment, index) => <span key={index} style={segment.color ? { color: segment.color } : undefined}>{segment.text}</span>)}</pre></div>}
    </section>

    <details ref={exportRef} className="bd-sec bd-export"><summary className="disclosure" data-disclosure-level="section"><h2>{text.exportTitle}</h2></summary>
      <h3 ref={shareHeadingRef} tabIndex={-1} className="bd-subtitle">{text.currentStageShare}</h3>
      <p className="bd-hint">{tt('share.hint')}</p>
      <div className="bd-actions bd-actions-start"><Button variant={shareCode ? 'outline' : 'default'} onClick={generateCode} disabled={session.busy || generating}>{tt(generating ? 'share.generating' : 'share.generate')}</Button>{shareCode && <CopyButton text={shareCode} lang={lang} />}</div>
      {shareError && <p className="bd-error" role="alert">{shareError}</p>}
      {share && !shareCode && <p className="bd-hint" role="status">{tt('share.stale')}</p>}
      {shareCode && <AppTextarea className="import-code" rows={3} readOnly value={shareCode} spellCheck={false} aria-label={tt('share.title')} onFocus={event => event.target.select()} />}

      <h3 className="bd-subtitle">{text.buildFileTitle}</h3>
      <p className="bd-hint">{text.shareHint}</p>
      <p className="bd-hint">{build?.baseline ? text.shareWithBaseline : text.shareWithoutBaseline}</p>
      <div className="bd-actions bd-actions-start"><Button variant="outline" disabled={session.busy} onClick={() => download(session.exportLocalBuild(), 'pobr-build-stages.json')}>{text.share}</Button></div>

      <h3 className="bd-subtitle">{tt('plannerFile.title')}</h3>
      <p className="bd-hint">{tt('plannerFile.hint')}</p>
      {hasImportedLoadouts && <p className="bd-hint">{tt('plannerFile.loadoutHint')}</p>}
      {hasPobSource && session.build && !hasImportedLoadouts && <p className="bd-hint">{tt('plannerFile.noLoadouts')}</p>}
      <div className="bd-actions bd-actions-start"><Button variant="outline" disabled={session.busy || generating} onClick={() => exportPlanner(false)}>{tt('plannerFile.current')}</Button>
        {hasImportedLoadouts && <Button variant="outline" disabled={session.busy || generating} onClick={() => exportPlanner(true)}>{tt('plannerFile.all')}</Button>}</div>
      {plannerFiles && <div aria-live="polite" className="bd-actions bd-actions-start">{plannerFiles.files.map(file => <Button key={file.filename} variant="ghost" onClick={() => download(file.content, file.filename)}>{file.filename}</Button>)}
        {plannerFiles.files.length === 0 && plannerFiles.warnings.length === 0 && <p className="bd-hint">{tt('plannerFile.noFiles')}</p>}
        {plannerFiles.warnings.map(warning => <p className="bd-hint" key={warning}>{plannerExportWarning(warning, lang)}</p>)}</div>}

      <h3 className="bd-subtitle">{text.backupTitle}</h3>
      <p className="bd-hint">{text.backupHint}</p>
      <div className="bd-actions bd-actions-start"><Button variant="outline" onClick={() => download(session.exportWorkspace(), 'pobr-workspace.json')} disabled={session.busy || importing}>{text.backup}</Button></div>
    </details>
  </section>;
}
