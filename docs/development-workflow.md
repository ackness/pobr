<a id="development-and-ci-workflow"></a>

# Development and CI Workflow

Development commands are defined as mise tasks in the root `mise.toml`: `mise tasks` lists all of them and `mise run <task> [args]` executes them, forwarding any arguments after the task name unchanged. Python development and workflow tasks run directly through the unified `devtools/` package (`python3 -m devtools ...`); Cargo and shell wrappers live in `devtools/dev.py`. Canonical agent skills live under `.agents/skills/`, with symlinks under `.claude/skills/` kept as compatibility entry points.
The game CLI (`mise exec -- cargo run -p pobr-cli`, binary `pobr`) provides only game calculation and planning commands—never development tasks.

This document maintains build, test, caching, CI, merging, and release mechanics. For validation tiers, review trade-offs, and calculation conventions see [maintainer-guide.md](maintainer-guide.md); for three-repository coordination see [cross-repo-guide.md](cross-repo-guide.md); for initial Web setup see [web/README.md](../web/README.md); for the data pipeline see [pipeline/README.md](../pipeline/README.md); and for data bumps and app releases see [RELEASING.md](../RELEASING.md).

## Environment: Local mise, Native Tool Actions in CI

Install or update the tool manager following the [official mise guide](https://mise.jdx.dev/getting-started.html). Local machines and agents use the current stable mise; the repository declares the minimum compatible version.
`mise.toml` requests `latest` stable versions of Node, pnpm, Python, wasm-pack, actionlint, and gh, while the committed `mise.lock` pins exact resolved versions, download sources, and checksums. `rust-toolchain.toml` remains the sole source of truth for the exact Rust version, `rustfmt`/`clippy`, and the `wasm32-unknown-unknown` target.

Run local commands via `mise run <task>` or `mise exec -- <command>` when no named task exists; do not let individual agents ad-hoc install an alternate runtime. CI uses official or maintained tool Actions, reading exact versions via [setup-tools](../.github/actions/setup-tools/action.yml) after verifying the binding between `mise.toml` and `mise.lock`; CI does not install mise itself. Missing, stale, or ambiguous lock entries fail immediately—CI never resolves `latest` independently. Test suites and temporary data imports use these pinned versions; pure stdlib routing and gate-summary jobs use the runner Python without reinstalling the full test toolchain. Host Rust jobs do not install the WASM target, and Web-only checks do not restore Rust caches.

One-time setup in a fresh environment:

```bash
mise trust
mise bootstrap --only packages,tools,task    # Host packages -> pinned tools -> daily deps; does not compile the app
# Compatible short entry point; safe to re-run in an existing environment.
mise run setup
```

Supported Unix environments are macOS and Debian/Ubuntu. Host packages are declared via mise's native bootstrap, and `setup` verifies `git`, `make`, and a C compiler; on macOS, Apple SDK / Command Line Tools remain system-provided. `mise` installs locked tools and `setup` installs frozen Web dependencies without downloading browsers, compiling the CLI, or fetching large reference repositories by default.

Additional dependencies are prepared automatically on demand:

| Work area | Entry point and automatic preparation |
| --- | --- |
| Daily Web dev / tests | `mise run web <cmd>`, e.g. `mise run web test <file>`; manual review via [`mise run web:preview`](#local-web-preview) |
| Web UI localization | To add a UI language, copy `web/src/locales/en-US.json` to `<lang>.json`, translate all keys, and set `language.name`. Register it in `web/src/locales/index.ts` so the selector and types update automatically. `mise run i18n:check` verifies key sets, `{placeholders}`, and fallbacks. While translating, you can run `mise exec -- node web/scripts/check-locales.mjs --allow-missing` locally. PR, full CI, and gate Web steps all enforce this check. UI fallback uses `language.fallback`; game text uses the data pack and `language.gameTextFallback`. |
| Standalone game/locale data | `mise run data:prepare` imports pinned owner inputs from `pipeline/data.lock.json`; `data:check` verifies offline. Raw acquisition, decoding, and translation production live in the owner repos. |
| Visual art atlases | `mise run art:prepare` fetches and verifies the pinned `art/<patch>-<n>` WebP/JSON archive declared in `web/art.lock.json` (`pobr-art-lock/v1`) into `.cache/art-downloads/<sha256>`; `mise run web sync-data` (or `POBR_REQUIRE_ART=1 pnpm --dir web sync-data`) publishes it into `web/public/data/h/<sha16>/art/*.webp` and `web/public/data/art/manifest.json`. |
| PoB2 comparison, triage, modifier audit | The relevant tasks depend on `setup:oracle`, automatically preparing the pinned LuaJIT commit and pinned vendor checkout; subsequent runs reuse caches. |
| Browser regressions | `mise run e2e [browser\|smoke\|affected\|default\|release]` (see [Browser Tests](#browser-tests)): `browser` runs Vitest Browser Mode (no data/WASM/dist required); higher tiers check and rebuild WASM, sync data, and build `dist` on demand, prompting `mise run setup:e2e` if Chromium is missing. |

`setup:oracle` exposes the compatible LuaJIT binary in `.cache/runtime/bin`; mise adds that directory to `PATH` and configures `LUA_PATH` for the vendor checkout so no manual shell edits are needed. Default setup builds the pinned upstream commit, while `POBR_LUAJIT` / `LUAJIT` remain supported as explicit debug overrides.
The pinned PoB2 repository and commit are managed in `devs/reference-sources.json`, independently of historical vendor commits recorded in owner parser `_meta`. PoBR never generates production data from `vendor/`; for PoB2 parser comparison run `mise exec -- bash pipeline/diagnostics/modifier-audit.sh` (pass `--offline` when no vendor checkout is present—the report explicitly notes the omission). First-time source builds handle macOS deployment target automatically, and tasks with missing prerequisites fail with actionable messages. `mise run status` reports tool and data status read-only without downloading or building.

Routine installs follow the committed lockfile. To explicitly refresh pinned tools:

```bash
mise lock --bump --platform linux-x64,macos-arm64 node pnpm python gh actionlint aqua:wasm-bindgen/wasm-pack
mise install --locked
mise current
```

Inspect and commit the updated `mise.lock`; this does not alter npm/pnpm/uv dependency lockfiles or historical source receipts. Legacy virtual environments for pinned decoders remain untouched for evidence replay, and ordinary tool bumps do not implicitly recreate them. Passing checks are reused for identical inputs; pins and locks change only during explicit tool or dependency updates. Toolchain changes are verified by full CI rather than making full product builds a prerequisite for daily `setup`.

## Daily Commands

Before pushing, run `mise run check:pr`: it reuses the area-routing rules in `devtools/ci_plan.py` across `merge-base(origin/master, HEAD)..HEAD` plus staged, unstaged, and untracked files; docs-only changes finish immediately. Rust checks formatting first (failing fast), then validates the workspace and runs the exact full-CI Clippy flags (enabling `benchmarks`/`diagnostics` for selected crates) and tests on every touched crate plus its transitive reverse dependents. Crate dependency edges are read from offline Cargo metadata; `mise run check:pr --plan-only` prints the planned areas and packages without running checks.
Only on a clean `release/v<version>` branch based on current `origin/master` whose diff touches exclusively the app version, workspace-inheriting lock entries, and `CHANGELOG.md`, local pre-push narrows to offline release policy, Rust formatting, and locked workspace compilation. Any change to dependencies, toolchains, data, code, or other files runs the normal plan. Automatic full CI on release PRs, remote tag checks, and local `e2e release` all remain enforced.
When automation contracts are affected, check `venv` and `ensurepip` using the actual child `python3` up front so interpreter issues surface immediately.

Changes to data, shared inputs, or full-scope areas check all crates, and full-scope changes run every local area; architecture-boundary changes additionally run `devs/scripts/test_architecture.py`.
Web checks run i18n (including `--unused-ui`), lint (`oxlint`), typecheck (also checking `tsconfig.e2e.json` when local WASM bindings are present), unit tests (including the real-data suite `test:real-data`), Worker tests, and Vitest Browser Mode component tests (`test:browser`) when locked Chromium is installed (printing an explicit `SKIP` when absent). Scripts changes run offline automation contracts.
`*.real-data.test.ts` suites depend on `data:prepare` snapshots and imported API fixtures and are excluded from default `pnpm test`: a fresh source checkout can typecheck and run default unit tests with zero generated artifacts, while CI explicitly runs both suites after `prepare-data`.
`check:pr` skips dependency installation, data downloads, and remote tag queries; it uses already-prepared deps, WASM, and fixtures, failing with an explanation if required inputs are missing.

For fast feedback while editing, run `mise run check:pr --quick`: Rust runs `rustfmt` and `cargo check` on affected packages (skipping Clippy and tests), while Web runs i18n (`--unused-ui`), lint, typecheck, and changed-file unit/browser tests (`--changed origin/master --passWithNoTests`, including uncommitted files), skipping real-data, Worker, and automation-contract suites. Always run full `mise run check:pr` before pushing.

You can opt in once per clone via `mise run hooks:install`, which sets `core.hooksPath` to `devs/hooks` so the pre-push hook runs `check:pr` automatically. **All worktrees of the same clone share this setting** and invoke their own local `devs/hooks`. Skip once with `POBR_SKIP_PREPUSH=1 git push`. Older branches without `devs/hooks/pre-push` push without running the hook. Note that `core.hooksPath` replaces any existing hooks under `.git/hooks`.
PRs touching Rust, production data, or the pipeline trigger full validation automatically—inspect that run directly instead of manually dispatching `ci.yml`. When the pre-push hook is installed, let it run pre-push checks rather than running them twice manually.

```bash
mise run check:pr                             # Before pushing: changed areas, offline
mise run check:pr --quick                     # While editing: fmt, cargo check, i18n, types, changed unit tests
mise run e2e                                  # Browser: @smoke + specs mapped from the change (see below)
mise run data:migrate                         # Offline migration candidates after data:adopt / data:bump
mise run data:accept                          # New-patch acceptance (see New Patch Acceptance)
mise run hooks:install                        # Opt in once per clone; shared by worktrees
mise run targets                              # List current suites without compiling
mise run verify build skills support_gating:: # Selected tests, fmt, and Clippy
mise run test rules parser mod_parser::       # One integration suite and filter
mise run test item lib                        # Library unit tests
mise run lint build skills                    # fmt and selected Clippy target
mise run build                                # Application CLI only
mise run cache                                # Read-only storage and file counts
mise run gate                                 # Optional local batch validation on a warm checkout
mise run gate --only core,parity              # Rerun only the failed steps
mise run warm <warm checkout>                 # New worktree: copy its target/debug (CoW, else cp -a)
```

### Patch Handoff Status (Read-Only)

`mise run patch:status [<patch>]` summarizes live handoff evidence across `repoe` → `poe2-zh-cn-stats` → `pobr` → production deployments without acquiring files, building, modifying locks, fetching Git refs, dispatching CI, or publishing.
By default it invokes RePoE's `client:version` logic to observe the official endpoint and select the advertised patch, falling back to the local lock (and explicitly reporting unknown) if observation is unavailable. Passing an explicit `<patch>` fixes the target regardless of advertised versions. Version 1 inspects the `poe2 / international` target only.

```sh
mise run patch:status <patch>
mise run patch:status --offline --json
mise run patch:status <patch> --repoe /path/to/repoe --locale /path/to/poe2-zh-cn-stats
```

- `--pobr` specifies which PoBR checkout to inspect (defaults to the current tree); the two owner repos default to sibling directories next to the main PoBR checkout or can be passed explicitly. No data is borrowed from another tree.
- Online mode reads remote refs, Release asset metadata, small `SHA256SUMS`/`receipt.json` files, Actions statuses, and `/data/manifest.json` from both production sites. It never downloads ZIP archives, writes caches, or creates report files; missing `gh`, network failures, or absent local remote Git objects are reported as `unknown` rather than implicitly fetched. Refs are re-read at the end of the run, instructing a rerun if they moved mid-check.
- Status meanings: `ready` means only that the described metadata/small-receipt checks passed; `observed` is a scoped observation; `pending` means the stage has not completed yet; `blocked` means a mismatch or failure was observed; `unknown` means evidence is insufficient. The first incomplete stage prints a suggested next step—**never an automatic action**. Local unpublished candidates and newer unfinished remote tags are listed separately so they never hide verified official releases.
- Published game contracts use the receipt's tag/commit/version, while the local adapter dependency is shown separately (it does not need to chase doc-only contract tags). Game/locale assets and receipt pins must mutually agree; declaration bytes on the producer commit are checked separately from dirty/stale local declarations so local edits never override official release evidence. Adoption status is read from remote `master`'s lock, with dirty local locks reported separately. CI checks accept only exact SHAs and required jobs/steps; PoBR full validation recognizes `Full gate` in `pr.yml`/`release.yml` and never treats `PR gate` as full CI.
- Beyond required asset names and `uploaded` state, when the active lock is a v3 inputs-only lock, app Release inspection also verifies `wasm-size.json`'s digest against `SHA256SUMS` as well as its `packageVersion`, `dataVersion`, and `dataRuntimeIdentity` (mismatches mark both `release` and `sites` as `blocked`; unreachable remote assets or missing fields mark `sites` as `unknown`). Live site status binds to the highest stable `v0` tag's lock and that tag's real deploy step, comparing each site's published `/data/manifest.json` against the expected `runtime_identity` (read from `pipeline/data.lock.json` on legacy immutable tags, or from verified `wasm-size.json` for v3 inputs-only locks). Sites do not expose an independent app-version JSON endpoint, so the check does not claim to verify page version, asset bytes, or browser behavior.
- `--json` writes `pobr-patch-status/v1` to stdout, containing observation time, target, checkout/remote identities, selected packages, per-stage evidence, `first_incomplete`/`next`, and an `attention` list for unverified newer tags or local/producer declarations. Redirect into an ignored directory to save a handoff snapshot. `--offline` disables network calls and official endpoint queries, leaving remote conclusions `unknown`. Normal report generation exits 0 even when blocked/unknown items exist; invalid arguments or inability to pick a target exits 2—never treat exit 0 as acceptance.

This report does not replace owner release-eligibility checks (including D40), ZIP reproduction, L2 row-by-row attribution, local `e2e release`, or post-release strict display audits. Formal adoption and rollout still follow [RELEASING.md](../RELEASING.md).

Benchmarks and manual diagnostics compile only on demand; normal test runs never compile Criterion or the eight WASM diagnostic/fixture-generator targets:

```bash
mise exec -- cargo bench -p pobr-calc --features benchmarks --bench mod_db_bench
mise exec -- cargo bench -p pobr-rules --features benchmarks --bench mod_parser_bench
mise exec -- cargo bench -p pobr-build --features benchmarks --bench perform_bench
mise exec -- cargo test -p pobr-wasm --features diagnostics --test perf_timing -- --ignored --nocapture
```

Full CI and `mise run full` explicitly enable `pobr-calc/benchmarks`, `pobr-rules/benchmarks`, `pobr-build/benchmarks`, `pobr-wasm/diagnostics`, and `pobr-wasm/wasm` during Clippy so manual tools and WASM bindings stay lint-clean; routine targeted tests omit those features (`check:pr` enables them for touched crates). `gen_fixtures` likewise requires `--features diagnostics`.

For file-level change recipes see [recipes.md](recipes.md); for which checks a change requires see [Validation Tiers](maintainer-guide.md#validation-tiers). This section covers command mechanics only. Local `mise run verify`, `mise run gate`, and `mise run full` are on-demand tools rather than mandatory predecessors to cloud CI on the same inputs.

Short crate aliases map `build` -> `pobr-build`, `calc` -> `pobr-calc`, `rules` -> `pobr-rules`; full package names also work. `lib` selects unit tests while any other name selects `--test <suite>`. Calling without targets prints usage and exits. Examples for checking a single Rust crate or running targeted tests:

```bash
mise exec -- cargo check --locked -p pobr-calc --lib  # Optional; dependencies/macros may still compile
mise run test rules parser mod_parser::              # Runtime assertions when useful
mise run verify build skills <filter>                # Tests, fmt, and Clippy for one target
mise run check:workflows                             # Automation contracts; no Rust build
```

### Rust Unit Tests and Real-Data Integration Tests

Once the Rust toolchain is installed and Cargo dependencies are cached, `CARGO_NET_OFFLINE=true cargo test --workspace --lib` runs completely offline without mise, `data:prepare`, or generated Web JSON. Unit tests needing game-data shapes use the [synthetic pack](../fixtures/synthetic-pack/README.md), which is never a runtime fallback for missing data.

Assertions against real skills, rules, translations, and runtime packs live in each crate's `real_data` integration test target, while real builds remain covered by `pobr-build`'s `skills`, `parity`, and related targets. Prepare data in the active worktree with `mise run data:prepare`, then run `mise exec -- cargo test --locked --workspace --test real_data`. These targets fail if release data is missing rather than silently skipping. In full CI, every Rust shard installs the prepared locked snapshot before running package-selected `cargo test` across all targets, exercising both library unit tests and `real_data` integration suites.

<a id="repository-layout"></a>

## Repository Layout

The repository is organized by maintenance ownership. Confirm who reads a file before moving or deleting it; directory names and timestamps alone do not prove a file is unused.

| Path | Ownership |
| --- | --- |
| `crates/`, `apps/`, `web/src/` | Calculation engine, CLI/WASM apps, and Web source; generated Web inputs are listed below |
| [tools/](../tools/README.md) | Rust tools with fixed entry points (`pobr-pack`, `pobr-parity`) and Lua oracle bridge |
| [pipeline/](../pipeline/README.md) | Data locks, composition manifests, importer/adapter scripts, and tests |
| [devs/](../devs/README.md) | CI/release policy scripts, hooks, and pinned test reference sources |
| [devtools/](../devtools/README.md) | Unified Python dev/workflow/diagnostic package (`python3 -m devtools ...`) |
| `rules/` | Evergreen domain policy, engine presets, and shared override rules compiled by `tools/pobr-pack` |
| [data/](data-directory.md) | Active version pointer (`data/CURRENT`) and PoBR-owned overlays; full snapshots are prepared locally from the lock |
| [examples/](../examples/README.md) | Build inputs, provenance, and regression corpora; retain dynamically walked groups |
| [docs/](README.md) (including historical 0.5.0 notes in `mechanics/reference/`) | Active developer guides, contracts, and mechanics specs |
| [docs/assets/](assets/README.md), `web/public/` | README media, sourced UI screenshots, and static app assets (not a scratch screenshot folder) |
| `.github/`, `.agents/skills/` | CI workflows, contribution templates, and reproducible agent skills |

The following local artifacts are ignored by Git. They remain active inputs for subsequent builds or verification—never blindly wipe an entire directory as post-task cleanup.

| Local path | Purpose and recovery command |
| --- | --- |
| `target/` | Worktree Cargo build cache; preserve warm artifacts per Storage Decisions below |
| `web/node_modules/` | Frozen Web dependencies; restored by `mise run setup` |
| `data/<version>/`, external shared files, `web/src/fixtures/*.json` | Compiled/imported pinned owner inputs; restored by `mise run data:prepare` (older versions via explicit historical lock only) |
| `.cache/art-downloads/`, `web/public/data/art/`, `web/public/data/h/*/art/` | Verified visual art archive and synced WebP sheets pinned in `web/art.lock.json`; restored by `mise run art:prepare` + `mise run web sync-data` |
| `web/src/wasm/pkg/`, `web/public/data/` | Web WASM bindings and synced runtime data chunks; see [web/README.md](../web/README.md) |
| `vendor/` | Pinned PoB2 reference checkout from `devs/reference-sources.json`; restored by `mise run vendor` |
| `.cache/`, optional `study/` | Temporary downloads, diagnostic reports, and local research; never maintain a second "current product spec" here |

If finished personal plans or historical receipts need long-term retention, archive them outside the repository with a path index and migrate any active conventions into guides or tests. Public docs never link machine-local archive paths.

## Caches and Disk Footprint

Local development uses mise-managed tools and CI uses native Actions; both consume the same version specs, lockfiles, and build profiles, and every check executes with its prescribed profile and feature set. Caches speed up downloads and compilation without altering required installs, validations, or tests.

<a id="storage-decisions"></a>

### Storage Decisions

Before creating new caches, running large validation batches, or diagnosing low disk space, run `mise run cache` and `mise exec -- df -h .`. The first measures per-directory usage read-only without compiling or deleting; the second checks actual remaining volume space. Small routine edits keep using targeted checks without adding storage gates.

- Reuse the current worktree's artifacts first; when a fresh worktree is genuinely needed, warm it with `mise run warm` below rather than creating ad-hoc extra targets or sharing a writable `target/` across parallel writers.
- Changing toolchain, profile, features, target triple, or build environment creates distinct artifacts; keep daily settings stable and use diagnostic/release profiles only when needed instead of churning configurations.
- The per-checkout cache report excludes sibling worktrees, global mise/rustup installs, Cargo registry/git caches, the pnpm store (`mise exec -- pnpm store path`), and compiler caches. Copy-on-write clones and hardlinks share disk blocks, so directory totals cannot simply be summed as exclusive space or guaranteed reclaimable bytes.
- Confirm directory purpose, running builds, and retention needs before deleting anything. Clean finished temporary outputs and confirmed obsolete worktrees/profiles first; preserve warm build caches, release artifacts, and user files. Never run global Cargo/pnpm purges or `cargo clean` as automatic setup, test prep, or low-disk recovery.

### Local Cache Reuse

Each worktree reuses a single default `target/`. Sessions in the same worktree share it and run Cargo serially; never create per-session or per-gate copies like `target-gate`, and never share one writable `target/` across two worktrees. If you see `Blocking waiting for file lock`, inspect the running process instead of stacking another Cargo command.

A fresh worktree starts with an empty `target/`, which would recompile all dependencies from scratch. Pick an idle, version-compatible warm checkout and run `mise run warm <warm-checkout>` inside the new worktree to copy `target/debug`. It prefers copy-on-write (`clonefile` on APFS or `--reflink` on Linux) so blocks are shared until modified; otherwise it falls back to `cp -a` (preserving mtimes for Cargo fingerprinting, ~5.5 GB for the main checkout) and refuses if free space is less than twice the copy size. It never uses hardlinks or symlinks, skips `incremental/`, and refuses to overwrite an existing `target/debug`. Cargo reuses unchanged dependencies while recompiling path-sensitive workspace crates (measured: 61 s cold vs. 42 s warm for the Rust test suite). WASM builds and `target/release` are not warmed because LTO and `wasm-opt` dominate (~90–100 s cold or warm).

Analysis tools (`gap`, `gaps`, `triage`, `compare`, `config:coverage`, `skills:sweep`, `devtools output-coverage`) build `pobr-parity` by default and cache ledgers and PoB2 oracle outputs under the current checkout's `.cache/`. Set `POBR_BIN=<checkout>/target/debug/pobr-parity` to reuse an already-built `pobr-parity`, and `POBR_CACHE_DIR=<checkout>/.cache` to share cached ledgers/oracle outputs (ledgers invalidate on binary content; oracle outputs invalidate on build code and vendor pin). Note that `POBR_BIN` runs *that* checkout's engine—use it to inspect game data, ledgers, or PoB2 outputs, never to measure code edits in your current worktree.

Root `Cargo.toml` sets `opt-level = 3` for third-party dependencies in dev/test while keeping workspace crates unoptimized. Snapshot loading involves JSON parsing and SHA-256 verification, so optimized dependencies cut repeated load times; dependencies compile once and stay warm while you iterate on workspace code.
`pobr-build --test skills` shares the active snapshot via a single read-only `LazyLock`; tests that mutate data clone explicitly, and synthetic-pack tests stay independent. New tests in that suite must reuse `crate::test_data()` instead of reloading the snapshot. Daily tests and full gates both use `mise exec -- cargo test` (reusing the in-suite snapshot and covering doctests) without external test runners. Rule validation tests verify determinism and contracts using the same two generated results, and item round-trip tests check counts, semantics, and byte diffs in a single corpus walk without dropping assertions.

Root `Cargo.toml` also sets `debug = "line-tables-only"` and `incremental = false` for dev/test. This preserves backtrace line numbers while preventing unbounded per-crate incremental object accumulation. Cargo still reuses unchanged deps, libraries, and test binaries via input fingerprints, so repeating a test does not recompile. Editing a crate recompiles that crate; during extended single-crate iteration you may opt into `CARGO_INCREMENTAL=1`, keeping it consistent rather than toggling back and forth (which duplicates artifacts). `test` inherits `dev`; WASM uses a separate `wasm-release` profile (below), and standard `release` is unchanged. See [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html#incremental) and [build cache](https://doc.rust-lang.org/cargo/reference/build-cache.html).

Adopting a new profile recompiles existing workspace artifacts once without deleting older incremental, toolchain, or feature artifacts. Never use `cargo clean` as a routine pre-build step; changing toolchain, profile, features, `RUSTFLAGS`, or target invalidates cache reuse. For temporary variable debugging use `CARGO_PROFILE_DEV_DEBUG=2` or `CARGO_PROFILE_TEST_DEBUG=2`, then restore defaults afterward.

```bash
mise run cache
mise run web build-wasm                   # Verify and reuse unchanged output
mise run web build-wasm --force           # Rebuild through Cargo, without cleaning
```

`cache` resolves the active target/build directory via offline Cargo metadata and reports sizes and file counts across host/WASM `deps`, `incremental`, `.cache`, Web deps, `dist`, WASM pkg, and synced data without compiling, deleting, or following symlinks. Where supported it reports allocated blocks; hardlinks, CoW, or compression can still differ from logical bytes. Local Cargo config and `CARGO_INCREMENTAL` / `CARGO_PROFILE_*` override repo defaults. Global Cargo registry/git, pnpm store, and compiler caches are stored separately and excluded from the repo report. If `sccache` is configured locally, inspect it with `sccache --show-stats`; the repo respects an existing wrapper without installing or changing global settings.

`build-wasm` uses `wasm-release`: it inherits `release` with `opt-level = "s"`, full LTO, and `codegen-units = 1`, affecting only WASM builds without touching dev/test caches.

The WASM build receipt checks Rust source, shared config JSON, manifests/lockfiles, JSON contracts, tool versions, relevant env/Cargo config, binding hashes, and the live schema. When inputs and outputs match, `wasm-pack` is skipped and the original build commit and dirty flag are preserved; missing, corrupt, or legacy receipts trigger one clean rebuild. Ordinary UI, doc, and runtime game-data edits do not recompile WASM. PoBR-owned config option JSON files live under `crates/pobr-gamedata/src/domains/config_options/` (15 files: 14 `*_config_options.json` including `enemy_encounter_config_options.json`, plus `poe_1_0.json`); because they compile into the engine, edits there trigger a WASM rebuild. Game-data changes still require `mise run web sync-data`.

These settings reduce ongoing growth but are not a disk quota or auto-cleaner. Historical diagnostics, release bundles in `.cache/`, and old worktrees can still accumulate—verify purpose and retention before cleaning manually. Scripts never auto-delete release assets, user files, or other worktrees.

### CI Cache Restoration and Skipping

Rust jobs use `Swatinem/rust-cache`, partitioned by platform, toolchain, and purpose: full Clippy uses the `host-check` cache and the three test shards keep separate caches. PRs, feature-branch manual CI, and tag builds read Rust caches read-only so unshared refs do not burn the 10 GiB repository quota; only `master` runs (merge pushes, manual dispatches, and scheduled regressions) write updates. After a prefix hit, Cargo still determines what needs recompilation. Skipping save on an exact-key hit is normal. Verify cache behavior from restore keys, hit status, save status, and actual compile logs—never assume reuse merely because a cache action is present.

WASM separately caches its compact bindings and build receipt keyed directly on source fingerprints and build inputs (never commit SHA or lockfile alone). `ci.yml` (`wasm-build`), `pr.yml` (standalone `web` and `candidate`), and [warm-cache.yml](../.github/workflows/warm-cache.yml) share the exact same `setup-tools` inputs and `wasm-bindings-v2` cache prefix to prevent cross-workflow rebuilds. Even on a cache hit, `build-wasm` still re-verifies source, environment, binding hashes, and live schema. CI computes keys and runs `build-wasm` directly via `node` so pnpm's temporary `PATH` injection does not invalidate the receipt on every run. Real WASM contract tests, data sync, site build, packaging, and unpacked calculation smoke tests always run. The Rust dependency cache also retains precompiled `wasm-bindgen`/Binaryen tools fetched by `wasm-pack`; pinned LuaJIT has no official binary and caches only the compiled executable keyed on its source pin. Playwright's Chromium headless shell cache (`~/.cache/ms-playwright`, prefix `playwright-shell-v1` keyed on `web/pnpm-lock.yaml`, installed with `--only-shell chromium`) is saved only on `master` by `warm-cache.yml` and `data-smoke`; PR jobs restore read-only and skip installation on hit. Tool installation never uses `cargo install` or `go install`.

When a PR merges to `master` and `pr.yml` reuses the PR result to skip `ci.yml`, `warm-cache.yml` independently warms those two default-branch caches on `master` whenever WASM inputs or `web/pnpm-lock.yaml` change (building directly from `master`, never copying PR artifacts). Standalone PR `web` runs and full CI both use 3-shard `web-smoke` via `web/scripts/run-playwright-smoke.mjs`, passing only files containing `@smoke` to Playwright to avoid collecting unrelated specs. Within the 10 GiB cache budget, CI never caches `dist`, `node_modules`, imported `data/<version>/`, or historical diagnostic outputs.

Full CI compiles the production snapshot once via [prepare-data](../.github/actions/prepare-data/action.yml) in `share` mode. The three Rust shards, Web build/smoke (`web-build`, `web-smoke`, `data-smoke`), scripts, and runtime-bundle jobs all consume that run's `prepared-data` artifact, independently verifying the production lock bytes, producer bundle ID, every file digest, runtime identity, contracts, and standalone test fixtures; any missing or mismatched item fails immediately. The artifact expires after 14 days (requiring a fresh workflow run afterward). Standalone Web or script checks still prepare data directly from the lock. Every path runs `check-data.sh` to verify data ownership and working-tree cleanliness. Review-lock candidate snapshots are validated strictly separately from current production data.

`setup-node` restores the pnpm store, not `node_modules`; jobs must still run `pnpm install --frozen-lockfile` before invoking scripts. PR merge-ref caches serve subsequent runs of that PR and may fall back to default-branch caches, but PR caches never leak back into `master` or other PRs.

When a same-repo PR passes in full, `PR gate` records the exact tested merge tree and both parent commits. On a merge push to `master`, `pr.yml` looks up the latest PR run for the second parent and verifies workflow, repository, conclusion, both gates, and matching tree + parents. Only an exact match reuses the passing result; direct pushes, multi-merge pushes, external fork PRs, missing proofs, or API query failures always fall back to full validation. Reuse covers verification results only—releases and deployments always use artifacts built freshly by the tag workflow itself.

The project-owned [.agents/skills/workflow](../.agents/skills/workflow/SKILL.md) skill gives agents three-repo triage and links directly to the governing docs; this guide and the in-repo skills are self-sufficient and never rely on personal skills or external delegation tools.

## CI Responsibilities and Triggers

Workflows own events, environments, and permissions; `mise.toml`, `devtools/`, and `devs/scripts/` own commands. Run local checks proportional to your change rather than blindly duplicating remote integration builds.

| Workflow | Trigger and responsibility | Success gate |
| --- | --- | --- |
| [pr.yml](../.github/workflows/pr.yml) | Automatically routes PR validation by full change scope; verifies merge evidence on `master` | `PR gate` |
| [ci.yml](../.github/workflows/ci.yml) | Reusable full gate, manual `workflow_dispatch`, and daily 19:00 UTC `master` regression | `Full gate` |
| [warm-cache.yml](../.github/workflows/warm-cache.yml) | Asynchronously warms default-branch WASM & Playwright caches on `master` after WASM input or `web/pnpm-lock.yaml` changes (non-blocking) | Non-gating |
| [release.yml](../.github/workflows/release.yml) | `v*` tags: verifies release identity, runs full gate, publishes assets from the same run, and deploys conditionally | Release / deploy jobs |
| [patch-sync-pr.yml](../.github/workflows/patch-sync-pr.yml) | Responds to `pobr-locale-published` dispatch from `poe2-zh-cn-stats` (or manual dispatch), validates published owner assets, and opens/updates the single-file v3 review-lock PR | Review PR (triggers `pr.yml`) |

PRs diff the tested merge commit against the base parent (covering the whole PR); `master` pushes diff `before..after` across all pushed commits, treating renames on both old and new paths. Unreadable PR diff baselines fail fast instead of producing a green empty plan; `master` initial pushes or missing baselines conservatively run full validation. New PR commits supersede in-flight runs; `master` pushes stay independent so a doc commit never cancels a preceding code run. Ordinary Markdown and doc-image commits on `master` are filtered out by event paths (fixture Markdown still triggers). PRs do not path-filter docs at the workflow level so required checks never stall pending—instead, `pr.yml` runs lightweight routing and finishes `PR gate` green.

[ci_plan.py](../devtools/ci_plan.py) is the single source of truth for event and path routing:

| Changed area | Automatic PR checks | `master` push |
| --- | --- | --- |
| Rust, `rules/`, production data, build inputs, shared configs, `web/src/api/{types.ts,generated/*.ts}`, toolchains, workflows, unknown inputs | Single `PR integration / Full gate`, including strict display audit and `@smoke` | Verify PR merge proof; run full integration if unverified |
| Review lock `pipeline/data.lock.v3.json` only | Candidate snapshot strict rebuild, L2, display audit, and browser `@smoke` | No production data change |
| Web | Web checks + `@smoke`; changes in `web/scripts/`, `web/public/`, `web/worker-tests/`, or `web/src/lib/configGameRelevance.json` also run automation contracts | Full integration |
| Dev scripts | Shell, Actions, Python, and Node automation contracts | Full integration |
| Docs, templates, doc images | No product builds, stable `PR gate` passes; fixture text still counts as input | Docs do not trigger; other inert inputs report gate only |

Full Rust tests run in three parallel shards—build/CLI, WASM, and remaining libraries/tools—preserving default unit, integration, and doctests per crate (new workspace members automatically land in shard 3; `ci-rust-tests.py` and its tests guarantee every crate is covered exactly once). Shards use `fail-fast: false` so one failure does not cancel others, and `Full gate` requires all shards to succeed. Each shard installs the run's verified snapshot via pinned Python.
Formatting, Clippy, WASM bindings (`wasm-build`), offline Web checks (`web-checks`), and snapshot compilation (`prepare`) start in parallel at t=0. `web-build` waits on `prepare` and `wasm-build`, then runs real-data unit tests, E2E typecheck, real WASM contracts, Vite bundling, strict display audit, and standalone WASM packaging; `runtime` and 3-shard Playwright `@smoke` (`web-smoke` on PRs) or `data-smoke` (on branch lock changes) finish in parallel.
When a PR's non-doc diff is strictly limited to `tools/pobr-pack/` (excluding `Cargo.toml`), `rules/`, or `data/overlay-common/`, `ci_plan.py` skips offline `web-checks` (i18n/lint/tsc/vitest/worker) while keeping real-data unit tests, WASM contracts, strict display audit, and `@smoke`; edits in `crates/` never skip `web-checks` because some Web unit tests read files under `crates/`. Asset publishing still waits for all verification jobs.

`PR gate` requires the planner and every selected job to succeed, rejecting failure, cancellation, absence, or unexpected skips. PRs routed to full CI do not duplicate overlapping standalone Rust, Web, or script jobs. `Full gate` requires Rust, Web, automation contracts, and declarative runtime-bundle assembly to succeed. The `runtime` job composes the compact release bundle from the prepared owner snapshot, verifies and materializes it, and consumes it with the same run's WASM without switching live site data. Fork and Dependabot PRs run on the exact same read-only, secret-free path; first-time contributor workflow approval is governed by GitHub settings, and approving a run does not imply code approval.

Full CI covers `rustfmt`/Clippy (with `benchmarks`/`diagnostics`/`wasm` features), workspace tests/doctests, parity/reference non-regression assertions, byte-for-byte derived-rule reproduction and validation on prepared data, data compatibility, Web types/unit/Worker tests, real WASM contracts, and packaged calculation. Checks requiring `vendor/` skip explicitly and are never described as verified. Full CI is distinct from local `mise run gate` (which adds extra accuracy reports and local-only inputs).
Automatic PR `web-smoke` (3-shard Playwright `@smoke`) already includes [data-bump-smoke.spec.ts](../web/e2e/data-bump-smoke.spec.ts), so it is not executed twice in the same run. `data-smoke` runs that spec standalone on `master` fallback runs or branch `workflow_dispatch` runs when the production lock changed (or diff scope is unknown). Tag and nightly CI do not run browsers; full browser matrices run locally (see [Browser Tests](#browser-tests)).

The default Playwright configuration ([playwright.config.ts](../web/playwright.config.ts)) skips tagged specs defined in [e2e/tags.ts](../web/e2e/tags.ts): `@quarantine` is reserved for UI-changed specs awaiting rewrite or decision (currently zero specs use it); `@extended` marks extra locale/viewport/same-path matrix cells (representative cells like English 1440px and zh-CN 390px remain in the default set) or slow exhaustive sweeps (such as all config controls, split across 4 workers). Setting `POBR_E2E_ALL=1` includes them, and adding `--grep @quarantine` runs only quarantined specs. Remove `@quarantine` once fixed; real product bugs are never quarantined.
Local `mise run e2e release` sets `POBR_E2E_ALL=1` with `--grep-invert @quarantine` so every active matrix cell runs. The default config enforces a 30 s per-action/navigation timeout (explicit `expect(...)` timeouts wrap real WASM import/calc waits), runs 4 local workers without trace (`POBR_E2E_TRACE=1` enables traces; CI retains traces on failure), and distributes tests inside a spec across workers (`fullyParallel`) using fresh browser contexts; specs that genuinely need serial ordering opt out with `test.describe.configure({ mode: 'default' })` and a comment explaining why. The standalone real-WASM fixture config (`controls.config.ts`) keeps its own worker settings. WASM-free component browser tests live in `web/src/**/*.browser.test.tsx` and run via `pnpm --dir web test:browser` in Vitest Browser Mode (Chromium).

### Browser Tests

When accepting a patch candidate, run `mise exec -- node web/scripts/test-candidate.mjs <patch:sync-out-dir>` in a worktree with Web deps, current-source WASM bindings, and Playwright Chromium installed. It reads the candidate receipt, snapshot, and config-relevance table, builds the site into an isolated directory, and syncs the three Web data chunks. Browser tests verify actual served manifest and chunk URLs and validate real-build import, calculation, crafting, passive tree, and save reload. Append `--smoke` to run the entire `@smoke` suite against the candidate (used by v3 candidate PR CI without installing the active production lock). Missing or mismatched L2 reports fail immediately; valid L2 reports with numeric diffs still run browser tests and then fail the candidate check while preserving per-stat diffs and browser logs for review. Outputs go under `.cache/browser-candidates/`.

`mise run e2e [tier] [--workers N] [Playwright args]` ([e2e.py](../devtools/e2e.py)) runs tiered browser tests:

| Tier | What runs | When to use |
| --- | --- | --- |
| `browser` | `pnpm test:browser` (Vitest Browser Mode, real Chromium + mocked backend; no data/WASM/dist required; ~15 s local) | Pure UI, layout, or dialog component edits, or targeting `*.browser.test.tsx` |
| `smoke` | Only the ~20 files containing `@smoke` passed to Playwright: one pass per top-level page and core flow with real WASM on representative viewports (~35 s local) | First check after any UI edit; selection rules in [e2e/tags.ts](../web/e2e/tags.ts) |
| `affected` (default) | `@smoke` plus specs mapped from the change (explicit file list avoids collecting unrelated specs): change scope matches `check:pr` (`merge-base..HEAD` + uncommitted files), mapped via `AFFECTED` in `e2e.py`. Edits limited to `*.browser.test.tsx`, `vitest.browser.config.ts`, or `browserSetup.ts` run `browser` only (skipping WASM/data/dist); edited specs run themselves; edited example fixtures run specs that read them; shared stylesheets run layout specs plus `controls`; unmapped Web files fall back to `default`; engine, WASM inputs, and data lock run calc/import specs; docs, Node unit tests, and scripts skip with an explanation | Routine changes before pushing |
| `default` | Full default Playwright set (excluding `@extended`/`@quarantine`; ~8.5 min local, near the 4-worker serial floor) | Shared Web code (`hooks`, `lib`, `locales`) or broad edits |
| `release` | Runs Vitest Browser Mode (`browser`), then the full Playwright matrix (`POBR_E2E_ALL=1 --grep-invert @quarantine`) and standalone real-WASM `controls` config with a merged summary (~12 min local) | Before every release; see [RELEASING.md](../RELEASING.md#4-application-release-and-deployment) |

Pre-flight checks in `mise run e2e`: offline-installs `node_modules` if missing; stops with `mise run setup:e2e` if lockfile-matched Chromium is absent (default headless checks `--only-shell` matching CI, while `--headed`/`--debug`/`--ui` require full Chromium); skips data/WASM/dist checks for `browser`-only runs. When hashes of the data lock, manifest, `data/<version>/patch`, `data/overlay-common`, or `web/scripts/sync-data.mjs` change (or `web/public/data` is absent), it runs offline locked install (`build_data --install data --offline`), verifies ownership, and runs `pnpm sync-data`. It runs `build-wasm.mjs` every time (~0.2 s when fresh) and runs `vite build` (without re-typechecking) only when source (including `src/wasm/pkg`), build config, `VITE_*`, data, or `dist/index.html` changed. Hashes live in `.cache/e2e/inputs.json`. If the worktree's Rust `target/` is empty, it hints `mise run warm`; unrecoverable blockers print a single `STOP …` line with the fix command.

The preview server binds strictly to `127.0.0.1` on a worktree-derived `POBR_E2E_PORT` (4200–4999, incrementing if occupied); direct `playwright test` uses each config's fixed port. Existing servers are reused only with `POBR_E2E_REUSE=1`, preventing accidental tests against another worktree's build. The runner defaults to 4–8 workers (1 per 4 logical CPUs, clamped), overridable via `--workers N`. The summary lists pass/fail/flaky/skip counts and timings per suite, plus HTML report (`.cache/e2e/runs/<suite>/html`), screenshot, and trace paths on failure. To generate layout review screenshots in `visual.spec.ts`, set `POBR_E2E_SCREENSHOTS=1` (or `LAYOUT_REVIEW_PHASE`), which writes to `web/e2e/screenshots/` (failure screenshots are unaffected). Cross-platform shortcut tests (paste, select-all) must use `ControlOrMeta+...` so macOS does not fail on hardcoded `Control+...`.

`mise run web:e2e` remains the raw legacy Playwright wrapper without the pre-flight checks above.

Both standalone PR `web` and full CI `web-build` print game-text missing-translation statistics in the job summary via `devtools/translation_coverage.py`: per-language noun tables, stat description templates (compared verbatim against English templates), and native display-text coverage. Missing translations are informational only and never fail checks; unreadable tables, locales, or snapshots print `unreadable: <reason>` and exit 0 (with `continue-on-error` in CI). Missing translations fall back to English in Web/WASM (`translationFallback.test.ts`, `pobr-i18n` rendering tests).

```bash
mise run check:workflows                   # Automation contracts; no Rust build
mise run i18n:check                        # Web UI key sets, placeholders, and locale registration
mise run i18n:coverage                     # Game-text missing-translation report (informational only)
mise run ci feature/my-change              # Manual fallback; checks existing remote full CI for the same branch+SHA first
mise run ci-status --branch feature/my-change
mise run full                              # Explicit full local Rust validation (no Web)
```

`mise run ci` checks for an existing full CI run on the same branch and SHA first (plus PR number and base for PRs), waiting if a PR update is under 90 seconds old, and dispatches only when no reusable run exists (never dispatching on query failure). Manual runs never replace required PR checks. Statistical calculation reviews are chosen per batch by the coordinator; default full CI already enforces parity/reference baselines, while extra accuracy/triage reports run locally on a warm checkout. Workflow changes are verified with `mise run check:workflows` (no Cargo/WASM/E2E required). Its bundled `actionlint` 1.7.12 does not yet recognize GitHub's `queue: max` key and exempts only that specific unknown-key error while keeping all other syntax and expression checks active (see [GitHub concurrency docs](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)).

Full runtime inputs are composed temporarily from the single [`pipeline/data.lock.json`](../pipeline/data.lock.json). Each real consumer explicitly prepares the active version; to reproduce an older version, check out the corresponding code and lock in a separate worktree. The `runtime` job assembles the compact release bundle from the prepared snapshot for consumption by the same run's WASM without embedding raw upstream tables into `web-dist` or committing snapshots into PoBR Git; see [build-data.md](../pipeline/runtime/build-data.md) and [runtime-bundle.md](../pipeline/runtime/runtime-bundle.md).

## Local Web Preview

Run from the root of the PoBR worktree you want to inspect. In a fresh worktree, first run `mise trust`, `mise run data:prepare`, and `mise run setup`.

```bash
mise run web:preview                                 # http://127.0.0.1:4173 with local Pages Worker API
mise run web:preview --port 4180 --tunnel            # Temporary public URL (WeGame share import enabled by default; requires cloudflared in PATH)
mise run web:preview --port 4180 --tunnel --no-wegame # Static-only temporary public URL (disables WeGame import)
```

This task reuses the build freshness checks from [Browser Tests](#browser-tests), preparing locked data and real WASM on demand without requiring Playwright. Local mode reuses Web `dist`, binds strictly to `127.0.0.1`, and stops if the port is occupied rather than silently shifting ports.

`--tunnel` shares the build over a Cloudflare Quick Tunnel (`cloudflared` prints a random `https://…trycloudflare.com` URL). Links have no access control—share them only with intended reviewers. By default, tunnel mode serves static assets and exposes same-origin `POST /api/import/wegame` (reusing the production Worker's share-link validation and response trimming, never forwarding cookies/credentials or caching responses) so testers can paste PoB codes, import local files or WeGame share links, calculate, and inspect gear; pass `--no-wegame` for a static-only preview (legacy `--allow-wegame` remains accepted). Test trade and hosted-build link proxies in local mode or on production sites.
Tunnel mode performs a fresh isolated build from current source, locked data, and `HEAD`'s static assets and public reference builds—local patches, uncommitted `web/public/` files, and stale output directories are excluded. Review current source before sharing so no private data, credentials, or personal builds leak. Each tunnel URL is a distinct browser origin with its own local storage.

Press `Ctrl+C` in the launching terminal to stop both preview and tunnel; restarting issues a new URL. This task never tags, uploads releases, or substitutes for release acceptance.

## Agent Commits, Review, and Merging

When to use an independent reviewer, regression tests, or screenshots is defined in [Validation Tiers](maintainer-guide.md#validation-tiers); this section covers PR and merge mechanics. There are no mandatory audit JSON schemas, ritual approval counts, per-PR issue requirements, or forced reviewer rotations—neither bots nor human approvals replace concrete execution evidence.

The [PR template](../.github/pull_request_template.md) prompts for Problem, Change, Validation, and Remaining limits without CI-enforced formatting. Report only commands actually run and their results, include before/after evidence for UI changes where helpful, and cite game data/stat IDs for mechanics. Draft PRs are welcome for early feedback without becoming an extra mandatory phase.

Before an authorized merge, inspect PR state, `PR gate`, conflicts, and exact head/base commits with `gh pr view <N>` and `gh pr checks <N>` (for full-CI PRs also verify `PR integration / Full gate` in the same run; for review-lock-only PRs verify `v3 data lock preview`). If the base branch advances, update dependent PRs and verify the new run—a pass on an older commit never certifies a newer commit. Merge with:

```bash
gh pr merge <N> --merge --match-head-commit <head-sha>
```

Merge commits are the default so original branch commits remain reachable from `master` and review evidence / `--match-head-commit` SHAs stay resolvable after branch deletion. Cross-repo PoBR contract references (`contract/<n>.<m>`) are preserved by immutable tags independent of merge style. Post-update base protection depends on configured server rules and re-verification—never assume strict mode is enabled from local files alone.

## Issues and Automated Maintenance

The bug report form collects reproduction steps, app/data version, environment, build codes, and expected vs. actual numbers; the feature form asks for user goals and improved outputs without requiring internal architecture knowledge. Sanitize private details from build inputs before posting. Maintainers deduplicate, confirm scope, request specific evidence when incomplete, group bugs by root cause, and use `Refs` for partial fixes rather than prematurely closing issues. Game-data and translation issues route to their owning repository per [Which repository owns the fix](../CONTRIBUTING.md#which-repository-owns-the-fix). Unproven event-simulation requests stay out of scope per PoBR's static calculation boundary.

Dependabot checks Actions updates daily (grouped) and Cargo, Rust toolchain, and Web dependencies monthly. Actions are pinned to verified latest stable tags and follow the PR routing rules above. There is no auto-merge bot and no stale-bot closing confirmed bugs. We do not add paid review services, contributor allowlists, or secret-bearing fork previews for process theater.

## Release and Deployment

Releases are standalone version-bump PRs touching only the workspace version and a new section in `CHANGELOG.md`, never bundled with feature work or data bumps. Step-by-step commands from PR creation through tagging, deployment verification, and rollback live in [RELEASING.md](../RELEASING.md); this section describes the underlying checks and workflows.

The application version lives in `[workspace.package].version`; the eight core libraries and `data/CURRENT` are versioned independently. After bumping the app version, refresh `Cargo.lock` with `mise exec -- cargo metadata --format-version 1 > /dev/null`. [release-policy.py](../devs/scripts/release-policy.py) validates SemVer progression, checks every workspace-inheriting app/tool entry in `Cargo.lock`, and requires a matching `CHANGELOG.md` section (format in `RELEASING.md`); remote tag query failures error out instead of assuming "tag does not exist." PR bumps require an unused tag; post-merge `master` checks accept an existing tag pointing to that same commit. Release PRs run full CI automatically and follow the merge checks above.

Pushing a `v*` tag first verifies tag/version/commit/lock identity and the `CHANGELOG.md` section, then runs the full validation gate on that commit. On success, the release job downloads WASM assets from the same run, verifies `SHA256SUMS`, re-verifies the remote tag's peeled SHA before upload, and creates the GitHub Release using the tag commit's `CHANGELOG.md` section followed by the WASM size report. Rerunning on an existing Release overwrites same-named assets without altering release notes (for idempotent retries on an immutable tag—never move a published tag). Prerelease versions publish as prereleases. Manual CI uploads Actions artifacts only and never publishes or deploys.

Production deploys accept only stable `v0.x.y` tags. Deployment waits for full gate and Release asset publication, reusing the exact `web-dist` from that run without rebuilding. Production deploy jobs share a serial queue without cancelling in-flight deploys; after acquiring the lock, the job re-reads remote tags and deploys only if this tag is the highest stable `v0` tag. Older tags finishing late are skipped; same-SHA retries are allowed; moved tags are rejected. This policy is intentionally conservative: even a failed CI run on a newer stable tag blocks older tags from deploying afterward—fix forward with a newer version rather than relying on a late old run for implicit rollback.

Verification jobs hold only `contents: read`; the GitHub Release job alone requests `contents: write`, and Cloudflare credentials are passed solely to the final deploy action. Build, install, and test jobs never touch publish credentials. Linux WASM builds keep `BINARYEN_CORES=1` to retain optimization safely (see [Binaryen #7570](https://github.com/WebAssembly/binaryen/issues/7570)). For WASM package identity and usage see [wasm-package.md](wasm-package.md).

## GitHub Server-Side Enforcement

Local workflow YAML defines checks but does not configure branch protection automatically. Always inspect live enforcement directly with `gh api` rather than assuming protection from local files or green runs. `master` protection/rulesets should:

- Require PR merges, forbid branch deletion and force pushes, and require up-to-date base checks (`strict`).
- Mark only the stable `PR gate` status as required (never jobs that are skipped for some paths).
- Clean up superseded status names and audit admin/automation bypass permissions and unresolved review-thread rules.
- Enforce independent reviewer identity via team/account configuration (a single account self-approving is not independent review).

Verify live rules via:

```bash
gh api repos/ackness/pobr/branches/master/protection
gh api repos/ackness/pobr/rulesets
```

Server settings, pushes, PRs, merges, and releases execute strictly within explicit authorization; local workflow edits never auto-publish.

## Handling External PRs

Read the full diff before executing external code in an isolated checkout, and never run external code with real user credentials or publish secrets. The standard path is `review -> request changes -> author updates -> re-verify final head/base -> authorized merge`, applying the same risk-proportional checks as internal PRs (do not run redundant full builds for small isolated external edits).

Review mechanism evidence, rule generality, sibling affected skills, diagnostics, and backward compatibility, citing game data as ground truth. Only append commits or open a superseding PR when the author cannot continue or asks maintainers to take over: preserve authorship, link original and replacement PRs, verify co-authors if squashing, and close the original PR pointing to the merged result. Do not rewrite contributor commits or treat superseding PRs as a routine requirement for external contributions.

## L2 Output Snapshot Commands

```bash
mise run test parity output_snapshot        # Default check; also runs in normal parity / workspace tests
mise run snapshot:report                    # Compare current lock output against committed snapshot; prints table without writing
mise run snapshot:record                    # Same comparison, re-recording after review and printing old -> new
```

Corpus, fields, numeric formatting, and acceptance rules live in [Parity System & Regression Baselines](maintainer-guide.md#parity-system-regression-baselines).
`POBR_SNAPSHOT_REPORT=<abs-path>` makes `report`/`record` additionally emit a `pobr-output-diff/v1` JSON report whose `differences` entries contain `build`, a single-element `stats`, `before`, `after`, and empty `attribution`/`reason`. `build` is the corpus-relative path; when moving a persistent deliberate difference into `known-differences.json`, shorten `build` to the directory-name fragment convention used there. `POBR_OUTPUT_SNAPSHOT=<abs-path>` selects an alternate snapshot file (default `examples/output-snapshot.json`). `POBR_SNAPSHOT_LOCK=<abs-path>` selects the lock file; under active v3 inputs-only locks, the actual data identity must match `generated/prepared-receipt.json` (or the lock's embedded identity for legacy v2 locks). See [RELEASING.md](../RELEASING.md#2-new-game-patch-pobr-lock-adoption) for `data:adopt` (legacy `data:bump`) flow and failure handling.

## Data Migration Reports

Run `mise run data:migrate` after lock adoption (`data:adopt` / `data:bump`) and before `data:accept` to verify local data against the current lock offline and gather migration candidates without modifying tracked files. Output defaults to a new `.cache/data-migrate/<timestamp>-<id>/` directory; pass `mise run data:migrate -- --out <path>` for a fresh direct subdirectory under `.cache/data-migrate/`. Passing `--skip l2` marks the report incomplete.

The report directory contains `report.json`, `inputs.json`, `README.md`, `measurements/`, and `drafts/`:
- Config relevance is computed by `pobr-pack config-relevance` (wrapped by `devtools/config_relevance.py`).
- L2 recalculates and diffs with empty `attribution` and `reason` (`measurements/l2.json` and `l2.md`). `data:migrate` isolates other `POBR_*` env vars but resolves and forwards `POBR_SNAPSHOT_BASELINE_DATA`; pointing it at the prior data directory adds a root-cause summary grouped by fact diffs.
- `drafts/` holds `configGameRelevance.json`, plus a candidate `output-snapshot.json` only when L2 build metrics actually changed (skipped when there are 0 numeric diffs).

Exit code 0 means collection finished for review—not acceptance. Missing, failed, or skipped items report `INCOMPLETE` and exit non-zero. Candidates are never applied automatically; tree labels must be verified by a human rather than guessed, and PoB2/reference identities are never rewritten. Cargo runs offline against the current worktree's `target/` (locked deps required); inspect `logs/` on failure. Follow [RELEASING.md](../RELEASING.md#2-new-game-patch-pobr-lock-adoption) to review, attribute, apply changes, and then run `data:accept` and full CI.

## New Patch Acceptance

`mise run data:accept` runs in order: current pack metadata tests (`multi_version`), CLI calculation across every current-season build, `audit:display --strict` on the same corpus, and finally `mise run e2e smoke --grep data-bump-smoke.spec.ts`. It reads build codes directly from [examples/reference-builds/current/builds/](../examples/reference-builds/current/builds/) and fails if the directory is empty. The display audit reuses E2E's dependency, data-sync, and WASM freshness checks, and the browser step builds `dist` on demand. Data preparation uses only locked archives already in local cache, prompting `mise run data:prepare` if absent. See [Local Cache Reuse](#local-cache-reuse) for warming a new worktree and run `mise run setup:e2e` if Chromium is missing.

Each step continues collecting results even after a failure and prints a PASS / FAIL / SKIP summary table with timings, exiting non-zero if any step failed. `--skip multi-version|corpus|display|e2e` is repeatable (e.g. `mise run data:accept --skip e2e`), marking the run `INCOMPLETE` rather than full acceptance. This command does not diff numbers, re-record L2, or replace full CI or release `e2e release`. See [RELEASING.md](../RELEASING.md#2-new-game-patch-pobr-lock-adoption) for where it sits in patch adoption.

## Slow Builds and On-Demand Reports

```bash
mise run timings build parity                # Compile selected suite with Cargo HTML timings
# Open target/cargo-timings/cargo-timing.html

time mise run test build parity              # Compare unchanged cold/warm inputs

mise run snapshot:report                     # Native L2 output diff against examples/output-snapshot.json
mise exec -- cargo test -p pobr-parity --test parity -- --nocapture  # Reference agreement & canary parity suite

mise run triage [set dir | build dir ...]                         # Every worked build at once: whose differences and shared causes
mise run diagnose <build dir | code file | committed build name>  # One build's dropped inputs
mise run compare <build> [Stat ...]                               # One build against the pinned PoB2, stat by stat
mise run lookup <id or name> [--level N]                          # Game data records of a skill, stat, base, node, or unique
mise run accuracy [dir of */code.txt]                             # A corpus against the reference values its codes carry
mise exec -- cargo run -p pobr-cli -- calculate-build --file <code.txt> --breakdown TotalDPS,Life   # Breakdown for requested stats
```

`triage` is the first step for numeric discrepancies, checking the whole current-season corpus at once; use `diagnose` and `compare` only for builds that `triage` cannot immediately explain. See [Diagnosing Numeric Discrepancies](maintainer-guide.md#diagnosing-numeric-discrepancies) for the closed diagnostic loop and [diagnostics.md](diagnostics.md) for output formats. `triage` and `compare` require `vendor/` and LuaJIT, sharing PoB2 oracle caches keyed by build code under `.cache/pob2-oracle/`. `lookup` reads only the active data version (`POBR_DATA_ROOT` / `POBR_DATA_VERSION` / `CURRENT`, or `--version`). The Python wrappers use only the standard library; full oracle comparisons still require the CLI, vendor checkout, and LuaJIT.

`--timings` shows per-crate compile durations and dependency wait times (check Cargo output for the exact report path if `target/` was relocated). Never clear caches to take measurements. `mise run targets` lists real test targets from manifests; nested files under `tests/` are typically submodules of an umbrella suite rather than standalone binaries.

Separate compilation time from execution time when investigating slow tests; never reload the same read-only game snapshot per test case. Tests that mutate fixtures must clone explicitly, and tests checking uninitialized state must isolate that state rather than returning early based on execution order. Default regression gates (`output_snapshot_matches` L2, `reference_agreement_does_not_regress` L3, goldens, contracts, and independent corpus health assertions) are never trimmed for speed.

## Other On-Demand Checks

- `mise run smoke`: Representative aggregation, parsing, and build-code tests without building the whole workspace; an environment sanity check, not a replacement for full gates, and unnecessary once relevant targeted tests already pass.
- `mise exec -- python3 devs/scripts/test_workflows.py`: A subset of `mise run check:workflows` that verifies script failure propagation, temp-dir cleanup, workspace protection, `compare` source alignment, and `lookup` against synthetic data without invoking Cargo.
- `generated/special_derived.json`: In v3, compiled by `tools/pobr-pack` (`tools/pobr-pack/src/special_derived.rs`) from the target passive tree; merged modifier-rule validation and auditing run via `pobr-parity mod-audit` (or `pipeline/diagnostics/modifier-audit.sh`).
- `mise exec -- node web/scripts/bench-calc.mjs`: Benchmarks uncached calculation and 16-item batch calculation in real WASM across three committed builds (requires built WASM and synced data). Pass `--reference <old-pkg>` to assert byte-identical full output for behavior-preserving optimizations. v2 reports also record data read/verification, WASM init stages, cold first calculation before warmup, build receipts, and peak process RSS. Single-engine first-response timing starts inside the script and includes file reads/verification; paired runs omit startup timing. Receipt or digest mismatches fail fast (recording artifact identity without re-certifying current source or env). Filesystem cache is uncontrolled, so results are not cold-disk or browser-load measurements; peak RSS includes Node/measurement buffers and both engines in paired mode. Warm samples bypass API response caching while allowing internal calculation caches. Reports never overwrite existing files—pass a new `--output` path per run. Saved under ignored `.cache/`, on-demand only (not a CI gate); multiple separate Node processes are required for startup samples.
- Local performance and response-consistency tests require `--features diagnostics` (on-demand only, not a CI gate) and run with `--release -- --ignored --nocapture`:
  - `mise exec -- cargo test -p pobr-wasm --features diagnostics --test perf_uncached`: Measures three Web recalc paths (full recalc, follow-up breakdown open, per-skill summary), adding a distinct modifier per sample to bypass response and calculation caches (`perf_timing` repeats the same request to measure cache hits).
  - `mise exec -- cargo test -p pobr-wasm --features diagnostics --test perf_corpus`: Walks `examples/reference-builds/current/builds`, running no-breakdown recalc, default breakdowns, single-stat breakdowns, per-skill summary, and passive variants, printing response hashes and timings. Save tables with `POBR_CORPUS_OUT=<file>` to verify byte-identical responses across engine versions; narrow scope with `POBR_CORPUS_ONLY` / `POBR_CORPUS_LIMIT`; dump diffs with `POBR_CORPUS_DUMP=<dir>`; test browser staged byte-injection loading with `POBR_CORPUS_STAGED=1` (hashes must match); restore inline breakdown descriptors with `POBR_CORPUS_INLINE_DESCRIPTORS=1` for comparing against pre-optional baselines. If the same binary produces different hashes on repeat runs, fix non-determinism before comparing versions.
  - Use `perf record --call-graph dwarf` to profile the runs above. Measure the current version before optimizing and retain inputs, toolchain, host details, and raw samples instead of relying on stale hotspot notes.
- `mise run web package-wasm`: Packages prepared WASM and synced data into `.cache/wasm-release/`; `mise run web smoke-wasm-package` unpacks and runs a real calculation. `build-wasm` verifies source, toolchain, build settings, and receipts, reusing unchanged outputs (`mise run web build-wasm --force` forces a rebuild without cleaning Cargo caches). Packaging re-verifies source/binding fingerprints, live schema, and data snapshots while preserving the original compile commit. For script edits run `mise exec -- node --test web/scripts/package-wasm.test.mjs web/scripts/sync-data.test.mjs`; see [wasm-package.md](wasm-package.md) for distribution details. `release.yml` attaches Release assets after full gate passes; manual CI saves only Actions artifacts.
- `mise run web test:worker`: Tests the Pages Worker in a real `workerd` runtime using synthetic upstream responses (no external network required). CI uploads data-bump smoke screenshots and traces as `playwright-failure`; local E2E reports live under `.cache/e2e/runs/<suite>/`.
