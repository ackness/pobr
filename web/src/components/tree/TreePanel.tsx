import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { getBackend } from '../../api/backend';
import { formatApiError } from '../../api/error';
import type { CalculateBuildResponse, PassiveNode, TreeAllocationMode } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useTreeEditPreview } from '../../hooks/useTreeEditPreview';
import { bindT, t, type Lang } from '../../lib/i18n';
import { buildPassiveGraph, classStartSkill, implicitClassStarts } from '../../lib/passiveGraph';
import type { PassivePlan } from '../../lib/passivePlanner';
import { TreeConversionControls, useTreeConversion } from './TreeConversionControls';
import { jewelSocketNames } from './jewelSocketNames';
import { passivePointSummary } from './treePresentation';
import { useTreeOptimizer } from './TreeOptimizer';
import { passiveNodeName, usePassiveNodeNames } from './passiveNodeNames';
import { TreeCanvas } from './TreeCanvas';
import './tree.css';

interface Props {
  session: BuildSession;
  lang: Lang;
  active: boolean;
  /** Display only; diff baselines and edit calculations still use the current session. */
  settledCalc?: CalculateBuildResponse | null;
  focusPlanner?: { nonce: number; node?: number };
  onJewelSearch?: (socket: number) => void;
}

interface RoutePreview { plan: PassivePlan }

/** Passive tree viewer: SVG rendering + allocated highlights + pan/zoom / hover mods + click-to-allocate recalc. */
export function TreePanel(props: Props) {
  const { session, lang, active } = props;
  const conversion = useTreeConversion(session, lang, active);
  const currentTree = session.currentTreeVersion;
  if (session.treeVersion && session.treeVersion !== 'Default' && currentTree && session.treeVersion !== currentTree) {
    if (!active) return null;
    const text = t(lang, 'tree.historicalVersion', { version: session.treeVersion });
    return <section className="ui-page tree-historical"><p role="status">{bindT(lang)('tree.invalidImport')}</p><TreeConversionControls session={session} conversion={conversion} /><p>{text}</p></section>;
  }
  // The conversion controls sit in the canvas toolbar, not above the page.
  return <EditableTreePanel key={JSON.stringify([session.dataVersion, session.treeVersion])} {...props}
    conversion={active ? <TreeConversionControls session={session} conversion={conversion} /> : undefined} />;
}

