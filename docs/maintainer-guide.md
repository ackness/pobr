<a id="maintainer-guide"></a>

# Maintainer Guide

**PoBR** is Path of Building in Rust: an independent Rust build calculation
engine for Path of Exile 2 that preserves PoB2 build-code compatibility. The
engine aggregates structured modifiers (`Modifier`), evaluates multiple skills,
and retains item, affix, passive, gem, and config provenance for breakdowns and
attribution.

All contributors and coding agents share the build, validation, architecture,
and diagnostic rules on this page. [AGENTS.md](../AGENTS.md) (imported by
[CLAUDE.md](../CLAUDE.md)) provides the concise everyday summary; where prose
and code disagree, code and regression tests win.

## Document Map

| Need | Document |
| --- | --- |
| Three-repo architecture, local cross-repo testing, and multi-repo PR ordering | [Cross-Repository Contributor Guide](cross-repo-guide.md) |
| Daily commands, caches, CI routing, merge/release mechanics, external PRs | [Development and CI Workflow](development-workflow.md) |
| Data adoption, art lock updates, releases, deployment, and rollback | [RELEASING.md](../RELEASING.md) |
| Exact files and focused checks for common edits | [Change Recipes](recipes.md) |
| Modifier rule syntax and overlay data | [Contributing Modifiers](contributing-mods.md) |
| Per-mechanic game sources, implementations, and assumptions | [Mechanics Notes](mechanics/README.md) |
| CLI / WASM output fields and Calcs breakdowns | [Calculation Outputs](calc-outputs.md) |
| Build model, imports, saved sessions, orchestration, caches, Web runtime | [Build Model](build-model.md) |
| Data sources, three-repo ownership, storage boundaries, update pipeline | [Data Architecture](data-architecture.md) |
| Active locks, domain status, and remaining gaps | [Data Status](data-status.md) |
| Remaining PoB2 compatibility files and deliberate differences | [PoB2 Differences](pob2-differences.md) |
| Diagnostic outputs, line usage ledger, reference basis, and corpora | [Diagnostics](diagnostics.md) |
| Import formats / Web UI contracts | [Import Formats](import-formats.md) / [Web Contracts](web-contracts.md) |

Task-oriented entry points live in [docs/README.md](README.md).

## Build Environment

- Local development and agents use `mise` (`mise trust && mise bootstrap --only packages,tools,task`;
  run tasks with `mise run` and ad-hoc commands with `mise exec --`). CI uses
  official/maintained Actions pinned to the same tool versions. Development
  commands are `mise.toml` tasks backed by the `devtools/` Python package
  (`devtools/dev.py` wraps Cargo/shell tasks). Keep development commands out of
  `apps/pobr-cli` (`pobr`) and `apps/pobr-wasm`.
- **One `./target` per worktree**: run one Cargo command at a time in the
  foreground per worktree and never share a writable `CARGO_TARGET_DIR` across
  worktrees (symptoms: silent stall on `Blocking waiting for file lock`—do not
  pipe stderr through `tail` in a way that hides lock messages).
