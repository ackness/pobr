<a id="pobr-wasm-package"></a>

# PoBR WASM Standalone Package & Developer SDK

`pobr-wasm-v<version>-web.tar.gz` ships the PoBR calculation kernel, a zero-dependency
universal ESM Developer SDK (`sdk.mjs` + `sdk.d.ts`), raw `wasm-bindgen` bindings
(`pobr_wasm.js` + `pobr_wasm.d.ts`), full JSON contract types (`api-types.ts` + `generated/*.ts`),
the matching game data pack (`pobr-data.json.gz`), a runnable example (`example.mjs`),
the `use-pobr-wasm` skill (`skills/use-pobr-wasm/`), and the PoBR license.

It is designed for developers embedding PoBR's Path of Exile 2 calculation engine into
custom calculators, build sites, CLI tools, bots, backends, Web Workers, or Cloudflare Workers
without Lua, Rust, or the PoBR web frontend.

<a id="download-and-run"></a>

## Download & Verify

Download `pobr-wasm-v<version>-web.tar.gz` and `SHA256SUMS` from a chosen
[GitHub Release](https://github.com/ackness/pobr/releases), verify checksums, and extract
keeping the directory layout intact (Node.js 22+, Bun, or Deno):

```bash
sha256sum -c SHA256SUMS --ignore-missing
tar -xzf pobr-wasm-v<version>-web.tar.gz
cd pobr-wasm-v<version>-web
node example.mjs
# Or calculate a UTF-8 file containing a PoB2 build code:
node example.mjs --build-code build.txt
```

`manifest.json` records `packageVersion`, `schemaVersion`, `dataVersion`, `dataRuntimeIdentity`,
`dataManifestSha256`, `commit`, `build`, `exports`, and the byte size + SHA-256 of every shipped
runtime file (`pobr_wasm.js`, `pobr_wasm_bg.wasm`, `sdk.mjs`, `pobr-data.json.gz`).

Package entry points in `package.json` (`"type": "module"`):

| Subpath | Target | Purpose |
| --- | --- | --- |
| `.` / `./sdk` | `./sdk.mjs` + `./sdk.d.ts` | Universal Developer SDK (`createPobrEngine`, `PobrEngine`, `PobrBuild`, `PobrApiError`) |
| `./raw` / `./pobr_wasm.js` | `./pobr_wasm.js` + `./pobr_wasm.d.ts` | Raw `wasm-pack --target web` bindings (100% backward-compatible) |
| `./data` / `./pobr-data.json.gz` | `./pobr-data.json.gz` | Matching compressed game data snapshot (`{ version, files, digests }`) |
| `./types` / `./api-types.ts` | `./api-types.ts` | Generated TypeScript JSON contract types |
| `./manifest.json` | `./manifest.json` | Package, schema, and file integrity manifest |

## Quick Start

### Node.js / Bun / Deno (Zero-Config)

`createPobrEngine()` automatically reads sibling `pobr_wasm_bg.wasm` (`initSync`),
decompresses `pobr-data.json.gz`, verifies every schema-3 file digest natively, and initializes
the engine in one line:

```js
import { createPobrEngine, getStat } from './sdk.mjs';

const engine = await createPobrEngine();
const report = engine.inspectBuild(
  { character: { class_name: 'Warrior', level: 90 } },
  { breakdown: ['Life'], attribution: ['Life', 'TotalDPS'] },
);

console.log({
  schema: engine.schemaVersion,
  data: engine.dataInfo().data_version,
  life: getStat(report.calculation, 'Life'),
  unsupported: report.calculation.unsupported_modifiers,
  itemErrors: report.calculation.item_errors,
});
```

### Browser / Vite / Web Worker

Serve the extracted runtime files over HTTP(S) with `.wasm` as `application/wasm` and
`pobr-data.json.gz` as `application/gzip` (without `Content-Encoding: gzip`, or let the CDN
decompress transparently — the SDK inspects gzip magic bytes automatically). Run heavy
calculations inside a Web Worker to keep the UI thread responsive:

```js
import { createPobrEngine } from './sdk.mjs';

const engine = await createPobrEngine({
  baseUrl: new URL('/pobr-wasm/', self.location.origin),
  defaultLocale: 'en-US',
});

const result = engine.calculateBuild({
  character: { class_name: 'Sorceress', level: 90 },
  breakdowns: [],
});
```

### Cloudflare Workers

Cloudflare Workers disallow runtime `WebAssembly.compile` from raw bytes, so import the
precompiled `WebAssembly.Module` statically and pass `pobr-data.json.gz` from Assets, R2, or KV:

```js
import wasmModule from './pobr_wasm_bg.wasm';
import * as rawWasm from './pobr_wasm.js';
import { createPobrEngine } from './sdk.mjs';

let enginePromise;

export default {
  async fetch(request, env) {
    enginePromise ??= env.ASSETS.fetch(new URL('/pobr-data.json.gz', request.url))
      .then(res => createPobrEngine({
        wasmModule: rawWasm,
        wasm: wasmModule,
        dataPack: res,
      }));
    const engine = await enginePromise;
    const { pob_code } = await request.json();
    return Response.json(engine.calculateBuild({ pob_code, breakdowns: [] }));
  },
};
```

## Recipes

### Stateful Incremental Build Calculator (`PobrBuild`)

`engine.openBuild(source, options?)` accepts a PoB2 share code, a `.build` / WeGame JSON string
or object, a web/CLI `SavedSession` v1 object, a `BuildState`, a decoded `BuildJson`, or a
`CalculateBuildRequest`. Edits go through Rust's incremental `applyBuildPatchJson` session,
reusing already-parsed items and passive trees across tweaks:

```js
const build = engine.openBuild(pobCode, { breakdowns: [] });
try {
  build.setCalcOptions({ enemy_tier: 'pinnacle', mode_effective: true });
  build.equipItem('ring1', [
    'Rarity: RARE',
    'Storm Loop',
    'Iron Ring',
    '--------',
    '+60 to maximum Life',
  ].join('\n'));
  build.setTree([...build.state.allocatedNodes], build.state.attributeChoices);
  build.setSkills(build.state.socketGroups, 0);
  build.setCustomModifiers(['+100 to maximum Life']);

  console.log('Life:', build.stat('Life'), 'TotalDPS:', build.stat('TotalDPS'));

  // Export back to PoB2 share code, PoE2 .build files, or pobr.win SavedSession v1
  const shareCode = build.encode();
  const plannerExport = build.encodeBuildFile('MyBuild');
  const savedSession = build.toSavedSession('tuned for pinnacle');
} finally {
  build.dispose(); // or use `using build = engine.openBuild(...)` in Node 22+
}
```

Multiple `PobrBuild` handles (or `build.clone()`) can coexist safely: if another handle takes over
the WASM runtime's active edit session, the SDK transparently rebases on the next edit.

### Batch Variant Evaluation (`optimizeVariants`)

Evaluate up to 512 candidate changes (gems, items, jewels, flasks, socket groups, passive nodes,
or modifier text) against one baseline in a single WASM call:

```js
const comparison = build.optimizeVariants(
  [
    { label: '+100 Life', extra_modifiers: ['+100 to maximum Life'] },
    { label: '15% more Damage', extra_modifiers: ['15% more Damage'] },
    { label: 'Swap Ring 1', set_items: [{ slot: 'ring1', text: candidateRingText }] },
  ],
  ['TotalDPS', 'CombinedDPS', 'Life', 'TotalEHP'],
);

for (const row of comparison.variants) {
  console.log(row.label, row.stats, row.error);
}
```

### Build Planning, Optimization & Offline Trade Helpers

Both `PobrEngine` (all 17 planners) and `PobrBuild` (14 stateful helpers that auto-inject
`this.toRequest()`) expose typed convenience wrappers over `planJson` — zero extra runtime
dependencies and zero raw `{ kind, ... }` boilerplate:

```js
const build = engine.openBuild(pobCode, { breakdowns: [] });
try {
  // Support gem beam search & targeted comparison
  const supports = build.optimizeSupports({ objective_preset: 'dps', capacity: 5 });
  const cmpSupports = build.compareSupports(['SupportRapidAttacksPlayer', 'SupportElementalArmamentPlayer']);

  // Connected passive tree & gem upgrade planners
  const passives = build.planPassives({ points: 3, mode: 'allocate', objective_preset: 'balanced' });
  const gemUpgrades = build.planGemUpgrades({ objective_preset: 'dps' });

  // Slot fitting, offline trade weights, scoring, and official intl/cn search URLs
  const fit = build.fitEquipment(candidateRingText);
  const weights = build.tradeWeights('ring1', { objective_preset: 'dps' });
  const scored = build.scoreTradeItems([candidateRingText], weights.weighted);
  const tradeUrl = build.buildTradeUrl('ring1', { realm: 'intl' });
  const gemUrl = engine.buildGemTradeUrl({
    league: 'Forbidden Rites',
    gem: { name: 'Ice Shot', level: 20, quality: 20 },
  });

  // Side-by-side build diff & relevant config resolution
  const alt = build.clone();
  alt.setCustomModifiers(['+100 to maximum Life']);
  const diff = build.compareWith(alt, { basis: 'own', include_structural_diff: true });
  const config = build.resolveConfig({ all_options: false });
  alt.dispose();

  // Lossless item base drafting & line editing (preserves {tags} & EOLs)
  const draft = engine.craftBaseText({ base_name: 'Iron Ring', rarity: 'RARE', item_level: 82 });
  const edited = engine.editItemLines({ text: draft.text, added: ['+60 to maximum Life'] });

  console.log({
    topSupports: supports.plans[0]?.supports.map(g => g.skill_id),
    topPassive: passives.plans[0]?.allocate,
    bestFit: fit.positions[0]?.slot,
    tradeUrl: tradeUrl.url,
    gemUrl: gemUrl.url,
    lifeDiff: diff.stats.find(s => s.id === 'Life')?.delta,
    relevantConfigCount: config.visible_vars.length,
    crafted: edited.text,
  });
} finally {
  build.dispose();
}
```

### Custom Data & Overlay Adapter

Supply custom packs (`URL`, `Response`, `ArrayBuffer`, `Uint8Array`, or `{ version, files }`),
patch overlays, or subset fixtures for testing:

```js
// 1. Add non-destructive patch/* overrides while keeping schema-3 SHA-256 verification on:
const patched = await createPobrEngine({
  dataOverlay: {
    'patch/base/stats.json': JSON.stringify(customStatPatch),
  },
});

// 2. Replace a sealed file directly or pass a custom subset map (opt out of manifest SHA-256):
const custom = await createPobrEngine({
  dataFiles: customFilesMap,
  verifyIntegrity: false,
});

// 3. Hot-swap data into an existing engine instance:
await custom.reloadData({ dataPack: newPackUint8Array, verifyIntegrity: true });
```

### Structured Errors (`PobrApiError`) & Diagnostics

Every WASM domain failure throws `PobrApiError` (`instanceof Error`) with `code`, `message`,
optional `slot`, `exportName`, and `raw`:

```js
import { PobrApiError } from './sdk.mjs';

try {
  engine.decodeBuild(userInput);
} catch (err) {
  if (err instanceof PobrApiError) {
    console.error(err.code, err.message, err.slot ?? '');
  }
}
```

Always preserve `unsupported_modifiers`, `item_errors`, and `provenance` (`engine_version`,
`data_version`, `data_sha256`) in your UI, logs, or bug reports. An unchanged `schemaVersion`
does not imply identical game formulas or complete PoB2 mechanic coverage.

## Complete API Index (All 56 WASM Exports)

All methods on `PobrEngine` are synchronous after `await createPobrEngine()` (except
`reloadData()`). Pass `engine.callRawJson(exportName, ...args)` or access `engine.raw` directly
to call any raw or future WASM export without waiting on an SDK update.

- **Lifecycle & Meta (7):** `schemaVersion` (`schemaVersion`), `dataInfo()` (`dataInfo`),
  `isDataReady()` (`isDataReady`), plus bootstrap staging (`stageDataFile`, `stageDataBytes`,
  `initStagedData`, `initStagedDataVerified`).
- **Decode / Encode / Import / Loadouts (8):** `decodeBuild` (`decodeBuildJson`),
  `encodeBuild` (`encodeBuildJson`), `decodeBuildLoadout` (`decodeBuildLoadoutJson`),
  `manageLoadout` (`manageLoadoutJson`), `decodeBuildFile` (`decodeBuildFileJson`),
  `encodeBuildFile` (`encodeBuildFileJson`), `importTradeItems` (`importTradeItemsJson`),
  `importPartyMember` (`importPartyMemberJson`).
- **Calculation, Incremental Session & Analysis (11):** `calculate` (`calculateJson`),
  `calculateBuild` (`calculateBuildJson`), `startBuildSession` (`startBuildSessionJson`),
  `applyBuildPatch` (`applyBuildPatchJson`), `skillMetrics` (`skillMetricsJson`),
  `breakdownDescriptors` (`breakdownDescriptorsJson`), `attribution` (`attributionJson`),
  `lineUsage` (`lineUsageJson`), `nodePower` (`nodePowerJson`),
  `optimizeVariants` (`optimizeVariantsJson`), `plan` (`planJson`).
- **Items / Crafting / Runes / Supports (9):** `classifyItemLines` (`classifyItemLinesJson`),
  `runeCatalog` (`runeCatalogJson`), `itemAugmentInfo` (`itemAugmentInfoJson`),
  `reforgeRunes` (`reforgeRunesJson`), `uniqueCatalog` (`uniqueCatalogJson`),
  `uniqueItemDraft` (`uniqueItemDraftJson`), `itemCraftingCatalog` (`itemCraftingCatalogJson`),
  `normalizeItemDraft` (`normalizeItemDraftJson`),
  `supportGroupsCompatible` (`supportGroupsCompatibleJson`).
- **Passive Tree (3):** `previewTreeEdit` (`previewTreeEditJson`),
  `reconcileJewelAllocation` (`reconcileJewelAllocationJson`),
  `checkTreeConnectivity` (`checkTreeConnectivityJson`).
- **Catalogs (11):** `displayCatalog` (`displayCatalogJson`), `gemCatalog` (`gemCatalogJson`),
  `minionCatalog` (`minionCatalogJson`), `tradeCatalog` (`tradeCatalogJson`),
  `jewelBases` (`jewelBasesJson`), `passiveTree` (`passiveTreeJson`),
  `passiveTreeMeta` (`passiveTreeMetaJson`), `configOptions` (`configOptionsJson`),
  `enemyPresets` (`enemyPresetsJson`), `classNames` (`classNamesJson`),
  `gemDescriptions` (`gemDescriptionsJson`).
- **i18n (7):** `availableLocales` (`availableLocales`), `gameName` (`gameName`),
  `translateLines` (`translateLines`), `translateLinesDetailed` (`translateLinesDetailed`),
  `parseLocalizedLines` (`parseLocalizedLines`),
  `localizeLinesDetailed` (`localizeLinesDetailedJson`),
  `localizeNamesDetailed` (`localizeNamesDetailedJson`).
- **Typed Planners (17 helpers backed by `planJson`):**
  - On `PobrEngine`: `optimizeSupports`, `compareSupports`, `planPassives`, `planJewelPassives`,
    `planEquipment`, `fitEquipment`, `tradeWeights`, `optimizeTradeAffixes`, `scoreTradeItems`,
    `tradePriority`, `planGemUpgrades`, `buildTradeUrl`, `buildGemTradeUrl`, `compareBuilds`,
    `craftBaseText`, `editItemLines`, `resolveConfig`.
  - Stateful on `PobrBuild` (14 helpers auto-injecting live `this.toRequest()`):
    `optimizeSupports`, `compareSupports`, `planPassives`, `planJewelPassives`, `planEquipment`,
    `fitEquipment`, `tradeWeights`, `optimizeTradeAffixes`, `scoreTradeItems`, `tradePriority`,
    `planGemUpgrades`, `buildTradeUrl`, `compareWith`, `resolveConfig`.
- **High-Level Helpers:** `openBuild(source?, options?) -> PobrBuild`,
  `inspectBuild(source, options?)`, `callRawJson(exportName, ...args)`, `raw`, `reloadData(options)`.

<a id="agent-skill-and-browsernodejs-api"></a>

## Skill Bundle & Detailed API Reference

The archive ships `skills/use-pobr-wasm/`. Copy that directory into a skill path to use
`use-pobr-wasm` with coding tools; pass `--package <dir>` when invoking its demo script outside
the extracted package directory.

See `skills/use-pobr-wasm/references/api.md` inside the archive — or the repository originals
[SKILL.md](https://github.com/ackness/pobr/blob/master/.agents/skills/use-pobr-wasm/SKILL.md) and
[API Reference](https://github.com/ackness/pobr/blob/master/.agents/skills/use-pobr-wasm/references/api.md) —
for exact signatures and payloads of all 56 WASM exports. `sdk.d.ts` re-exports all types from
`api-types.ts` and its 8 generated files (`generated/*.ts`: `analysis`, `build`, `calculation`,
`catalog`, `dataInfo`, `request`, `session`, `tree`).

<a id="build-and-release-maintenance"></a>

## Build & Release Maintenance

In a checkout prepared with `mise run setup` and `mise run data:prepare`, run:

```bash
mise run web build-wasm
mise run web sync-data
mise run web package-wasm
mise run web smoke-wasm-package
```

Outputs are written to `.cache/wasm-release/` (`pobr-wasm-v<ver>-web.tar.gz`, `wasm-size.json`,
`wasm-size.md`, `SHA256SUMS`). Packaging reuses the existing WASM build and Web data manifest
(including shared overlays and i18n, excluding UI assets, art, reference builds, and audit
reports) and never rebuilds or downloads automatically.

- `build-wasm` compiles with the `wasm-release` profile (`opt-level = "s"`, full LTO,
  `codegen-units = 1`) and skips recompilation when source fingerprints, tool versions, Cargo
  config, binding hashes, and compiled schema are unchanged (`--force` rebuilds cleanly).
- `package-wasm` re-verifies the build receipt, generated bindings, compiled schema, synced data
  bytes (including v3 `prepared-receipt.json` freshness), root-relative pack paths and outer
  `digests` SHA-256 entries inside `pobr-data.json.gz`, and every exported file declared in the
  tarball's `package.json`.
- `smoke-wasm-package` verifies `SHA256SUMS`, `manifest.json` file digests, `package.json`
  exports, raw `example.mjs` / `demo.mjs`, and an isolated end-to-end Developer SDK test suite.
- For narrow runtime candidate verification against a materialized candidate root (without
  loading the tarball's bundled `pobr-data.json.gz`), run:

```bash
node web/scripts/smoke-runtime-candidate.mjs --package <wasm-release-dir> --data <materialized-root> --expected-runtime <release.runtime_identity> --out <fresh-receipt.json>
```

- Pushing a `v*` tag triggers [release.yml](https://github.com/ackness/pobr/blob/master/.github/workflows/release.yml),
  which attaches `pobr-wasm-v<ver>-web.tar.gz`, `wasm-size.json`, `wasm-size.md`, and `SHA256SUMS`
  to the GitHub Release after all Rust, Web, and smoke gates pass.
- Size reports compare WASM + JS + compressed data against the pinned historical snapshot in
  `devs/ci/pob-web-wasm-size-baseline.json` (disk/transfer sizes only, not runtime memory or
  numerical parity). Run unit tests with:

```bash
mise exec -- node --test web/scripts/package-wasm.test.mjs web/scripts/wasm-sdk.test.mjs
```

See [development-workflow.md](https://github.com/ackness/pobr/blob/master/docs/development-workflow.md)
for caching and local dev workflows.

<a id="web-data-load-comparison"></a>

### Web Data Load Comparison: Per-File Snapshot vs Compact Pack

`web/scripts/bench-web-load.mjs` benchmarks the built Web app in fresh headless Chromium (cold
HTTP and code cache) comparing `sync-data` per-file snapshots (current production path) against
`syncRelease` compact packs (`POBR_RUNTIME_PACK`, 3 blocks) across host, 4x CPU throttle, and
Fast 4G profiles:

```bash
mise run web build-wasm && mise run web sync-data && pnpm --dir web exec vite build
python3 -m pipeline.runtime.runtime_pack build --data data --out .cache/runtime-pack
node web/scripts/bench-web-load.mjs --pack .cache/runtime-pack/player --iterations 7 [--profiles host,4g]
```

Medians of 7 runs on Linux dev host (2026-11-05, Ryzen 9 7950X3D, Playwright Chromium 1248,
data `0.5.5.5`, compact `release_id` `9932ea87...`; relative deltas matter more than absolutes):

| Profile | Mode | First result | Splash gone | First calc | Second calc | Transfer | Data transfer | Raw data | Requests | Peak PSS | Steady PSS |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Host | Per-file | 1.10 s | 1.04 s | 60 ms | 9 ms | 8.29 MB | 4.73 MB | 72.1 MB | 97 | 594 MB | 467 MB |
| Host | Compact | 1.43 s | 1.36 s | 61 ms | 8 ms | 7.55 MB | 3.98 MB | 48.8 MB | 14 | 585 MB | 440 MB |
| CPU 4x | Per-file | 1.63 s | 1.56 s | 72 ms | 39 ms | 8.29 MB | 4.73 MB | 72.1 MB | 97 | 564 MB | 466 MB |
| CPU 4x | Compact | 1.96 s | 1.89 s | 75 ms | 41 ms | 7.55 MB | 3.98 MB | 48.8 MB | 14 | 599 MB | 442 MB |
| 4G | Per-file | 10.12 s | 10.07 s | 58 ms | 7 ms | 8.29 MB | 4.73 MB | 72.1 MB | 97 | 567 MB | 466 MB |
| 4G | Compact | 9.88 s | 9.82 s | 64 ms | 7 ms | 7.55 MB | 3.98 MB | 48.8 MB | 14 | 537 MB | 423 MB |
| CPU 4x + 4G | Per-file | 10.57 s | 10.50 s | 69 ms | 35 ms | 8.29 MB | 4.73 MB | 72.1 MB | 97 | 591 MB | 499 MB |
| CPU 4x + 4G | Compact | 10.34 s | 10.28 s | 57 ms | 36 ms | 7.55 MB | 3.98 MB | 48.8 MB | 14 | 544 MB | 457 MB |

Decision: keep per-file snapshots in production Web deployments. Compact packs save ~9% data
transfer and ~6–8% steady PSS, but are ~20–30% slower on fast networks due to sequential
block-wide `JSON.parse` + re-encode + SHA-256 (only ~2% faster on 4G), break per-file
incremental cache reuse on patch updates, and currently omit full secondary-locale name/affix
tables.
