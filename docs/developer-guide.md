# PoBR Developer Guide

## Toolchain and pack inputs

From the repository root, build the CLI with `mise exec -- cargo build --locked -p pobr` (binary at `./target/debug/pobr`). The checkout pins Rust in [`rust-toolchain.toml`](../rust-toolchain.toml). For a real-data session, build a game pack from a verified facts archive and its pinned digest:

```sh
mise exec -- cargo run --locked -p pobr-pack -- \
  --facts "$FACTS_ARCHIVE" --sha256 "$FACTS_SHA256" --out game-pack.json
```

For the Web workbench, pass `--ui-catalog web/public/data/ui-catalog.json` alongside `--out web/public/data/game-pack.json`. Generate both from the same facts archive so skill groups use the matching support-granted effects and reservation flags.

Set `FACTS_ARCHIVE` to the input archive and `FACTS_SHA256` to the matching SHA-256 digest (see **Locked Inputs** in [`docs/stage1-experiment.md`](stage1-experiment.md) for the current reference digest). Use `--locale zh-CN:locale-zh-CN.json` to also compile a locale pack. Pass `--pack game-pack.json` to `./target/debug/pobr serve --stdio` before opening sessions that reference native game IDs. Load a matching locale pack for localized item text decoding.

Rebuild older packs to include the per-base data from `Flasks` and `ComponentCharges`. A missing row on an equipped flask or charm produces `missing_flask_properties`. For native builds, key `flask_quality` by base ID and use the same ID in each item's `provenance.entity_id`. Local rolls require one matching base and slot. The optional `scenario.charm_event` accepts a single event such as `"freeze"`. See [the SDK](../packages/sdk/src/index.ts) for the list.

Full evaluations return optional `flasks` entries indexed by `equipped_bases` position and `buff_stats` keyed by native effect ID. The latter includes linked effects on a uniquely identified granted skill. A `_mult` value of 100 means unchanged, `_pct` uses percentage points, `_seconds` measures time and `radius_m` uses metres. These details are separate from the compact batch metric array. An imported ring copy carries the modifier and source packet IDs in `provenance.reflection` so a removal invalidates the dependent bonuses. Reimport older PoB2 codes to populate this metadata.

## Try a session

From the repository root, run the session fixture below. It opens a build with 300 base mana, raises the pool by adding a source packet in a what-if evaluation, and reads the baseline again.

```sh
mise exec -- cargo run --quiet --locked -p pobr -- serve --stdio < docs/session.ndjson
```

