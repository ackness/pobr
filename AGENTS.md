# AGENTS.md — PoBR

Concise authoritative rules for humans and coding agents. Rewrite or delete
obsolete rules instead of appending history.

## Language, i18n & Releases
- **Code, comments, commits, PRs, and docs**: English as the primary language.
- **Version releases** (Release Notes / CHANGELOG / user-facing announcements):
  bilingual (English + Simplified Chinese).
- **Runtime i18n architecture**: core calculation runs strictly on canonical
  international-realm English/native IDs (language-independent), while the i18n
  boundary supports all international-realm client locales AND official China-realm
  (`zh-CN`) translations (tracking `realm` separately from `locale`; switching
  locale never changes calculated numbers or internal IDs).
- Published tags (`data/*`, `facts/*`, `art/*`, `locale/*`, `v*`) are immutable; fix
  forward with a new sequence. Push, PR, merge, tag, and release each require
  explicit user authorization.

## Modern Rust Conventions (MSRV 1.100, Edition 2024)
- Use stable Rust 1.101 with Rust 1.100 compatible idioms: `edition = "2024"`, `rust-version = "1.100"`,
  workspace `[lints.cargo] unused_dependencies = "deny"`, `.cargo/config.toml`
  `warnings = "deny"` and `global-min-publish-age = "3 days"`.
- Prefer std over tiny crates: `std::fmt::from_fn`, `std::fmt::NumBuffer`,
  `std::mem::DropGuard`, `std::assert_matches`, `cfg_select!`, `!`,
  `bool::ok_or`, `Option::map_or_default`, `str::trim_prefix/suffix`,
  `str::strip_circumfix`, `Vec::from_fn`, `Vec::push_mut`, `slice::array_windows`,
  `if let ... && ...` chains and match-arm guards.
- Keep dependencies minimal: zero heavy proc-macro or runtime crates in `core`,
  `planner`, `wasm`, or `cli`.

## Architecture Boundaries (Hard)
- **Dependency direction**: `pobr` consumes the published runtime and the
  commit-pinned Rust model from `ackness/pobr-data`. The data repository owns
  extraction, official translations, catalogs and packaging. No reverse dependency.
- **Data trust**: download into a fresh empty dir, verify locked SHA-256 and
  bounds-checked extraction (reject path traversal/symlinks) before promoting
  to the digest-addressed cache. Never derive production rules/data from PoB2.
- **Domain reference sources**: when clarifying PoE2 mechanics or formulas,
  consult the official PoE2 Wiki, `poe2db.tw`, `11wonder/poe2-foundry`, and PoB2
  algorithms as conceptual/oracle references only—then adapt cleanly into
  `pobr-core`'s own typed stages and primitives.
- **`pipeline/data.lock.json`**: one immutable release per patch revision.
  Validate and install it as a unit. Keep data compilation out of the application.
- **`crates/core`**: immutable staged calc pipeline + 4-layer rule engine
  (`SourcePacket -> Binding -> Effect -> plugins`) + 3-locale clipboard decoder
  + minimal PoB Build Code codec + `evalBatch`.
  - Keep internal stages and `ModDb` private.
  - Entity-specific mechanics belong in explicit `plugins/` registry (pure fn
    reading one immutable stage, bounded typed output; >100 LOC triggers
    abstraction review).
  - Never mark empty/unmodelled/partial effects as complete; propagate
    `Unsupported`/`Ambiguous` (`coverage_gate`) through core, WASM, and CLI.
  - Enforce pre-allocation size/decompression limits on Build Code, clipboard,
    and stdio inputs; fail explicitly.
- **`crates/planner`**: internal calculation deps limited to `core` public API
  (`evalBatch`, tree/slot queries). Never rank incomplete builds as complete.
- **`apps/wasm` & `apps/cli`**: thin, core-driven shells over shared primitives.
  - Extra features (AI-agent workflows, auditing, CoW exploration, solvers) MUST
    remain cleanly organized, dependency-light, and strictly core-driven (built
    on `evalBatch`, `coverage_gate`, and `game-pack` catalog—never parallel logic).
  - CLI must serve both AI agents and humans: `--format auto` (CSV-first tables,
    concise `key: value` summaries), `--json`/`--compact`/`--fields`/
    `--max-output-bytes`, `@file`/`-`, `--skill [topic]`, `doctor`, CoW
    `what-if`/`verify`/`ablate`, `serve --stdio`, deterministic exit codes
    (`0` ok, `1` internal, `2` bad_request/gate, `3` decode, `4` data, `5` net/offline).
  - Core is 100% offline; any optional public live endpoint is strictly
    zero-cookie, stops on HTTP 403/429, and hard-blocks under `--offline` (exit 5).
- **`web/` (TS)**: UI, display formatting/grouping, WeGame/`.build`, Trade URL
  assembly, Cloudflare `_worker.js`. Zero PoE2 math formulas, zero planner mirrors.

## Code Quality & Anti-Bloat
- **Reuse before writing**: search first and reuse existing functions, domain
  concepts, and test harnesses instead of creating parallel helpers or conventions.
- **Keep files concise**: split modules by responsibility before a single file
  grows unwieldy (target <=400–500 LOC per logic file; keep pure data tables compact).
- **Zero dual-track**: clean cutover on every design change; no `legacy`
  fallbacks, shims, or second hand-maintained JSON truth sources.
- **Prune every change**: before committing, deduplicate and prune touched
  modules (dead code, unused bindings, redundant branches, stale comments).
- **Keep guides current**: update the relevant [user guide](docs/user-guide.md)
  or [developer guide](docs/developer-guide.md) in the same PR as a change to
  documented workflows, interfaces, or setup. Edit the existing section, remove
  superseded instructions, and link to executable examples and command help.
  Keep rollout evidence in the PR and private benchmark files outside Git.
- **Anti-cement tests**: prefer compact data-driven tables (inline Rust or
  shared JSON/TOML) and offline black-box Oracle parity. Never snapshot UI prose
  or assert CI YAML strings.

## Privacy, Local Files & Hygiene
- **Zero local paths, usernames, hostnames, secrets, or local overrides** in
  tracked files, commit messages, author/committer emails, receipts, or shipped
  artifacts. Enforced via `.githooks/` (`pre-commit`, `commit-msg`, `pre-push`)
  and CI history scans. Never echo matched secrets in logs; revoke/rotate
  immediately if a real secret leaks.
- Keep scratch notes, verification reports, and progress logs outside worktrees
  in gitignored `<workspace>/.local/` (`.local/progress/`, `.local/scratch/`,
  `.local/cache/`). `docs/` holds only current live specs.

## Git & Multi-Worktree Workflow
- **Atomic small commits**: one independently verifiable, revertible change per
  commit (`type(scope): imperative lowercase`). Always run `fmt`, lint, and
  scoped tests (or document skipped checks on doc-only commits).
- **Multi-worktree**: one writer per branch/worktree under
  `wt/<repo>/<topic>`; never use `git stash`; keep `./target` isolated per
  worktree; verify merged, idle, and no needed ignored files before removing.
