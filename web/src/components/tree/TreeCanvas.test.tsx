import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { PassiveJewelState, PassiveNode } from '../../api/types';
import type { TreeConnectivityRequest } from '../../api/backend';
import type { BuildSession } from '../../hooks/useBuildSession';
import { SHEET_RETRY_COOLDOWN_MS, setArtManifestForTest, type ArtManifest } from '../../lib/artAtlas';
import { buildPassiveGraph } from '../../lib/passiveGraph';
import { TreeCanvas } from './TreeCanvas';
import type { TreeOptimizerState } from './TreeOptimizer';

const ui = vi.hoisted(() => ({
  connectivity: vi.fn<(req: TreeConnectivityRequest) => Promise<{ disconnected: boolean; free_nodes: number[] }>>(),
  previewTreeEdit: vi.fn(async () => ({ valid: false, reason: 'no_legal_path', result: null })),
  onLocate: undefined as ((node: PassiveNode, fromList: boolean) => void) | undefined,
  onNodeClick: undefined as ((node: PassiveNode, event: React.MouseEvent) => void) | undefined,
  passiveTreeEdgesCalls: 0,
}));

const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../../testing/hookHarness');
  return createHookHarness({
    refs: true,
    memo: 'deps',
    callback: 'deps',
    effects: { comparison: 'objectIs', cleanup: 'previous' },
    layoutEffect: 'ignore',
  });
});

vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../../api/backend', () => ({
  getBackend: async () => ({
    checkTreeConnectivity: ui.connectivity,
    previewTreeEdit: ui.previewTreeEdit,
    translateLines: async (lines: string[]) => lines,
    translateNames: async (names: { name: string }[]) => names.map(entry => entry.name),
  }),
}));
vi.mock('./useTreeScene', async original => {
  const actual = await original<typeof import('./useTreeScene')>();
  return {
    ...actual,
    useTreeScene: (props: Parameters<typeof actual.useTreeScene>[0]) => {
      ui.onNodeClick = props.handleNodeClick;
      return actual.useTreeScene(props);
    },
  };
});
vi.mock('../../lib/treeGeometry', async original => {
  const actual = await original<typeof import('../../lib/treeGeometry')>();
  return {
    ...actual,
    passiveTreeEdges: (list: PassiveNode[]) => {
      ui.passiveTreeEdgesCalls += 1;
      return actual.passiveTreeEdges(list);
    },
  };
});
vi.mock('../../hooks/useTreeEditPreview', () => ({ useTreeEditPreview: () => null }));
vi.mock('../../hooks/useLocalizedLines', async original => ({
  ...await original<typeof import('../../hooks/useLocalizedLines')>(),
  useItemDisplayNames: (texts: (string | undefined)[]) => texts.map(t => t ?? ''),
}));
vi.mock('./TreeHeatmap', () => ({
  TreeHeatmap: () => null,
  useTreeHeatmap: () => ({ heatStat: '', heatData: null, heatMax: 0, heatStatOptions: ['Life'] }),
}));
vi.mock('./TreeOptimizer', () => ({ TreeOptimizer: () => null }));
vi.mock('./NodePowerTable', () => ({ NodePowerTable: () => null }));
vi.mock('./TreeNodeSearch', () => ({
  TreeNodeSearch: (props: { onLocate: (node: PassiveNode, fromList: boolean) => void }) => {
    ui.onLocate = props.onLocate;
    return null;
  },
}));
vi.mock('./TreeLandmarks', () => ({ TreeLandmarks: () => null }));
vi.mock('./TreeAttributePanel', () => ({ TreeAttributePanel: () => null, allocatedAttributeNodes: () => [] }));
vi.mock('./TreeNodeChanges', () => ({ TreeNodeChanges: () => null }));
vi.mock('./TreeTooltip', () => ({ createTooltipPositionStore: () => ({ set() {}, subscribe: () => () => {}, snapshot: () => ({ x: 0, y: 0 }) }), TreeTooltip: () => null }));
vi.mock('./useTreeHover', () => ({
  useTreeHover: () => ({ hover: null, setHover: vi.fn(), hoverNode: vi.fn(), keepHover: vi.fn(), leaveHover: vi.fn(), onFocus: vi.fn(), onBlur: vi.fn() }),
}));
vi.mock('./useTreeLocation', () => ({ useTreeLocation: () => {} }));
vi.mock('./useTreePanZoom', () => ({
  useTreePanZoom: () => ({
    view: { x: 0, y: 0, w: 1000, h: 1000 },
    canvasSize: { width: 1000, height: 1000 },
    dragRef: { current: null },
    svgRef: { current: null },
    attachSvg: vi.fn(),
    sceneRef: { current: null },
    suppressClickRef: { current: false },
    onWheel: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    finishDrag: vi.fn(),
  }),
}));
vi.mock('../shared/AppDialogs', () => ({ useAppDialogs: () => ({ confirm: vi.fn() }) }));
vi.mock('../shared/useSessionAction', () => ({ useSessionAction: () => () => () => true }));
vi.mock('../shared/AppSelect', () => ({ AppSelect: () => null }));
vi.mock('./SidebarResizeHandle', () => ({ SidebarResizeHandle: () => null }));

