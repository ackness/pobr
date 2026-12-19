---
name: use-pobr-wasm
description: Integrate the standalone PoBR WebAssembly calculation engine and zero-dependency Developer SDK (`createPobrEngine`, `PobrEngine`, `PobrBuild`) in Node.js, Bun, Deno, browsers, Web Workers, or Cloudflare Workers. Use for consuming PoBR WASM packages, not for changing PoE2 formulas or operating the PoBR UI.
---

# Use PoBR WASM

Embed PoBR's Path of Exile 2 calculation engine using a matching release engine/data pair.
`pobr-wasm-v<version>-web.tar.gz` ships both the zero-dependency universal Developer SDK
(`sdk.mjs` + `sdk.d.ts`, package default `.` / `./sdk`) and the raw `wasm-pack --target web`
bindings (`pobr_wasm.js` + `pobr_wasm.d.ts`, package `./raw`). It requires no Lua, Rust, or
PoBR web frontend.

## Quick start with `createPobrEngine()` & `PobrBuild`

In Node.js 22+, Bun, or Deno, import `./sdk.mjs` from the extracted package directory — binary
loading, gzip decompression, and schema-3 SHA-256 verification happen automatically:

```js
import { createPobrEngine, getStat, PobrApiError } from './sdk.mjs';

const engine = await createPobrEngine();
const build = engine.openBuild(pobCode, { breakdowns: [] });
try {
  build.setCalcOptions({ enemy_tier: 'pinnacle', mode_effective: true });
  build.setCustomModifiers(['+100 to maximum Life']);
  console.log({
    life: build.stat('Life'),
    dps: build.stat('TotalDPS'),
    unsupported: build.lastResult.unsupported_modifiers,
    itemErrors: build.lastResult.item_errors,
  });
  const saved = build.toSavedSession('tuned'); // compatible with pobr.win SavedSession v1
} finally {
  build.dispose();
}
```

For one-shot inspection without maintaining a session, use `engine.inspectBuild(source, { breakdown, attribution, usage, skillMetrics })`.
For planning and optimization, both `PobrEngine` (all 17 planners: `optimizeSupports`, `compareSupports`, `planPassives`, `planJewelPassives`, `planEquipment`, `fitEquipment`, `tradeWeights`, `optimizeTradeAffixes`, `scoreTradeItems`, `tradePriority`, `planGemUpgrades`, `buildTradeUrl`, `buildGemTradeUrl`, `compareBuilds`, `craftBaseText`, `editItemLines`, `resolveConfig`) and `PobrBuild` (14 stateful helpers auto-injecting `this.toRequest()`, including `compareWith`) expose typed wrappers over `planJson`.
For custom runtimes (Browser, Web Worker, Cloudflare Worker, or custom data overlays), pass
`baseUrl`, `wasm`, `wasmModule`, `dataPack`, `dataFiles`, or `dataOverlay` to `createPobrEngine(options)` —
see [references/api.md](references/api.md).

## Obtain and verify the package

- Use an extracted `pobr-wasm-v<version>-web.tar.gz` provided by the user, or download a pinned
  release from `https://github.com/ackness/pobr/releases`. Do not silently substitute source
  archives or a different version.
- Verify the sibling `SHA256SUMS` against downloaded assets. After extraction, inspect
  `manifest.json` for `packageVersion`, `schemaVersion`, `dataVersion`, `exports`, and file
  digests. Keep `sdk.mjs`, `pobr_wasm.js`, `pobr_wasm_bg.wasm`, and `pobr-data.json.gz` together.
- If building from a checkout, use its mise environment and run `mise run web build-wasm`,
  `mise run web sync-data`, `mise run web package-wasm`, and `mise run web smoke-wasm-package`.
  Outputs are written to `.cache/wasm-release/`.

## Run the verified demo

Node.js 22 or newer is sufficient; no npm install is needed. Run:

```bash
node <skill-dir>/scripts/demo.mjs --package <extracted-package-dir>
node <skill-dir>/scripts/demo.mjs --package <extracted-package-dir> --build-code <build-code.txt>
```

The package also ships the same script as `example.mjs` (`node example.mjs` from the extracted
directory). It loads the raw WASM bindings, initializes all data, calculates a level-90 Warrior
with the default 5% Life quest reward disabled, adds `+100 to maximum Life`, and asserts that
Life increases by exactly 100. With `--build-code`, it calculates that PoB2 code and verifies
positive Life. Report observed output and failures; never describe merely importing WASM as a
successful calculation.

## Integration rules

- Read [references/api.md](references/api.md) for all **56 WASM exports**, `createPobrEngine()`
  adapter options, `PobrBuild` incremental mutators, `PobrApiError`, and runnable Browser /
  Web Worker / Cloudflare Worker snippets.
- Import types from `sdk.d.ts` (which re-exports all types from `api-types.ts` and `generated/*.ts`)
  or `api-types.ts` using `import type`.
- Initialize once per WASM instance; calculation calls after `await createPobrEngine()` are
  synchronous. Run expensive browser work inside a Web Worker. Each Worker owns separate memory.
- Look up stats by stable `stats[].id` (`getStat(res, 'Life')`), never by array index or
  translated label. `value` can be `null` for unavailable stats.
- Always preserve `unsupported_modifiers`, `item_errors`, `provenance`, and `PobrApiError`
  diagnostics (`code`, `message`, `slot`). Never swallow errors or substitute zero DPS.
- PoBR is an independent implementation with incomplete PoB2 coverage; a parsed modifier,
  passing demo, or unchanged `schemaVersion` does not prove numerical parity for every build.
  Do not publish, upload builds, or modify remote releases as part of this consumption workflow.
