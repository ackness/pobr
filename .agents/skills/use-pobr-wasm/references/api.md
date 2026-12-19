# PoBR WASM Developer SDK & Full API Reference

This reference covers the zero-dependency universal ESM Developer SDK (`sdk.mjs` + `sdk.d.ts`)
and all **56 `#[wasm_bindgen]` exports** shipped in `pobr_wasm.js` + `pobr_wasm.d.ts`.

## Package entry points & types

| Import | File | Notes |
| --- | --- | --- |
| `.` / `./sdk` | `sdk.mjs` / `sdk.d.ts` | Recommended Developer SDK (`createPobrEngine`, `PobrEngine`, `PobrBuild`, `PobrApiError`, `getStat`) |
| `./raw` / `./pobr_wasm.js` | `pobr_wasm.js` / `pobr_wasm.d.ts` | Raw `wasm-pack --target web` exports (100% backward-compatible) |
| `./data` / `./pobr-data.json.gz` | `pobr-data.json.gz` | Matching compressed game data snapshot (`{ version, files, digests }`) |
| `./types` / `./api-types.ts` | `api-types.ts` + `generated/*.ts` | Generated JSON contract TypeScript types (`import type`) |

`sdk.d.ts` re-exports every type from `api-types.ts` and `generated/*.ts`.

## Bootstrapping with `createPobrEngine(options?)`

```ts
const engine = await createPobrEngine({
  baseUrl,               // URL | string — directory containing pobr_wasm.js, .wasm, pobr-data.json.gz
  wasm,                  // URL | string | ArrayBuffer | Uint8Array | WebAssembly.Module | Response
  wasmModule,            // Pre-imported `import * as raw from './pobr_wasm.js'` namespace
  dataPack,              // URL | string | ArrayBuffer | Uint8Array | Response | { version?, files } | null | false
  dataFiles,             // Record<string, string | Uint8Array> — custom file map (replaces default pack if dataPack omitted, overlays if both given)
  dataOverlay,           // Record<string, string | Uint8Array> — extra files merged over loaded dataPack (e.g. `patch/base/...`)
  verifyIntegrity: true, // default true: native SHA-256 + initStagedDataVerified (falls back to in-WASM initStagedData); false skips digest check
  expectedSchemaVersion, // optional number — omit to accept schema bumps cleanly; throws PobrApiError on mismatch
  defaultLocale: 'en-US',// default locale used when i18n methods omit `lang`
  forceReload: false,    // re-stage even if isDataReady() is already true
});
```

### Node.js / Bun / Deno

```js
import { createPobrEngine, getStat } from './sdk.mjs';

const engine = await createPobrEngine();
const res = engine.calculateBuild({
  character: { class_name: 'Warrior', level: 90 },
  config_inputs: { 'questInterlude 2Khari CrossingMolten Shrine': false },
  extra_modifiers: ['+100 to maximum Life'],
  breakdowns: [],
});
console.log(getStat(res, 'Life'), res.unsupported_modifiers, res.item_errors);
```

### Browser / Web Worker

Serve `.wasm` as `application/wasm` and `pobr-data.json.gz` over HTTP(S). Both raw gzip and
CDN-decompressed responses are detected automatically via gzip magic bytes (`0x1f 0x8b`).

```js
import { createPobrEngine } from './sdk.mjs';

const engine = await createPobrEngine({
  baseUrl: new URL('/pobr-wasm/', self.location.origin),
});
const info = engine.dataInfo();
```

### Cloudflare Workers

```js
import wasmModule from './pobr_wasm_bg.wasm';
import * as rawWasm from './pobr_wasm.js';
import { createPobrEngine } from './sdk.mjs';

const engine = await createPobrEngine({
  wasmModule: rawWasm,
  wasm: wasmModule,
  dataPack: await env.ASSETS.fetch(new URL('/pobr-data.json.gz', request.url)),
});
```

### Raw low-level initialization (backward-compatible)

See [../scripts/demo.mjs](../scripts/demo.mjs) for raw `pobr_wasm.js` usage (`initSync` +
`stageDataFile`/`stageDataBytes` + `initStagedData`). Never prepend the data version to staged
keys (`"base/stats.json"`, `"overlay-common/..."`, `"i18n/..."`).

## Stateful editing with `PobrBuild`

`engine.openBuild(source?, options?)` accepts:
- a PoB2 share code string,
- a `.build` planner or WeGame JSON string or parsed object,
- a `pobr.win` / CLI `SavedSession` v1 object or JSON string,
- a `BuildState`, `BuildJson`, `SelectedLoadoutJson`, or `CalculateBuildRequest`, or
- `undefined` for a blank level-1 Warrior.

