# PoBR Data Pipeline (`pipeline/`)

Downloads immutable external inputs declared by the sole active data lock
[`data.lock.json`](data.lock.json) (`pobr-data-lock/v3`)—neutral game facts
from `ackness/repoe` (`facts/<patch>-<n>`), locale packages from
`ackness/poe2-zh-cn-stats` (`locale/<patch>-<m>`), and the pinned `compat_seed`—and
compiles them locally with evergreen [`rules/`](../rules/README.md) through
[`tools/pobr-pack`](../tools/README.md) into schema-3 runtime snapshots and
compact Web bundles.

PoBR never decodes raw PoE2 clients. Raw DAT/CSD/PSG decoding, neutral `facts/*`,
WebP visual atlases (`art/*`, pinned separately in `web/art.lock.json`), and
async `china-text/*` live in `ackness/repoe`; runtime JSON projection lives here
in `tools/pobr-pack/` + `rules/`. Three remaining legacy compatibility files
stay in pinned `--compat-seed` (`generated/special_vendor.json`,
`overlay/trade_catalog.json`, and the base layer of `overlay/uniques.json`).

See [Data Architecture](../docs/data-architecture.md) for boundaries,
[Data Status](../docs/data-status.md) for live domain status,
[Cross-Repository Contributor Guide](../docs/cross-repo-guide.md) for local
three-repo testing, and [RELEASING.md](../RELEASING.md) for adoption and release
procedures.

## Directory Map

| Path | Contents & entry points |
| --- | --- |
| [data.lock.json](data.lock.json) | Sole active production lock (`pobr-data-lock/v3`, input-only): target, locale, `inputs.facts`, `inputs.locale`, `compat_seed`, optional `test_fixtures` (derived output IDs live in ignored `generated/prepared-receipt.json`) |
| [data.lock.v3.json](data.lock.v3.json) | Single-file review lock updated by `patch:sync:pr` / `patch-sync-pr.yml`, validated by `candidate` CI, and promoted via `mise run data:adopt` |
| [runtime/](runtime/build-data.md) | Lock-driven compilation, receipt writing, and compact bundle packing (`data:prepare`, `data:pack`, `data:bundle`); local lock preview/rollback (`data:update`, [locked-update.md](runtime/locked-update.md)) |
| [imports/](imports/sources.lock.json) | Release asset & pinned Git transport, fixture import, ownership/sync verification (`check_data_ownership.py`), and legacy v2 `data:bump` |
| [diagnostics/](diagnostics/README.md) | Version diffs, description source audits, and modifier audits (read-only; never adopts data) |

Run Python modules from the repository root (`mise exec -- python3 -m pipeline.runtime.runtime_pack --help`)
or prefer the stable `mise` tasks below. Keep scratch downloads, reports, and
materialized packs under gitignored `.cache/`.

## Active Data Sources and Projection

| Domain | Source | Projection & boundary |
| --- | --- | --- |
| Bases, affixes, stats, gems, runes, actors | RePoE `facts/<patch>-<n>` (client DAT/OT facts) | Projected directly by `tools/pobr-pack` + `rules/policies/` |
| Gem quality | `GrantedEffectQualityStats` / `GrantedEffects` / `Stats` | `tools/pobr-pack` + `rules/policies/gem-quality.json` |
| Stat descriptions & scalability | Client CSD & lookup tables | `tools/pobr-pack` + `rules/policies/stat-descriptions.json` (`overlay/stat_descriptions.json`, `overlay/mod_scalability.json`) |
| Passive tree & jewels | DAT/PSG, tree CSD, pinned official tree reference | `tools/pobr-pack` + `rules/policies/{passive-tree,jewel-radii,passive-jewels}.json` (plus 4 affinity & 7 timeless tables in `base/jewel_tables.json`) |
| Crafting catalog | Seven-table crafting facts in `facts` | `tools/pobr-pack` -> `overlay/trade_crafting_sources.json` |
| Rules, compat catalog, uniques, locale | `rules/common/` (4), `rules/engine/` (5), 3 `--compat-seed` files (`special_vendor`, `trade_catalog`, `uniques` base + curated uniques), `locale/<patch>-<m>` | Provenance tracked per domain; see [pob2-differences.md](../docs/pob2-differences.md) |

## Sources and Owner Tooling

