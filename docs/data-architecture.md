# Unified Data Architecture and Maintenance Design

This document specifies PoBR's long-term data architecture: three-repository
responsibilities, how data enters PoBR, identity and storage boundaries, update
and rollback policy, source rules, and acceptance criteria. It does not track
live progress, commits, or counts.

<a id="5-当前已有数据与实际缺口"></a>
<a id="51-剩余字段与关闭条件"></a>
<a id="52-源码候选采用与玩家验收分别记账"></a>

Live adoption status, open gaps, and priorities live in
[Data Status](data-status.md). For step-by-step local cross-repo development by
external contributors, see [Cross-Repository Contributor Guide](cross-repo-guide.md).
Commands and file layouts live in [Data Pipeline](../pipeline/README.md) and
[Build Model](build-model.md); where prose and code disagree, code wins.

## 1. Goals and Three-Repository Ownership

PoBR consumes game facts, visual art atlases, and localization exclusively from
immutable GitHub Releases published by two upstream owner repositories, imported
temporarily by pinned digest during local testing, CI, and releases. PoBR Git
never stores full game or language data.

| Repository | Primary responsibility | Boundary |
| --- | --- | --- |
| [ackness/repoe](https://github.com/ackness/repoe) | Client acquisition, DAT/PSG/CSD/`.it` decoding, neutral facts (`facts/<patch>-<n>`), derived WebP visual atlases (`art/<patch>-<n>`), async China capture text (`china-text/<patch>-<n>`), standalone `trade2` snapshots | No PoBR damage math, enemy defaults, or build configuration semantics |
| [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) | China/international modifier templates, reviewed supplements, native catalog pairing, and `locale/<patch>-<m>` Releases | Never substitutes translation text for game stat IDs |
| [ackness/pobr](https://github.com/ackness/pobr) | Data contracts (`crates/pobr-data`), lock-driven import, `tools/pobr-pack` + `rules/` compilation, calculation engine, CLI/WASM/SDK, Web app (`web/art.lock.json`), and compact runtime bundles | Never decodes raw PoE2 clients or manufactures raw game facts |

- **Facts belong to RePoE; projection policies and build semantics belong to PoBR.**
  In v3, RePoE publishes neutral `facts/<patch>-<n>`, and PoBR compiles them
  together with `locale/<patch>-<m>`, evergreen `rules/` (`rules/policies/`,
  `rules/engine/`, `rules/common/`), and the pinned `compat_seed` via
  `tools/pobr-pack` into schema-3 snapshots and compact Web packs. Five former
  compatibility files now live in `rules/engine/` (`enemy_presets.json`,
  `config_options.json`, `curse_priority.json`, `mod_parser_rules.json`,
  `skill_stat_map.json`); `--compat-seed` retains only 3 frozen/base files
  (`generated/special_vendor.json`, `overlay/trade_catalog.json`, and the base
  layer of `overlay/uniques.json`).
- **PoB2 reference vs. registered compatibility inputs.** `vendor/` is pinned
  strictly for oracle/parity cross-checks (`compare`, `triage`, build-code
  compatibility)—PoBR never generates production facts or rules from vendor Lua.
  Narrow compatibility exceptions follow
  [Registered Compatibility Sources](#registered-compatibility-sources) and
  [PoB2 differences](pob2-differences.md).
- **Single producer per domain.** Conflicts between sources are decided by
  realm, patch, unit, and scope evidence—never majority vote or last-writer-wins.
  Manual overrides bind to entity, field, patch, expected prior value, reason,
  and evidence.

### 1.1 Cross-Repository Issue Routing

| Problem | Owning repository | Downstream action |
| --- | --- | --- |
| DAT/CSD/PSG decoding, raw slots, byte spans, visual DDS/WebP extraction | `ackness/repoe` | PoBR bumps `facts/*` or `art/*` lock and verifies contracts |
| Trade templates, translation conflicts, manual supplements, client text candidates | `ackness/poe2-zh-cn-stats` (raw CSD glitches fixed in RePoE first) | PoBR adopts new `locale/*` Release; never duplicates worklists |
| Stable ID adaptation, field units/scopes, runtime JSON projection | `ackness/pobr` (`tools/pobr-pack`, `rules/policies/`) | Update types/tests; no upstream lock change unless new raw tables needed |
| Stat semantics, modifiers, build admission, calculation math | `ackness/pobr` Rust crates | Verify CLI/WASM/Web contracts and provenance |
| Unwired translations, missing UI labels, language switching, display grouping | `ackness/pobr` display/Web layer | Keep imported raw text lossless |

### Registered Compatibility Sources

Registered compatibility codecs and the legacy unique base table may retain
pinned PoB2 provenance; when refreshes are required, RePoE restores only the
narrow generator needed, pins source commits in its receipt, and delivers via
standard owner Releases. Because client files omit server `Unique -> Base/Mods/Rolls`
assembly tables, uniques keep the registered base layer supplemented by direct
client projections and curated entries in `rules/policies/uniques.json`.

## 2. Data Flow and Import Timing

```text
RePoE facts/* ────┐
                  ├──► PoBR data.lock.json ──► tools/pobr-pack + rules/ ──► schema-3 snapshot ──► compact pack
Locale locale/* ──┘                                                               │
RePoE art/* ─────────► web/art.lock.json ────► mise run art:prepare ──► Web UI ◄──┴── CLI / WASM / Web
```

| Scenario | Import path |
| --- | --- |
| Local development & real-data tests | `mise run data:prepare` (and `mise run art:prepare` for Web sprites) installs pinned artifacts into ignored `data/<ver>/` and `.cache/` |
| CI | `prepare-data` builds the locked snapshot once in `prepare` (`share` mode) and downstream shards restore and verify it |
| Application release | Tag workflow validates everything and bundles artifacts into GitHub Releases and `pobr.win` without writing data into Git |
| Pure unit tests | Read small synthetic fixtures under `fixtures/synthetic-pack/` with zero external data |

Missing, mismatched, or undeclared inputs fail closed—never falling back to
stale snapshots or floating branches.

## 3. Release and Import Contracts

- **Owner Releases.** RePoE publishes `facts/<patch>-<n>` (`repoe-facts-<patch>.zip` + `SHA256SUMS`),
  `art/<patch>-<n>` (`repoe-art-<patch>.zip` + `SHA256SUMS`), and async
  `china-text/<patch>-<n>`. `poe2-zh-cn-stats` publishes `locale/<patch>-<m>`
  (`pobr-locale-<patch>.zip`, `receipt.json`, `SHA256SUMS`; formal v3 locks
  require `source.facts` to match the selected `facts` archive SHA-256).
- **Test fixtures.** Optional `test_fixtures` pins patch-independent PoBR API
  response samples (preserving their original `target` across patch bumps).
- **Gem descriptions (Contract 1.3).** English lives in optional snapshot member
  `overlay/gem_descriptions.json` (`repoe-gem-descriptions/v1`), projected by
  `tools/pobr-pack` (`projections/gem_descriptions.rs`) with exactly two scopes:
  `ActiveSkills.Description` and `GemEffects.SupportText`. Markup is restricted
  to `[A]` and `[A|B]` (non-nested); unexpected markup fails compilation.
  Translations live under the same scopes in `i18n/<locale>/display_texts.json`
  as `[english, translated]` pairs (omitting missing IDs rather than writing
  `null` so `zh-TW` fallback to `zh-CN` is not blocked).
- <a id="item-class-names"></a>**Item class names (Contract 1.4).** Optional
  `overlay/item_class_names.json` (`repoe-item-class-names/v1`), projected by
  `tools/pobr-pack` (`projections/item_class_names.rs`) with scope
  `ItemClasses.Name` mapping stable `ItemClasses.Id` to verbatim English `Name`
  (blank/whitespace names skipped; missing/duplicate/non-string IDs rejected).
  Locale packs pair by exact stable ID and byte-identical target English.
- **Gem & display supplements.** Reviewed supplements ship in
  `PoBR.BaseItemTypes.Name`, `PoBR.ActiveSkills.Description`,
  `PoBR.GemEffects.SupportText`, and `PoBR.Command.ShortDescription` (display
  only; official client text always takes precedence; never used for import
  matching).
- **Addressing & locks.** [`pipeline/data.lock.json`](../pipeline/data.lock.json)
  (`pobr-data-lock/v3`) pins target, locale, `inputs.facts`, `inputs.locale`,
  `compat_seed`, and optional `test_fixtures` (input-only: derived output IDs
  never go into the v3 lock, preventing merge conflicts across rule/compiler
  PRs). Review updates land first in
  [`pipeline/data.lock.v3.json`](../pipeline/data.lock.v3.json) and promote via
  `mise run data:adopt`. Visual art atlases are pinned separately in
  [`web/art.lock.json`](../web/art.lock.json) (`pobr-art-lock/v1`).
- **Prepared receipts & identity.** `mise run data:prepare` writes ignored
  `data/<patch>/generated/prepared-receipt.json` (`lock_sha256`,
  `compiler_inputs_sha256`, `snapshot_manifest`, `runtime_identity`,
  `release_id`). Schema-3 `manifest.json` enumerates every valid runtime file
  and SHA-256; `GameData::identity()` feeds calculation `provenance`.
- **Rollback.** Rollback operates on the entire data lock file via `git revert`
  (re-verified against current `CONTRACT_VERSION`); local `patch/` overlays
  carry separate identity and are re-validated after rollback.

### 3.1 Data Contract Versioning

`base/passive_tree_meta.json` class entries may carry `integer_id` from
`Characters.IntegerId` for PoB `Spec.classInternalId` (never inferred from array
index).

The shared runtime JSON contract between `pobr-data` and `pobr-gamedata` is
versioned by `pobr_data::CONTRACT_VERSION` (`crates/pobr-data/src/lib.rs`,
currently **1**):

- **When to increment**: any incompatible schema or loader change (field
  rename/removal/type change, optional -> required, enum spelling change, or
  changed meaning of existing bytes). Additive optional fields
  (`#[serde(default)]`) with unchanged fallback semantics keep the same major
  version.
- **Manifest enforcement**: schema-3 `manifest.json` declares top-level integer
  `contract_version`. Loaders and `build_data.prepare` check it first and fail
  closed on absence or mismatch. `contract_version` is preserved in compact
  packs and checked in browser loaders (not mixed into `GameData::identity()`).
- **Tag convention (`contract/<n>.<m>`)**: immutable tags marking major
  contract `<n>` and additive minor revisions `<m>`:
  - `contract/1.0`: initial contract.
  - `contract/1.1`: `game.base_maximum_rage` and `base/active_skill_types.json`
    (`active_skill_types/v1`); unknown native passive stats ignored per node.
  - `contract/1.2`: optional `origin` (`"agent"` | `"human"`) on
    `i18n/<locale>/stat_lines.json` rows (official templates always outrank
    supplements) and optional top-level `origins` on `display_texts.json`.
  - `contract/1.3`: optional `overlay/gem_descriptions.json`, locale scopes
    `GemEffects.SupportText` / `ActiveSkills.Description`, and
    `i18n/zh-TW/display_texts.json`.
  - `contract/1.4`: optional `overlay/item_class_names.json` and locale scope
    `ItemClasses.Name`.
- **Compiler side**: `tools/pobr-pack` writes `pobr_data::CONTRACT_VERSION`
  directly into every compiled manifest.

## 4. Storage Boundaries

| Content | Path | Git |
| --- | --- | --- |
| Code, contracts, data/review/art locks, acceptance ledger | `crates/`, `tools/`, `pipeline/`, `web/art.lock.json` | Tracked |
| Evergreen domain policies, engine presets, owned shared overlays | `rules/`, `data/overlay-common/{local_mods,special_mods}.json` | Tracked |
| Active version pointer | `data/CURRENT` | Tracked |
| Small synthetic test fixtures | `fixtures/synthetic-pack/`, crate `tests/fixtures/` | Tracked |
| Compiled runtime snapshots | `data/<patch>/` | Ignored |
| Non-owned generated overlays | other files in `data/overlay-common/` | Ignored |
| Download caches, rehearsals, reports | `.cache/` | Ignored |
| Synced Web data & art sheets, imported API fixtures | `web/public/data/` (including `art/` & `h/*/art/`), `web/src/fixtures/` | Ignored |
| Pinned PoB2 reference checkout | `vendor/` | Ignored |

`pipeline/imports/check_data_ownership.py` enforces that `data/` tracks only
`CURRENT` plus `OWNED_SHARED` (verified byte-identical to `rules/common/`) and
that `data:prepare` leaves the worktree clean.

## 5. Updates, Adoption, and Release

Policy summary (step-by-step commands live in [RELEASING.md](../RELEASING.md)):

1. **Owner publication**: RePoE publishes `facts/<patch>-<n>` (and `art/<patch>-<n>`);
   `poe2-zh-cn-stats` publishes `locale/<patch>-<m>`.
2. **Review lock & adoption**: `patch-sync-pr.yml` updates
   `pipeline/data.lock.v3.json` for `candidate` CI; after merge, maintainers
   replay strictly and run `mise run data:adopt` to update
   `pipeline/data.lock.json`, `data/CURRENT`, and `configGameRelevance.json`
   (see [Data Status](data-status.md#release-and-adoption)).
3. **Verification**: Adoption PRs pass `PR gate` and `PR integration / Full gate`
   (compiling the snapshot, verifying compact `release_id`, running WASM
   contracts and `@smoke` E2E).
4. **Adoption**: Merging the adoption PR activates the lock on `master` without
   deploying. (`mise run data:update` is strictly for local candidate/rollback
   preview; see [locked-update.md](../pipeline/runtime/locked-update.md).)
5. **Release & deploy**: A separate `release/v0.x.y` PR + annotated `v0.x.y`
   tag re-runs full validation, publishes Release assets, and deploys
   `pobr.win` ([release and deployment](development-workflow.md#release-and-deployment)).

## 6. Source Rules

- RePoE decodes official client resources via PyPoE and pinned dat-schema
  (offline by default; optional `trade2` snapshots stay outside `facts/*` with
  explicit receipts).
- Primary sources by domain: official CDN/local client DAT/PSG/CSD/`.it`/`.ot`
  via RePoE; official `poe2-skilltree-export` for tree geometry/fallback;
  `poe2-zh-cn-stats` for China/international trade catalogs and curated
  translations (never passing Traditional-to-Simplified conversion off as
  official China text).
- Keep raw client files out of Git and public Releases; game data and artwork
  remain property of Grinding Gear Games.

## 7. Identity and Target Domain Structure

Domains organize by game concept (items/affixes, skills/quality, passives/jewels,
actors/minions, descriptions/localization, rules/presets, compatibility codecs):

- **Primary keys**: stable string game IDs (`_row` indices stay intra-export FK
  wiring only). Keep tree graph IDs, definition IDs, trade IDs, and PoB indices
  distinct.
- **Stats & conditions**: retain raw stat IDs, scaling units, scopes, and
  conditions rather than flattening to global bonuses.
- **Explicit unknown states**: distinguish unknown, missing, not-applicable,
  unsupported, and verified—never defaulting all of them to `0`.
- **Skill stat sets & quality**: `stat_set_index` remains the 1-based PoB2
  compatibility index at import boundaries, resolving via `vendor_set_index`
  toward stable `GrantedEffectStatSets.Id` internally. Quality scopes read
  `overlay/gem_quality_stats.json` (`_meta.unapplied_stat_set_scopes`) with
  explicit diagnostics on unknown/out-of-range scopes.

## 8. Quality Targets and Domain Exit Criteria

| Criterion | Required evidence | Non-evidence |
| --- | --- | --- |
| Completeness | Full target definition inventory, all stat slots/branches, dependency closures, documented exclusions | File exists, similar counts |
| Accuracy | Pinned raw bytes & schema, independent checks on units/scopes/calculations | Matching hash only, agreeing only with PoB2 |
| Usability | End-to-end load, search, edit, calculate, save/reopen across CLI/WASM/Web with visible diagnostics | Exporter exited 0 |
| Consistency | Unified domain schemas, stable IDs, clear provenance/realm/version | Directory rename alone |
| Performance | Measured bundle size, cold load, peak RAM, uncached calc & batch planner latency | Warm-cache numbers only |

Exit criteria for retiring legacy compatibility paths require verified
reproducibility on the current-season corpus
([examples/reference-builds/README.md](../examples/reference-builds/README.md)),
one domain at a time, without mixing format migrations and large mechanic
rewrites.

## 9. Maintenance and Cross-Repo Collaboration

Keep upstream-friendly RePoE fixes small and clean; pin PyPoE/schema versions
explicitly. Every cross-repo handoff records producer commit, artifact digests
and schemas, patch/realm, semantic changes, consumer impact, checks run, and
gaps left unrun. Source merge, owner Release publication, PoBR lock adoption,
and app deployment remain distinct deliberate steps.