const nodes: PassiveNode[] = [
  { skill: 1, id: 'start', name: 'Start', kind: 'normal', x: 0, y: 0, connections: [2, 3] },
  { skill: 2, id: 'set1_node', name: 'Set 1 Node', kind: 'notable', x: 100, y: 0, connections: [1] },
  { skill: 3, id: 'set3_node', name: 'Set 3 Node', kind: 'notable', x: 200, y: 0, connections: [1, 4] },
  { skill: 4, id: 'set3_island', name: 'Set 3 Island', kind: 'notable', x: 300, y: 0, connections: [3] },
];
const graph = buildPassiveGraph(nodes);
const effects: PassiveJewelState = {
  class_starts: { witch: 1 }, allocation_grants: [], nodes: {}, conquered: [], unresolved: [], rings: [], warnings: [],
};
const planner = { expanded: false, goal: { preset: 'dps' }, clearPreview: vi.fn(), containerRef: { current: null } } as unknown as TreeOptimizerState;

function makeSession(thirdExclusive: number[]): BuildSession {
  return {
    treeVersion: '1_0',
    stateVersion: 1,
    busy: false,
    calcError: null,
    calc: { tree_effects: effects },
    character: { class_name: 'Witch', ascendancy_name: '', level: 50 },
    allocatedNodes: [1, 2],
    attributeChoices: {},
    jewels: [],
    editorDrafts: {},
    activeWeaponSet: 1,
    weaponSwap: {
      active: 1,
      alternate_items: [],
      third_items: [],
      exclusive_nodes: [[2], []],
      third_exclusive_nodes: thirdExclusive,
    },
    treeMeta: { tree: '1_0', classes: [{ name: 'Witch', base_str: 7, base_dex: 7, base_int: 30 }] },
    classNames: { classes: {}, ascendancies: {} },
    currentRequest: () => ({ allocated_nodes: [1, 2] }),
    canUndoTree: false,
    undoTree: vi.fn(),
    setEditorDraft: vi.fn(),
  } as unknown as BuildSession;
}

function renderCanvas(
  session: BuildSession,
  lang: 'en-US' | 'zh-CN' = 'en-US',
  routePreview: { plan: { allocate: number[]; deallocate: number[]; goal: string; summary: string; steps: [] } } | null = null,
  viewOpts: { weaponViewMode?: 'active' | 'shared' | 'all'; exclusiveOnly?: boolean } = {},
) {
  hooks.beginRender();
  const html = renderToStaticMarkup(
    <TreeCanvas
      consumedLocation={{ current: undefined }}
      ascendancyFocus={{ current: null }}
      allocationMode={3}
      onAllocationMode={vi.fn()}
      weaponViewMode={viewOpts.weaponViewMode}
      exclusiveOnly={viewOpts.exclusiveOnly}
      session={session}
      lang={lang}
      nodes={nodes}
      originalNodes={nodes}
      nodeNames={new Map()}
      socketLabels={new Map()}
      onSearch={vi.fn()}
      error={null}
      routePreview={routePreview as never}
      graph={graph}
      startSkill={1}
      implicitStarts={new Set([1])}
      grants={[]}
      allocated={new Set(session.allocatedNodes)}
      pointSummary={{ used: 1, max: 50, weapon: [1, 0, session.weaponSwap?.third_exclusive_nodes?.length ?? 0] }}
      importCheckReason={null}
      planner={planner}
      overlayReset={0}
    />,
  );
  hooks.runEffects();
  return html;
}

beforeEach(() => {
  hooks.reset();
  setArtManifestForTest(null);
  ui.onLocate = undefined;
  ui.onNodeClick = undefined;
  ui.passiveTreeEdgesCalls = 0;
  ui.previewTreeEdit.mockReset().mockResolvedValue({ valid: false, reason: 'no_legal_path', result: null });
  ui.connectivity.mockReset().mockResolvedValue({ disconnected: false, free_nodes: [] });
});

