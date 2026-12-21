# Data Versioning and Overlay Layers

PoBR decouples application versions, core library versions, and game-data versions. Game facts and locale packs come from immutable Releases published by `ackness/repoe` and `ackness/poe2-zh-cn-stats` (see [Data Architecture](data-architecture.md)); versioned directories are compiled/installed locally via `mise run data:prepare` and never committed to Git. This page explains the layering under `data/`.

| Path | Responsibility |
| --- | --- |
| `data/CURRENT` | Default local game-data version selected at runtime |
| `data/<version>/base/` | Compiled/imported base game data for that version |
| `data/<version>/overlay/` | Per-version supplements, corrections, and compatibility projections (compiled in v3 by `tools/pobr-pack` from `facts`, `rules/`, and `compat_seed`) |
| `data/<version>/generated/` | Derived artifacts built from pinned inputs (`special_derived.json`, `special_vendor.json`; legacy v2 `overlay/stat_id_map.json` is maintenance-only and excluded from runtime manifest) |
| `data/<version>/i18n/` | Temporary runtime projection of verified `locale` artifacts preserving provenance and digests |
| `data/overlay-common/` | Two Git-tracked PoBR-owned rule files (`special_mods.json`, `local_mods.json`, kept byte-identical with `rules/common/`) plus two shared files installed by `data:prepare` from `rules/common/` (`buff_definitions.json`, `high_precision_mods.json`). PoBR's 15 config-option JSON files (`crates/pobr-gamedata/src/domains/config_options/`: 14 `*_config_options.json` + `poe_1_0.json`) and trigger rules (`crates/pobr-gamedata/src/domains/trigger_configs.rs`) compile directly into `pobr-gamedata` |
| `data/<version>/patch/` | Optional patch overlay outside the manifest, mirroring relative paths under `data/<version>/` |

<a id="p1-3-version-independent-curated-overlay-dataoverlay-common"></a>

## Shared Rules and Version Overlays

The legacy marker **P1-3** in source comments refers to the shared-overlay convention: evergreen semantic rules live in `rules/common/` / `data/overlay-common/` instead of being copied on every game patch. Domains that support stable-key merging let versioned files override matching keys while inheriting shared entries; whole-file fallback domains read the versioned file when present and fall back to the shared file when absent. Always verify each domain's exact loader behavior in `pobr-gamedata` rather than assuming one merge policy across all files.

## Current Pipeline and Boundaries

Under v3, PoBR downloads pinned `facts`, `locale`, and fixed `compat_seed` archives per `pipeline/data.lock.json` and compiles the full snapshot and compact release pack via `tools/pobr-pack` + `rules/`. Upstream client decoding and translation curation stay in `ackness/repoe` and `ackness/poe2-zh-cn-stats`. Routine builds replay the lock; game updates flow through the review lock (`pipeline/data.lock.v3.json`) into `mise run data:adopt` (legacy v2: `mise run data:bump`), never auto-adopting upstream releases. Per-domain coverage and exit gaps are tracked centrally in [Data Status](data-status.md).

## Developer Entry Points

- Data version selection, manifest verification, identity digests, and snapshot lifecycle: [Build Model](build-model.md#data-snapshot-identity-and-sessions).
- Temporary preparation of active/historical locks and strict verification: [build-data.md](../pipeline/runtime/build-data.md); lock adoption and offline `mise run data:check`: [pipeline/README.md](../pipeline/README.md).
- Locale packages are built and published by `poe2-zh-cn-stats` and pinned in [pipeline/data.lock.json](../pipeline/data.lock.json); locks and `data/CURRENT` change only in reviewed adoption PRs.
- Historical input archives stay in `ackness/repoe` for diagnostics only and never switch active data via old tags.
- Daily tooling, caching, and verification scopes: [Development and CI Workflow](development-workflow.md).
