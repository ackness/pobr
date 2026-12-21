# Data Status

Last verified: 2026-12-21. Updated in place when status changes (no history
log). Long-term design lives in [Data Architecture](data-architecture.md),
commands in [Data Pipeline](../pipeline/README.md), and three-repo workflows in
[Cross-Repository Contributor Guide](cross-repo-guide.md).

Active targets and immutable external inputs are governed by
[pipeline/data.lock.json](../pipeline/data.lock.json) (`pobr-data-lock/v3`),
`data/CURRENT`, and [web/art.lock.json](../web/art.lock.json)
(`pobr-art-lock/v1`). Runtime manifests, identities, and compact release IDs are
compiled reproducibly by `tools/pobr-pack` from locked inputs plus `rules/` and
recorded in ignored `generated/prepared-receipt.json`. Updates flow through the
review lock [`pipeline/data.lock.v3.json`](../pipeline/data.lock.v3.json) and
`mise run data:adopt`. Owner Releases live at
[RePoE Releases](https://github.com/ackness/repoe/releases) (`facts/<patch>-<n>`,
`art/<patch>-<n>`, `china-text/<patch>-<n>`) and
[Translation Releases](https://github.com/ackness/poe2-zh-cn-stats/releases)
(`locale/<patch>-<m>`); this page never duplicates hashes or version logs.
Adoption and release steps live in [RELEASING.md](../RELEASING.md).

## Release and Adoption

| Capability | Status | Open blockers |
| --- | --- | --- |
| Game facts & compilation | Pinned in `pipeline/data.lock.json` from `ackness/repoe` `facts/<patch>-<n>` and compiled locally with `compat_seed` via `tools/pobr-pack` + `rules/` into schema-3 snapshots (embedded data exclusions enforced by `crates/pobr-data/tests/no_embedded_data.rs`) | `compat_seed` still draws from `0.5.5.4.2` for 3 remaining compatibility files (see [PoB2 differences](pob2-differences.md)) |
| Locale packages | Pinned in `pipeline/data.lock.json` from `ackness/poe2-zh-cn-stats` `locale/<patch>-<m>`; formal v3 locks verify `source.facts` matches the active `facts` archive SHA-256 (`en`, `zh-CN`, `zh-TW`) | None |
| Visual art atlases | Pinned in `web/art.lock.json` (`pobr-art-lock/v1`) from `ackness/repoe` `art/<patch>-<n>` (`repoe-art-<patch>.zip`, WebP sprite sheets for items, uniques, jewels, passive tree, skill/gem icons, and UI frames); verified by `mise run art:prepare` | None |
| Test fixtures | `test_fixtures` pinned by `handoff/*` tag + commit, retaining original target metadata across patch bumps | None |
| Runtime manifest & receipts | `tools/pobr-pack` compiles schema-3 `manifest.json` (with `i18n/**`, `languages`, `contract_version`) and compact Web packs; `data:prepare` validates integrity and writes ignored `generated/prepared-receipt.json` (`lock_sha256`, `compiler_inputs_sha256`, `snapshot_manifest`, `runtime_identity`, `release_id`) | None |
| PoBR-owned rules | `local_mods.json` and `special_mods.json` (`OWNED_SHARED`) stay byte-identical between `rules/common/` and `data/overlay-common/`; evergreen policies live in `rules/` (`pobr-pack verify-rules`); config options and PoE2 trigger configs compile directly into `pobr-gamedata` | None |
| Adoption & migration | Review lock `pipeline/data.lock.v3.json` -> strict `patch:sync` replay -> `mise run data:adopt` -> `mise run data:accept`; L2 passes automatically on 0 numeric diffs | Requires review, `PR gate`, and `PR integration / Full gate` |
| Deployment & distribution | Merging a lock PR runs Full CI without deploying; production deploys only from the highest stable `v0.x.y` tag ([RELEASING.md](../RELEASING.md)), shipping matching CLI, WASM SDK, data, and Web bundles | Rollback requires manual forward release; real-device player telemetry not automated |

## Domain Status

Remaining compatibility-seed dependencies and exit order live once in
[pob2-differences.md](pob2-differences.md).

| Domain | Status | Open blockers |
| --- | --- | --- |
| Bases, affixes & crafting | Projected directly by `tools/pobr-pack` from client `facts` (including `overlay/base_item_overrides.json`, all 13 charm buffs, `overlay/catalysts.json`, and `base/weapon_types.json`, retired from `compat_seed`) | Crafting weights and some affix eligibility rules remain incomplete |
| Affinity & timeless jewels | `pobr-pack` projects 4 affinity tables (97-entry `affinities` catalog consumed by `calc_orchestrator/affinity.rs`), 7 timeless raw tables in `base/jewel_tables.json`, `overlay/passive_jewel_slots.json`, `base/jewel_radii.json`, and `overlay/passive_jewels.json` directly from client `facts` | `jewel_tree.rs` still reads `overlay/passive_jewels.json` rather than the 7 raw timeless tables; client data lacks seed-to-node tables (`seed_tables` stays `unavailable`) |
| Skills & quality | Native scopes plus direct `pobr-pack` projection of `overlay/gem_effects.json`, `overlay/skill_overrides.json`, and `overlay/stat_set_labels.json` (retired from `compat_seed`) | `rules/policies/stat-set-codec.json` retains 3 legacy PoB2 code-order overrides; a few quality branches lack display indices |
| Passive tree | `base/passive_tree.json` and `base/passive_tree_meta.json` project directly from client `facts` (DAT + PSG + CSD + pinned official tree coordinates), retired from `compat_seed` | `rules/policies/passive-tree.json` retains edge-case context guards; a small set of nodes without CSD falls back to same-patch official tree text |
| Runes & soul cores | Fully projected from `SoulCores`/`SoulCoreStats` + global CSD, retired from `compat_seed` | 3 entries without client CSD are declared explicitly in `rules/policies/socketables.json` (fails loudly if client adds CSD later) |
| Descriptions & tiers | `overlay/stat_descriptions.json` (global/passive/aura) and `overlay/mod_scalability.json` project directly from CSD + lookup tables, retired from `compat_seed` | Rare duplicate-owner or unsupported-handler CSD records are logged in receipt diagnostics |
| Actors, constants & links | `overlay/minions.json`, `overlay/spectres.json`, `overlay/granted_effect_minions.json`, monsters, totems, boss values, `item_granted_skills.json`, `unarmed_data.json`, and game/character constants all project directly from `facts` + `rules/policies/actors-*.json`, retired from `compat_seed` | Curated minion/spectre membership lists and historical `mod_list`/`spawn_location` entries remain in `rules/policies/actors-*.json` |
| Uniques | `overlay/uniques.json` combines the 435-entry `compat_seed` base layer with direct projections for lookup diamond jewels and curated 1.0/abyss uniques in `rules/policies/uniques.json` | Client ships no server `Unique -> Base/Mods/Rolls` assembly table; new uniques require curation in `rules/policies/uniques.json` plus `poe2-zh-cn-stats` translations |
| Localization & display | `zh-CN` and `zh-TW` wired end to end (including `ItemClasses.Name`, gem descriptions, and reviewed supplements); measure live gaps via `mise run i18n:coverage` and `mise run audit:display` | Some passive lines, affixes, and names remain untranslated; China-client numeric equivalence remains uncertified |
| Visual sprites | Derived WebP atlases from `ackness/repoe` `art/<patch>-<n>` pinned in `web/art.lock.json` and served by Web UI | Art archive updates follow manual `art:extract` + lock bump PRs |

Raw acquisition provenance lives in [RePoE `sources/`](https://github.com/ackness/repoe/tree/master/sources)
and [Translation `sources/`](https://github.com/ackness/poe2-zh-cn-stats/tree/main/sources);
`pipeline/imports/sources.lock.json` records PoBR's consumer acceptance decisions.

## Current Priorities

1. Land focused, reproducible engine and data batches without blocking unrelated
   application fixes on release windows.
2. Fill data or semantic gaps affecting real builds with minimal consumer edits;
   optimize performance only against measured bottlenecks.