Mutators execute incrementally via `applyBuildPatchJson` (rolling back local state on error,
and transparently rebasing if another `PobrBuild` handle becomes active):

- `patch(buildPatch)` — apply any atomic or `compound` `BuildPatch`
- `setConfig(key, value)` — set or clear (`null`/`undefined`) one `<Config>` input (`enemyIsBoss` tiers and `null`/`undefined` sync automatically with `enemy_tier`)
- `equipItem(slot, itemTextOrDraft, { target? })` — accepts raw text or `{ text }` draft (`active` | `alternate` | `third`)
- `unequipItem(slot, { target? })` — remove one equipped slot
- `setEquipment(itemsOrPatch)` — wholesale active/alternate/third slots & weapon swap (omits unchanged slot text so Rust reuses parsed items)
- `setTree(nodes, attrOverrides?)` — replace allocated passive nodes and attribute choices
- `setSkills(groups, mainGroupIndex?)` — replace socket groups and optional 0-based main group
- `setCharacter({ level?, class_name?, ascendancy_name? })` — update or reset (`null`) identity
- `setCustomModifiers(blocksOrLinesOrNull)` — `CustomModifierBlock[]`, `string[]`, or `null`
- `setCalcOptions({ mode_effective?, enemy_tier? })` — toggle effective DPS basis / enemy tier
- `setFlaskActive(indexOrSlot, active)` — toggle utility flask/charm by 0-based index or slot name
- `setNotes(notes)` — update notes without recalculating

Inspection, planning & serialization on `PobrBuild`:
- `.state`, `.lastResult`, `.notes`, `.revision`, `.sessionId`, `.disposed`
- `.stat(id)`, `.toRequest(overrides?)`, `.calculate(overrides?)`
- `.breakdown(statIds?, actor?)`, `.attribution(fields?)`, `.usage()`, `.skillMetrics()`
- `.nodePower(powerStat?, options?)`, `.optimizeVariants(variants, statsOrOptions?)`
- **Stateful planners (14, auto-injecting live `this.toRequest()`):**
  `optimizeSupports`, `compareSupports`, `planPassives`, `planJewelPassives`, `planEquipment`,
  `fitEquipment`, `tradeWeights`, `optimizeTradeAffixes`, `scoreTradeItems`, `tradePriority`,
  `planGemUpgrades`, `buildTradeUrl`, `compareWith`, `resolveConfig`
- `.encode(options?)`, `.encodeBuildFile(name?, options?)`, `.toSavedSession(notes?)`, `.clone()`, `.dispose()` / `[Symbol.dispose]()`

One-shot helper on `PobrEngine`:
- `engine.inspectBuild(source, { breakdown?, breakdownActor?, attribution?, usage?, skillMetrics?, overrides? })`

## Typed Planner Methods (17 `planJson` Operations)

All 17 Rust planners are exposed as typed methods on `PobrEngine`, and the 14 build-scoped ones
also live on `PobrBuild` (automatically filling `request: this.toRequest()` and smart defaults):

| `PobrEngine` method | `PobrBuild` stateful helper | `PlanRequest.kind` | Purpose |
| --- | --- | --- | --- |
| `optimizeSupports(params)` | `optimizeSupports(opts?)` | `optimize_supports` | Support gem beam search for a socket group |
| `compareSupports(params)` | `compareSupports(skillIds, opts?)` | `compare_supports` | Marginal comparison of specific candidate supports |
| `planPassives(params)` | `planPassives(opts?)` | `plan_passives` | Connected passive allocation or refund/reallocation |
| `planJewelPassives(params)` | `planJewelPassives(cands, opts?)` | `plan_jewel_passives` | Joint jewel socket + passive tree planning |
| `planEquipment(params)` | `planEquipment(cands, opts?)` | `plan_equipment` | Multi-slot equipment upgrade selection |
| `fitEquipment(params)` | `fitEquipment(raw, slots?, opts?)` | `fit_equipment` | Check valid slots, limits, and stat deltas for an item |
| `tradeWeights(params)` | `tradeWeights(slot, opts?)` | `trade_weights` | Offline marginal affix weights for one slot |
| `optimizeTradeAffixes(params)` | `optimizeTradeAffixes(slot, opts?)` | `optimize_trade_affixes` | Beam search optimal multi-affix combinations |
| `scoreTradeItems(params)` | `scoreTradeItems(items, weightsOrSlot, opts?)` | `score_trade_items` | Score candidate item texts offline against weights |
| `tradePriority(params)` | `tradePriority(slots?, opts?)` | `trade_priority` | Rank equipment slots & gems by marginal upgrade gain |
| `planGemUpgrades(params)` | `planGemUpgrades(opts?)` | `plan_gem_upgrades` | Gem level, quality, and support upgrade plans |
| `buildTradeUrl(params)` | `buildTradeUrl(slotOrParams, opts?)` | `build_trade_url` | Offline weighted-sum trade search URL (`intl` / `cn`) |
| `buildGemTradeUrl(params)` | — | `build_gem_trade_url` | Offline gem trade search URL (`intl` / `cn`) |
| `compareBuilds(params)` | `compareWith(other, opts?)` | `compare_builds` | Side-by-side stat & structural diff (`own` / `a` basis) |
| `craftBaseText(params)` | — | `craft_base_text` | Canonical seed PoB item draft text for a base item |
| `editItemLines(params)` | — | `edit_item_lines` | Lossless line edits preserving `{tags}` & EOLs |
| `resolveConfig(params?)` | `resolveConfig(opts?)` | `resolve_config` | Resolve build-relevant/applicable config options |