- Recurring new-worktree and sandbox errors live in
  [AGENTS.md — Common Pitfalls](../AGENTS.md#common-pitfalls).
- When warming a fresh worktree without a shared Cargo fork, use
  `mise run warm <warm-checkout>` (CoW reflink if supported, else `cp -a`; see
  [local cache reuse](development-workflow.md#local-cache-reuse)). Analysis
  tools can reuse an existing binary/cache via `POBR_BIN` and `POBR_CACHE_DIR`
  ([working in a new worktree](recipes.md#working-in-a-new-worktree)).
- Check disk usage with `mise run cache` and `mise exec -- df -h .` before
  large builds; follow
  [storage decisions](development-workflow.md#storage-decisions) rather than
  running `cargo clean` automatically.
- Root `Cargo.toml` intentionally sets `[profile.dev]` to
  `debug = "line-tables-only"`, `incremental = false`, and
  `[profile.dev.package."*"] opt-level = 3` so third-party crates stay fast and
  cached. Do not change profiles, features, or `RUSTFLAGS` casually.
- Rust edition 2024. Root `[workspace.package].version` tracks application
  releases (`v0.x.y`); library crates under `crates/` keep independent versions
  for build reuse.

## Validation Tiers

**Choose validation by risk, payoff, and cost—do not treat full local builds as
mandatory for every commit.** Documentation edits need diff, link
(`python3 -m devtools check-docs`), and example review; algorithmic or
cross-boundary changes benefit from focused tests, compilation, or independent
review. Remember that `cargo check` still compiles dependencies, proc macros,
and build scripts.

Final acceptance evidence expected before merging (individual workers do not
have to run every step locally):

| Change type | Required acceptance evidence |
| --- | --- |
| Local Rust logic / algorithm | Code & caller review + regression assertions; `mise run verify <crate> <suite> [filter]` as needed; green automatic `PR integration / Full gate` before merge |
| Modifier rules | Cite game source + `examples`; run `mise run data:prepare`, `pobr-parity mod-audit --check`, and `cargo test -p pobr-parity --test real_data` |
| Calculation / Modifier / parser | Focused mechanic tests; green `PR integration / Full gate` (including parity/reference baselines); batch `triage`/`accuracy` as needed |
| Cross-crate API / DTOs | Direct consumer contract & regression tests + `mise run schema:check`; green `PR integration / Full gate` |
| Web TS / React / Worker | Typecheck + relevant Vitest / Worker suites; run local [`mise run e2e`](development-workflow.md#browser-tests) (`@smoke` + affected specs) for UI interactions |
| Rust -> WASM / Web contract | Full CI WASM rebuild, contract checks, and standalone package smoke; local `mise run e2e` for interactive impact |
| Data lock adoption / art lock update | Review `patch:sync` receipt & `data:adopt` identity diffs (or `web/art.lock.json` checksum); green `PR integration / Full gate` (includes data-bump smoke E2E) |
| Automation / workflow scripts | `mise run check:workflows` (shell, `actionlint`, Python, Node, `check-docs`; no Rust build) |
| Docs only | Diff, link (`python3 -m devtools check-docs`), and example review; no product build |

- Discover test targets without compiling via `mise run targets`, then target a
  single `--test <suite>` or `--lib`. Avoid blindly chaining
  `check -> build -> clippy -> test`.
- Report code inspection, review, `cargo check`, and runtime tests distinctly;
  never claim one as another.
- **Centralized integration**: coordinators integrate worker branches and
  verify once via automatic PR CI (`PR gate` and `PR integration / Full gate`).
  Never dispatch a second manual CI run when PR CI is already selected.
  `mise run gate` remains an optional local batch runner on a warm checkout.
- **Pre-push check**: coordinators run `mise run check:pr` before pushing (or
  enable `mise run hooks:install`; see
  [daily commands](development-workflow.md#daily-commands)).
- **Risk-proportional review**: use an independent reviewer for complex or
  high-risk changes (core engine, persistence/import compatibility, toolchain,
  releases); small fixes and docs do not need a separate audit ceremony.
- Pure Web TS/CSS edits reuse existing WASM; rebuild WASM only when Rust,
  features, or toolchain inputs change.

## Common Commands

```bash
mise run check:pr                                 # Offline pre-push check by changed areas
mise run check:pr --quick                         # Fast edit-loop check
mise run targets                                  # List test targets without compiling
mise run verify build skills support_gating::     # Targeted tests + fmt + Clippy
mise run test rules parser mod_parser::           # Single suite + filter
mise run data:prepare && mise run data:check      # Compile/install pinned data; verify clean data/
mise run art:prepare                              # Fetch & verify pinned WebP visual art archive
mise run data:adopt .cache/<replay>               # Promote verified v3 review lock into data.lock.json
mise run schema:check                             # Check WASM TypeScript contract drift
mise run gate [--only step,...]                   # Optional local batch gate

mise exec -- cargo run -p pobr-cli -- calc run -b <build.pobr.json> [--json]
mise exec -- cargo run -p pobr-parity -- calculate-build --file <code.txt> [--breakdown TotalDPS,Life] [--usage] [--reference-basis] [--json]

mise run triage [set-or-build-dir ...]            # Batch compare builds vs. reference & pinned PoB2
mise run diagnose <build>                         # Import loss, reference diffs & dropped inputs
mise run compare <build> [Stat ...]               # Stat-by-stat diff vs. pinned PoB2 (needs vendor/LuaJIT)
mise run gaps [--kind unique|passive|...]         # Ranked game-text gaps; inspect one with `mise run gap`
mise run lookup <id-or-name> [--level N]          # Inspect game data skills, stats, bases, passives, uniques
mise run accuracy [dir-with-codes]                # Compare build codes against embedded reference values
mise run skills:sweep / mise run config:coverage  # Skill and config coverage sweeps
mise run audit:display [--release <tag>] <corpus> # Headless Web display check: errors, raw IDs, missing text
```

Output details live in [diagnostics.md](diagnostics.md); additional tasks live
in [development-workflow.md](development-workflow.md). PoB2 oracle:
`mise exec -- bash tools/pob2-oracle/run.sh <build.xml>`; modifier rule audit:
`mise exec -- bash pipeline/diagnostics/modifier-audit.sh [--offline]`.

## Parallel Agents, Commits, and PRs

- Parallel writers use isolated checkouts/branches (git worktrees); read-only
  researchers may share a clean checkout. **Never use `git stash`** (shared
  across worktrees).
- Delegated workers commit locally; the coordinator integrates, regenerates
  generated files instead of hand-merging them, and owns authorized pushes/PRs.
  After integrating modifier rule batches, run `mise run data:prepare`,
  `pobr-parity mod-audit --check`, and `cargo test -p pobr-parity --test real_data`.
- Keep concurrent agents on disjoint files; duplicate display IDs or rules are
  semantic conflicts resolved by the later writer.
- **CLI-only AI interface (never MCP) & zero-cookie network boundary**: PoBR
  will **never** implement or ship an MCP server or daemon; all AI-agent
  workflows execute the standalone `pobr` CLI directly (`pobr --skill`,
  `pobr setup`). Public live commands (`econ`, `trade live-*`, `ninja`,
  `debug wegame`, public share URLs) must remain strictly zero-cookie,
  HTTPS-only in production, stop immediately on HTTP 403/429 without retry,
  and exit with code `5` under global `--offline`.
- Use concise English commit subjects (`fix: preserve skill selection`,
  `docs(pipeline): ...`), one logical change per commit. Merge PRs with merge
  commits. PR descriptions explain problem, change, actual validation, and
  remaining limits; external contributor rules live in
  [CONTRIBUTING.md](../CONTRIBUTING.md).

## Workspace Layout

Root [Cargo.toml](../Cargo.toml), crate `src/lib.rs` exports, and architecture
tests (`devs/scripts/test_architecture.py`) are authoritative. 12 Cargo
workspace members: 8 libraries, 2 applications, 2 Rust tools (`web/` and the
Lua oracle live outside Cargo). The v3 data pipeline compiles `facts` from
`ackness/repoe`, `locale` from `ackness/poe2-zh-cn-stats`, and the pinned
`compat_seed` through `tools/pobr-pack` + `rules/`. Before modifying packet
types or loader semantics in `pobr-data`, read
[data contract versioning](data-architecture.md#31-data-contract-versioning).

| Member | Responsibility |
| --- | --- |
| `crates/pobr-data` | Pure data schemas (`catalog/`, damage, build config, display stat, monster types, and pure `text` helpers); zero calculation or I/O |
| `crates/pobr-calc` | Pure math kernel (`model/`, `aggregate/` `ModDb`, `calc/`, `attribute/` `TraceGraph`); depends only on `pobr-data` + `thiserror`, zero text parsing or I/O |
| `crates/pobr-rules` | Text parsing (`parse/`), rules & `HandlerRegistry` (`rules/`, `handlers/`), source ingestion (`ingest/`), `skill_env/`, and rule-aware `session`; zero production I/O |
| `crates/pobr-gamedata` | Runtime data loader; all production file I/O for game data (`GameData::new(version_dir)` lazy domain loading, `GameData::from_memory` for WASM) |
| `crates/pobr-i18n` | Language-agnostic game-text engine (`LocalePack`, `LineParser`, `LineRenderer`) driven by locale `_meta.json` fallback chains; depends only on `pobr-data`, `serde`, `serde_json` |
| `crates/pobr-tree` | Passive tree topology, allocated node modifiers, radius jewels, and `AllocationTree::edit` |
| `crates/pobr-build` | Build state, PoB2 code/XML codec, `.build` planner codec, calculation orchestrator, `BuildSession`, 17 offline planners (`planner/`), shared JSON API, `display/` catalog & detail views, diagnostics, and locale loading |
| `crates/pobr-item` | Shared `ParsedItem` segmentation (`ItemDraft` lossless editor view vs. evaluated calculation view) |
| `apps/pobr-cli` | Standalone CLI `pobr`: build sessions, calculation, comparison, item/tree/skill/config editing, 17 offline planners (`pobr optimize` / `pobr trade`), built-in `pobr --skill` docs, and `pobr debug wegame` ([docs/cli.md](cli.md)) |
| `apps/pobr-wasm` | Thin WASM FFI boundary (`wasm` feature), `build_api/` `ts-rs` TypeScript contract export, and `diagnostics` feature targets; packaged with zero-dep Developer SDK `sdk.mjs` ([docs/wasm-package.md](wasm-package.md)) |
| `tools/pobr-pack` | Offline facts + locale compiler and config-relevance tool (`build`, `config-relevance`, `verify-rules`) backing `data:prepare`, `data:migrate`, and `patch:sync` |
| `tools/pobr-parity` | Offline PoB2 parity runner, exporter-rule pruning, corpus diagnostics, L2 snapshots, and `mod-audit` (strictly excluded from `pobr-cli`/`pobr-wasm` dependencies) |
| `tools/pob2-oracle` | Non-Cargo Lua wrapper launching pinned PoB2 headlessly and emitting JSON calculation breakdowns |

Dependency direction flows strictly upward from `pobr-data` -> `pobr-calc`/`pobr-item`/`pobr-tree`/`pobr-gamedata`/`pobr-i18n` -> `pobr-rules` -> `pobr-build` -> `apps/*` and `tools/*`. Test helpers (`test-rules`, `test-pins`, `test-fixtures`, `test-real-data`) stay behind dev-dependency features.

Other top-level directories:
- `web/` — React / TypeScript / Vite app (runs WASM in a module Worker, pins RePoE WebP art atlases in `web/art.lock.json`, includes `web/e2e/` and `web/worker-tests/`).
- `rules/` — Evergreen domain policies, engine presets, and shared overlays.
- `data/` — Git tracks only `CURRENT` and owned overlays (`local_mods.json`, `special_mods.json`); `data/<patch>/` is compiled locally by `mise run data:prepare`.
- `pipeline/`, `devtools/`, `devs/`, `examples/`, `docs/mechanics/reference/`.

**Data pipeline**: Game facts (`facts/<patch>-<n>`), visual art atlases
(`art/<patch>-<n>`), and locale packages (`locale/<patch>-<m>`) come exclusively
from immutable owner Releases pinned in `pipeline/data.lock.json` and
`web/art.lock.json`. `mise run data:prepare` compiles the schema-3 snapshot and
writes ignored `generated/prepared-receipt.json` (protected by `lock_sha256` and
`compiler_inputs_sha256`). See [data-architecture.md](data-architecture.md),
[cross-repo-guide.md](cross-repo-guide.md), [pipeline/README.md](../pipeline/README.md),
and [RELEASING.md](../RELEASING.md).

## Runtime Data and Sessions

- Active data version resolves from `POBR_DATA_VERSION`, then
  `POBR_DATA_ROOT/CURRENT` (default `data/`), failing closed if both are absent.
  Imports and calculations target only the active passive tree.
- Schema-3 `manifest.json` enumerates runtime files and SHA-256 digests;
  unlisted files do not exist. `patch/` and `overlay-common/` are separate
  overlays. `GameData` validates and caches an immutable snapshot on first
  access; create a new instance after replacing data on disk.
- `GameData::identity()` digests snapshot, shared overlays, and active patch
  into response `provenance` (`engine_version`, `data_version`, `data_sha256`).
- `CalculationSession` / `Env` runs exactly once (`AlreadyPerformed` on re-run);
  build entry points return read-only `CompletedCalculationSession`.
- Callers must preserve `unsupported_modifiers`, `missing_items`, and
  `item_errors` diagnostics rather than silently treating them as zero effect.

Details: [build-model.md](build-model.md).

## Calculation Engine Architecture

Split by modifier lifecycle across `pobr-calc`, `pobr-rules`, and
`pobr-build::display`:

| Directory | Role |
| --- | --- |
| `model/` | `Modifier`, `ModTag`, evaluation context `CalcConfig` |
| `parse/` | Text -> `Modifier` (`mod_parser/`, `mod_cache.rs`) |
| `rules/` | Rule tables -> `Modifier`: stat maps, special mods, config, buff interpretation, `skill_stats.rs`, handler contracts |
| `ingest/` | Source ingestion (item, passive, skill, character, campaign) preserving `SourceId` |
| `skill_env/` | Skills & stat sets, support eligibility, buff specs, minions, triggers, weapon contributions |
| `aggregate/` | `ModDb`: sum / more / flag / override / list queries with trace support |
| `calc/` | `CalculationSession` / `Env` and offence, defence, ailment, buff, EHP, recovery passes (`perform.rs`) |
| `attribute/` | `TraceGraph` and direct / marginal / interaction attribution |
| `pobr-build::display` | Display field `catalog.rs`, units, panel views, and `SessionDetailExt` (`tools/pobr-parity/src/pob_keys.rs` owns PoB2 key mapping) |

Data flow: data/text -> parse & rule mapping -> ingest -> `ModDb` -> `calc` ->
`OutputTable` / Breakdown / Trace / Attribution.

`crates/pobr-build/src/calc_orchestrator/` orchestrates full builds (`prepare.rs`,
`sources.rs`, `inject.rs`, `skill/`, `item/`, `full_dps.rs`, `diagnosis.rs`).
Invariants:
- Resolve complete skill, config, and weapon state before calculation (never
  placeholder-fill and patch later).
- Source ingestion holds only `SourceWriter` (no `ModDb` reads) until
  `finish_sources` hands it off.
- `KeywordFlags::from_name` must fail on unknown keyword names (dropping a
  keyword widens a modifier to all skills).
- Pass stat-map catalog, observation mode, and trigger sub-calc state explicitly
  via `CalculationContext` (no thread-locals); use `calculate_with_data_report`
  for mapping diagnostics.
- Auras and buffs flow exclusively through `calc/buff_pass.rs` (gated by
  `mode_buffs`, and curses/debuffs by `mode_effective`).
- Mutable writes to `Env` stay inside `perform`; parallelism runs only over
  read-only snapshots.
- Per-skill, FullDPS, and trigger sub-calculations share memos only within the
  same explicit `SelectionScope` (never across different gear or weapon sets).
- `DataCalcCache` keys destructure every input field explicitly (no `..`).

## Relationship to PoB2

PoBR is an independent PoE2 engine, not a PoB2 port. PoB2 build-code
import/export is a permanent product feature; PoB2 data and Lua formulas are
dependencies being steadily retired without breaking gates.

- Derive mechanics from game data (`data/<ver>/base/` stat IDs, skill tables,
  constants, modifier text, official patch notes) and cite those in code/tests
  (e.g. `attack_damage_final_permyriad_per_rage = 100` in
  `crates/pobr-calc/src/calc/rage.rs`). Use PoB2 only as a cross-check.
- Add skill stat mappings in `crates/pobr-rules/src/rules/skill_stats.rs`
  (keyed by game stat ID, checked ahead of `rules/engine/overlay/skill_stat_map.json`).
- Do not add `vendor X.lua:line` comments; describe the game rule itself.
- Own modifier rules declare `exporter: "absent"` or `"differs"` plus
  `game_source`. Document confirmed deliberate differences in
  [pob2-differences.md](pob2-differences.md) and register affected rows in
  `devs/scripts/known-differences.json`.
- Almost all domains now project directly from RePoE `facts` via `tools/pobr-pack`
  and `rules/`; `--compat-seed` retains only 3 compatibility files
  (`generated/special_vendor.json`, `overlay/trade_catalog.json`, and the base
  layer of `overlay/uniques.json`).
- `vendor/PathOfBuilding-PoE2/` is gitignored and pinned in
  `devs/reference-sources.json` (`mise run vendor`, search via
  `mise run vendor:lua "<pattern>"`).

## Parity System (Regression Baselines)

Four validation layers (PoB2 is a cross-check, never ground truth):

| Layer | Evidence | Gate |
| --- | --- | --- |
| L1 Mechanics | Synthetic & game-rule assertions; golden / dual-run invariants | Always runs |
| L2 Output Snapshot | [output_snapshot.rs](../tools/pobr-parity/tests/output_snapshot.rs) ([snapshot.rs](../tools/pobr-parity/src/snapshot.rs)) computes PoBR's native outputs over the current-season corpus | Verifies loaded `GameData` matches `generated/prepared-receipt.json` (`lock_sha256`, `compiler_inputs_sha256`, `snapshot_manifest`) and compares every stat; 0-diff passes across `runtime_identity` changes |
| L3 External Reference | `reference_agreement_does_not_regress` vs. embedded build-code values; `triage` uses PoB2 to localize causes | Enforces build count, comparable rows, and agreement floor |
| L4 Live Feedback | Unsupported lines, player reports, data coverage | Feeds fix backlog (not a numeric gate) |

**One axis per PR**: engine (Rust + owned rules) OR data lock. Engine PRs must
not change L2 outputs unexpectedly (intentional deltas require explicit
line-by-line review and re-recording L2). Data PRs keep the engine fixed and
attribute every L2 delta before updating `examples/output-snapshot.json`:
- `game changed` — with patch notes or fact-diff evidence;
- `new content unsupported` — tracked in coverage and follow-up issue;
- `unexplained` — file an investigation issue without blocking data adoption.

`examples/output-snapshot.json` records `runtime_identity`, `engine_version`,
and string-formatted values rounded to 6 decimal places (explicit `"Infinity"` /
`"-Infinity"`; `NaN` always fails). Re-record/report commands live in
[L2 output snapshot commands](development-workflow.md#l2-output-snapshot-commands).

Reference comparisons use `pobr_parity::reference_conditions()` +
`pobr_parity::on_reference_basis()` (`tools/pobr-parity/src/basis.rs`). Register
new exporter-absent models in `on_reference_basis` and single modifier rules via
`exporter`, never by lowering per-build baselines.

Integration test targets:
- `pobr-calc`: `aggregation`, `defence`, `engine`, `offence`
- `pobr-rules`: `aggregation`, `defence`, `engine`, `golden`, `offence`, `parser`, `real_data`, `sources`
- `pobr-build`: `codec`, `display`, `dualrun`, `parity`, `planner_file`, `real_data`, `skills`

## Diagnosing Numeric Discrepancies

### Static Simulation Scope and Trade-offs

PoBR aims for PoB2-class calculation with broader modifier coverage for the
current game patch (never adding legacy-patch compatibility layers):

- **Calculate static effects directly** from gear, passives, skills, and active
  options.
- **Expose user settings for combat conditions** (stacks, trigger rates, nearby
  enemies, recent events) matching PoB2 options and adding new ones as needed.
- **Compute what is determinable first** (e.g. per-hit trigger damage plus
  user-configured trigger rate) without inventing event rates, uptime, or
  history.
- Preserve raw modifier text and diagnostics. Use `unmodelled` only when game
  data is missing or outcomes are purely random under any user setting (stating
  why). Reserve `no_effect` / `S0` strictly for text that cannot affect any
  output under any condition.

### Diagnosis Loop

Batch first, individual builds second (see [diagnostics.md](diagnostics.md)):

1. Run `mise run triage` against the current corpus (`engine` = PoB2 agrees with
   reference, `reference` = both calculators agree, `both` = three-way split).
2. Fix top causes affecting the most builds using triage clusters, unparsed
   templates, `calculate-build --usage`, and `mise run gaps` / `mise run gap`.
3. Validate once per batch (prefer automatic PR Full CI, or `mise run gate` on a
   warm checkout), re-run `mise run triage`, and raise baselines with evidence.
4. Drill into remaining outliers with `mise run diagnose`, `mise run compare`,
   and `--breakdown ... --usage`.
5. Never treat PoB2 or embedded reference values as truth; resolve conflicts from
   game data and record deliberate differences in `pob2-differences.md` +
   `known-differences.json`.

### Inputs Must Never Disappear Silently

Every dropped input leaves a diagnostic (`ImportReport`,
`unsupported_modifier_texts`, `Diagnosis`, `pobr_build::usage::line_usage`):
- Register modifier readers so diagnostics track them
  ([registering new modifier readers](diagnostics.md#registering-new-modifier-readers)).
- Call `SourceWriter::note_line` when consuming or stripping modifier lines
  outside `ModDb`.
- Register pass/orchestration conditions in `calc/pass_vars.rs::PassCondition`
  (`PassMultiplier`) or `diagnosis.rs::OrchestrationCondition`.
- Wire new gem level/quality text paths into `skill::resolve::gem_property_bonuses`.
- Reject partial parses (`Parsed` with remaining `unparsed` text) back to
  unparsed raw lines rather than applying half a modifier.

## Game-Mechanic Verification Order

Verify before implementing any mechanic:
1. Game data (`data/<ver>/base/` via `mise run lookup`), item/gem text, and
   official patch notes;
2. PoE2 Wiki / PoE2DB;
3. `docs/mechanics/reference/` (early PoE2 0.5.0 Chinese notes; may be stale);
4. Vendored PoB2 Lua (cross-check only; PoE1 formulas often differ from PoE2,
   e.g. armour formula `*5` vs. `*10`).

## Key Conventions

- **Stable IDs internally** (`StatId`, `ModName`, `SourceId`); localize only at
  display boundaries (Web UI copy in `web/src/locales/`, game text via
  `pobr-i18n` locale packs). Code and comments are in English.
- **Style & test layout**: Rust edition 2024 (`rustfmt`, 4-space); TypeScript
  (2-space); `snake_case` Rust functions/modules, `PascalCase` types/React
  components; Rust integration tests in crate `tests/`, frontend unit tests
  colocated `*.test.ts`, browser specs in `web/e2e/*.spec.ts`.
- **Determinism**: identical inputs yield byte-identical outputs (never depend
  on `HashMap` iteration order).
- **Lossless compatibility**: preserve raw item text, unknown config keys, and
  JSON compatibility; bump `pobr_wasm::SCHEMA_VERSION` and Web
  `EXPECTED_SCHEMA_VERSION` together.
- **Production purity**: `POBR_DBG_*` / `POBR_GATE_DENY` (`dbg_env!`) exist only
  in debug builds; test helpers live behind dev features.
- **Three layers of feature coverage**: engine calculation, JSON/CLI output, and
  Web UI controls/breakdowns.

## Documentation Upkeep

- Keep this guide focused on cross-cutting, durable rules. Put per-mechanic
  rules in [mechanics/](mechanics/README.md), outputs in
  [calc-outputs.md](calc-outputs.md), build/session contracts in
  [build-model.md](build-model.md), and PoB2 deltas in
  [pob2-differences.md](pob2-differences.md).
- Update this guide and [AGENTS.md](../AGENTS.md) whenever crate boundaries,
  parity rules, or validation flows change; update
  [web-contracts.md](web-contracts.md) when Web behavior changes.
- Maintain every rule in one home and link rather than copy. Rewrite or delete
  superseded text instead of appending history. Keep scratch audits and
  measurements in gitignored `study/` or `.cache/`.
- Developer, architecture, and workflow docs are maintained in **English**;
  `README.zh-CN.md` and `web/README.zh-CN.md` mirror end-user READMEs for
  Chinese users. Always run `python3 -m devtools check-docs` after doc edits.
