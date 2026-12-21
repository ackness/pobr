# devtools — Unified Python Development Toolkit

PoBR's helper Python package housing repository development, workflow, and diagnostic automation.
The user-facing CLI (`pobr`) and WASM binary contain only game calculation and planning logic; this package holds development acquisition, diagnostics, CI routing, and data workflow commands.

## Usage

Run directly from the repository root with no installation required:

```bash
python3 -m devtools --help
python3 -m devtools data --help
python3 -m devtools diag --help
python3 -m devtools ninja --help
```

`--help` (including `diag`/`data` subcommands) requires no prepared data, vendor checkout, or compilation; `setup:oracle` runs only after argument parsing when needed.

You can also install it editable via `pip install -e .` as `pobr-devtools` to expose the `devtools` entry point (zero third-party dependencies; requires Python 3.11+, plus `curl` for online fetches).

## Commands

| Command | Purpose |
| --- | --- |
| `devtools dev <subcommand>` | Repository dev wrappers: `targets`, `test`, `lint`, `verify`, `timings`, `build`, `smoke`, `full`, `gate`, `warm`, `vendor`, etc. (backing `mise run` tasks) |
| `devtools data lookup <id or name>` | Look up skills, stats, base items, passive nodes, or uniques in prepared game data (`mise run lookup`) |
| `devtools data diff <A> <B>` | Semantic diff between two prepared data versions (`mise run data:diff`) |
| `devtools diag diagnose <build>` | Single-build import drop audit, reference diff, and lost inputs (`mise run diagnose`) |
| `devtools diag compare <build>` | Stat-by-stat comparison of one build against pinned PoB2 (`mise run compare`) |
| `devtools diag triage` | Compare all active reference builds against embedded references and pinned PoB2 (`mise run triage`) |
| `devtools diag gaps` / `gap` | Game-text gap queue and single-line research card (`mise run gaps` / `gap`) |
| `devtools diag skills:sweep` | Synthetic single-skill builds compared across both calculators (`mise run skills:sweep`) |
| `devtools diag accuracy` | Compare a corpus of build codes against their embedded reference stats (`mise run accuracy`) |
| `devtools diag snapshot:report` / `record` | L2 native output snapshot report and re-recording (`mise run snapshot:*`) |
| `devtools ninja benchmarks` | Fetch one WASM benchmark fixture per base class from the public poe.ninja index (`base-class-first-v1`, 8 classes; `--selection-file` replays a pinned snapshot/selection) |
| `devtools ninja ascendancy` | Sample reference builds per ascendancy from poe.ninja (`--pick first\|last`, excluding already committed examples; `--replay` replays `selection.json`) |
| `devtools ninja ingest` | Convert raw poe.ninja character API JSON into standard repo fixtures (`code.txt`, `decoded.xml`, `meta.json`, `stats.json`, `notes.md`) |
| `devtools ci-plan` | Single source of truth for PR / push / `workflow_dispatch` area routing (shared by `.github/workflows/pr.yml` and `check:pr`) |
| `devtools check-pr` | Offline pre-push local area checks (`mise run check:pr`) |
| `devtools e2e` | Tiered local Playwright & Vitest Browser Mode runner (`mise run e2e`) |
| `devtools web-preview` | Local Web preview and Cloudflare Quick Tunnel sharing (`mise run web:preview`) |
| `devtools data:accept` / `data:migrate` | Offline migration candidate collection and post-adoption acceptance (`mise run data:migrate` / `data:accept`); `python3 -B -m devtools.adopt_data` runs v3 lock adoption (`mise run data:adopt`) |
| `devtools patch:status` / `patch:sync` / `patch:sync:pr` | Read-only cross-repo patch status, isolated v3 candidate replay, and single-file review-PR preparation (`mise run patch:status` / `patch:sync` / `patch:sync:pr`) |
| `devtools check-docs` | Tracked Markdown link, anchor, and stale-reference validator (run by `mise run check:workflows`) |
| `devtools translation-coverage` | Per-language game-text missing-translation statistics (`mise run i18n:coverage` and CI Web jobs) |
| `devtools config-coverage` / `config-relevance` | Config control coverage stats and game-relevance filter table generation |
| `devtools output-coverage` | Coverage report comparing `pobr-parity pob-keys --json` against full oracle output |
| `devtools cache-report` | Read-only size/count report for `.cache/`, `target/`, and Web build caches (`mise run cache`) |

Python dev tasks in `mise.toml` and GitHub Actions call `python3 -m devtools ...` directly; legacy duplicate entry points under `devs/scripts/` and standalone poe.ninja wrappers have been consolidated here. `devtools/dev.py` implements Cargo/shell wrappers, while `diagnose`/`accuracy`/`snapshot`/`mod-audit` implementations live in the offline Rust tool crate `tools/pobr-parity` (this package forwards arguments and exit codes).

## Layout and Worktree Binding

- `common.py`: Shared helpers (active data version, cache root, `pobr-parity` path/build, corpus build discovery, atomic JSON writes, and PoB2 reference config lookup).
- `pobcode.py`: PoB2 build-code encoding/decoding and XML metadata extraction (shared by `ninja_api.py`, `ascendancy.py`, `ingest.py`, `compare_build.py`, `skill_sweep.py`).
- `ninja_api.py`: Public poe.ninja PoE2 index wire format (protobuf field decoding, index rows, class dictionaries) and acquisition primitives.
- `benchmarks.py` / `ascendancy.py`: Benchmark-corpus and ascendancy-sampled reference-build fetch pipelines.
- `ingest.py`: Converts raw character JSON into local build directories (default output `.cache/ninja-ingest/builds`).
- `dev.py`: Cargo and shell dev command wrappers (`targets`, `test`, `lint`, `verify`, `gate`, `warm`, `vendor`, etc.).
- `ci_plan.py` / `ci_data.py` / `ci_reuse.py` / `check_pr.py` / `e2e.py` / `web_preview.py`: CI routing, CI data prepare/restore, merge-proof reuse, pre-push checks, tiered E2E, and local preview.
- `adopt_data.py` / `accept_data.py` / `config_relevance.py` / `data_migrate.py` / `patch_status.py` / `patch_sync.py` / `patch_sync_pr.py`: Patch status, candidate sync, single-file review PR, v3 lock adoption, migration collection, and acceptance.
- `check_docs.py` / `translation_coverage.py` / `config_coverage.py` / `output_coverage.py` / `cache_report.py`: Documentation, translation, config, output coverage, and cache statistics.
- `lookup.py` / `compare_build.py` / `triage.py` / `gaps.py` / `skill_sweep.py` / `diff_data.py`: Diagnostics and data-diff implementations (direct intra-package imports).
- `diagnostics.py`: CLI adapter layer for data/diagnostic commands (argument validation, caller-relative path resolution, `pobr-parity` forwarding, exit codes).
- `worktree.py`: Target worktree binding. In-repo runs always bind to the package's own worktree; non-editable installed CLIs walk up from the caller's working directory to find a checkout containing `mise.toml` and `pipeline/data.lock.json`, allowing one install to work from any PoBR worktree subdirectory.
- `cli.py` / `__main__.py`: Sole CLI assembly point.
- `tests/`: Offline unit tests for `devtools` (executed by `mise run check:workflows`).
