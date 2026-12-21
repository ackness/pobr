---
name: audit-builds
description: >-
  Collect PoE2 builds from poe.ninja or other build sites into local cache,
  compare PoBR calculations against PoB2/reference values, separate genuine
  PoBR engine bugs from PoB2 bugs or intentional mechanics using game data,
  and implement, verify, and ship minimal fixes. Use when auditing build parity,
  fetching new builds to test PoBR, investigating large calculation
  discrepancies (~5%+ heuristic), or running iterative accuracy rounds.
---

# Audit PoBR Against External Builds

Run an evidence-first loop to find and fix meaningful PoBR calculation bugs
without chasing noise or copying PoB2 defects. Defer repository rules,
validation tiers, and data boundaries to [AGENTS.md](../../../AGENTS.md),
[Maintainer Guide](../../../docs/maintainer-guide.md),
[Diagnostics Guide](../../../docs/diagnostics.md), and
[Workflow Skill](../workflow/SKILL.md).

## Guiding Principles

- **Strictly PoE2-only:** Audit only **Path of Exile 2 (PoE2)** builds,
  endpoints, guide sections, and mechanics (`poe2wiki.net`, `poe2db.tw`, PoE2
  ladder data). Reject any export code whose decompressed XML root is PoE1
  `<PathOfBuilding>` rather than `<PathOfBuilding2>`.
- **`~5%` is a triage heuristic, not a rigid quota.** Focus on discrepancies
  indicating missed mechanics, unmapped `skill_data` or gem stats, formula
  errors, wrong weapon/trigger scopes, or silently dropped inputs. Ignore tiny
  rounding deltas or exporter-only artifacts.
- **Check intentional differences before editing.** Never assume PoB2 or an
  exported reference is right. Inspect
  [docs/pob2-differences.md](../../../docs/pob2-differences.md),
  [known-differences.json](../../../devs/scripts/known-differences.json), and
  existing tests under `crates/pobr-build/tests/skills/` first.
- **Judge truth in strict order:** (1) game data and item/gem text
  (`mise run lookup`, `data/<ver>/base/`), (2) PoE2 Wiki / PoE2DB, (3) vendored
  PoB2 Lua as cross-check only. Never port a PoB2 bug into PoBR.
- **Scope and ownership:** Route decoding/fact fixes to `ackness/repoe`,
  translations to `ackness/poe2-zh-cn-stats`, and calculation/modifier fixes to
  `ackness/pobr` (see [docs/cross-repo-guide.md](../../../docs/cross-repo-guide.md)).
  Only model mechanics affecting supported static-simulation outputs, and never
  let an input disappear without a diagnostic.
- **Workspace hygiene:** Store fetched builds only under `.cache/` (never
  commit `.cache/`, `web/src/fixtures/*.json`, or scratch reports). Stop
  scraping immediately on HTTP `429`, Cloudflare, or anti-bot gates and fall
  back to offline corpora. Never run `triage`, `diagnose`, or `compare` on a
  designated holdout set. Run strictly one Cargo command at a time per worktree.

## Workflow

### 1. Acquire or Stage Build Codes

See [Build Sources Reference](./references/build-sources.md) for PoE2-only raw
PoB endpoints, `poe2.ninja` / `poe.ninja/poe2` ladder APIs, PoE2 guide hubs,
and non-PoB formats.

- Fetch a fresh PoE2 `poe.ninja` cohort (one character per ascendancy):
  ```bash
  mise run builds:fetch .cache/<batch> --pick first   # or --pick last
  ```
- Normalize PoE2 build codes from PoE2-specific links or shares
  (`maxroll.gg/poe2/pob/...`, `poe2db.tw/pob/...`, PoE2 `pobb.in` /
  `pastebin.com` / `rentry.co`) into `.cache/<batch>/builds/<build-id>/code.txt`
  (with optional `meta.json`) after confirming `<PathOfBuilding2>`.
- If live scraping hits HTTP `429` or anti-bot checks, stop immediately and
  audit existing `.cache/` batches and `examples/reference-builds/current/builds`.

