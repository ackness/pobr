# Diagnostics and Line-Usage Ledger

Batch first to isolate shared root causes, then inspect individual builds.
Follow the diagnosis loop in
[Maintainer Guide](maintainer-guide.md#diagnosing-numeric-discrepancies);
command flags and caching live in
[Development Workflow](development-workflow.md#slow-builds-and-on-demand-reports).

## Where Inputs Can Be Lost

Successful import and parsing never guarantee a modifier affected calculation.
The engine tracks loss across four stages:

| Stage | What can drop | Recorded in |
| --- | --- | --- |
| XML -> Build | Rejected items, unmodelled equipment slots | `ImportReport::skipped_items` / `unmodelled_slots` |
| Text -> Modifier | Unparsed lines or partial parses with leftover text | `CalculationSession::unsupported_modifier_texts`, `Diagnosis::unparsed_lines`, ledger `unparsed` |
| Gem stat -> Modifier | Rejected stat-map entry or unmapped stat | `Diagnosis::unmapped_stats` / `unknown_stats` |
| Modifier -> Calculation | Unread modifier name, missing multiplier, unset condition | `unread_modifiers`, `unprovided_multipliers`, `unset_conditions` |

`pobr_build::diagnose` runs the normal calculation pipeline with ModDb /
CalcConfig read tracing and Compare mapping enabled, reporting dropped inputs
alongside the resolved main skill and level.

### Per-Line Statuses

`pobr_build::usage::line_usage` (CLI `calculate-build --usage [--json]`, WASM
`lineUsageJson` / Rust `line_usage_json`) accounts for every input line across
items, flasks/charms, jewels, passives, quest rewards, custom lines, config, and
gem stats:

| Status | Meaning |
| --- | --- |
| `applied` | Contributed to calculation (`used_in` lists target stats) |
| `partial` | Some emitted modifiers were used (still never applies partially parsed raw text) |
| `inactive` | A reader exists, but condition, flag, or state was unmet (`reason` + optional `read_gate: {state, config_option}`) |
| `unread` | No query read this modifier name, or gem level/quality text affected no skill |
| `outside` | Consumed outside `ModDb` (local item defence/damage, gem level/quality, jewel radius, `AdditionalRingSlot`, `GemlingQuality`); `reason` names the reader |
| `no_effect` | Confirmed `S0` no-op or unused config option |
| `unmodelled` | Recognized text whose mechanic is not yet modeled (emits no modifiers) |
| `unparsed` | Whole line could not be parsed completely; zero fragments applied |
| `no_modifier` | Parsed modifier was never stored (needs ledger explanation) |

Orchestration records outside-`ModDb` consumers via `SourceWriter::note_line` /
`LineFate`. Whenever you add local-line stripping or direct text reading,
register it there so the ledger never misreports `unparsed` or `no_modifier`.

### Unset Conditions Are Not Always Bugs

Many conditions are written only when active. Register calculation-pass
conditions/multipliers in `crates/pobr-calc/src/calc/pass_vars.rs`
(`PassCondition` / `PassMultiplier`) and build-derived conditions in
`diagnosis.rs::OrchestrationCondition` so other builds do not emit false
alarms. User-configurable conditions display `config: off`; only conditions with
zero providers indicate a missing input.

## Batch Triage and Gap Tools

### `triage`, `diagnose`, and `compare`

1. `mise run triage` compares the current corpus against embedded references and
   pinned PoB2 (`--json .cache/triage.json` records PoB2 commit, PoBR data
   version, and XML digests).
2. Drill into outliers with `mise run diagnose <build>` (section 1: import loss,
   section 2: reference diffs, sections 3–9: dropped inputs).
3. Inspect game-basis breakdowns with
   `mise exec -- cargo run -p pobr-cli -- calc breakdown -b <build>` (or
   `pobr-parity calculate-build --file <code.txt> --breakdown <Stat,...> --reference-basis [--usage]`)
   and inspect raw data with `mise run lookup <id-or-name>`.
4. Diff stat-by-stat against PoB2 with `mise run compare <build> [Stat ...]`
   (supports minion keys like `MinionTotalDPS` / `Minion:TotalDPS`; lower-level
   output via `tools/pob2-oracle/run.sh`).
5. Judge truth from game text and game data; document intentional differences in
   [pob2-differences.md](pob2-differences.md) and
   `devs/scripts/known-differences.json`.

`triage` buckets every discrepant row:

| Bucket | Meaning |
| --- | --- |
| `engine` | PoB2 matches exported reference; PoBR differs |
| `both` | All three values differ |
| `reference` | PoBR and PoB2 agree, both differing from exported value |
| `no oracle` | No comparable PoB2 value available |
| `known` | Registered intentional difference |

PoB2 oracle outputs cache in `.cache/pob2-oracle/` (shared by `triage` and
`compare`; pass `--refresh` to recompute both sides).

### `gaps` and `gap`

`mise run gaps` merges `generated/modifier-audit.json` with current-season line
usage, normalizing numbers to `#` and ranking by affected build count and source
priority (`unique`, `passive`, `mods`, `compound`, `jewel_node`, `bases`).

Audit categories: `pobr_gap` (PoB2 parses, PoBR does not), `upstream_gap`
(neither complete), `recognized_empty`, `no_effect`, `ledger_gap`.
Usage buckets: `dropped`, `unused`, `config-gated`, `state-gated`,
`skill-mismatch`, `handled`. By default only actionable `dropped` rows are
shown (`--all`, `--kind`, `--limit`, `--json`, `--binary`, `--refresh`).

`mise run gap "<template or text>"` prints numeric variants, matching
`stat_descriptions.json` / `base/stats.json` records, full source text, affected
builds, ledger buckets, and nearby rule candidates. Follow up with
`mise run lookup <stable-id>`.

### Skill and Output Coverage

- `mise run skills:sweep` tests every non-support active effect in active data
  on a synthetic level-90 Witch against pinned PoB2, classifying `agree`,
  `known`, `differs`, `pobr_zero`, `pob2_zero`, `both_zero`, `error`, and
  `pob2_other_skill` (writes `.cache/skill-sweep/report.{json,txt}`).
- `mise exec -- python3 -m devtools output-coverage` compares full PoB2 outputs
  keyed by `pobr-parity pob-keys --json` across the current corpus (`--oracle-cache`,
  `--refresh-missing`).

### Frontend Display Audit

`mise run audit:display [--release <tag> | --package <dir-or-tar.gz> | --data-root <dir>] [--skill-metrics] [--strict] <corpus | build-dir | code.txt ...>`
runs the Web app's actual WASM exports (`decodeBuildJson`, `calculateBuildJson`,
`lineUsageJson`, `skillMetricsJson`, `gemCatalogJson`, `classNamesJson`,
`passiveTreeJson`, `classifyItemLinesJson`, `localizeLinesDetailedJson`,
`localizeNamesDetailedJson`; requires `schema >= 23`) plus `web/src/lib` ESM
display helpers and `web/src/locales/*.json` without launching a browser.

- **Sources**: local `mise run web build` output by default (fails on schema
  mismatch), `--data-root` / `POBR_DATA_ROOT`, `--package`, or `--release v0.x.y`
  (downloads and verifies `SHA256SUMS` into `.cache/display-audit/`; `--refresh`
  re-downloads).
- **Sections reported**: `Errors` (export/item errors, unresolved main skill,
  non-finite numbers, non-positive Life+ES or minion life), `Raw ids` (raw IDs,
  leaked `undefined`/`null`/`NaN`/`[object Object]`/`{0}` across `en-US`,
  `zh-CN`, `zh-TW`), untranslated names/lines, `Supplement` lines (`agent` /
  `human` origin, informational), calculation coverage, and unresolved gems.
- **`--strict`**: exits 1 if `strictFailures > 0`, requested languages are
  missing, or the full gem catalog contains raw IDs. Supports `--json`,
  `--skill-metrics`, `--langs`, `--samples N`, `--no-lines`.
- **Limits**: submits `pob_code` only (not full Web session state), reads data
  from memory rather than browser `h/<digest>/` fetches, uses heuristic Latin
  detection for untranslated text, and excludes Config/Trade/Compare UI pages.

## Readers, Registration, and Parsing Boundaries

### Complete Parsing and Rule Classification

Every ingestion path runs through `ParseOutcome::into_applicable` and applies a
line **only** when `is_complete` is true—partial parses with leftover text fall
back whole to `unsupported` / `unparsed` rather than applying a misleading
fragment. Display markup (`[Thorns|Thorns]`, `[Strength]`) is expanded by
`strip_display_markup` before item annotations are stripped.

`Multiplier` and numeric `MultiplierThreshold` tags map to config options when a
known setter exists (e.g. `use<Kind>Charges` / `override<Kind>Charges`,
`multiplierCursesOnSelf`).

### Registering New Modifier Readers

- Query modifiers by name through `ModDb::named(name)` or aggregation queries—never
  `iter_mods().filter(...)`, which bypasses read tracking and causes false
  `unread` reports.
- Register modifiers consumed outside `ModDb` in
  `diagnosis.rs::READ_OUTSIDE_THE_DATABASE`.
- Register state-gated modifiers in `READ_UNDER_A_STATE` with reader, state, and
  config ID, and add an `inactive -> applied` regression test in
  `crates/pobr-build/tests/skills/line_usage.rs`.
- Keep `S0` strictly for proven no-ops (`no_effect`) and `unmodelled` for
  recognized-but-unimplemented mechanics (`source_note` explains the gap).

## Config Coverage

`mise run config:coverage [--json <file>]` reports `read`, `handler`, `implied`,
`unread`, and `no_effect` per section across the current corpus.
`pobr-pack config-relevance` (wrapped by `devtools/config_relevance.py`)
generates `web/src/lib/configGameRelevance.json` over the 15 owned config files
in `crates/pobr-gamedata/src/domains/config_options/` (checked by
`mise run check:workflows`).

## Reference Basis, Exporter Rules, and Corpus

### Two Calculation Bases

- **Game basis** (production CLI `pobr`, Web UI, default tests): runs all PoBR
  engine models and all owned rules.
- **Reference basis** (`tools/pobr-parity/tests/parity/`, `pobr-parity`):
  combines `DataOrchestratorOptions::against_reference_enemy()` with
  `pobr_parity::on_reference_basis()` (disabling PoB2-absent models such as
  `energy_triggers`, `require_trigger_events`, `rain_landings`,
  `periodic_uptime`, `ancestral_boost_snapshots`, `slam_aftershocks`,
  `affinities`; enabling `sustained_flammability` on 1.0 enemies) and
  `ParityData::reference_data()`. Add `--fresh-guard` when comparing against
  PoB2 0.26.0 flask/charm guard snapshots. Register new exporter-absent models
  in `tools/pobr-parity/src/basis.rs::on_reference_basis`.

### Exporter Rules

Owned modifier rules declare `game_source` plus `exporter: "absent"` or
`"differs"`. Production `pobr-gamedata` ignores `"exporter"` and keeps every
rule; `tools/pobr-parity/src/exporter_rules.rs` owns offline pruning for
reference comparisons (`reference.exporter_absent_rules_omitted`). Single
`absent` rules need no `known-differences.json` entry.

### Corpus and Baselines

Default corpus: [examples/reference-builds/README.md](../examples/reference-builds/README.md).
`reference_agreement_does_not_regress` enforces build count, comparable rows,
and agreement floors without substituting for game-data evidence.