/** Retain planner inputs and complete receipts, never the interactive canvas. */
function EditableTreePanel({ session, lang, active, settledCalc, focusPlanner, onJewelSearch, conversion }: Props & { conversion?: ReactNode }) {
  const [allocationMode, setAllocationMode] = useState<TreeAllocationMode>(0);
  const mode = allocationMode === 0 ? 0 : session.activeWeaponSet;
  const changeMode = (next: TreeAllocationMode) => {
    setAllocationMode(next);
    if (next !== 0) session.setWeaponSet(next);
  };
  const [rawNodes, setNodes] = useState<PassiveNode[] | null>(null);
  const displayCalc = session.calcError ? null : session.calc ?? settledCalc ?? null;
  const treeEffects = displayCalc?.tree_effects;
  // Recalculation clears the result before replacing it, often with identical node changes.
  const displayChangesKey = useMemo(() => JSON.stringify(treeEffects?.nodes ?? {}), [treeEffects?.nodes]);
  const nodes = useMemo(() => rawNodes?.map(node => {
    const change = treeEffects?.nodes[String(node.skill)];
    return change ? { ...node, name: change.name,
      stats: change.replace ? change.stats : [...(node.stats ?? []), ...change.stats] } : node;
  }) ?? [], [rawNodes, displayChangesKey]);
  const [error, setError] = useState<string | null>(null);
  const [routePreview, setRoutePreview] = useState<RoutePreview | null>(null);
  const byId = useMemo(() => new Map(nodes.map(node => [node.skill, node])), [nodes]);
  const ascendancy = session.treeMeta?.classes.flatMap(entry => entry.ascendancies ?? [])
    .find(entry => entry.name === session.character?.ascendancy_name)?.id;
  const namedNodes = useMemo(() => nodes.filter(node => !node.ascendancy_id || node.ascendancy_id === ascendancy), [nodes, ascendancy]);
  const [nameSearch, setNameSearch] = useState('');
  const nodeNames = usePassiveNodeNames(namedNodes, lang, active, nameSearch);
  const socketLabels = useMemo(() => jewelSocketNames(nodes, nodeNames, lang), [nodes, nodeNames, lang]);
  const [located, setLocated] = useState<{ nonce: number; node: number }>();
  const consumedLocation = useRef<number | undefined>(undefined);
  const ascendancyFocus = useRef<string | null>(null);
  const [overlayReset, setOverlayReset] = useState(0);
  const grants = useMemo(() => treeEffects?.allocation_grants ?? [], [treeEffects]);
  const allocated = useMemo(() => new Set(session.allocatedNodes), [session.allocatedNodes]);
  const startSkill = classStartSkill(treeEffects, session.character?.class_name);
  const implicitStarts = useMemo(() => implicitClassStarts(treeEffects), [treeEffects]);
  // Use all nodes, not the canvas subset filtered by current ascendancy.
  const graph = useMemo(() => {
    const allowed = new Set([startSkill, ...grants.flatMap(grant => grant.roots)]);
    return buildPassiveGraph(nodes.filter(node => !implicitStarts.has(node.skill) || allowed.has(node.skill)));
  }, [nodes, implicitStarts, startSkill, grants]);
  const editRequest = useMemo(() => session.currentRequest(), [session.currentRequest]);
  // A protected-root preview reports the current budget and diagnoses incompatible imports.
  const importCheck = useTreeEditPreview(editRequest, startSkill, 0, 'refund');
  const pointSummary = useMemo(() => passivePointSummary(nodes, session.allocatedNodes, session.weaponSwap, treeEffects, importCheck?.current_points),
    [nodes, session.allocatedNodes, session.weaponSwap, treeEffects, importCheck]);
  const planner = useTreeOptimizer({ session, lang, active, nodes, pointSummary,
    onLocate: node => setLocated({ node, nonce: Date.now() }),
    onRun: () => setOverlayReset(value => value + 1),
    nodeLabel: skill => {
      const node = byId.get(skill);
      return socketLabels.get(skill) ?? (node ? passiveNodeName(node, nodeNames) : t(lang, 'tree.passive'));
    },
    onPreview: plan => setRoutePreview(plan ? { plan } : null), focusPlanner: focusPlanner?.node === undefined ? focusPlanner : undefined });
  useEffect(() => {
    let cancelled = false;
    getBackend()
      .then(b => b.loadPassiveTree())
      .then(loadedNodes => { if (!cancelled) setNodes(loadedNodes); })
      .catch(err => { if (!cancelled) setError(formatApiError(err)); });
    return () => { cancelled = true; };
  }, []);
  if (!active) return null;
  const activeBuild = session.workspace?.builds.find(build => build.id === session.workspace?.activeBuild);
  const canvasContext = JSON.stringify([activeBuild?.id, activeBuild?.activeStage,
    session.activeLoadout, session.activeWeaponSet, session.socketGroupRevision,
    session.character?.class_name, session.character?.ascendancy_name]);
  return <TreeCanvas key={canvasContext} session={session} lang={lang} settledCalc={settledCalc} onJewelSearch={onJewelSearch}
    consumedLocation={consumedLocation} ascendancyFocus={ascendancyFocus} socketLabels={socketLabels} onSearch={setNameSearch}
    graph={graph} startSkill={startSkill} implicitStarts={implicitStarts} grants={grants} allocated={allocated} pointSummary={pointSummary}
    importCheckReason={importCheck?.reason} focusNode={located && located.nonce > (focusPlanner?.nonce ?? -1) ? located : focusPlanner?.node !== undefined ? focusPlanner : undefined} allocationMode={mode} onAllocationMode={changeMode} nodes={rawNodes ? nodes : null} nodeNames={nodeNames} error={error} routePreview={routePreview} planner={planner} conversion={conversion} overlayReset={overlayReset} />;
}
