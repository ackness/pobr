# Repository Guidelines

This is a short English digest for agent tools that load `AGENTS.md`. The rules
themselves live in the [maintainer guide](docs/maintainer-guide.md) (Chinese;
read it in full before changing code) and the documents it links. Where this
digest and the guide disagree, the guide wins; current code and regression
tests win over both.

## Where a change belongs

PoBR is the consumer repository of a three-repository split. Put each fix in
the repository that owns it ([routing](.agents/skills/workflow/SKILL.md),
[contributor table](CONTRIBUTING.md#which-repository-owns-the-fix)):

- `ackness/repoe`: client decoding and neutral game facts (`facts/*`, plus
  async `china-text/*`).
- `ackness/poe2-zh-cn-stats`: term templates, translations and language
  packages (`locale/*`).
- `ackness/pobr` (here): data contracts, evergreen rules (`rules/`), runtime
  JSON projection (`tools/pobr-pack`), stat meaning, modifier rules, the
  engine, CLI/WASM bindings and the Web app.

PoBR does not produce raw game or language data. `pipeline/data.lock.json` pins
the owners' GitHub Release assets; `mise run data:prepare` compiles and
installs them for real-data tests and builds; `mise run patch:sync` +
`mise run data:adopt` moves the active v3 lock from a reviewed
`pipeline/data.lock.v3.json` PR (`mise run data:bump` is retained only for
historical v2 locks). Never commit game or language data, and never derive it
from PoB2 vendor Lua: PoB2 is a test reference pinned in
`devs/reference-sources.json`. Data design:
[data architecture](docs/data-architecture.md); data bumps and releases:
[RELEASING.md](RELEASING.md).

Layout: `crates/` (eight libraries), `apps/` (CLI, WASM/JSON API), `tools/`
(`pobr-pack`, `pobr-parity`, `pob2-oracle`), `rules/` (evergreen policies,
engine presets and shared overlays), `web/` (React/TypeScript app and Pages
Worker), `pipeline/` (data lock and import), `devtools/` (unified Python dev
CLI and workflow tools), `devs/` (shell/CI helper scripts, CI baselines),
`examples/` (regression corpora).
See [workspace structure](docs/maintainer-guide.md#workspace-结构).

## Commands

Run everything through mise from the repository root: `mise run <task>` or
`mise exec -- <command>`; `mise tasks` lists the tasks. First setup:
`mise trust && mise bootstrap --only packages,tools,task`.

```bash
mise run check:pr                        # before pushing; optional pre-push hook
mise run data:prepare                    # pinned owner data for real-data tests
mise run patch:status                    # read-only cross-repo patch handoff status
mise run patch:sync                      # isolated replay of reviewed v3 lock or candidate patch
mise run data:adopt <replay-dir>         # promote a verified v3 replay into the active lock
mise run data:migrate                    # collect migration config/L2 drafts after data:adopt
mise run data:accept                     # accept an adopted patch (smoke, L2, strict display, browser smoke)
mise run test rules parser mod_parser::  # one suite, one filter
mise run verify build skills support_gating::
mise run targets
mise run web test src/lib/skillSelection.test.ts
mise run web:preview                     # build and serve locally on loopback (--tunnel for public static preview)
mise run e2e [browser|smoke|affected|default|release]  # tiered local browser tests
```

Common small changes: [change recipes](docs/recipes.md). Commands, caches, CI,
merge and release mechanics: [development workflow](docs/development-workflow.md).

## Common pitfalls

- **`missing manifest` / `Cannot find module '../fixtures/*.json'` in a new worktree.**
  `data/` starts with only `CURRENT` and `overlay-common/`, and `web/` has no
  `node_modules`. Run `mise run data:prepare` (imports `data/<version>/` and
  `web/src/fixtures/*.json`) and `mise run setup` (frozen Web dependencies) first.
- **Tests use another checkout's data.** `POBR_DATA_ROOT` overrides `data/`; in a
  worktree leave it unset or set `POBR_DATA_ROOT=$PWD/data`.
- **Never `git add` `web/src/fixtures/*.json`.** They are untracked local inputs
  ([local preparation](docs/development-workflow.md#repository-layout)).
- **`mise run` fails with `failed to ln -sf … trusted-configs … Read-only file system`.**
  mise must trust the worktree's `mise.toml` and records it under
  `~/.local/state/mise/`. Run `mise trust`; where that path is read-only, point
  `MISE_STATE_DIR` and `MISE_CACHE_DIR` at writable temporary directories.
- **`<tool> is not provided by the active node@…`.** Inside the repo mise pins
  Node, so globally installed npm CLIs built for another version are hidden.
  Start such tools from outside the repository directory.
- **`mise run check:pr` stops at `Rust fmt`.** It stops before compiling when
  formatting differs, and `mise run lint` only checks. Run
  `mise exec -- cargo fmt --all` before committing.
- **Offline or sandboxed Cargo fails to resolve crates.** Set
  `CARGO_NET_OFFLINE=true`.

## Hard rules

- **Validate by risk.** Choose evidence by risk and cost
  ([validation tiers](docs/maintainer-guide.md#验证分层)). Documentation needs
  diff/link review only. Changed behaviour needs regression assertions, which
  may be handed off unrun. Report what you inspected and actually ran; never
  present review or `cargo check` as passing tests. Engine PRs must not change
  results unexpectedly; data PRs attribute each L2 change before accepting it
  ([L2/L3 policy](docs/maintainer-guide.md#parity-体系回归基准)).
- **Before merging.** Verify the automatic `PR integration / Full gate` and
  `PR gate` for the latest Rust, active data or pipeline PR. Review-lock-only
  PRs run the candidate checks. Do not dispatch a second CI run. Run
  `mise run check:pr` before pushing ([local checks and hook](docs/development-workflow.md#日常命令)):
  the coordinator who pushes runs it; workers that only commit locally do not.
- **Builds.** One `./target` per worktree and one Cargo command at a time; never
  share a writable `CARGO_TARGET_DIR` across worktrees. Do not change the
  dev/test profile, run `cargo clean` automatically, or chain
  check/build/Clippy/test by default.
- **Parallel agents.** One worktree/branch per writer. Never `git stash`: all
  worktrees share it. Workers commit locally; the coordinator integrates,
  regenerates generated files instead of merging them, and owns any authorized
  push or PR ([details](docs/maintainer-guide.md#并行-agent提交与-pr)).
- **Calculation.** Use stable IDs inside the engine and translate at display
  boundaries. Keep output deterministic, preserve raw imported text and JSON
  compatibility, and report any input the calculation cannot use. Implement
  mechanics from game data and use PoB2 as a cross-check. Do not add
  compatibility layers for older game versions.
- **[Modifier coverage](docs/maintainer-guide.md#静态模拟的范围与取舍).** PoBR aims
  to be a build calculator like PoB2 with more complete modifier coverage.
  Calculate static effects directly. For effects that depend on events, timing
  or secondary targets, let users set stack counts, event rates, nearby enemy
  counts or recent events. Support equivalent PoB2 options and add others as
  needed. Never invent missing rates, event history or uptime. Reserve
  `unmodelled` for missing game data or purely random outcomes that no user
  setting can determine. Explain why and calculate any part that is known.
  Use S0 only for text that cannot affect any output under any conditions.
- **Accuracy work is batched.** Start with `mise run triage`; never triage or
  diagnose the holdout set ([diagnosis loop](docs/maintainer-guide.md#排查数值差异诊断闭环)).
- **Style.** Rust edition 2024 with rustfmt; two-space TypeScript; `snake_case`
  Rust functions and modules, `PascalCase` types and React components; code and
  comments in English.
- **Commits and PRs.** Subjects like `fix: preserve skill selection` or
  `docs(pipeline): …`, one focused change per commit. PRs state the problem,
  resulting behaviour, validation and remaining limits. Push, merge and release
  only within the authorized scope.
- **Documentation.** Rewrite or delete superseded paragraphs; keep no history in
  current documents. Generated reports and personal research go in `.cache/` or
  `study/`. Each rule has one home ([documentation upkeep](docs/maintainer-guide.md#文档维护)).
