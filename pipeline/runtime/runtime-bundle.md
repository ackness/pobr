# Runtime Data Bundles and Compact Release Packs

`data/<version>/manifest.json` pins versioned files while runtime also loads
shared rules from sibling `overlay-common/`. `data:bundle` seals both (together
with imported translations and compatibility tables) into one portable directory
for archival inspection and offline rollback drills. Sealing does not re-export
game data or replace domain/consumer verification.

```sh
mise run data:bundle -- --out .cache/data-bundles/first
mise run data:bundle:verify -- --bundle .cache/data-bundles/first
```

Defaults to `data/CURRENT` (or pass `--version`). Requires a patch-matching
schema-3 manifest, verifying every file's SHA-256 and JSON while rejecting
candidate markers, symlinks, or mutations during sealing. Output must be a fresh
directory outside `data/`. `bundle.json` is written last as the completion
marker.

Two distinct receipt identities:
- `bundle_id`: pins the entire sealed archive and receipt contract (pass to
  `--expected-id` when verifying a transferred bundle).
- `runtime_identity`: matches Rust `GameData::identity()` over runtime inputs +
  shared rules (excluding user `patch/`).

Example:

```sh
mise run data:bundle:verify -- --bundle .cache/data-bundles/first --expected-id "$POBR_BUNDLE_ID"
POBR_DATA_ROOT="$PWD/.cache/data-bundles/first/data" mise exec -- cargo run -p pobr-cli -- \
  calculate-build --file examples/reference-builds/current/builds/user-2026-12-14-sorceress-chronomancer-ice-nova-b3502949c4dc/code.txt --json
```

Local `patch/` overlays keep a separate identity and are re-verified after any
rollback; type conflicts or digest mismatches reject WASM initialization while
preserving the previously loaded dataset.

## Three-Block JSON Release Bundle

Production Web (`pnpm sync-data` without `POBR_RUNTIME_PACK`) and standalone
WASM packages (`web/scripts/package-wasm.mjs`) still ship per-file schema-3
snapshots; the three-block bundle is verified on every Full CI `runtime` job
(deterministically derived by `pobr-pack` and `runtime_pack.py` and checked
against `prepared-receipt.json` + CI `--expected-id`).

`runtime_pack.py` performs a pure transport projection over an already-prepared
schema-3 snapshot, reusing existing `GameData` paths and DTOs without reading
raw client tables or adding a second loader.

The player directory contains exactly four files: `manifest.json` and
`blocks/{core,rules,locale}.json`:
- `core`: all `base/` domains.
- `rules`: `overlay/`, `generated/`, shared rules, and compatibility tables
  (including `trade_catalog.gems`).
- `locale`: selected locale dictionary + `display_texts` (when `locale == "zh-CN"`
  with `_meta.json` `fallback: ["zh-TW"]`, also bundles verified
  `i18n/zh-TW/display_texts.json`) plus the virtual schema-3 inventory.

Each block's `files` maps original relative paths to **compact JSON strings**
(sorted object keys, preserving array order, numeric tokens, strings, and nulls;
Web re-encodes strings directly to UTF-8 without `JSON.parse`/`JSON.stringify`
number rewriting). Projection strips document `_meta`, locale `_meta.json`, and
audit-only special-rule fields (`vendor_pattern`, `source_note`, `examples`)
while retaining `batch`, `verified`, `exporter`, `game_source`, CSD branches,
native passive provenance, and null translation blockers.

`manifest.json` pins target, locale, virtual file SHA-256s, per-block digests,
projected `runtime_identity`, and `release_id`. `mise run data:pack build` also
writes deterministic `runtime-pack.zip` into a fresh directory outside `data/`.

## CLI and WASM Integration

```sh
mise run data:pack build --out .cache/runtime-pack
mise run data:pack materialize --pack .cache/runtime-pack/runtime-pack.zip \
  --expected-id "$RELEASE_ID" --out .cache/runtime-materialized
POBR_DATA_ROOT="$PWD/.cache/runtime-materialized/data" mise exec -- ./target/debug/pobr \
  calculate-build --file "$BUILD_CODE_FILE" --json
POBR_RUNTIME_PACK="$PWD/.cache/runtime-pack/player" \
POBR_RUNTIME_RELEASE_ID="$RELEASE_ID" mise exec -- node web/scripts/sync-data.mjs
```

`materialize` reconstructs a legacy-shaped `data/` tree plus `bundle.json`
byte-identical to Web staging (`stageDataBytes` / `initStagedDataVerified` need
zero Rust changes). Web sync atomically swaps `manifest.json` + three
content-addressed blocks (rolling back on failure and reporting any retained
`previous` backup path). `loadDataPack` streams one block at a time, verifies
SHA-256s, stages into WASM, and immediately releases JS copies.

## Owner Inputs and CI

Full runtime inputs are prepared by [`build_data.py`](build-data.md) and
`active_data.py` from `data.lock.json` via `tools/pobr-pack` + `rules/`:

```sh
mise run data:prepare
mise run data:pack build --out .cache/runtime-pack
mise run data:pack verify --pack .cache/runtime-pack/player
```

`build` verifies the installed snapshot's schema-3 manifest against
`generated/prepared-receipt.json` (`lock_sha256`, `compiler_inputs_sha256`,
`snapshot_manifest`) and asserts the output matches `release_id` (and CI's
`--expected-id`). Full CI compiles once in `prepare` (`share` mode), restores
in downstream shards, and validates the three-block pack inside `runtime` using
that exact run's WASM binary.

Targeted tests: `test_v3_lock.py`, `test_active_data.py`, `test_build_data.py`,
and `test_runtime_pack.py`.
