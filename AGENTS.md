# Repository Guidelines

Concise authoritative entry point for contributors and coding agents (imported
by [CLAUDE.md](CLAUDE.md)). Deeper architecture, validation, and diagnostic
policies live in [docs/maintainer-guide.md](docs/maintainer-guide.md); where
prose and code disagree, code and regression tests win.

## Three-Repository Split & Ownership

PoBR is the consumer repository of a three-repository pipeline. Put each fix in
the repository that owns it ([cross-repo guide](docs/cross-repo-guide.md),
[CONTRIBUTING.md](CONTRIBUTING.md#which-repository-owns-the-fix)):

- **`ackness/repoe`**: client acquisition/decoding, neutral game facts
  (`facts/<patch>-<n>`), derived WebP visual atlases (`art/<patch>-<n>`),
  asynchronous China-realm text (`china-text/<patch>-<n>`), and standalone
  `trade2` snapshots.
- **`ackness/poe2-zh-cn-stats`**: term templates, reviewed translations, and
  language packages (`locale/<patch>-<m>`).
- **`ackness/pobr` (here)**: data contracts (`crates/pobr-data`), evergreen
  rules (`rules/`), runtime JSON projection (`tools/pobr-pack`), modifier rules,
  calculation engine, CLI (`pobr` + 17 planners), WASM + zero-dep Developer SDK
  (`sdk.mjs`), and the Web app (`web/`).

Data never lives in PoBR Git. `pipeline/data.lock.json` pins `facts/*` and
`locale/*`; `web/art.lock.json` pins `art/*`. `mise run data:prepare` compiles
the runtime snapshot locally; `mise run art:prepare` downloads and verifies
WebP art atlases. For multi-repo external contributions (local testing without
publish permissions and PR ordering), follow
[docs/cross-repo-guide.md](docs/cross-repo-guide.md). Never derive production
data from PoB2 vendor Lua (test reference only, pinned in
`devs/reference-sources.json`).

Layout: `crates/` (8 libraries), `apps/` (`pobr-cli`, `pobr-wasm`), `tools/`
(`pobr-pack`, `pobr-parity`, `pob2-oracle`), `rules/`, `web/`, `pipeline/`,
`devtools/`, `devs/`, `examples/`. See
[workspace layout](docs/maintainer-guide.md#workspace-layout).

## Commands

Run everything through `mise` from the repository root (`mise run <task>` or
`mise exec -- <command>`; `mise tasks` lists all tasks). First-time setup:
`mise trust && mise bootstrap --only packages,tools,task`.

```bash
mise run check:pr                        # before pushing; optional pre-push hook (mise run hooks:install)
mise run check:pr --quick                # fast edit loop: fmt, cargo check, web i18n/lint/typecheck/changed tests
mise run data:prepare                    # compile/install pinned owner data for real-data tests
mise run art:prepare                     # fetch/verify pinned RePoE visual art archive for Web builds
mise run patch:status                    # read-only cross-repo patch handoff status
mise run patch:sync                      # isolated replay of reviewed v3 lock or candidate patch
mise run data:adopt <replay-dir>         # promote a verified v3 replay into pipeline/data.lock.json
mise run data:migrate                    # collect migration config/L2 drafts after data:adopt
mise run data:accept                     # accept an adopted patch (smoke, L2, strict display, browser smoke)
mise run test rules parser mod_parser::  # one suite, one filter
mise run verify build skills support_gating::
mise run schema:check                    # check WASM TypeScript contract drift
mise run targets                         # list Rust crates & test suites without compiling
mise run web test src/lib/skillSelection.test.ts
mise run web:preview                     # build and serve locally on loopback (--tunnel for preview)
mise run e2e [browser|smoke|affected|default|release]  # tiered local browser tests
```

More entry points: [change recipes](docs/recipes.md),
[development workflow](docs/development-workflow.md),
[RELEASING.md](RELEASING.md), and [docs/README.md](docs/README.md).
Project skills live in `.agents/skills/` (symlinked under `.claude/skills/`):
`workflow`, `run-pobr`, `audit-builds`, `use-pobr-wasm`, and `release-pobr`.

## Common Pitfalls

- **`missing manifest` / `Cannot find module '../fixtures/*.json'` in a new worktree**:
  `data/` starts with only `CURRENT` and `overlay-common/`, and `web/` has no
  `node_modules`. Run `mise run data:prepare` and `mise run setup` first (or
  run targeted Rust checks if working on a Rust-only fork PR without Web deps).
- **Tests reading another checkout's data**: `POBR_DATA_ROOT` overrides `data/`.
  Leave it unset in a worktree or set `POBR_DATA_ROOT=$PWD/data`.
- **Never `git add` `web/src/fixtures/*.json`**: untracked local inputs
  ([repository layout](docs/development-workflow.md#repository-layout)).
- **`mise run` fails with read-only `trusted-configs`**: run `mise trust`; in
  read-only sandboxes point `MISE_STATE_DIR` and `MISE_CACHE_DIR` at writable
  temp dirs.
- **`<tool> is not provided by the active node@...`**: inside the repo, `mise`
  pins Node and hides global npm CLIs built for other versions; run those from
  outside the repo.
- **`mise run check:pr` stops at `Rust fmt`**: `mise run lint` only checks. Run
  `mise exec -- cargo fmt --all` before committing.
- **Offline or sandboxed Cargo fails to resolve crates**: set
  `CARGO_NET_OFFLINE=true`.

## Hard Rules

- **Validate by risk**: choose checks by risk and cost
  ([validation tiers](docs/maintainer-guide.md#validation-tiers)). Docs need
  diff/link review (`python3 -m devtools check-docs`). Changed behavior needs
  regression assertions. Report what you inspected and actually ran; never
  present review or `cargo check` as passing tests. Engine PRs must not change
  L2 outputs unexpectedly; data PRs attribute every L2 change before accepting
  ([parity system](docs/maintainer-guide.md#parity-system-regression-baselines)).
- **Before merging**: verify automatic `PR integration / Full gate` and
  `PR gate` on the latest head for Rust, active data, or pipeline PRs (do not
  dispatch a duplicate CI run). Run `mise run check:pr` before pushing
  ([daily commands](docs/development-workflow.md#daily-commands)).
- **Builds**: one `./target` per worktree and one Cargo command at a time;
  never share a writable `CARGO_TARGET_DIR` across worktrees. Preserve
  `Cargo.toml` dev/test profiles and avoid automatic `cargo clean`.
- **Parallel agents**: one worktree/branch per writer; never `git stash`
  (shared across worktrees). Merge PRs with merge commits; regenerate generated
  files instead of hand-merging them
  ([parallel agents](docs/maintainer-guide.md#parallel-agents-commits-and-prs)).
- **Calculation & modifier coverage**: use stable IDs internally and translate
  at display boundaries. Keep outputs deterministic, preserve raw text and JSON
  compatibility, and report dropped inputs. Follow game data first (PoB2 is a
  cross-check only) and never add legacy-patch compatibility layers. Calculate
  static effects directly; expose user settings for event/timing conditions;
  reserve `unmodelled` for missing game data or purely random outcomes and `S0`
  for true no-ops
  ([static simulation scope](docs/maintainer-guide.md#static-simulation-scope-and-trade-offs)).
- **Accuracy work**: start with `mise run triage`; never triage or diagnose a
  holdout set ([diagnosis loop](docs/maintainer-guide.md#diagnosing-numeric-discrepancies)).
- **Style & language**: English for code, comments, commit subjects
  (`fix: ...`, `docs(pipeline): ...`), PR descriptions, and developer docs
  (`README.zh-CN.md` and `web/README.zh-CN.md` mirror end-user READMEs). Rust
  edition 2024 (`rustfmt`); 2-space TypeScript; `snake_case` Rust items,
  `PascalCase` types/React components.
- **Documentation upkeep**: rewrite or delete superseded prose instead of
  appending history; keep scratch reports in `.cache/` or `study/`. Each rule
  has one home ([documentation upkeep](docs/maintainer-guide.md#documentation-upkeep)).
- **CLI-only agent interface (never add an MCP server)**: PoBR serves AI agents
  exclusively through the standalone `pobr` CLI (`pobr --skill`, `pobr setup`,
  structured CSV/JSON output, and deterministic exit codes). Never add, propose,
  or wrap PoBR in an MCP server or long-lived RPC daemon.
- **Zero-cookie network boundary**: all core calculation, audit, solver,
  encyclopedia, crafting-odds, and regex commands remain 100% offline. Optional
  live public queries (WeGame, public `trade2` instant-buyout `securable`,
  `poe2scout`, `poe.ninja`, and public share URLs) must never accept, read, or
  emit `POESESSID` or any account cookie, must stop immediately on HTTP 403/429,
  and must fail fast with exit code `5` under `--offline`.
