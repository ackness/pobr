import { TreeNodeChanges } from './TreeNodeChanges';
import { useTreeHover } from './useTreeHover';
import { useChineseScriptVersion } from '../../hooks/useChineseScriptVersion';
import { hasDisconnectedTreeNodes, isDisconnectedTree, isImportProblem, isInvalidTreeAllocation } from './treeImportStatus';
import { TreeRefundNotice, type RefundReceipt } from './TreeRefundNotice';
import { TreeHeatmap, useTreeHeatmap } from './TreeHeatmap';
import { trackBarBottom } from './barClearance';
import { SidebarResizeHandle } from './SidebarResizeHandle';
import { readSideWidth, writeSideWidth } from './sidebarWidth';
import { TreePointSummary } from './TreePointSummary';
import { defaultReportStat, passivePointSummary, treeHoverLines } from './treePresentation';
import { ValueText } from '../shared/ValueText';
import { classDisplayName } from '../../lib/nativeDisplayNames';
import { useAppDialogs } from '../shared/AppDialogs';
import { useSessionAction } from '../shared/useSessionAction';
import { AppButton, AppSelectControl } from '../shared/controls';
import { TreeNodeSearch } from './TreeNodeSearch';
import { TreeLandmarks } from './TreeLandmarks';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { getBackend } from '../../api/backend';
import type { AttributeChoice, CalculateBuildResponse, PassiveAllocationGrant, PassiveNode, TreeAllocationMode } from '../../api/types';
import { useTreeEditPreview } from '../../hooks/useTreeEditPreview';
import { resolveTreeHoverPlan } from './hoverPreviewPlan';
import type { BuildSession } from '../../hooks/useBuildSession';
import { cleanLine, useItemDisplayNames } from '../../hooks/useLocalizedLines';
import { bindT, messages, type Lang } from '../../lib/i18n';
import {
  allocationAccess,
  type buildPassiveGraph,
} from '../../lib/passiveGraph';
import { isAttributeNode as isAttrNode, passiveTreeEdges, treeExtent, type ViewBox } from '../../lib/treeGeometry';
import { diffStats, type DiffEntry } from '../../lib/compare';
import { nodeUnavailableKey, TreeTooltipBenefit } from './TreeTooltipBenefit';
import { treeStatDelta } from './treePresentation';
import { AppSelect } from '../shared/AppSelect';
import { hasThirdWeaponSet, hasThirdWeaponSetUnlocked } from '../../lib/weaponSets';
import { TreeOptimizer, type TreeOptimizerState } from './TreeOptimizer';
import type { PassivePlan } from '../../lib/passivePlanner';
import { NodePowerTable } from './NodePowerTable';
import { useTreeLocation } from './useTreeLocation';
import { placedRouteNodes, routeViewBox, type RouteScope } from './plannedRoute';
import { PanelRightClose, PanelRightOpen } from 'lucide-react';
import { passiveNodeMatcher, translatePassiveCard, type PassiveNodeNames } from './passiveNodeNames';
import { createTooltipPositionStore, TreeTooltip } from './TreeTooltip';
import { TreeAttributePanel, allocatedAttributeNodes } from './TreeAttributePanel';
import { TreeJewelEditor } from './TreeJewelEditor';
import { TreeTimelessChoices } from './TreeTimelessChoices';
import { useTreePanZoom } from './useTreePanZoom';
import { useTreeScene } from './useTreeScene';
import { TreeArtCanvas, type TreeArtCanvasHandle } from './TreeArtCanvas';
import { useArtManifest, useArtSheetLoaded } from '../../lib/artAtlas';
import { TreeWeaponViewControl } from './TreeWeaponViewControl';
import {
  buildTreeWeaponView,
  isDirectTreeClickBlocked,
  type TreeWeaponViewMode,
  type TreeWeaponViewSelection,
} from './weaponSetView';

interface RoutePreview { plan: PassivePlan }

const ATTRIBUTE_KEYMAP: Record<string, AttributeChoice> = {
  s: 'str', d: 'dex', i: 'int', '1': 'str', '2': 'dex', '3': 'int',
};

interface CanvasProps {
  focusNode?: { nonce: number; node?: number };
  consumedLocation: RefObject<number | undefined>;
  ascendancyFocus: RefObject<string | null>;
  allocationMode: TreeAllocationMode;
  onAllocationMode: (mode: TreeAllocationMode) => void;
  weaponViewMode?: TreeWeaponViewMode;
  onWeaponViewSelect?: (selection: TreeWeaponViewSelection) => void;
  exclusiveOnly?: boolean;
  onExclusiveOnlyChange?: (exclusiveOnly: boolean) => void;
  session: BuildSession;
  lang: Lang;
  settledCalc?: CalculateBuildResponse | null;
  onJewelSearch?: (socket: number) => void;
  nodes: PassiveNode[] | null;
  originalNodes: PassiveNode[] | null;
  nodeNames: PassiveNodeNames;
  socketLabels: ReadonlyMap<number, string>;
  onSearch: (query: string) => void;
  error: string | null;
  routePreview: RoutePreview | null;
  graph: ReturnType<typeof buildPassiveGraph>;
  startSkill: number | null;
  implicitStarts: ReadonlySet<number>;
  grants: readonly PassiveAllocationGrant[];
  allocated: Set<number>;
  pointSummary: ReturnType<typeof passivePointSummary>;
  importCheckReason: string | null | undefined;
  planner: TreeOptimizerState;
  /** Counts the planner searches started; a new one replaces the heatmap's colours. */
  overlayReset: number;
}