Expect the what-if delta to be 20 mana, the baseline to remain 300, and the final reply to confirm that the session closed. A client should read `result.session_id` from the open reply. The fixture starts a fresh process, so its first session is `1`. See [`StdioReq`](../apps/cli/src/serve.rs#L20) for request shapes and [`packages/sdk/src/index.ts`](../packages/sdk/src/index.ts) for the WASM client contract.

### Sessions and diagnostics

CLI and WASM share [SessionStore](../crates/core/src/session_store.rs). Loading a game pack clears locale data for future imports. Existing sessions retain their pack until closed. Loading the same language again replaces its templates. When constructing a pack directly in Rust, call `sort_for_lookup()` after editing indexed tables. The pack compiler and JSON loader do this automatically.

Pass a partial `BuildSpec` to `calc` or `open_session`. Unknown top-level fields are rejected. For build documents, use the matching import operation. For native support ranking, supply candidates such as `[{"gem":"SupportAddedChaosDamagePlayer"}]`. Use `buffs` for persistent effects or pass explicit support packets. A ranking requires complete baseline and candidate evaluations. Unknown or inapplicable links remain visible in the diagnostics.

The Worker accepts `/api/decode-item` with `text`, `locale` and `slot`, and `/api/eval-batch` with `build`, a list of patch lists in `patches`, and `metrics`. Read the flat `values` array in row order using `metric_ids`. Each row has its own `complete`, `unsupported_counts` and `added_unsupported_counts` entry. Added counts compare occurrences by source, stat, reason and value, including ambiguity. Tree rows use the same comparison against the original build.

Run `bun scripts/sync-metric-ids.ts` after changing `MetricId`. Charge generation uses charges per minute. Flask and charm recovery, rate, charge cost and duration multipliers use 100 for the unmodified value. Native action and geometry parameters appear in `active_skill_stats`, with a `minion:` prefix for the companion's skill.

### Plan passive paths and refunds

Open a session with a game pack. Send `plan_tree` over stdio, call `session.planTree(request)` in the SDK, or POST `{ "kind": "tree", "build": ..., "request": ... }` to `/api/plan`. Supply the class start IDs and selected class and ascendancy starts from the matching UI catalog. Include all three weapon sets and any filled sockets known only to the editor in `scope.weapon_sets` and `scope.protected_ids`.

```jsonl
{"op":"plan_tree","session_id":1,"request":{"scope":{"class_starts":[44683,47175,50459,50986,54447,61525],"start_node":47175},"mode":"route","metric":"max_life","budget":5,"reallocate":false}}
```

[TreeAction](../crates/planner/src/tree/mod.rs) also supports `paths` for hover paths and bridge checks, `power` for gain per point, and `refund` for connected cuts. Routes with `reallocate` spend exactly the refunded budget or return an empty plan.

### Exchange an active stage

Load a game pack and its English locale pack for ascendancy names. The following requests use the same [document](../crates/core/src/build_document.rs) in the CLI and WASM. The CLI accepts one request per line.

```jsonl
{"op":"load_locale_pack","path":"locale-en.json"}
{"op":"export_build_code","build":{"class_name":"Witch","level":18},"meta":{"ascendancyName":"Infernalist","notes":"Act 2"}}
{"op":"export_planner_file","build":{"class_name":"Witch","level":18},"meta":{"name":"Act 2"}}
{"op":"import_planner_file","json":"{\"name\":\"Act 2\",\"passives\":[],\"skills\":[],\"inventory_slots\":[]}"}
```

PoB2 imports (`import_build_code` in the CLI and `importBuildCode` in WASM) return `build`, `summary` and `meta`. Keep `meta` alongside `build` for export. The selected skill determines `activeWeaponSet` when the saved set cannot use it. Use `slotItemIds` to look up original item text in `vaultItems`, including inactive weapon sets. Core applies campaign rewards once. The Web editor supplies missing Boss encounter defaults unless `hasNativeInputs` is true.

WASM accepts the serialized document without `op` in `exportBuildCode` and `exportPlannerFile`. The former returns the code directly. Parse the latter as JSON to read `json` and `warnings`. Pass raw planner text to `importPlannerFile` and retain the returned `meta` alongside `build` for subsequent exports. The [format tests](../crates/core/tests/m1_domains.rs) cover supported hints and rejection cases.

## Where changes belong

- `repoe` owns game facts and `poe2-zh-cn-stats` owns curated translations. `crates/pack` compiles the inputs and `crates/core` evaluates native stat IDs. Use PoB2 and the legacy engine as verification references.
- `crates/planner` composes core queries. CLI, WASM, SDK, and Worker adapters expose those operations to callers. When adding a binding, verify a numerical effect through the public evaluation API and retain a regression case for unsupported behavior.
- [`web/`](../web/README.md) runs as an independent HTTP client. See [`scripts/build-wasm.sh`](../scripts/build-wasm.sh) for WASM packaging. For a local Worker host, initialize the WASM bindings and game pack before calling `createWorkerHandler(bindings)`. The default Wrangler entry expects a host-provided `POBR_WASM` binding and reports HTTP 503 for calculation requests when it is absent. Reference builds use an optional preview-host endpoint.

## Verify and document changes

Use [PR Checks](../.github/workflows/pr.yml) for the self-contained Rust, SDK, Worker, and web commands. Real-data checks require separately supplied game packs and reference builds. Read the corresponding integration test for its environment variables. Keep private fixtures and diagnostics in ignored local storage.

Update the relevant section of this guide or the [user guide](user-guide.md) when a workflow or interface changes. Prefer a link to the current source, help, or executable example. Record benchmark and rollout history in the [draft PR](https://github.com/ackness/pobr/pull/604).