### 2. Batch Triage and Cluster Discrepancies

Prepare local data if needed (`mise run data:prepare`), then triage the batch
(`mise run triage` automatically prepares the pinned oracle and LuaJIT):

```bash
mise run triage --jobs 4 --json .cache/<batch>/triage-before.json .cache/<batch>/builds
```

Inspect `engine`, `both`, and `no oracle` rows with meaningful deltas (`~5%+`
relative diff or unexpected `0`/`inf`). Cluster affected builds by shared
`stat`, `leads`, `unsupported` lines, `unread` modifiers, or rejected
`gem_stats` rather than patching individual builds.

### 3. Attribute PoBR vs. PoB2 / Exporter Root Causes

For each cluster, inspect a representative build before editing code:

1. Check [docs/pob2-differences.md](../../../docs/pob2-differences.md),
   [known-differences.json](../../../devs/scripts/known-differences.json), and
   `crates/pobr-build/tests/` to avoid reverting intentional PoE2 mechanics.
2. Inspect formulas, breakdowns, and line fate:
   ```bash
   mise run compare <build> [Stat ...]
   mise run diagnose <build>
   mise exec -- cargo run -p pobr-parity -- calculate-build --file <code.txt> --reference-basis --breakdown <Stat,...> --usage
   mise run gap "<template or line>"
   mise run lookup <stat-or-skill-id>
   ```
3. Decide:
   - **Genuine PoBR bug / missing rule** (contradicts game data/text on a
     supported output) -> Step 4.
   - **PoB2 bug / exporter artifact / intentional PoE2 model** -> leave engine
     unchanged; document evidence in `docs/pob2-differences.md` /
     `known-differences.json` if appropriate.
   - **Upstream data / locale bug** -> route via
     [docs/cross-repo-guide.md](../../../docs/cross-repo-guide.md).

### 4. Implement Minimal Fixes and Regression Tests

- Fix the shared rule, formula, or stat-mapping root cause cleanly.
- If modifier/rule data changed, keep `rules/common/` and `data/overlay-common/`
  byte-identical and run `mise run data:prepare`,
  `mise exec -- cargo run -p pobr-parity -- mod-audit --check`, and
  `mise exec -- cargo test -p pobr-parity --test real_data` once for the batch.
- Add L1 unit tests (`crates/pobr-calc`, `crates/pobr-rules`, `crates/pobr-item`,
  or `crates/pobr-tree`) and/or real-data integration tests
  (`crates/pobr-build/tests/`) reproducing the mechanic from game data.

### 5. Proportionate Verification (One Cargo Command at a Time)

1. Format and run focused checks for the changed crate/suite:
   ```bash
   mise exec -- cargo fmt --all
   mise run verify <crate> <suite> <filter>
   ```
2. Check L2 invariance and corpus accuracy:
   ```bash
   mise run snapshot:report   # Expect 0 unexpected L2 output changes
   mise run accuracy          # Confirm no regressions on the current build corpus
   ```
   Investigate any unexpected L2 diff immediately before proceeding.
3. Re-run triage on the target batch to confirm the cluster dropped with zero
   regressions:
   ```bash
   mise run triage --jobs 4 --json .cache/<batch>/triage-after.json .cache/<batch>/builds
   ```
4. Before pushing, run `mise run check:pr` (automatically invoked when
   `mise run hooks:install` is enabled; covers formatting, affected Clippy/tests,
   and Web/workflow checks without redundant manual chaining).

### 6. Commit, Push, and Report

- Confirm `git status --short` and `git diff --stat` include only intended code,
  rules, or tests (never `.cache/` or `web/src/fixtures/*.json`).
- Commit (`fix(...): ...`), push within authorized scope, and verify automatic
  `PR gate` and `PR integration / Full gate` pass (`gh pr checks <pr>`).
- Report exact before/after numbers, list fixed PoBR bugs with game-data
  evidence, and separate confirmed PoB2 bugs or intentional mechanics.
