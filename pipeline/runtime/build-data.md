# Temporary build and real-test data

PoBR tracks code, evergreen rules (`rules/`), owned shared rules (`data/overlay-common/`),
contracts and one active data declaration. Complete version directories, dictionaries and
other installed shared files are ignored; `data/CURRENT` selects the intended version but
supplies no payload fallback.

Run before a build or a test that reads real game data:

```sh
mise run data:prepare
```

CI compiles the pinned snapshot once in its `prepare` job (`prepare-data` in `share` mode)
and restores it across Rust runtime tests, Web builds/smoke tests, `runtime` and automation
script checks (`restore` mode). Quick Rust format/check does not need complete data. Pure
importer/archive/cache tests use small synthetic fixtures. A historical snapshot is prepared
only through an explicit older lock; it never replaces `CURRENT` and is a byte-bound
comparison input rather than newly certified official source data. The compact release is
packaged separately from the prepared snapshot.

## Active `pobr-data-lock/v3` compilation

[`pipeline/data.lock.json`](../data.lock.json) is the only active production data
declaration (pending updates first enter the review lock
[`pipeline/data.lock.v3.json`](../data.lock.v3.json) and are promoted via `patch:sync` +
`mise run data:adopt`). Under `pobr-data-lock/v3`, `build_data.py` validates the lock via
`v3_lock.py` and delegates compilation to `active_data.py`:

- **Input-only lock:** An active v3 lock pins only the immutable external inputs: `target`
  (`game`, `game_patch`, `realm`), `locale`, the two owner GitHub Release assets
  (`inputs.facts` from `ackness/repoe` and `inputs.locale` from
  `ackness/poe2-zh-cn-stats`), the fixed immutable `compat_seed`
  (`handoff/rollback-0.5.5.4.2-20261101`, `game-build-part.zip`), and optional
  `test_fixtures`. Active v3 locks carrying legacy output pins (`snapshot_manifest`,
  `runtime_identity`, `release_id`) or local candidate paths are rejected.
- **Reproducible local compilation:** `active_data.compile_bundle` acquires and verifies the
  pinned `facts`, `locale`, and `compat_seed` archives, confirms tracked
  `data/overlay-common/` rules match `rules/common/`, builds `tools/pobr-pack` in this
  worktree's `./target`, and compiles `data/<patch>/`, `data/overlay-common/`, `data/CURRENT`
  and the compact Web runtime pack strictly (`--strict`) from those verified inputs plus
  tracked `rules/`.
- **Prepared receipt:** Compiled outputs (`snapshot_manifest`, `runtime_identity`, compact
  `release_id`) are verified against `pobr_data::CONTRACT_VERSION` and sealed into the
  ignored `data/<patch>/generated/prepared-receipt.json` (schema `pobr-prepared-data/v1`,
  bound by `lock_sha256` and `compiler_inputs_sha256`). Downstream checks (`data:pack`,
  `data:migrate`, L2 `output_snapshot_matches`, CI `runtime --expected-id`, and
  `package-wasm`) verify this receipt fail-closed so stale snapshots cannot silently pass.
- **Transport:** Owner Release assets are downloaded from
  `https://github.com/<repository>/releases/download/<tag>/<asset>` (or through
  `gh release download` with `POBR_RELEASE_TRANSPORT=gh`); `compat_seed` and Git-pinned
  `test_fixtures` are fetched at their 40-character immutable revision. The lock holds no
  publisher-internal state (publication indexes, descriptor chains, lock generations).