```js
// Stateful planner workflow on a live PobrBuild handle
const supports = build.optimizeSupports({ objective_preset: 'dps' });
const passives = build.planPassives({ points: 2, mode: 'allocate' });
const fit = build.fitEquipment(candidateRingText);
const url = build.buildTradeUrl('ring1', { realm: 'intl' });
const diff = build.compareWith(otherBuild, { basis: 'own' });
const relevantCfg = build.resolveConfig({ all_options: false });
```

## Complete reference of all 56 WASM exports

All `PobrEngine` methods are synchronous after `createPobrEngine()` (except `reloadData`).
`engine.callRawJson(exportName, ...args)` and `engine.raw` provide forward-compatible access to
any raw export.

### 1. Lifecycle & Data Staging (7 exports)

| Raw WASM export | `PobrEngine` / SDK API | Input | Result |
| --- | --- | --- | --- |
| `schemaVersion()` | `engine.schemaVersion` | none (static) | `number` — JSON contract schema version |
| `dataInfo()` | `engine.dataInfo()` | none (data ready) | `DataInfo` (`{ data_version, tree_version, locales }`) |
| `isDataReady()` | `engine.isDataReady()` | none | `boolean` |
| `stageDataFile(path, content)` | handled by `createPobrEngine` / `reloadData` / `engine.raw` | relative path, JSON string | `void` |
| `stageDataBytes(path, bytes)` | handled by `createPobrEngine` / `reloadData` / `engine.raw` | relative path, `Uint8Array` | `void` |
| `initStagedData()` | handled by `createPobrEngine` / `reloadData` / `engine.raw` | none | `void` (verifies SHA-256 in WASM) |
| `initStagedDataVerified()` | handled by `createPobrEngine` / `reloadData` / `engine.raw` | none | `void` (skips SHA-256 when pre-verified natively) |

### 2. Decode, Encode, Import & Loadouts (8 exports)

| Raw WASM export | `PobrEngine` method | Input | Result |
| --- | --- | --- | --- |
| `decodeBuildJson(code)` | `decodeBuild(code)` | PoB2 share code string | `BuildJson` (editable/import model; do not pass wholesale to `calculateBuild`) |
| `encodeBuildJson(reqJson)` | `encodeBuild(request)` | `CalculateBuildRequest` (`character.class_name` required; optional `base_code`, `notes`) | PoB2 share code `string` (raw string, not JSON) |
| `decodeBuildLoadoutJson(reqJson)` | `decodeBuildLoadout(request)` | `LoadoutRequest` (`{ code, tree?, item?, skill?, config? }`) | `SelectedLoadoutJson` (`BuildJson` + selected `code`) |
| `manageLoadoutJson(reqJson)` | `manageLoadout(request)` | `ManageLoadoutRequest` (`{ code, op, name?, kind?, tree?, item?, skill?, config? }`) | Updated PoB2 share code `string` |
| `decodeBuildFileJson(content)` | `decodeBuildFile(content)` | `.build` planner or WeGame JSON string (SDK also accepts object) | `BuildJson` (may carry `import_warnings`) |
| `encodeBuildFileJson(reqJson)` | `encodeBuildFile(request)` | `BuildPlannerExportRequest` (`{ code, name, all_loadouts?, source? }`) | `BuildPlannerExport` (`{ files, warnings }`) |
| `importTradeItemsJson(inputJson)` | `importTradeItems(items)` | Array of trade API item objects (max 100) | `TradeItemImportResult[]` |
| `importPartyMemberJson(code)` | `importPartyMember(code)` | PoB2 share code string | `PartyMember` |