afterEach(() => {
  for (const slot of hooks.slots) {
    if (slot && typeof slot === 'object' && 'cleanup' in slot && typeof slot.cleanup === 'function') {
      (slot.cleanup as () => void)();
    }
  }
  hooks.reset();
  setArtManifestForTest(null);
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test('passes third_exclusive_nodes to checkTreeConnectivity and re-queries when Set 3 exclusive nodes change', async () => {
  renderCanvas(makeSession([3]));
  await vi.waitFor(() => expect(ui.connectivity).toHaveBeenCalledTimes(1));
  expect(ui.connectivity).toHaveBeenLastCalledWith(expect.objectContaining({
    allocated: [1, 2],
    exclusive_nodes: [[2], []],
    third_exclusive_nodes: [3],
    root: 1,
  }));

  ui.connectivity.mockResolvedValueOnce({ disconnected: true, free_nodes: [] });
  renderCanvas(makeSession([4]));
  await vi.waitFor(() => expect(ui.connectivity).toHaveBeenCalledTimes(2));
  expect(ui.connectivity).toHaveBeenLastCalledWith(expect.objectContaining({
    third_exclusive_nodes: [4],
  }));
  const updated = renderCanvas(makeSession([4]));
  expect(updated).toContain('tree-import-notice');
});

test('renders Weapon set 3 in node details for Set 3 exclusive nodes and defines .node.node-weapon-3 stroke style', () => {
  const session = makeSession([3]);
  renderCanvas(session, 'zh-CN');
  ui.onLocate?.(nodes[2], false);
  const html = renderCanvas(session, 'zh-CN');
  expect(html).toContain('#3 · 未加点 · 武器组 3');
  expect(html).not.toContain('#3 · 未加点 · 共用');

  const css = readFileSync(join(dirname(fileURLToPath(import.meta.url)), 'tree.css'), 'utf8');
  expect(css).toMatch(/\.node\.node-weapon-3\s*\{[^}]*stroke:/);
  expect(css).toMatch(/\.tree-canvas\.has-tree-art\s+\.node-weapon-1\s*\{[^}]*stroke:/);
  expect(css).toMatch(/\.tree-canvas\.has-tree-art\s+\.node-weapon-2\s*\{[^}]*stroke:/);
  expect(css).toMatch(/\.tree-canvas\.has-tree-art\s+\.node-weapon-3\s*\{[^}]*stroke:/);
  expect(css).toMatch(/\.tree-canvas\.has-tree-art\s+\.tree-edges:not\(\.tree-preview-edges,\s*\.tree-plan-edges\)/);
});

test('keeps SVG fallback visible while tree-frames is loading or failed, and enables .has-tree-art only once loaded', () => {
  vi.useFakeTimers();
  const images: { src: string; onload: (() => void) | null; onerror: (() => void) | null }[] = [];
  class FakeImage {
    src = '';
    decoding = '';
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    constructor() {
      images.push(this);
    }
  }
  vi.stubGlobal('Image', FakeImage);
  vi.stubGlobal('requestAnimationFrame', () => 0);
  vi.stubGlobal('cancelAnimationFrame', () => {});

  const manifest: ArtManifest = {
    schema: 'repoe-art-manifest/v1',
    game: 'poe2',
    game_patch: '1.0.0.5',
    realm: 'international',
    sheets: {
      'tree-frames': { file: 'sheets/tree-frames.webp', url: '/data/h/1111111111111111/art/tree-frames.webp', width: 256, height: 256, bytes: 100, sha256: 'a'.repeat(64) },
    },
    items: {},
    items_by_name: {},
    uniques: {},
    jewel_sockets: {},
    tree: { icons: {}, icons_disabled: {}, frames: {}, backgrounds: {}, masteries_active: {}, masteries_disabled: {}, jewels_fallback: {}, mastery_nodes: {} },
    ui: {},
  };
  setArtManifestForTest(manifest);

  const session = makeSession([]);
  const loadingHtml = renderCanvas(session);
  expect(loadingHtml).not.toContain('has-tree-art');
  expect(loadingHtml).not.toContain('tree-art-canvas');
  expect(images).toHaveLength(1);

  // If tree-frames fails to load, stay cleanly on the SVG fallback.
  images[0].onerror?.();
  const failedHtml = renderCanvas(session);
  expect(failedHtml).not.toContain('has-tree-art');
  expect(failedHtml).not.toContain('tree-art-canvas');

  // After cooldown, remounting retries loading tree-frames and activates .has-tree-art only on onload.
  vi.advanceTimersByTime(SHEET_RETRY_COOLDOWN_MS);
  hooks.reset();
  ui.passiveTreeEdgesCalls = 0;
  renderCanvas(session);
  expect(images).toHaveLength(2);
  images[1].onload?.();
  const readyHtml = renderCanvas(session, 'en-US', {
    plan: { allocate: [3], deallocate: [2], goal: 'dps', summary: '', steps: [] },
  });
  expect(readyHtml).toContain('has-tree-art');
  expect(readyHtml).toContain('tree-art-canvas');
  expect(readyHtml).toContain('tree-edges tree-plan-edges');
  expect(readyHtml).toContain('edge-plan-add');
  expect(readyHtml).toContain('edge-plan-remove');
  // Hoisted passiveTreeEdges runs once for both useTreeScene and TreeArtCanvas, and stays memoized across allocation edits.
  expect(ui.passiveTreeEdgesCalls).toBe(1);
  const updatedSession = { ...session, allocatedNodes: [1, 2, 3] };
  renderCanvas(updatedSession);
  expect(ui.passiveTreeEdgesCalls).toBe(1);
});

test('filters inactive weapon sets off the canvas while supporting shared, merged, and exclusive-only modes', () => {
  const session = makeSession([3]);

  // Default active view (Set 1): Set 1 node is highlighted + badged, Shared node is dimmed, Set 3 node is hidden.
  const activeHtml = renderCanvas(session, 'zh-CN');
  expect(activeHtml).toMatch(/data-skill-id="1"[^>]*class="[^"]*node-allocated node-shared-dim/);
  expect(activeHtml).toMatch(/data-skill-id="2"[^>]*class="[^"]*node-allocated[^"]*node-weapon-1/);
  expect(activeHtml).not.toMatch(/data-skill-id="3"[^>]*class="[^"]*node-weapon-3/);
  expect(activeHtml).toContain('data-weapon-badge="1"');
  expect(activeHtml).not.toContain('data-weapon-badge="3"');

  // Shared-only view: Shared node stays full brightness and all weapon-set badges/classes disappear.
  const sharedHtml = renderCanvas(session, 'zh-CN', null, { weaponViewMode: 'shared' });
  expect(sharedHtml).toMatch(/data-skill-id="1"[^>]*class="[^"]*node-allocated/);
  expect(sharedHtml).not.toContain('node-shared-dim');
  expect(sharedHtml).not.toContain('node-weapon-1');
  expect(sharedHtml).not.toContain('data-weapon-badge=');

  // Merged view: both Set 1 and Set 3 nodes render with badges while Shared node dims.
  const mergedHtml = renderCanvas(session, 'zh-CN', null, { weaponViewMode: 'all' });
  expect(mergedHtml).toMatch(/data-skill-id="1"[^>]*class="[^"]*node-shared-dim/);
  expect(mergedHtml).toMatch(/data-skill-id="2"[^>]*class="[^"]*node-weapon-1/);
  expect(mergedHtml).toMatch(/data-skill-id="3"[^>]*class="[^"]*node-weapon-3/);
  expect(mergedHtml).toContain('data-weapon-badge="1"');
  expect(mergedHtml).toContain('data-weapon-badge="3"');

  // Exclusive-only toggle in active view: hides Shared node completely and leaves only Set 1 highlighted.
  const exclusiveHtml = renderCanvas(session, 'zh-CN', null, { weaponViewMode: 'active', exclusiveOnly: true });
  expect(exclusiveHtml).not.toMatch(/data-skill-id="1"[^>]*class="[^"]*node-allocated/);
  expect(exclusiveHtml).toMatch(/data-skill-id="2"[^>]*class="[^"]*node-allocated[^"]*node-weapon-1/);
  expect(exclusiveHtml).not.toContain('data-weapon-badge="3"');

  // Clicking a hidden shared node in Exclusive-only or a highlighted inactive-set node in Merged
  // inspects its details instead of triggering a blind refund or cross-set promotion.
  ui.onNodeClick?.(nodes[0], { clientX: 0, clientY: 0 } as React.MouseEvent);
  const afterHiddenSharedClick = renderCanvas(session, 'zh-CN', null, { weaponViewMode: 'active', exclusiveOnly: true });
  expect(afterHiddenSharedClick).toContain('data-skill-id="1"');
  expect(afterHiddenSharedClick).toContain('#1 · 已加点 · 共用');
  expect(ui.previewTreeEdit).not.toHaveBeenCalled();

  renderCanvas(session, 'zh-CN', null, { weaponViewMode: 'all' });
  ui.onNodeClick?.(nodes[2], { clientX: 0, clientY: 0 } as React.MouseEvent);
  const afterMergedInactiveClick = renderCanvas(session, 'zh-CN', null, { weaponViewMode: 'all' });
  expect(afterMergedInactiveClick).toContain('#3 · 未加点 · 武器组 3');
  expect(ui.previewTreeEdit).not.toHaveBeenCalled();
});