- **Gem descriptions and display texts:** Under v3, `tools/pobr-pack` projects English
  `overlay/gem_descriptions.json` and `overlay/item_class_names.json` directly from `facts`,
  and copies `i18n/<locale>/display_texts.json` (plus `zh-TW/display_texts.json` when
  present) from the verified `locale` Release; no separate display input is imported. See the
  [description contract](../../docs/data-architecture.md#3-release-and-import-contracts).

## Shared rules (`rules/common/` and `data/overlay-common/`)

Under v3, the four cross-patch shared overlay tables live in `rules/common/` (verified by
`pobr-pack verify-rules`), with a strict split between Git-tracked and prepared files:

| Location | Files | Sync / install rule |
| --- | --- | --- |
| Tracked in both `rules/common/` and `data/overlay-common/` (`v3_lock.OWNED_SHARED`) | `local_mods.json`, `special_mods.json` | Must remain byte-identical; enforced by `check_data_ownership.py` (`check_owned_shared_sync`), `active_data.compile_bundle`, and `pobr-pack verify-rules` |
| Tracked in `rules/common/`, installed into ignored `data/overlay-common/` by `data:prepare` | `buff_definitions.json`, `high_precision_mods.json` | Compiled/installed from `rules/common/` into `data/overlay-common/`; cannot be tracked in `data/overlay-common/` |

PoBR's **15** built-in config-option JSON files in
`crates/pobr-gamedata/src/domains/config_options/` (14 `*_config_options.json` files in
`OWNED_CONFIG_OPTIONS`, including `enemy_encounter_config_options.json`, plus
`poe_1_0.json`) and PoE2 trigger rules (`crates/pobr-gamedata/src/domains/trigger_configs.rs`)
are compiled directly into `pobr-gamedata` as engine code: they count toward the engine
identity rather than the data-pack identity.

Engine presets and frozen compatibility rule tables (`enemy_presets.json`,
`config_options.json`, `curse_priority.json`, `mod_parser_rules.json`, `skill_stat_map.json`)
live in `rules/engine/`; `--compat-seed` supplies only the remaining 3 compatibility files
(`generated/special_vendor.json` and `overlay/trade_catalog.json` copied verbatim via
`COMPAT_SEED_FROZEN`, plus `overlay/uniques.json` as the 435-item baseline merged with
projected diamonds and curated 1.0/Abyssal uniques).

## Installation, caching, and offline mode

All inputs are authenticated before a fresh complete bundle is published. `data_bundle`
verifies the schema-3 inventory and runtime identity. An interrupted preparation leaves no
complete output. Explicit `--out` retains a verified bundle (and optional
`--prepared-receipt` writes the v3 receipt sidecar); `--install data` uses temporary
expanded inputs and installs only the ignored version directory, installed shared files, and
`generated/prepared-receipt.json`. It never rewrites `CURRENT` or tracked local rules.

An intact stale same-version install — every runtime file still listed in and matching its
own manifest — is replaced in place, preserving the local `patch/` and maintenance layers;
an installed non-owned shared file that differs is refreshed the same way. Edited, corrupt or
unlisted installs and changed PoBR-owned shared rules still reject rather than being repaired
or silently selected; remove `data/<version>` to re-prepare. The default loader and all
CLI/WASM DTOs stay unchanged.

Downloads live in an ignored hash-addressed cache; set `POBR_DATA_CACHE` to share one cache
across worktrees — every cache hit is still pin-verified. `--offline` rejects a cache miss or
corruption and never consults tracked/history snapshots, local hints, latest revisions or
another data version. Local paths are command arguments, never active lock fields. Deleting an
ignored prepared version and rerunning `mise run data:prepare` rebuilds it from its external
pins; rerunning prepare on an intact stale same-version install refreshes it in place.
Older version directories are not inputs; historical Git objects are neither rewritten nor
used as runtime fallbacks. `check_data_ownership.py` rejects full payloads forced into PoBR's
Git index.

## Optional `test_fixtures`

The optional `test_fixtures` entry retains eleven API response samples in RePoE for mock
development and UI contracts. They are opaque historical test inputs, with unknown original
client identity, rather than current game-fact references. Preparation validates the archive,
manifest, target (the entry's `target`, preserved across patch adoptions by `data:adopt` or
historical `data:bump`, else the lock target) and exact inventory before materializing
ignored `web/src/fixtures/*.json`; complete fixture tables cannot be tracked. If the lock
omits `test_fixtures`, preparation skips fixture import and installation. Small synthetic
unit fixtures remain in the tests that own their behavior.

## Historical `pobr-data-lock/v2` compatibility

Historical `pobr-data-lock/v2` locks (used for `0.5.5.x` replay and rollback) remain accepted
by `build_data.py` alongside `pobr-data-lock/v3`; locks with any other schema are rejected.
Differences specific to historical v2 locks:

- A v2 lock declares `packages.game` and `packages.language` (each a `pobr-build-data-part/v1`
  ZIP, or a `poe2-retained-locale-publication/v1` Git tree for retained language publications
  whose authenticated `evidence/` stays outside the runtime root), plus `shared_files` pins
  and output pins (`snapshot_manifest`, `runtime_identity`, optional `release_id`). Release
  entries may also record `receipt`, `producer_commit`, and `contract_version`, written by
  `mise run data:bump` (`pipeline/imports/data_bump.py`, which rejects v3 locks).
- In v2, RePoE projected runtime JSON (including `trade_crafting_sources.json` and optional
  `overlay/gem_descriptions.json`) into the game part and pinned the game snapshot manifest
  via `snapshot_manifest`; `build_data.compose_manifest` merged the language part's `i18n/`
  members and `languages` into the runtime `data/<patch>/manifest.json` (rejecting older
  `game/0.5.5.5-1` snapshots that still listed `i18n/` or `languages`, and rejecting locks
  carrying a `crafting` field).
- Explicit `--game` / `--language` local ZIP overrides apply **only** to historical v2 locks
  (and still require exact pin matches); `build_data.prepare` rejects them for active v3 locks.

## Tests

- Focused Python contract tests:
  - `test_v3_lock.py`: v3 lock schema, pure-input enforcement (rejecting output pins / local
    candidate paths in active mode), `prepared-receipt.json` validation, and transport checks.
  - `test_active_data.py`: `active_data.compile_bundle`, `OWNED_SHARED` sync enforcement,
    `verify_installed_data`, and prepared-receipt verification.
  - `test_build_data.py`: historical v2 owner/path separation, retained language evidence,
    shared intersections, exact identity, archive/cache corruption, missing/unpublished pins,
    `CURRENT` gating, and tracked-data rejection.
  These synthetic contracts are not Rust calculation or remote CI evidence.
- Real-data gamedata and build tests check structural invariants directly against the
  prepared snapshot without binding manifest hashes or exact vendor row counts; exact count
  and field-preservation tests live on synthetic fixtures in their owning crates. Tests never
  bless or mutate the immutable prepared bundle.