Raw acquisition provenance lives in RePoE
[`sources/`](https://github.com/ackness/repoe/tree/master/sources) and
`poe2-zh-cn-stats` [`sources/`](https://github.com/ackness/poe2-zh-cn-stats/tree/main/sources).
[sources.lock.json](imports/sources.lock.json) stores PoBR's consumer acceptance
records; PoB2 test reference pinning lives separately in
[devs/reference-sources.json](../devs/reference-sources.json).

## Runtime Bundle Sealing

Versioned snapshots and shared overlays can be sealed and verified offline
([runtime-bundle.md](runtime/runtime-bundle.md)). `mise run data:pack build`
assembles the three-block compact bundle from the prepared snapshot and checks
`release_id` against `generated/prepared-receipt.json` (and CI `--expected-id`).
Full CI compiles the snapshot once in `prepare` (`share` mode) and restores it
across downstream shards.

## Modifier Audit

Audit compiled modifier rules against the pinned PoB2 parser:

```bash
mise exec -- bash pipeline/diagnostics/modifier-audit.sh
# Without vendor PoB2:
mise exec -- bash pipeline/diagnostics/modifier-audit.sh --offline
```

Runs strict rule validation (`pobr-parity mod-audit --check`) first, then audits
corpus lines from stat descriptions, affixes, crafting, implicits, uniques,
passives, rule `examples`, and translated imports. Read-only (never edits rules
or switches data versions).

Outputs (all gitignored):
- `data/<version>/generated/modifier-audit.json` — full reproducible audit snapshot.
- `.cache/modifier-audit/<version>/validation.json` — strict rule validation report.
- `.cache/modifier-audit/<version>/current.delta.json` — regressions, new gaps, resolved and removed lines.
- `corpus.txt` / `oracle.jsonl` — PoB2 comparison input/output.

Classifications: `pobr_gap` (PoB2 parses, PoBR incomplete), `upstream_gap`
(neither complete), `recognized_empty` (0 modifiers), `no_effect` (`S0`,
counted as supported), `uncompared_gap` (offline). Any regression on previously
parsed lines fails the command without overwriting the previous snapshot. See
[contributing-mods.md §7](../docs/contributing-mods.md#7-validate-test-and-open-a-pr).

## Localization and Gem Descriptions

Locale packages (`locale/<patch>-<m>`) come strictly from
[ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats#readme)
via `data.lock.json` (fix translations there, never in PoBR). English gem
descriptions project from `facts` into `overlay/gem_descriptions.json`
([Data Architecture §3](../docs/data-architecture.md#3-release-and-import-contracts));
translations live in `i18n/<locale>/display_texts.json`
(`GemEffects.SupportText`, `ActiveSkills.Description`).

## Commands

```sh
mise run patch:sync --lock pipeline/data.lock.v3.json --fetch --strict --verify-display --verify-l2 --out .cache/<replay>
mise run data:adopt .cache/<replay>                       # Promote verified v3 review lock into data.lock.json
mise run data:version                                     # Print data/CURRENT
mise run data:prepare                                     # Compile/install locked data & write prepared-receipt.json
mise run data:check                                       # Offline: data ownership, rules/common sync, clean worktree
mise run data:pack build --out .cache/runtime-pack        # Assemble compact three-block bundle from prepared snapshot
mise run data:update --lock <lock> --out .cache/review    # Local-only candidate or rollback preview
```

`data:check` verifies `data/` tracks only `CURRENT` and `OWNED_SHARED`
(`local_mods.json`, `special_mods.json`, byte-identical to `rules/common/`) and
leaves no untracked non-ignored files. `data:update` never edits
`data.lock.json`; see [locked-update.md](runtime/locked-update.md).

## Extending and Upgrading

Adoption and release steps live in [RELEASING.md](../RELEASING.md). Key rules:
- **Review -> adopt**: `patch:sync:pr` updates `data.lock.v3.json` (validating
  target agreement and `locale.source.facts` binding); after merge, strict
  replay + `mise run data:adopt` rejects downgrades, verifies display audit and
  zero L2 diffs, and writes `data.lock.json`, `data/CURRENT`, and
  `web/src/lib/configGameRelevance.json`.
- **New data domains**: add raw tables in RePoE `facts/*`, define DTOs in
  `pobr-data` ([§3.1](../docs/data-architecture.md#31-data-contract-versioning)),
  and project them in `tools/pobr-pack/` + `rules/policies/`.
- **Legacy v2 (`data:bump`)**: retained only for historical `pobr-data-lock/v2`
  locks (refuses v3 locks and points to `patch:sync` + `data:adopt`).