### 3. Calculation, Incremental Sessions & Analysis (11 exports)

| Raw WASM export | `PobrEngine` method | Input | Result |
| --- | --- | --- | --- |
| `calculateJson(inputJson)` | `calculate(input)` | `MinimalCalculateRequest` (base scalars + `modifiers[]`) | `MinimalCalculateResponse` |
| `calculateBuildJson(reqJson)` | `calculateBuild(request)` | `CalculateBuildRequest` | `CalculateBuildResponse` (`stats`, `breakdowns`, `main_skill`, `unsupported_modifiers`, `item_errors`, `provenance`, ...) |
| `startBuildSessionJson(reqJson)` | `startBuildSession(request)` / `openBuild()` | `CalculateBuildRequest` | `BuildSessionResponse` (`{ revision, response }`) |
| `applyBuildPatchJson(rev, patchJson)` | `applyBuildPatch(revision, patch)` / `PobrBuild.patch()` | `revision: number`, `BuildPatch` (10 atomic ops incl. `compound`) | `BuildSessionResponse` (`{ revision, response }`) |
| `skillMetricsJson(reqJson)` | `skillMetrics(request)` | `CalculateBuildRequest` | `SkillMetricsResponse` (`{ skills, item_errors }`) |
| `breakdownDescriptorsJson()` | `breakdownDescriptors()` | none (static; callable before data init) | `Record<string, DetailKind>` |
| `attributionJson(reqJson)` | `attribution(request)` | `AttributionRequest` (`{ request, fields? }`) | `AttributionResponse` (`{ baseline, entries }`) |
| `lineUsageJson(reqJson)` | `lineUsage(request)` | `CalculateBuildRequest` | `LineUsageResponse` (`{ usage, item_errors }`) |
| `nodePowerJson(reqJson)` | `nodePower(request)` | `NodePowerRequest` (`{ request, power_stat, max_depth?, nodes?, window? }`) | `NodePowerResponse` (`{ base, entries, total? }`) |
| `optimizeVariantsJson(reqJson)` | `optimizeVariants(request)` | `OptimizeVariantsRequest` (`{ request, stats, variants, include_baseline? }`, up to 512 variants) | `OptimizeVariantsResponse` (`{ baseline, variants }`) |
| `planJson(reqJson)` | `plan(request)` | Tagged `PlanRequest` (`{ kind, ... }`: supports, passives, jewel passives, equipment, trade, compare, craft/edit item text, config resolution) | Matching tagged `PlanResponse` (`{ kind, ... }`) |

### 4. Items, Crafting, Runes & Supports (9 exports)

| Raw WASM export | `PobrEngine` method | Input | Result |
| --- | --- | --- | --- |
| `classifyItemLinesJson(text)` | `classifyItemLines(text)` | PoB item text string | `ItemLineJson[]` (categories, modifier sources, tiers, prefix/suffix) |
| `runeCatalogJson(itemText)` | `runeCatalog(itemText?)` | optional item text (`''` for full catalog; non-empty attaches applicable lines) | `RuneCatalogEntry[]` |
| `itemAugmentInfoJson(itemText)` | `itemAugmentInfo(itemText)` | PoB item text string | `ItemAugmentInfo` (`sockets`, `max_sockets`, `runes`, `editable`, `options`) |
| `reforgeRunesJson(reqJson)` | `reforgeRunes(request)` | `ReforgeRequest` (`{ text, runes, sockets? }`) | `ItemTextResponse` (`{ text }`) |
| `uniqueCatalogJson()` | `uniqueCatalog()` | none | `UniqueEntry[]` |
| `uniqueItemDraftJson(reqJson)` | `uniqueItemDraft(selection)` | `UniqueSelection` (`{ id, variant?, alts, version?, groups, rolls }`) | `UniqueDraft` (`{ base, required_level, text }`) |
| `itemCraftingCatalogJson()` | `itemCraftingCatalog()` | none | `CraftingCatalog` (`{ bases, mods }` with native `display_names`) |
| `normalizeItemDraftJson(text)` | `normalizeItemDraft(text)` | PoB item text string | `ItemTextResponse` (`{ text }`) |
| `supportGroupsCompatibleJson(inputJson)` | `supportGroupsCompatible(groupsOrReq)` | `SocketGroupInput[]` or `{ groups }` | `boolean[]` (one per group) |

### 5. Passive Tree Validation (3 exports)

