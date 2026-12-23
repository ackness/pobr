import { useEffect, useMemo, useRef, useState } from 'react';
import { getBackend } from '../../api/backend';
import { formatApiError } from '../../api/error';
import type { CalculateBuildResponse, PassiveNode, TreeAllocationMode } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useTreeEditPreview } from '../../hooks/useTreeEditPreview';
import { t, type Lang } from '../../lib/i18n';
import { buildPassiveGraph, classStartSkill, implicitClassStarts } from '../../lib/passiveGraph';
import type { PassivePlan } from '../../lib/passivePlanner';
import { groupEnabledInSet, hasThirdWeaponSetUnlocked } from '../../lib/weaponSets';
import { jewelSocketNames } from './jewelSocketNames';
import { passivePointSummary } from './treePresentation';
import { useTreeOptimizer } from './TreeOptimizer';
import { passiveNodeName, usePassiveNodeNames } from './passiveNodeNames';
import { TreeCanvas } from './TreeCanvas';
import type { TreeWeaponViewMode, TreeWeaponViewSelection } from './weaponSetView';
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
  return <EditableTreePanel key={props.session.dataVersion} {...props} />;
}

/** Retain planner inputs and complete receipts, never the interactive canvas. */
function EditableTreePanel({ session, lang, active, settledCalc, focusPlanner, onJewelSearch }: Props) {
  const [allocationMode, setAllocationMode] = useState<TreeAllocationMode>(0);
  const [weaponViewMode, setWeaponViewMode] = useState<TreeWeaponViewMode>('active');
  const [exclusiveOnly, setExclusiveOnly] = useState(false);
  const thirdUnlocked = hasThirdWeaponSetUnlocked(session);
  const mode: TreeAllocationMode = allocationMode === 0
    ? 0
    : session.activeWeaponSet === 3 && !thirdUnlocked
      ? 0
      : session.activeWeaponSet;
  const changeMode = (next: TreeAllocationMode) => {
    if (next === 3 && !thirdUnlocked) return;
    setAllocationMode(next);
    if (next !== 0) {
      session.setWeaponSet(next);
      if (weaponViewMode === 'shared') setWeaponViewMode('active');
    } else if (exclusiveOnly) {
      setExclusiveOnly(false);
    }
  };
  const selectWeaponView = (next: TreeWeaponViewSelection) => {
    if (next === 'all' || next === 'shared') {
      setWeaponViewMode(next);
      return;
    }
    if (next === 3 && !thirdUnlocked) return;
    const main = session.calcParams?.main_socket_group;
    const mainGroup = main === undefined ? undefined : session.socketGroups?.[main];
    if (!mainGroup || groupEnabledInSet(mainGroup, next)) {
      setWeaponViewMode('active');
      if (session.activeWeaponSet !== next) session.setWeaponSet(next);
      return;
    }
    const hasCompatibleSkill = session.socketGroups.some(
      group => group.enabled && groupEnabledInSet(group, next),
    );
    if (hasCompatibleSkill) {
      setWeaponViewMode('active');
      session.setWeaponSet(next, { preserveSkillBinding: true });
      return;
    }
    setWeaponViewMode(next);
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
  const activeBuild = session.workspace?.builds.find(build => build.id === session.workspace?.activeBuild);
  const canvasContext = JSON.stringify([activeBuild?.id, activeBuild?.activeStage,
    session.activeLoadout, session.socketGroupRevision,
    session.character?.class_name, session.character?.ascendancy_name]);
  useEffect(() => {
    setAllocationMode(0);
    setWeaponViewMode('active');
    setExclusiveOnly(false);
  }, [canvasContext]);
  if (!active) return null;
  return <TreeCanvas key={canvasContext} session={session} lang={lang} settledCalc={settledCalc} onJewelSearch={onJewelSearch}
    consumedLocation={consumedLocation} ascendancyFocus={ascendancyFocus} socketLabels={socketLabels} onSearch={setNameSearch}
    graph={graph} startSkill={startSkill} implicitStarts={implicitStarts} grants={grants} allocated={allocated} pointSummary={pointSummary}
    importCheckReason={importCheck?.reason} focusNode={located && located.nonce > (focusPlanner?.nonce ?? -1) ? located : focusPlanner?.node !== undefined ? focusPlanner : undefined} allocationMode={mode} onAllocationMode={changeMode} weaponViewMode={weaponViewMode} onWeaponViewSelect={selectWeaponView} exclusiveOnly={exclusiveOnly} onExclusiveOnlyChange={setExclusiveOnly} nodes={rawNodes ? nodes : null} originalNodes={rawNodes} nodeNames={nodeNames} error={error} routePreview={routePreview} planner={planner} overlayReset={overlayReset} />;
}
