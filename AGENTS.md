# AGENTS.md — PoBR

Concise authoritative rules for humans and coding agents. Rewrite or delete
obsolete rules instead of appending history.

## Language, i18n & Releases
- **Code, comments, commits, PRs, and docs**: English as the primary language.
- **Version releases** (Release Notes / CHANGELOG / user-facing announcements):
  bilingual (English + Simplified Chinese). For each release, [write concise
  technical highlights](RELEASING.md#write-the-highlights) in CHANGELOG.md for
  GitHub and `/updates`. [Archive the previous series](RELEASING.md#archive-a-series)
  when the major or minor version changes. Review the generated notes with
  `mise run release:preflight`.
- **Runtime i18n architecture**: core calculation runs strictly on canonical
  international-realm English/native IDs (language-independent), while the i18n
  boundary supports all international-realm client locales AND official China-realm
  (`zh-CN`) translations (tracking `realm` separately from `locale`; switching
  locale never changes calculated numbers or internal IDs).
- Published tags (`data/*` and `v*`, along with historical `facts/*`, `art/*`,
  and `locale/*` tags on retired repositories) are immutable; fix forward with
  a new sequence. Push, PR, merge, tag, and release each require explicit user
  authorization.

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
- **Dependency direction**: `pobr` consumes only the published runtime and the
  commit-pinned Rust model from `ackness/pobr-data`. The data repository owns
  extraction, official translations, catalogs and packaging. No reverse dependency.
  The legacy `ackness/repoe` and `ackness/poe2-zh-cn-stats` repositories have
  been migrated into `ackness/pobr-data` and are retired (no longer used or
  maintained).
- **Data trust**: download into a fresh empty dir, verify locked SHA-256 and
  bounds-checked extraction (reject path traversal/symlinks) before promoting
  to the digest-addressed cache. Never derive production rules/data from PoB2.
- **Mechanics and values**: use the locked patch's native data and game text.
  Check scope, units, timing and caps even when an ID suggests an older value.
  Use the PoE2 Wiki, `poe2db.tw`, `11wonder/poe2-foundry` and PoB2 for comparison.
  Investigate differences. Never tune a formula to match a saved build or PoB2.
- **`pipeline/data.lock.json`**: one immutable release per patch revision.
  Validate and install it as a unit. Keep data compilation out of the application.
- **`crates/core`**: immutable staged calc pipeline + 4-layer rule engine
  (`SourcePacket -> Binding -> Effect -> plugins`) + 3-locale clipboard decoder
  + minimal PoB Build Code codec + `evalBatch`.
  - Keep internal stages and `ModDb` private.
  - Reserve the explicit `plugins/` registry for mechanics that need their own
    calculation. Each reads one immutable stage and returns a bounded typed
    result. Review functions over 100 lines for shared behavior.
  - Never mark empty/unmodelled/partial effects as complete; propagate
    `Unsupported`/`Ambiguous` (`coverage_gate`) through core, WASM, and CLI.
    Verify a live `calc/` consumer for the exact `(TargetSel, ModKey, TagMask)`
    before whitelisting in `is_executed_on`, and bind `local_*` item stats only
    to `TargetSel::SelfItem` or their owning item resolver—never `TargetSel::Player`.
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

## Model modifiers by mechanic
- Group unsupported cases by the calculation they require. Check existing
  bindings, effects, consumers and tests before adding code. Review previous
  implementations by the same criteria.
- Decode localized text at import. Bind native data to a target, stat, operation
  and unit, then compose scope, conditions, scaling, duration and limits as needed.
  A new combination of known properties should use the existing calculation.
  Keep rolls and patch values in the data.
- Unique items use the same rules as other sources. Match complete coupled
  stats first. A specific binding may take precedence over a family rule when
  the modifier has distinct semantics. Document that distinction and reuse the
  same effects wherever possible. Check rarity only when the mechanic requires it.
- Avoid per-line, per-item and per-build branches and exhaustive lists of IDs
  for regular combinations. Preserve differences in stacking, order and rounding.
  An unknown qualifier, incomplete tuple or missing input must never become
  an unconditional bonus.
- PoBR compares builds at a chosen state. Reuse shared scenario inputs for
  common conditions such as enemy rarity. Avoid simulating a fight or adding
  switches for individual modifiers.
  - **Cannot model** (`in_game_random_effect`, 无法建模) covers unknown live
    outcomes such as Headhunter's stolen modifiers. Never choose a roll for
    the player. A known chance can still be reported as a chance.
  - **Complex to model** (`complex_mechanic`, 比较复杂的建模) covers effects
    needing a sequence of events or numerous dedicated inputs. Defer these
    effects instead of approximating them or growing the scenario form.
  - **Deferred / Not yet supported** (`unmodeled_alternate_tree`, etc.) covers
    explicitly out-of-scope systems such as historic/alternate-tree jewel rewrites.
  - Route these intentional exclusions into `coverage_gate.excluded` (centralized
    in `EXCLUDED_REASONS`) rather than `coverage_gate.unsupported`, while keeping
    `complete: false` and `added_since` tracking intact. Preserve the source and
    calculate independent modifiers. Keep missing shared inputs, unknown rules and
    parsing failures in `coverage_gate.unsupported`.
- Gate new `ModKey`, `FlagId`, `ConditionKey`, `ScenarioVar`, `StatRef`, and
  `PluginId` variants on affecting a real metric/combat invariant or serving a
  stat family; route display-only animation timings and single-unique trivia
  that cannot change build comparisons to `NoCombatEffect` or `complex_mechanic`.
- Prefer extending the nearest domain test or reusing shared fixtures and
  helpers in `tests/common` over duplicating setup ceremony, and fail loudly
  when pack fixtures are missing (never `else { return }`). Prioritize clarity
  over line count—never obscure a test or mechanic just to save lines. Include
  a new combination, an ineligible case, and a hand-checked value; retain
  distinct edge cases, tolerances, and coverage diagnostics. Use offline
  comparisons and the 141-build corpus for regressions, and report parsing
  coverage, numerical agreement, and verified game behavior separately.

## Code Quality & Anti-Bloat
- **Reuse before writing**: prefer existing functions, concepts and test harnesses.
- **Keep files concise**: split modules by responsibility before a single file
  grows unwieldy (target <=400–500 LOC per logic file; keep pure data tables compact).
- **Single source of truth**: clean cutover on every design change; avoid
  `legacy` fallbacks, parallel stat-interception pipelines, and hand-maintained
  mirrors across `resolve`, `calc`, and `web`. Share item-assembly and rule
  pipelines rather than re-implementing them per importer; derive projections
  (`relevant_inputs`, `derived_conditions`, UI field tables, meta-link filters,
  backup validators) from the rule's own definition wherever possible. Update
  codecs, backup validators, and round-trip tests in the same change when
  adding fields to `BuildSpec`, `ScenarioInput`, or `ParsedItemMeta`.
- **Clarity over line count**: remove duplicate pipelines, dead paths, and
  unnecessary layers at their architectural root, and split unwieldy modules by
  responsibility. Never sacrifice readability or introduce obscure shorthand
  just to lower LOC; preserve necessary complexity, guards, and assertions.
- **Keep guides current**: update the relevant [user guide](docs/user-guide.md)
  or [developer guide](docs/developer-guide.md) in the same PR as a change to
  documented workflows, interfaces, or setup. Edit the existing section, remove
  superseded instructions, and link to executable examples and command help.
  Keep rollout evidence in the PR and private benchmark files outside Git.
- Never snapshot UI prose or assert CI YAML strings.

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