| Raw WASM export | `PobrEngine` method | Input | Result |
| --- | --- | --- | --- |
| `previewTreeEditJson(reqJson)` | `previewTreeEdit(request)` | `TreeEditRequest` (`{ request, node, mode: 0\|1\|2\|3, action, quest_points? }`) | `TreeEditResponse` |
| `reconcileJewelAllocationJson(reqJson)` | `reconcileJewelAllocation(request)` | `ReconcileJewelAllocationRequest` | `ReconcileJewelAllocationResult` (`{ retained }`) |
| `checkTreeConnectivityJson(reqJson)` | `checkTreeConnectivity(request)` | `TreeConnectivityRequest` | `TreeConnectivityResult` (`{ disconnected, free_nodes }`) |

### 6. Catalogs (11 exports)

| Raw WASM export | `PobrEngine` method | Input | Result |
| --- | --- | --- | --- |
| `displayCatalogJson()` | `displayCatalog()` | none (static; no data needed) | `DisplayCatalogEntry[]` (`id`, `category`, `value_type`, `higher_is_better`) |
| `gemCatalogJson()` | `gemCatalog()` | none | `GemCatalogEntry[]` (with native display names merged) |
| `minionCatalogJson()` | `minionCatalog()` | none | `MinionCatalog` (`{ monsters, summoners }`) |
| `tradeCatalogJson()` | `tradeCatalog()` | none | `Record<string, unknown>` (`overlay/trade_catalog.json`) |
| `jewelBasesJson()` | `jewelBases()` | none | `JewelBase[]` |
| `passiveTreeJson(treeVersion)` | `passiveTree(treeVersion?)` | optional tree label (`''` for current tree) | `PassiveNode[]` |
| `passiveTreeMetaJson()` | `passiveTreeMeta()` | none | `PassiveTreeMeta` (`{ tree, classes }`) |
| `configOptionsJson()` | `configOptions()` | none | `ConfigOption[]` |
| `enemyPresetsJson()` | `enemyPresets()` | none | `EnemyPresets \| null` |
| `classNamesJson()` | `classNames()` | none | `ClassNames` |
| `gemDescriptionsJson()` | `gemDescriptions()` | none | `GemDescriptionIndex \| null` |

### 7. Localization / i18n (7 exports)

All SDK i18n methods default `lang` to `engine.defaultLocale` (`'en-US'` unless overridden).

| Raw WASM export | `PobrEngine` method | Input | Result |
| --- | --- | --- | --- |
| `availableLocales()` | `availableLocales()` | none | `LocaleInfo[]` (`{ code, fallback, chain, templates }`) |
| `gameName(lang, kind, id)` | `gameName(kind, id, lang?)` | `kind`: `base_item` \| `skill` \| `affix` \| `passive_node` \| `word` \| `rare_word` | `string \| undefined` |
| `translateLines(lang, linesJson)` | `translateLines(lines, lang?)` | English mod lines array | `string[]` |
| `translateLinesDetailed(lang, linesJson)` | `translateLinesDetailed(lines, lang?)` | English mod lines array | `DetailedLine[]` (`{ text, origin }`) |
| `parseLocalizedLines(lang, linesJson)` | `parseLocalizedLines(lines, lang?)` | Localized mod lines array | `string[]` (canonical English lines) |
| `localizeLinesDetailedJson(lang, linesJson)` | `localizeLinesDetailed(lines, lang?)` | English mod/display lines | `WasmLocalizedText[]` (with `script_convert` & `mentions`) |
| `localizeNamesDetailedJson(lang, reqsJson)` | `localizeNamesDetailed(requests, lang?)` | `GameNameRequest[]` (`passive`, `base`, `itemClass`, `monster`) | `WasmLocalizedText[]` |

## Semantics, Diagnostics & Errors

- **Replacement semantics on stateless requests:** optional fields such as `items`,
  `socket_groups`, `allocated_nodes`, and `flasks` in `CalculateBuildRequest` replace those
  sections wholesale; they are not patches. Use `PobrBuild` for incremental mutations.
- **Quest rewards:** campaign quest rewards default on (including 5% increased Life from
  Molten Shrine, controlled by `config_inputs['questInterlude 2Khari CrossingMolten Shrine']`).
- **Independent skill metrics:** identify rows by 0-based `group_index` and 1-based
  `active_skill_index`. Do not sum mutually exclusive skill DPS rows into one total.
- **Diagnostics:** preserve `unsupported_modifiers`, `item_errors`, `provenance`, and
  `import_warnings`. Non-empty `item_errors` means those items were skipped during calculation.
- **Structured errors:** all SDK calls wrap WASM failures into `PobrApiError` with `code`
  (`not_initialized`, `bad_request`, `decode_error`, `unknown_tree_version`,
  `tree_version_mismatch`, `internal`), `message`, optional `slot`, `exportName`, and `raw`.