export function TreeCanvas({ focusNode, consumedLocation, ascendancyFocus, allocationMode, onAllocationMode, weaponViewMode = 'active', onWeaponViewSelect, exclusiveOnly = false, onExclusiveOnlyChange, session, lang, settledCalc, onJewelSearch, nodes, originalNodes, nodeNames, socketLabels, onSearch, error, routePreview, graph, startSkill, implicitStarts, grants, allocated, pointSummary, importCheckReason, planner, overlayReset }: CanvasProps) {
  const plannedNodes = routePreview?.plan ?? null;
  const routeText = messages(lang, 'treeOptimizer');
  const tt = bindT(lang);
  const scriptVersion = useChineseScriptVersion();
  /** Whether the planner / details column beside the canvas is shown. */
  const [sideOpen, setSideOpen] = useState(true);
  const [sideWidth, setSideWidth] = useState(readSideWidth);
  const panelRef = useRef<HTMLElement>(null);
  const commitSideWidth = useCallback((rem: number) => { setSideWidth(rem); writeSideWidth(rem); }, []);
  const { hover, setHover, hoverNode, keepHover, leaveHover, onFocus: focusHover, onBlur: blurHover } = useTreeHover();
  const dialogs = useAppDialogs(lang);
  const captureAction = useSessionAction(session);
  const displayCalc = session.calcError ? null : session.calc ?? settledCalc ?? null;
  const treeEffects = displayCalc?.tree_effects;
  const canvasGeneration = useRef(0);
  useLayoutEffect(() => () => { canvasGeneration.current += 1; }, []);
  const [hoverPos] = useState(createTooltipPositionStore);
  const [hoverStats, setHoverStats] = useState<string[] | null>(null);
  /** Localized hovered node name (when matched in dictionary; null = show English name). */
  const [hoverName, setHoverName] = useState<string | null>(null);
  /** Node search query (substring match against name/mods; highlights matching nodes). */
  const [search, setSearch] = useState('');
  const [reportSearch, setReportSearch] = useState('');
  useEffect(() => { onSearch(search.trim() || reportSearch); }, [onSearch, search, reportSearch]);
  useEffect(() => () => onSearch(''), [onSearch]);
  const returnToResults = useRef(false);
  const classStarts = useMemo(() => new Set(Object.values(treeEffects?.class_starts ?? {})), [treeEffects?.class_starts]);
  const searchRef = useRef<HTMLInputElement>(null);
  const nextHitRef = useRef<HTMLButtonElement>(null);
  const detailsRef = useRef<HTMLDivElement>(null);
  const focusDetailsRef = useRef(false);
  const [selectedSkill, setSelectedSkill] = useState<number | null>(null);
  // A selected node's details, and a planner opened from elsewhere, live in the side column.
  useEffect(() => { if (selectedSkill !== null) setSideOpen(true); }, [selectedSkill]);
  useEffect(() => { if (planner.expanded) setSideOpen(true); }, [planner.expanded]);
  const [attributeDraft, setAttributeDraft] = useState<{
    skill: number; saved?: AttributeChoice; choice: AttributeChoice;
  } | null>(null);
  /** 3-way attribute choice popover (`node` + screen coordinates). */
  const [attrPicker, setAttrPicker] = useState<{ node: PassiveNode; x: number; y: number } | null>(
    null,
  );
  /** Jewel socket editor (active socket node ID + draft text). */
  const toolsRef = useRef<HTMLDivElement>(null);
  const [jewelSocket, setJewelSocket] = useState<number | null>(() => {
    const key = Object.keys(session.editorDrafts).find(key => key.startsWith('jewel:'));
    return key ? Number(key.slice(6)) : null;
  });
  const jewelDraftKey = `jewel:${jewelSocket}`;
  const socketText = session.jewels.find(jewel => jewel.socket_node === jewelSocket)?.text ?? '';
  const draftText = session.editorDrafts[jewelDraftKey] ?? socketText;
  const jewelEdit = useMemo(() => jewelSocket === null ? null : { socket: jewelSocket, draft: draftText },
    [jewelSocket, draftText, session.stateVersion]);
  const activeJewelEdit = useRef(jewelEdit);
  useLayoutEffect(() => {
    activeJewelEdit.current = jewelEdit;
    return () => { activeJewelEdit.current = null; };
  }, [jewelEdit]);
  const openJewel = useCallback((socket: number) => {
    setSideOpen(true);
    setJewelSocket(socket);
  }, []);
  const closeJewelEditor = (focusSkill = selectedSkill ?? jewelSocket) => {
    focusDetailsRef.current = true;
    setSelectedSkill(focusSkill);
    session.setEditorDraft(jewelDraftKey, null);
    setJewelSocket(null);
  };
  const applySocketJewel = (text: string, focusSkill: number | null) => {
    if (!jewelEdit) return;
    const jewels = session.jewels.filter(jewel => jewel.socket_node !== jewelEdit.socket);
    if (text) jewels.push({ socket_node: jewelEdit.socket, text });
    session.setJewels(jewels, () => {
      if (activeJewelEdit.current === jewelEdit) closeJewelEditor(focusSkill);
    });
  };
  /** Allocate/refund delta for hovered node (debounced recalc, invalidated per `stateVersion`). */
  const [refundReceipt, setRefundReceipt] = useState<RefundReceipt | null>(null);
  const [hoverOutcome, setHoverOutcome] = useState<{
    key: string;
    diffs: DiffEntry[] | null;
    gain: number | null;
    failed: boolean;
  } | null>(null);
  const [viewBox, setCameraView] = useState<ViewBox | null>(null);
  const [routeFocus, setRouteFocus] = useState<{ preview: RoutePreview; scope: RouteScope | null }>();
  const routeScope = routePreview && routeFocus?.preview === routePreview ? routeFocus.scope : routePreview && 'all';
  const routeControlsRef = useRef<HTMLDivElement>(null);
  const setViewBox = (view: ViewBox | null) => {
    if (routePreview && routeScope) setRouteFocus({ preview: routePreview, scope: null });
    setCameraView(view);
  };
  const allocatedSockets = useMemo(() => [...socketLabels.keys()].filter(id => allocated.has(id)), [socketLabels, allocated]);
  const socketContents = useItemDisplayNames(allocatedSockets.map(id => session.jewels.find(jewel => jewel.socket_node === id)?.text), lang);

  const [reportStat, setReportStat] = useState('');
  const heat = useTreeHeatmap(session, displayCalc, canvasGeneration, overlayReset, () => planner.clearPreview());
  const { heatStat, heatData, heatMax, heatStatOptions } = heat;

  // Stable ID of active ascendancy (e.g. `Warrior3`). PoB2 semantics: render only the chosen
  // ascendancy's cluster; hide all others (they overlap on the same main-tree plane).
  const currentAscId = useMemo(() => {
    const name = session.character?.ascendancy_name;
    if (!name) return null;
    for (const cls of session.treeMeta?.classes ?? []) {
      const hit = (cls.ascendancies ?? []).find((a) => a.name === name);
      if (hit) return hit.id;
    }
    return null;
  }, [session.character?.ascendancy_name, session.treeMeta]);

  const placed = useMemo(
    () =>
      (nodes ?? []).filter(
        (n) =>
          n.x !== undefined &&
          n.y !== undefined &&
          (!n.ascendancy_id || n.ascendancy_id === currentAscId),
      ),
    [nodes, currentAscId],
  );

  const byId = useMemo(() => new Map(placed.map((n) => [n.skill, n])), [placed]);
  const treeEdges = useMemo(() => passiveTreeEdges(placed), [placed]);

  const weaponView = useMemo(
    () => buildTreeWeaponView(placed, allocated, session.weaponSwap, session.activeWeaponSet, weaponViewMode, exclusiveOnly),
    [placed, allocated, session.weaponSwap, session.activeWeaponSet, weaponViewMode, exclusiveOnly],
  );
  const visualAllocated = weaponView.visibleAllocated;
  const owner = weaponView.allOwner;

  const localFreeNodes = useMemo(() => allocationAccess(graph, allocated, startSkill, grants).free,
    [graph, allocated, startSkill, grants]);
  const localDisconnected = useMemo(() => hasDisconnectedTreeNodes(nodes ?? [], graph, startSkill, grants,
    session.allocatedNodes, session.weaponSwap), [nodes, graph, startSkill, grants, session.allocatedNodes, session.weaponSwap]);
  const connectivityKey = useMemo(() => JSON.stringify([
    session.treeVersion ?? null, session.allocatedNodes, session.weaponSwap?.exclusive_nodes ?? null,
    session.weaponSwap?.third_exclusive_nodes ?? null, startSkill, grants,
  ]), [session.treeVersion, session.allocatedNodes, session.weaponSwap, startSkill, grants]);
  const [connectivityState, setConnectivityState] = useState<{ key: string; disconnected: boolean; free: Set<number> } | null>(null);
  useEffect(() => {
    if (!nodes?.length || startSkill === null) return;
    let cancelled = false;
    const generation = canvasGeneration.current;
    getBackend()
      .then(backend => backend.checkTreeConnectivity?.({
        tree_version: session.treeVersion,
        allocated: session.allocatedNodes,
        exclusive_nodes: session.weaponSwap?.exclusive_nodes ?? null,
        third_exclusive_nodes: session.weaponSwap?.third_exclusive_nodes ?? null,
        root: startSkill,
        grants: [...grants],
      }))
      .then(res => {
        if (!res || cancelled || generation !== canvasGeneration.current) return;
        setConnectivityState({ key: connectivityKey, disconnected: res.disconnected, free: new Set(res.free_nodes) });
      })
      .catch(() => {});
    return () => { cancelled = true; };
  }, [connectivityKey, nodes, session.treeVersion, session.allocatedNodes, session.weaponSwap, startSkill, grants, canvasGeneration]);
  const freeNodes = connectivityState?.key === connectivityKey ? connectivityState.free : localFreeNodes;
  /** Search match set (case-insensitive substring over node names + mods after stripping `[a|b]` tags). */
  const matches = useMemo(() => {
    void scriptVersion;
    const q = search.trim().toLowerCase();
    if (q.length < 2) return null;
    return placed.filter(passiveNodeMatcher(q, nodeNames))
      .sort((a, b) => a.skill - b.skill);
  }, [placed, search, nodeNames, scriptVersion]);
  const searchHits = useMemo(() => matches && new Set(matches.map(node => node.skill)), [matches]);
  const [editError, setEditError] = useState<string | null>(null);
  const selectedNode = selectedSkill === null ? null : byId.get(selectedSkill) ?? null;
  const selectedAllocated = selectedSkill !== null && allocated.has(selectedSkill);
  const editRequest = useMemo(() => session.currentRequest(), [session.currentRequest]);
  const selectedPreview = useTreeEditPreview(editRequest, selectedSkill, allocationMode,
    selectedAllocated ? 'refund' : 'allocate');
  const hoverOpensJewel = Boolean(hover && hover.kind === 'jewel_socket' && allocated.has(hover.skill));
  const hoverPreview = useTreeEditPreview(editRequest, hoverOpensJewel ? null : (hover?.skill ?? null), allocationMode, hover && allocated.has(hover.skill) ? 'refund' : 'allocate');
  const importProblem = isInvalidTreeAllocation(importCheckReason) || isInvalidTreeAllocation(editError);
  const disconnectedImport = (connectivityState?.key === connectivityKey ? connectivityState.disconnected : localDisconnected)
    || isDisconnectedTree(importCheckReason) || isDisconnectedTree(editError);
  const planContext = useMemo(() => ({
    request: editRequest,
    allocated,
    graph,
    nodesBySkill: byId,
    root: startSkill,
    implicitStarts,
    grants,
    ascendancyId: currentAscId,
  }), [editRequest, allocated, graph, byId, startSkill, implicitStarts, grants, currentAscId]);
  const selectedPlan = useMemo(() => resolveTreeHoverPlan({
    ...planContext,
    target: selectedSkill,
    action: selectedAllocated ? 'refund' : 'allocate',
    editPreview: selectedPreview,
  }), [planContext, selectedSkill, selectedAllocated, selectedPreview]);
  const hoverPlan = useMemo(() => resolveTreeHoverPlan({
    ...planContext,
    target: hoverOpensJewel ? null : (hover?.skill ?? null),
    action: hover && allocated.has(hover.skill) ? 'refund' : 'allocate',
    editPreview: hoverPreview,
  }), [planContext, hover, hoverOpensJewel, allocated, hoverPreview]);
  const hoverCalcKey = useMemo(
    () => (hover && hoverPlan && session.calc && editRequest
      ? JSON.stringify([hover.skill, hoverPlan.calculationRequest, session.stateVersion, heatStat])
      : null),
    [hover, hoverPlan, session.calc, editRequest, session.stateVersion, heatStat],
  );
  const activeHoverOutcome = hoverCalcKey && hoverOutcome?.key === hoverCalcKey ? hoverOutcome : null;
  useLayoutEffect(() => { setEditError(null); }, [session.stateVersion]);
  useEffect(() => {
    setAttrPicker(null);
    setAttributeDraft(null);
  }, [session.activeWeaponSet]);
  const selectedPath = selectedPreview?.result?.added ?? [];
  const previewNode = hover ?? (jewelSocket === null ? selectedNode : null);
  const opensJewelEditor = previewNode?.kind === 'jewel_socket' && allocated.has(previewNode.skill);
  const activePlan = previewNode && !opensJewelEditor ? (hover ? hoverPlan : selectedPlan) : null;
  const preview = previewNode && !opensJewelEditor ? (hover ? hoverPreview : selectedPreview) : null;
  const previewResult = preview?.result;
  const previewNodes = useMemo(() => ({
    added: new Set(activePlan?.added ?? previewResult?.added),
    removed: new Set(activePlan?.removed ?? previewResult?.removed),
    promoted: new Set(activePlan?.promoted ?? previewResult?.promoted),
    path: new Set(activePlan?.path ?? previewResult?.path),
  }), [activePlan, previewResult]);
  const editPending = useRef(false);
  const modeRef = useRef(allocationMode);
  modeRef.current = allocationMode;
  const selectedNeedsAttribute = Boolean(selectedNode && !selectedAllocated
    && isAttrNode(selectedNode) && selectedPath.length === 1);
  const selectedChoice = selectedSkill === null ? undefined : session.attributeChoices[String(selectedSkill)];
  const pendingAttribute = attributeDraft && attributeDraft.skill === selectedSkill && attributeDraft.saved === selectedChoice
    ? attributeDraft.choice : undefined;
  const selectedAttributeChoices = useMemo(() => !selectedAllocated && pendingAttribute && selectedSkill !== null
    ? { [String(selectedSkill)]: pendingAttribute } : undefined, [selectedAllocated, pendingAttribute, selectedSkill]);
  const selectedRefundCount = selectedPreview?.result?.removed.length ?? 0;
  const detailsLines = useMemo(() => selectedNode ? [
    selectedNode.name ?? selectedNode.id,
    ...(selectedNode.stats ?? []).map(cleanLine),
  ] : [], [selectedNode]);
  const detailsTextKey = useMemo(() => JSON.stringify([selectedSkill, lang, detailsLines]), [selectedSkill, lang, detailsLines]);
  const [translatedDetails, setTranslatedDetails] = useState<{ key: string; lines: string[] } | null>(null);
  const displayedDetails = lang !== 'en-US' && translatedDetails?.key === detailsTextKey
    ? translatedDetails.lines : detailsLines;

  useEffect(() => {
    if (!selectedNode || lang === 'en-US') return;
    let cancelled = false;
    const generation = canvasGeneration.current;
    getBackend()
      .then(backend => !cancelled && generation === canvasGeneration.current
        ? translatePassiveCard(backend, selectedNode, detailsLines.slice(1), lang) : null)
      .then(translated => {
        if (!translated || cancelled || generation !== canvasGeneration.current) return;
        setTranslatedDetails({ key: detailsTextKey, lines: translated });
      })
      .catch(() => {});
    return () => { cancelled = true; };
  }, [selectedNode, lang, detailsLines, detailsTextKey]);

  useLayoutEffect(() => {
    if (!focusDetailsRef.current || !selectedNode || !sideOpen || !detailsRef.current) return;
    focusDetailsRef.current = false;
    const details = detailsRef.current;
    const canvas = svgRef.current;
    if (returnToResults.current && canvas && details && details.getBoundingClientRect().top >= canvas.getBoundingClientRect().bottom) {
      canvas.focus({ preventScroll: true });
      canvas.scrollIntoView({ block: 'center' });
    } else {
      details?.focus({ preventScroll: true });
      details?.scrollIntoView({ block: 'nearest' });
    }
  });

  const closeDetails = () => {
    setSelectedSkill(null);
    setAttributeDraft(null);
    setHover(null);
    focusDetailsRef.current = false;
    const trigger = returnToResults.current ? searchRef.current : nextHitRef.current ?? searchRef.current;
    returnToResults.current = false;
    trigger?.focus();
  };

  const allocatedAttrNodes = useMemo(() => allocatedAttributeNodes(session.allocatedNodes, byId), [session.allocatedNodes, byId]);
  const fullExtent = useMemo(() => treeExtent(placed), [placed]);
  const artManifest = useArtManifest();
  const treeFramesReady = useArtSheetLoaded(artManifest, 'tree-frames');
  const artCanvasRef = useRef<TreeArtCanvasHandle | null>(null);
  const handleArtPanOffset = useCallback((tx: number, ty: number) => {
    artCanvasRef.current?.setPanOffset(tx, ty);
  }, []);
  const clearTreeHover = useCallback(() => setHover(null), [setHover]);
  const { view, canvasSize, dragRef, svgRef, attachSvg, sceneRef, suppressClickRef,
    onWheel, onPointerDown, onPointerMove, finishDrag } = useTreePanZoom(
    nodes, fullExtent, viewBox, setViewBox, clearTreeHover, handleArtPanOffset,
  );
  const sessionRef = useRef(session);
  sessionRef.current = session;

  /** Every manual allocation uses the same authoritative path and budget check. */
  const actOnNode = useCallback(async (skill: number,
    action: 'allocate' | 'refund' | 'promote' | 'attribute' | 'jewel', choice?: AttributeChoice) => {
    const s = sessionRef.current;
    const node = byId.get(skill);
    if (s.busy || editPending.current || !node || importProblem) return;
    const isAlloc = s.allocatedNodes.includes(skill);
    if (action === 'attribute' && (!isAttrNode(node) || !choice)) return;
    if (action === 'attribute' && isAlloc) {
      s.setAttributeChoices({ ...s.attributeChoices, [String(skill)]: choice! });
      setAttributeDraft(null);
      return;
    }
    if (action === 'jewel' && node.kind !== 'jewel_socket') return;
    if (action === 'jewel' && isAlloc) { openJewel(skill); return; }
    const request = s.currentRequest();
    if (!request) return;
    const generation = canvasGeneration.current;
    editPending.current = true;
    setEditError(null);
    try {
      const backend = await getBackend();
      const response = await backend.previewTreeEdit(request, skill, allocationMode,
        action === 'refund' || action === 'promote' ? action : 'allocate');
      if (generation !== canvasGeneration.current || modeRef.current !== allocationMode) return;
      if (!response.valid || !response.result) { setEditError(response.reason); return; }
      if (action !== 'refund' && response.result.added.length === 1 && isAttrNode(node) && !choice) return 'chooseAttribute';
      if (!sessionRef.current.applyTreeEdit(response.result, request, choice ? { [String(skill)]: choice } : undefined)) {
        setEditError('stale_edit'); return;
      }
      if (action === 'refund') setRefundReceipt({ version: s.stateVersion + 1, points: response.result.removed.length, baseline: s.calc });
      else setRefundReceipt(null);
      if (jewelSocket !== null && response.result.removed.includes(jewelSocket)) {
        focusDetailsRef.current = true;
        setSelectedSkill(current => current ?? jewelSocket);
        s.setEditorDraft(`jewel:${jewelSocket}`, null); setJewelSocket(null);
      }
      setAttrPicker(null);
      setAttributeDraft(null);
      if (action !== 'refund' && node.kind === 'jewel_socket') openJewel(skill);
    } catch { setEditError('backend_unavailable'); }
    finally { editPending.current = false; }
  }, [byId, allocationMode, jewelSocket, importProblem, openJewel]);

  const weaponViewRef = useRef(weaponView);
  weaponViewRef.current = weaponView;
  const allocatedRef = useRef(allocated);
  allocatedRef.current = allocated;

  const handleNodeClick = useCallback((node: PassiveNode, e: React.MouseEvent) => {
    if (suppressClickRef.current || dragRef.current?.moved) return;
    // Clicking a hidden allocated node or an inactive weapon set's node inspects its real ownership
    // in the details panel instead of silently refunding or promoting it across sets.
    if (isDirectTreeClickBlocked(node.skill, allocatedRef.current, weaponViewRef.current)) {
      focusDetailsRef.current = true;
      setSideOpen(true);
      setSelectedSkill(node.skill);
      setAttributeDraft(null);
      setAttrPicker(null);
      return;
    }
    const action = node.kind === 'jewel_socket' ? 'jewel'
      : sessionRef.current.allocatedNodes.includes(node.skill) ? 'refund' : 'allocate';
    const rect = svgRef.current?.getBoundingClientRect();
    const pos = rect ? { x: e.clientX - rect.left, y: e.clientY - rect.top } : null;
    void actOnNode(node.skill, action).then(result => {
      if (result === 'chooseAttribute' && pos) setAttrPicker({ node, ...pos });
    });
  }, [actOnNode]);

  const onNodeEnter = useCallback((node: PassiveNode, event: React.PointerEvent) => {
    if (dragRef.current?.moved) return;
    hoverNode(node);
    hoverPos.set(event.clientX, event.clientY);
  }, [dragRef, hoverNode, hoverPos]);
  const onNodeMove = useCallback((event: React.PointerEvent) => {
    // Pointer capture keeps sending events to the original node even while hit testing is disabled.
    if (!dragRef.current) hoverPos.set(event.clientX, event.clientY);
  }, [dragRef, hoverPos]);
  const { edgesEl, planEdgesEl, previewEdgesEl, nodesEl, weaponBadgesEl } = useTreeScene({ placed, edges: treeEdges, allocated, weaponView, previewNodes,
    jewels: session.jewels, plannedNodes, searchHits, selectedSkill, freeNodes, treeEffects,
    heatStat, heatData, heatMax, hasCanvas: Boolean(!error && nodes && view), handleNodeClick,
    onNodeEnter, onNodeMove, leaveHover });

  const routeNodes = useMemo(() => ({
    add: placedRouteNodes(plannedNodes?.allocate ?? [], byId),
    remove: placedRouteNodes(plannedNodes?.deallocate ?? [], byId),
  }), [plannedNodes, byId]);

  useLayoutEffect(() => {
    const svg = svgRef.current;
    if (!routeScope || !svg) return;
    const { top, bottom, width, height } = svg.getBoundingClientRect();
    let topInset = 0, bottomInset = 0;
    const obstructions = panelRef.current?.querySelectorAll('.tree-bar-top, .tree-bar-view, .tree-side-toggle, .tree-edit-error, .asc-hint, .tree-route-preview');
    for (const obstruction of obstructions ?? []) {
      const rect = obstruction.getBoundingClientRect();
      if (rect.bottom <= top || rect.top >= bottom) continue;
      if (rect.top < top + height / 2) topInset = Math.max(topInset, rect.bottom - top);
      else bottomInset = Math.max(bottomInset, bottom - rect.top);
    }
    const nodes = routeScope === 'all' ? [...routeNodes.add, ...routeNodes.remove] : routeNodes[routeScope];
    const view = routeViewBox(nodes, width, height, topInset, bottomInset);
    if (view) {
      setHover(null);
      setCameraView(view);
    }
  }, [routePreview, routeScope, routeNodes, canvasSize]);

  useEffect(() => {
    if (!routePreview) return;
    const frame = requestAnimationFrame(() => {
      const canvas = svgRef.current?.closest('.tree-canvas');
      const rect = canvas?.getBoundingClientRect();
      const screen = canvas?.closest('.shell-main')?.getBoundingClientRect();
      if (rect && (rect.top < (screen?.top ?? 0) - 1 || rect.bottom > (screen?.bottom ?? window.innerHeight) + 1)) {
        canvas?.scrollIntoView({ block: 'center', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' });
        routeControlsRef.current?.focus({ preventScroll: true });
      } else {
        const card = planner.containerRef.current?.querySelector('.is-previewed');
        card?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      }
    });
    return () => cancelAnimationFrame(frame);
  }, [routePreview, planner.containerRef]);

  // In Chinese UI, batch-translate hovered node name and mod lines via native catalog + mod templates
  // (async; verify the hover target still matches when late responses arrive).
  useEffect(() => {
    if (!hover) {
      setHoverStats(null);
      setHoverName(null);
      return;
    }
    const raw = (hover.stats ?? []).map(cleanLine);
    if (lang === 'en-US') {
      setHoverStats(raw);
      setHoverName(null);
      return;
    }
    const name = hover.name ?? hover.id;
    let cancelled = false;
    const generation = canvasGeneration.current;
    getBackend()
      .then(b => !cancelled && generation === canvasGeneration.current ? translatePassiveCard(b, hover, raw, lang) : null)
      .then((translated) => {
        if (!translated || cancelled || generation !== canvasGeneration.current) return;
        setHoverName(translated[0] !== name ? translated[0] : null);
        setHoverStats(translated.slice(1));
      })
      .catch(() => {
        if (cancelled || generation !== canvasGeneration.current) return;
        setHoverStats(raw);
        setHoverName(null);
      });
    return () => {
      cancelled = true;
    };
  }, [hover, lang]);

  const ascExtent = useMemo((): ViewBox | null => {
    const cluster = placed.filter((n) => n.ascendancy_id === currentAscId);
    if (!currentAscId || cluster.length === 0) return null;
    const xs = cluster.map((n) => n.x!);
    const ys = cluster.map((n) => n.y!);
    const pad = 700;
    return {
      x: Math.min(...xs) - pad,
      y: Math.min(...ys) - pad,
      w: Math.max(...xs) - Math.min(...xs) + pad * 2,
      h: Math.max(...ys) - Math.min(...ys) + pad * 2,
    };
  }, [placed, currentAscId]);

  useEffect(() => {
    const selected = ascendancyFocus.current;
    if (!selected) return;
    if (selected !== session.character?.ascendancy_name) {
      ascendancyFocus.current = null;
      return;
    }
    if (!ascExtent) return;
    ascendancyFocus.current = null;
    setViewBox(ascExtent);
  }, [ascendancyFocus, ascExtent, session.character?.ascendancy_name]);

  // Preview the full edit (validated or hypothetical over-budget / cross-set route), including dependent refunds.
  useEffect(() => {
    if (!hoverCalcKey || !hoverPlan || session.busy || !session.calc) return;
    let cancelled = false;
    const baselineCalc = session.calc;
    const timer = setTimeout(() => {
      getBackend().then(backend => backend.calculateBuild({ ...hoverPlan.calculationRequest, breakdowns: [] }))
        .then(next => {
          if (cancelled) return;
          setHoverOutcome({
            key: hoverCalcKey,
            diffs: diffStats(baselineCalc.stats, next.stats),
            gain: treeStatDelta(baselineCalc, next, heatStat),
            failed: false,
          });
        }).catch(() => {
          if (!cancelled) setHoverOutcome({ key: hoverCalcKey, diffs: null, gain: null, failed: true });
        });
    }, 300);
    return () => { cancelled = true; clearTimeout(timer); };
  }, [hoverCalcKey, hoverPlan, session.calc, session.busy, heatStat]);

  // Hotkeys S/D/I (or 1/2/3): select inside popover when open; directly allocate or switch hovered travel attribute node.
  useLayoutEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) return;
      // Hover shortcuts belong to the canvas (or the page body when nothing is focused), not tools.
      if (target && target !== document.body && !target.closest('.tree-canvas')) return;
      const choice = ATTRIBUTE_KEYMAP[e.key.toLowerCase()];
      if (!choice) return;
      if (attrPicker) {
        actOnNode(attrPicker.node.skill, 'allocate', choice);
        e.preventDefault();
        return;
      }
      if (hover && isAttrNode(hover)) {
        actOnNode(hover.skill, 'attribute', choice);
        e.preventDefault();
      }
    };
    // Capturing, so that the key is handled (and marked so) before the shell reads 1/2/3 as page numbers.
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [attrPicker, hover, actOnNode]);


  const locateNode = (node: PassiveNode, maxWidth: number) => {
    if (!view) return;
    setHover(null);
    setSideOpen(true);
    setSelectedSkill(node.skill); setAttributeDraft(null); setAttrPicker(null);
    const w = Math.min(view.w, maxWidth), h = w / view.w * view.h;
    setViewBox({ x: node.x! - w / 2, y: node.y! - h / 2, w, h });
  };
  const focusNodeOnTree = (node: PassiveNode) => {
    if (!view) return;
    returnToResults.current = false;
    locateNode(node, 6000);
    svgRef.current?.scrollIntoView({ block: 'center' });
    svgRef.current?.focus({ preventScroll: true });
  };
  const ascendancyPoints = useMemo(() => {
    const shared = previewResult?.allocation.shared ?? [...allocated].filter(id => !owner.has(id));
    if (shared.some(id => !byId.has(id))) return null;
    return shared.filter(id => {
      const node = byId.get(id);
      return node?.ascendancy_id && node.kind !== 'ascendancy_start' && !implicitStarts.has(id);
    }).length;
  }, [previewResult, allocated, owner, byId, implicitStarts]);
  useTreeLocation(focusNode, consumedLocation,
    focusNode?.node === undefined ? undefined : byId.get(focusNode.node), Boolean(view), focusNodeOnTree);
  if (error) return <div className="calc-error">{error}</div>;
  if (!nodes || !view) return <div className="empty-hint">{tt('tree.loading')}</div>;

  const onPanelKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== 'Escape' || (selectedSkill === null && !attrPicker)) return;
    e.preventDefault();
    setAttrPicker(null);
    closeDetails();
  };
  const thirdSetVisible = hasThirdWeaponSet(session) || allocationMode === 3;
  const thirdSetUnlocked = hasThirdWeaponSetUnlocked(session);
  const handleWeaponViewSelect = (selection: TreeWeaponViewSelection) => {
    setEditError(null);
    setAttrPicker(null);
    setAttributeDraft(null);
    if (onWeaponViewSelect) {
      onWeaponViewSelect(selection);
      return;
    }
    if (selection === 1 || selection === 2 || (selection === 3 && thirdSetUnlocked)) {
      session.setWeaponSet(selection);
    }
  };
  const weaponViewEl = (
    <TreeWeaponViewControl
      viewMode={weaponViewMode}
      activeWeaponSet={session.activeWeaponSet}
      hasThirdSet={thirdSetVisible}
      thirdSetUnlocked={thirdSetUnlocked}
      exclusiveCounts={weaponView.exclusiveCounts}
      exclusiveOnly={exclusiveOnly}
      disabled={session.busy}
      lang={lang}
      onSelect={handleWeaponViewSelect}
      onExclusiveOnlyChange={next => onExclusiveOnlyChange?.(next)}
    />
  );
  const modeEl = (
    <label className="tree-allocation-mode">
          {tt('tree.allocationMode')}
          <AppSelectControl aria-label={tt('tree.allocationMode')} value={allocationMode} disabled={session.busy}
            onChange={e => { setEditError(null); setAttrPicker(null); setAttributeDraft(null);
              onAllocationMode(Number(e.target.value) as TreeAllocationMode); }}>
            <option value={0}>{tt('tree.shared')}</option>
            <option value={1}>{tt('tree.set1')}</option>
            <option value={2}>{tt('tree.set2')}</option>
            {thirdSetVisible && (
              <option value={3} disabled={!thirdSetUnlocked}>{tt('tree.set3')}</option>
            )}
          </AppSelectControl>
        </label>
  );
  const searchEl = (
    <TreeNodeSearch query={search} matches={matches} names={nodeNames} socketLabels={socketLabels}
      classStarts={classStarts} allocated={allocated} lang={lang} inputRef={searchRef} nextRef={nextHitRef}
      onChange={value => {
        setSearch(value); setSelectedSkill(null); setAttributeDraft(null);
      }}
      onLocate={(node, fromList) => {
        returnToResults.current = fromList;
        focusDetailsRef.current = true;
        locateNode(node, fromList ? 6000 : 14000);
      }} />
  );
  const classEl = (
    <label className="tree-asc-picker">
          {tt('build.class')}
          <AppSelectControl
            value={session.character?.class_name ?? ''}
            disabled={session.busy}
            onChange={async (e) => {
              const nextClass = e.target.value;
              const valid = captureAction();
              if (session.hasBuildContent && !await dialogs.confirm(tt('build.confirmClassChange'))) return;
              if (valid()) session.newBuild(nextClass, '');
            }}
          >
            {(session.treeMeta?.classes ?? []).map((c) => (
              <option key={c.name} value={c.name}>
                {classDisplayName(session.classNames, c.name, lang, 'classes')}
              </option>
            ))}
          </AppSelectControl>
        </label>
  );
  const ascEl = (
    <label className="tree-asc-picker">
          {tt('tree.ascendancy')}
          <AppSelectControl
            value={session.character?.ascendancy_name ?? ''}
            disabled={session.busy}
            onChange={event => {
              const nextAscendancy = event.target.value;
              ascendancyFocus.current = nextAscendancy || null;
              session.setCharacter({ ascendancy_name: nextAscendancy });
            }}
          >
            <option value="">{tt('build.none')}</option>
            {(session.treeMeta?.classes ?? [])
              .find((c) => c.name === session.character?.class_name)
              ?.ascendancies?.map((a) => (
                <option key={a.id} value={a.name}>
                  {classDisplayName(session.classNames, a.name, lang, 'ascendancies')}
                </option>
              ))}
          </AppSelectControl>
        </label>
  );
  const focusAscEl = ascExtent && (
    <AppButton onClick={() => setViewBox(ascExtent)}>{tt('tree.focusAsc')}</AppButton>
  );
  const resetEl = (
    <AppButton onClick={() => setViewBox(null)}>{tt('tree.reset')}</AppButton>
  );
  const countEl = <TreePointSummary current={pointSummary} preview={preview} ascendancy={ascendancyPoints}
    invalidReason={isImportProblem(preview?.reason) ? '' : treeEditError(preview?.reason ?? null, lang)} lang={lang} />;
  const hoverOwnership = hover ? (() => {
    const set = owner.get(hover.skill);
    if (set !== undefined) {
      const setLabel = set === 1 ? tt('tree.set1') : set === 2 ? tt('tree.set2') : tt('tree.set3');
      const hidden = !weaponView.visibleOwner.has(hover.skill);
      return {
        set,
        hidden,
        label: hidden ? `${setLabel} · ${tt('tree.hiddenInView')}` : setLabel,
      };
    }
    if (allocated.has(hover.skill)) {
      const hidden = !weaponView.visibleAllocated.has(hover.skill);
      return {
        hidden,
        label: hidden ? `${tt('tree.shared')} · ${tt('tree.hiddenInView')}` : tt('tree.shared'),
      };
    }
    return null;
  })() : null;
  const routeScale = Math.min(canvasSize.width / view.w, canvasSize.height / view.h);
  const heatmapActive = Boolean(heatStat && heatData);
  const hasTreeArt = Boolean(artManifest && treeFramesReady && !heatmapActive);
  const canvasEl = (
    // Drag moves and ends are handled on the canvas: once the shield covers the SVG, or if the captured
    // node is removed mid-drag, the next pointer events reach the shield instead of the SVG.
    <div className={`tree-canvas${hasTreeArt ? ' has-tree-art' : ''}`} data-route-scope={routePreview ? routeScope ?? 'all' : undefined}
      onPointerMove={onPointerMove}
      onPointerUp={e => finishDrag(e)}
      onPointerCancel={e => finishDrag(e, true)}
      onLostPointerCapture={e => finishDrag(e, true)}>
        {artManifest && treeFramesReady && (
          <TreeArtCanvas
            ref={artCanvasRef}
            manifest={artManifest}
            placed={placed}
            edges={treeEdges}
            allocated={allocated}
            visualAllocated={visualAllocated}
            jewels={session.jewels}
            owner={owner}
            weaponView={weaponView}
            view={view}
            canvasSize={canvasSize}
            className={session.character?.class_name}
            ascendancyId={currentAscId}
            ascExtent={ascExtent}
            heatmapActive={heatmapActive}
          />
        )}
        <svg
          ref={attachSvg}
          tabIndex={-1}
          viewBox={`${view.x} ${view.y} ${view.w} ${view.h}`}
          onWheel={onWheel}
          onPointerDown={onPointerDown}
          role="img"
          aria-label={tt('tree.title')}
        >
          <g ref={sceneRef} className="tree-scene">
          {ascExtent && (
            <circle
              className="asc-backdrop"
              cx={ascExtent.x + ascExtent.w / 2}
              cy={ascExtent.y + ascExtent.h / 2}
              r={Math.max(ascExtent.w, ascExtent.h) / 2}
            />
          )}
          {(treeEffects?.rings ?? []).filter(ring => ring.source === (jewelSocket ?? selectedSkill)).map(ring => {
            const center = byId.get(ring.center);
            if (center?.x === undefined || center.y === undefined) return null;
            const circle = (r: number) => `M ${center.x! + r} ${center.y} a ${r} ${r} 0 1 0 ${-2 * r} 0 a ${r} ${r} 0 1 0 ${2 * r} 0`;
            return <path key={`${ring.source}:${ring.center}`} className="jewel-radius" data-jewel-source={ring.source}
              fillRule="evenodd" d={`${circle(ring.outer)} ${ring.inner > 0 ? circle(ring.inner) : ''}`} />;
          })}
          {edgesEl}
          {planEdgesEl}
          {previewEdgesEl}
          {nodesEl}
          {weaponBadgesEl}
          <TreeLandmarks placed={placed} classStarts={classStarts} selected={selectedNode} scale={routeScale}
            names={nodeNames} socketLabels={socketLabels} jewelLabel={tt('tree.jewel')} />
          {plannedNodes && routeScale > 0 && <g className="tree-route-markers" aria-hidden="true">
            {(['add', 'remove'] as const).flatMap(scope => routeNodes[scope].map(node =>
              <g key={node.skill} data-route-node={node.skill} data-change={scope}
                transform={`translate(${node.x} ${node.y}) scale(${1 / routeScale})`}>
                <circle r="9" />
                <path d={scope === 'add' ? 'M -4 0 H 4 M 0 -4 V 4' : 'M -4 0 H 4'} />
              </g>))}
          </g>}
          </g>
        </svg>
        {routePreview && (routeNodes.add.length > 0 || routeNodes.remove.length > 0) && <div className="tree-route-preview" ref={routeControlsRef} role="group" tabIndex={-1} aria-label={routeText.routePreview}>
          <strong>{routeText.routePreview}</strong>
          <div className="tree-route-scope">
            {(['all', 'add', 'remove'] as const).filter(scope => scope === 'all' || routeNodes[scope].length > 0).map(scope =>
              <AppButton key={scope} aria-pressed={routeScope === scope} data-scope={scope}
                onClick={() => setRouteFocus({ preview: routePreview, scope })}>
                {scope === 'all' ? routeText.focusAll : <>
                  <span aria-hidden="true">{scope === 'add' ? '+' : '−'}</span>
                  {(scope === 'add' ? routeText.addPoints : routeText.refundCount).replace('{count}', String(routeNodes[scope].length))}
                </>}
              </AppButton>)}
          </div>
          <AppButton className="tree-route-back" onClick={() => {
            const trigger = planner.containerRef.current?.querySelector<HTMLButtonElement>('.is-previewed [data-route-preview-trigger]');
            trigger?.scrollIntoView({ block: 'center' });
            trigger?.focus({ preventScroll: true });
          }}>{routeText.backToPlan}</AppButton>
          <AppButton className="tree-route-clear" onClick={() => { svgRef.current?.focus({ preventScroll: true }); planner.clearPreview(); }}>{routeText.clear}</AppButton>
        </div>}
        <div className="tree-drag-shield" aria-hidden="true" />
        {hover && !attrPicker && (
          <TreeTooltip
            node={hover}
            name={hoverName}
            ownership={hoverOwnership}
            stats={treeHoverLines(hoverStats ?? [], session.attributeChoices[String(hover.skill)], lang)}
            pos={hoverPos}
            canvasRef={svgRef}
            onPointerEnter={keepHover}
            onPointerLeave={leaveHover}
            onFocus={focusHover}
            onBlur={blurHover}
            benefit={(
              <TreeTooltipBenefit
                node={hover}
                allocated={allocated.has(hover.skill)}
                opensJewelEditor={hoverOpensJewel}
                startSkill={startSkill}
                preview={hoverPreview}
                plan={hoverPlan}
                diffs={activeHoverOutcome?.diffs ?? null}
                heatStat={heatStat}
                heatGain={activeHoverOutcome?.gain ?? null}
                calcFailed={activeHoverOutcome?.failed ?? false}
                hasBaseline={Boolean(session.calc)}
                hasEditRequest={Boolean(editRequest)}
                sessionBusy={session.busy}
                lang={lang}
              />
            )}
          />
        )}
        {attrPicker && (
          <div
            className="attr-picker"
            role="menu"
            style={{ left: attrPicker.x + 10, top: attrPicker.y + 10 }}
          >
            <div className="attr-picker-title">{tt('tree.attrPick')}</div>
            {(['str', 'dex', 'int'] as AttributeChoice[]).map((choice) => (
              <AppButton
                key={choice}
                role="menuitem"
                className={`attr-choice attr-${choice}`}
                disabled={session.busy}
                onClick={() => actOnNode(attrPicker.node.skill, 'allocate', choice)}
              >
                {tt(`tree.attr.${choice}` as Parameters<typeof tt>[0])}
                <kbd>{choice === 'str' ? 'S' : choice === 'dex' ? 'D' : 'I'}</kbd>
              </AppButton>
            ))}
            <AppButton className="attr-cancel" aria-label={tt('tree.closeDetails')}
              onClick={() => setAttrPicker(null)}>
              ×
            </AppButton>
          </div>
        )}
        {!routePreview && !currentAscId &&
          ((session.treeMeta?.classes ?? []).find(
            (c) => c.name === session.character?.class_name,
          )?.ascendancies?.length ?? 0) > 0 && (
            <div className="asc-hint">{tt('tree.pickAscHint')}</div>
          )}
      </div>
  );
  const detailsEl = selectedNode && (
        <div className="tree-node-details" ref={detailsRef} tabIndex={-1}
          role="group" aria-label={tt('tree.nodeDetails')} data-skill-id={selectedNode.skill}>
          <header className="tree-node-details-header">
            <h2>{socketLabels.get(selectedNode.skill) ?? displayedDetails[0]}</h2>
            <AppButton onClick={closeDetails}>{tt('tree.closeDetails')}</AppButton>
          </header>
          <p className="tree-node-details-state">
            #{selectedNode.skill} · {tt(selectedAllocated ? 'tree.allocated' : 'tree.notAllocated')}
            {(selectedAllocated || owner.has(selectedNode.skill)) && <> · {tt(owner.get(selectedNode.skill) === 1 ? 'tree.set1' : owner.get(selectedNode.skill) === 2 ? 'tree.set2' : owner.get(selectedNode.skill) === 3 ? 'tree.set3' : 'tree.shared')}</>}
          </p>
          {selectedAllocated && selectedNode.kind === 'jewel_socket' && (
            <p role="status">{socketContents[allocatedSockets.indexOf(selectedNode.skill)] || tt('tree.emptySocket')}</p>
          )}
          <ul className="tree-node-details-stats">
            {displayedDetails.slice(1).map((line, index) => <li key={index}><ValueText text={line} /></li>)}
          </ul>
          {isAttrNode(selectedNode) && (selectedAllocated || selectedNeedsAttribute) && (
            <label className="tree-node-attribute">
              {tt('tree.attributeChoice')}
              <AppSelectControl aria-label={tt('tree.attributeChoice')} disabled={session.busy}
                value={pendingAttribute ?? selectedChoice ?? ''}
                onChange={e => setAttributeDraft({ skill: selectedNode.skill,
                  saved: selectedChoice, choice: e.target.value as AttributeChoice })}>
                <option value="" disabled>{tt('tree.attrUnassigned')}</option>
                {(['str', 'dex', 'int'] as AttributeChoice[]).map(choice => (
                  <option key={choice} value={choice}>
                    {tt(`tree.attr.${choice}` as Parameters<typeof tt>[0])}
                  </option>
                ))}
              </AppSelectControl>
            </label>
          )}
          {!selectedAllocated && selectedPreview?.valid === false && <p className="tree-hint">{tt(nodeUnavailableKey(selectedNode, startSkill, selectedPreview.reason))}</p>}
          {!selectedAllocated && selectedPath.length > 1 && (
            <p className="tree-hint">{tt('tree.allocatePath')} · {selectedPath.length}</p>
          )}
          {selectedAllocated && selectedNode.kind !== 'jewel_socket' && selectedRefundCount > 1 && (
            <p className="tree-hint">{tt('tree.refundPath')} · {selectedRefundCount}</p>
          )}
          {selectedAllocated && selectedNode.kind === 'jewel_socket' && (
            <p className="tree-hint">{tt('tree.refundSocket')}</p>
          )}
          <div className="tree-node-details-actions">
            {selectedAllocated && isAttrNode(selectedNode) && (
              <AppButton disabled={session.busy || !pendingAttribute || pendingAttribute === selectedChoice}
                onClick={() => {
                  actOnNode(selectedNode.skill, 'attribute', pendingAttribute);
                  setAttributeDraft(null);
                }}>
                {tt('tree.applyAttribute')}
              </AppButton>
            )}
            {selectedAllocated ? (
              <AppButton disabled={session.busy || !selectedPreview?.valid} onClick={() => actOnNode(selectedNode.skill, 'refund')}>
                {tt('tree.refund')}
              </AppButton>
            ) : (
              <AppButton disabled={session.busy || !selectedPreview?.valid
                || (selectedNeedsAttribute && !pendingAttribute)}
                onClick={() => actOnNode(selectedNode.skill, 'allocate', pendingAttribute || undefined)}>
                {tt('tree.allocate')}
              </AppButton>
            )}
            {owner.has(selectedNode.skill) && <AppButton disabled={session.busy}
              onClick={() => actOnNode(selectedNode.skill, 'promote')}>{tt('tree.promote')}</AppButton>}
            {selectedAllocated && selectedNode.kind === 'jewel_socket' && (
              <AppButton disabled={session.busy} onClick={() => actOnNode(selectedNode.skill, 'jewel')}>
                {tt('tree.editJewel')}
              </AppButton>
            )}
          </div>
          <TreeNodeChanges request={editRequest} preview={selectedPreview} plan={selectedPlan} baseline={session.calc}
            attributeChoices={selectedAttributeChoices}
            busy={session.busy} allocated={Boolean(selectedAllocated)} lang={lang} />
        </div>
      );
  const warnEl = Boolean(treeEffects?.warnings.length) && <p className="tree-hint" role="status">{tt('tree.jewelSeedMissing')}</p>;
  const powerEl = (
    <NodePowerTable session={session} nodes={nodes ?? []} nodeNames={nodeNames} lang={lang}
        stat={heatStatOptions.includes(reportStat) ? reportStat : defaultReportStat(planner.goal.preset, heatStatOptions)} stats={heatStatOptions}
        onStat={setReportStat}
        onSearch={setReportSearch} visible={sideOpen}
        onFocus={focusNodeOnTree} />
  );
  const draftsEl = Object.keys(session.editorDrafts).filter(key => key.startsWith('jewel:')).map(key => (
        <AppButton key={key} onClick={() => openJewel(Number(key.slice(6)))}>
          {tt('editor.draft')} · {socketLabels.get(Number(key.slice(6))) ?? tt('tree.jewel')}
        </AppButton>
      ));
  const jewelEl = jewelEdit && <TreeJewelEditor session={session} lang={lang} jewelEdit={jewelEdit}
    socketText={socketText} socketLabel={socketLabels.get(jewelEdit.socket)} allocated={allocated.has(jewelEdit.socket)}
    activeRef={activeJewelEdit} onApply={applySocketJewel} onUnallocate={() => actOnNode(jewelEdit.socket, 'refund')}
    onClose={closeJewelEditor} onJewelSearch={onJewelSearch} selectedSkill={selectedSkill} />;
  const socketPicker = allocatedSockets.length > 0 && <AppSelect ariaLabel={tt('tree.chooseSocket')} placeholder={tt('tree.chooseSocket')}
        value={jewelSocket === null ? '' : String(jewelSocket)} disabled={session.busy || importProblem}
        options={allocatedSockets.map((id, index) => ({ value: String(id), label: socketLabels.get(id)!,
          hint: socketContents[index] || tt('tree.emptySocket') }))}
        onChange={value => openJewel(Number(value))} />;
  const toolsBody = (
    <>
      {socketPicker && <div className="tree-side-socket-picker">{socketPicker}</div>}
      {jewelEl}
      {detailsEl}
      {treeEffects?.timeless?.map(group => (
        <TreeTimelessChoices key={group.socket_node} group={group} session={session} lang={lang}
          originalNodes={originalNodes} selected={selectedSkill} allocated={allocated} />
      ))}
      <TreeAttributePanel session={session} lang={lang} allocatedAttrNodes={allocatedAttrNodes} />
      {warnEl}
      {powerEl}
      <TreeOptimizer planner={planner} />
      {draftsEl}
    </>
  );

  const toggleSide = () => {
    if (sideOpen) { setSideOpen(false); return; }
    setSideOpen(true);
    requestAnimationFrame(() => toolsRef.current?.focus({ preventScroll: true }));
  };
  return (
    <section ref={panelRef} className="ui-page tree-panel" aria-labelledby="tree-heading" style={{ '--tree-side-preference': `${sideWidth}rem` } as React.CSSProperties} data-side={sideOpen ? 'open' : 'closed'} onKeyDown={onPanelKeyDown}>
      <h2 id="tree-heading" className="sr-only">{tt('tree.title')}</h2>
      <div className="tree-stage">
        <div ref={trackBarBottom} className="tree-bar tree-bar-top" role="group" aria-label={tt('tree.findAndAllocate')}>
          {weaponViewEl}
          {searchEl}
          {modeEl}
          <TreeHeatmap heat={heat} lang={lang} busy={session.busy} stateVersion={session.stateVersion} />
          {socketPicker && <div className="tree-bar-socket-picker">{socketPicker}</div>}
        </div>
        <AppButton className="tree-side-toggle" aria-expanded={sideOpen} aria-controls="tree-side" onClick={toggleSide}>
          {sideOpen ? <PanelRightClose aria-hidden="true" /> : <PanelRightOpen aria-hidden="true" />}
          {tt('tree.editOptions')}
        </AppButton>
        {(importProblem || disconnectedImport) && <p className="tree-edit-error tree-import-notice" role="status">{tt(importProblem ? 'tree.invalidImport' : 'tree.disconnectedImport')}</p>}
        {editError && !isImportProblem(editError) && <p className="tree-edit-error" role="alert">{treeEditError(editError, lang)}</p>}
        <div className="tree-bar tree-bar-view" role="group" aria-label={tt('tree.viewAndBuild')}>
          <TreeRefundNotice receipt={refundReceipt} session={session} lang={lang} onUndo={() => { session.undoTree(); setRefundReceipt(null); }} />
          {countEl}
          {classEl}
          {ascEl}
          {focusAscEl}
          {resetEl}
          <AppButton disabled={!session.canUndoTree || session.busy} onClick={() => { session.undoTree(); setRefundReceipt(null); }}>
            {tt('tree.undoEdit')}
          </AppButton>
        </div>
        {canvasEl}
      </div>
      {sideOpen && <SidebarResizeHandle panelRef={panelRef} width={sideWidth} label={tt('tree.resizeSidebar')} onCommit={commitSideWidth} />}
      <aside id="tree-side" className="tree-side" hidden={!sideOpen} aria-label={tt('tree.editOptions')}>
        <div className="tree-edit-tools" ref={toolsRef} tabIndex={-1}>
          {toolsBody}
          <details className="tree-legend-help"><summary className="disclosure">{tt('tree.weaponLegend')}</summary><p className="tree-hint">{tt('tree.weaponRules')}</p></details>
        </div>
      </aside>
    </section>
  );
}

function treeEditError(reason: string | null, lang: Lang): string {
  const tt = bindT(lang);
  if (reason === 'passive_point_budget') return tt('tree.pointLimit');
  if (reason === 'weapon_point_budget') return tt('tree.weaponLimit');
  if (reason === 'ascendancy_point_budget') return tt('tree.ascLimit');
  if (reason === 'unsupported_node') return tt('tree.unsupportedNode');
  if (reason === 'stale_edit') return tt('tree.staleEdit');
  if (reason === 'backend_unavailable') return tt('tree.editUnavailable');
  if (reason === 'protected_root') return tt('tree.currentStart');
  if (reason === 'wrong_weapon_set') return tt('tree.wrongSet');
  if (reason === 'third_weapon_set_locked') return tt('tree.thirdSetLocked');
  if (isDisconnectedTree(reason)) return tt('tree.disconnectedImport');
  if (isInvalidTreeAllocation(reason)) return tt('tree.invalidImport');
  return tt('tree.noLegalPath');
}
