# Data Adoption, Releases, and Rollback

End-to-end maintainer runbook across all three repositories: adopting a new game
patch, updating a single upstream package (locale, facts, or visual art),
cutting an application release, and rolling back. Underlying design rules live
in [Data Architecture §5](docs/data-architecture.md#5-updates-adoption-and-release),
CI/release mechanics in [Development Workflow](docs/development-workflow.md#release-and-deployment),
current status in [Data Status](docs/data-status.md), and external-contributor
local three-repo testing in [Cross-Repository Contributor Guide](docs/cross-repo-guide.md).

Start any rollout with `mise run patch:status [<patch>]` to gather read-only
cross-repo and live-site metadata evidence
([patch handoff status](docs/development-workflow.md#patch-handoff-status-read-only));
it summarizes readiness but does not replace the verification steps below.

Data/art adoption and application release are **separate PRs**:

| Action | Files changed in PR | After merge |
| --- | --- | --- |
| Data adoption (§1–§3) | Review PR updates `pipeline/data.lock.v3.json`; adoption PR updates `pipeline/data.lock.json`, plus `data/CURRENT` on new patches and any changed `web/src/lib/configGameRelevance.json` / `examples/output-snapshot.json` | `master` verifies merge evidence; does **not** deploy |
| Visual art update (§3) | Updates `web/art.lock.json` to a published `ackness/repoe` `art/<patch>-<n>` Release | Verified in PR CI; ships with the next `v0.x.y` release |
| Application release (§4) | Touches **only** `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md` | Pushing annotated tag `v0.x.y` runs full validation, publishes Release assets, and deploys `pobr.win` |

A release ships whatever code, data lock, and art lock `master` currently holds;
never bump `[workspace.package].version` inside a data or art PR.

## 1. New Game Patch: Owner Releases First

Complete upstream owner Releases and the automated review-lock PR in order:

1. **RePoE publishes `facts/<patch>-<n>` (and `art/<patch>-<n>` if visual assets changed).**
   Run `publish-facts.yml` in [ackness/repoe](https://github.com/ackness/repoe)
   (`dry_run=true` first, then formal) to publish immutable `facts/<patch>-<n>`
   (`repoe-facts-<patch>.zip` + `SHA256SUMS`), which automatically dispatches
   `repoe-facts-published`. When new sprites/UI textures are needed, also run
   `mise run art:extract` in `repoe` and publish `art/<patch>-<n>`
   (`repoe-art-<patch>.zip` + `SHA256SUMS`).
2. **Translation repo publishes `locale/<patch>-<m>`.**
   `publish-locale.yml` in
   [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats)
   builds and publishes immutable `locale/<patch>-<m>` (`pobr-locale-<patch>.zip`,
   `receipt.json`, `SHA256SUMS`) using its pinned compiler and
   `config/locale-base.json`, then dispatches `pobr-locale-published`.
3. **PoBR opens the review-lock PR automatically.**
   `patch-sync-pr.yml` verifies both published Releases and opens a single-file
   PR updating `pipeline/data.lock.v3.json`. `pr.yml`'s `candidate` job runs a
   real isolated rebuild, strict display audit, zero-diff L2 check, and Chromium
   smoke test. Review and merge that PR before proceeding to §2.

(Legacy `pobr-data-lock/v2` locks, `game/<patch>-<n>`, and `mise run data:bump`
are retained solely for historical replay/rollback.)

## 2. New Game Patch: PoBR Lock Adoption

Once `pipeline/data.lock.v3.json` is merged on `origin/master`, branch from
`origin/master`, run a strict isolated replay, and promote it with
`mise run data:adopt`:

```sh
git fetch origin
git switch -c chore/data-adopt-<patch>-<n> origin/master
mise exec -- cargo build --locked --release -p pobr-pack
mise exec -- node web/scripts/build-wasm.mjs
mise exec -- python3 -B -m devtools patch:sync --lock pipeline/data.lock.v3.json \
  --fetch --strict --verify-display --verify-l2 --out .cache/adopt-<patch>-<n>
mise run data:adopt .cache/adopt-<patch>-<n>
mise run data:prepare
```

`facts` and `locale` sequence numbers increment independently (`<n>` and `<m>`
need not match).

- `patch:sync --lock pipeline/data.lock.v3.json --fetch --strict --verify-display --verify-l2`
  compiles the snapshot, compact Web pack, and `configGameRelevance.json` inside
  `.cache/`, writing `build-receipt.json` (including strict display audit and L2
  results).
- `mise run data:adopt <replay-dir>` verifies the replay lock matches tracked
  `pipeline/data.lock.v3.json`, rejects patch or owner-sequence downgrades,
  requires passing `display_audit` and zero L2 numeric diffs, verifies
  `snapshot_manifest`, `runtime_identity`, and `release_id`, preserves
  `test_fixtures`, and atomically writes input-only v3 `pipeline/data.lock.json`,
  `data/CURRENT`, and `web/src/lib/configGameRelevance.json`. Non-zero L2 diffs
  halt automatic promotion until every row is attributed.
- `data:adopt` never commits, pushes, or opens a PR.

Run `mise run data:migrate` to collect offline migration reports and drafts
([data migration reports](docs/development-workflow.md#data-migration-reports));
candidates are never written to tracked files automatically.

Migrate consumers bound to the game package in the same adoption PR:

| File | When to update | How |
| --- | --- | --- |
| `web/src/lib/configGameRelevance.json` | New game package changes excluded controls | Synced automatically by `data:adopt` (re-check via `mise exec -- python3 -m devtools config-relevance`) |
| `examples/output-snapshot.json` | Any build calculation value changed | No change needed when L2 diff is 0 (`output_snapshot_matches` allows `runtime_identity` changes); otherwise attribute every changed row per [parity L2/L3 rules](docs/maintainer-guide.md#parity-system-regression-baselines) and run `mise run snapshot:record` |
| `devs/reference-sources.json` | Updating the pinned PoB2 oracle | Verify commit and tree version; leave unknown game data patch blank |

Before committing a new patch adoption, run the four-step acceptance suite
([new patch acceptance](docs/development-workflow.md#new-patch-acceptance)):

```sh
mise run data:accept
```

All four steps must PASS (does not replace L2 attribution or PR Full CI). Then
commit, push, open the PR, and verify automatic `PR gate` + `PR integration / Full gate`
(which includes [data-bump-smoke.spec.ts](web/e2e/data-bump-smoke.spec.ts)):

```sh
git add pipeline/data.lock.json data/CURRENT <migrated consumer files>
git commit -m "chore(data): adopt facts/<patch>-<n> and locale/<patch>-<m>"
git push -u origin HEAD
gh pr create --title "chore(data): adopt <patch>" --body-file <pr-body>
mise run ci-status --branch chore/data-adopt-<patch>-<n>
```

Confirm both input Release tags/SHA-256s match the review lock and that
`snapshot_manifest`, `runtime_identity`, and `release_id` match between the
replay receipt and Full CI summary. Merge with a merge commit once `PR gate` and
`PR integration / Full gate` are green on the current head, then ship via §4.

## 3. Updating a Single Owner on the Same Patch

When `target` does not change, `data/CURRENT` stays unchanged:

- **Locale only**: after `poe2-zh-cn-stats` publishes `locale/<patch>-<m>`, let
  the review-lock PR (or `patch:sync --patch <patch> --facts facts/<patch>-<n> --locale locale/<patch>-<m> --formal --prepare-pr`)
  update `pipeline/data.lock.v3.json`, merge it, then run §2 replay +
  `mise run data:adopt` + `data:prepare` + `data:accept`. Zero-numeric-diff
  updates need no L2 re-record.
- **Facts only**: `repoe` publishes `facts/<patch>-<n+1>`, triggering a new
  `locale/<patch>-<m+1>` (bound to the new `facts` SHA-256); merge the updated
  review lock and follow §2.
- **Visual art only (`web/art.lock.json`)**: after `repoe` publishes
  `art/<patch>-<n>`, update `web/art.lock.json` with the tag, URL, byte count,
  and SHA-256 from `SHA256SUMS`, run `mise run art:prepare` and
  `mise run web build` (plus `mise run e2e smoke` to verify sprites), and merge
  through PR CI.

## Local Replay of a Known Target

Reproduce end-to-end compilation, strict display audit, and L2 verification for
the active v3 target in an isolated `.cache/` directory without modifying
tracked locks, active `data/`, or publishing anything. Run in a clean worktree
(`mise trust` first; follow [local cache reuse](docs/development-workflow.md#local-cache-reuse)):

```sh
set -eu
REPLAY_A=".cache/replay-v3-a-$(date +%Y%m%d%H%M%S)"
REPLAY_B=".cache/replay-v3-b-$(date +%Y%m%d%H%M%S)"

# 1. Build current compiler and WASM bindings (required by strict display audit)
mise exec -- cargo build --locked --release -p pobr-pack
mise exec -- node web/scripts/build-wasm.mjs

# 2. Isolated strict replay (pass --offline to use verified download cache only)
mise exec -- python3 -B -m devtools patch:sync \
  --lock pipeline/data.lock.v3.json --fetch --strict --verify-display --verify-l2 \
  --out "$REPLAY_A"
mise run data:check

# 3. Optional determinism check via second offline replay
mise exec -- python3 -B -m devtools patch:sync \
  --lock pipeline/data.lock.v3.json --offline --strict --verify-display --verify-l2 \
  --out "$REPLAY_B"
diff -rq "$REPLAY_A/data" "$REPLAY_B/data"
diff -rq "$REPLAY_A/web-pack" "$REPLAY_B/web-pack"
diff -u "$REPLAY_A/configGameRelevance.json" "$REPLAY_B/configGameRelevance.json"
```

Inspect `$REPLAY_A/build-receipt.json` (and optionally run
`mise exec -- node web/scripts/test-candidate.mjs "$REPLAY_A" --smoke`). To test
switching an alternate lock locally with rollback, use
`mise run data:update --lock <lock> --out .cache/<review>`
([locked-update.md](pipeline/runtime/locked-update.md)).

**Historical `0.5.5.x` v2 replay**: check out all three repositories at their
immutable v2 tags/commits (`game/0.5.5.8-1`, `locale/0.5.5.8-1`, and PoBR's
historical v2 commit) in isolated worktrees; do not run legacy v2 scripts on
current `master`.

## 4. Application Release and Deployment

Target **30 minutes** end to end (budget: 3 min prep, 15 min parallel PR Full CI
+ local `e2e release`, 12 min merge/tag/publish/site checks). The step-by-step
maintainer runbook and pitfall recovery live in the manual
[release-pobr skill](.agents/skills/release-pobr/SKILL.md).

A release PR touches **only** `[workspace.package].version` in `Cargo.toml`,
updated workspace entries in `Cargo.lock`, and a new top section in
[CHANGELOG.md](CHANGELOG.md). Read live baseline state directly from
`Cargo.toml`, `git tag --sort=-v:refname | head -n 5`, `data/CURRENT`,
`pipeline/data.lock.json`, and `web/art.lock.json`.

```sh
git fetch origin
git status --porcelain --untracked-files=normal              # must be empty
pnpm --dir web exec playwright install --dry-run chromium    # run `mise run setup:e2e` if missing
git switch -c release/v0.x.y origin/master
git log --first-parent --format='%s%n    %b' v<prev>..origin/master
git log --no-merges --oneline v<prev>..origin/master
git diff --stat v<prev>..origin/master -- apps/ crates/pobr-data/ pipeline/data.lock.json web/art.lock.json
# Edit Cargo.toml ([workspace.package].version) and CHANGELOG.md
mise exec -- cargo metadata --offline --format-version 1 > /dev/null || mise exec -- cargo metadata --format-version 1 > /dev/null
mise exec -- bash devs/scripts/release-check.sh origin/master   # must print release=true
python3 devs/scripts/release-policy.py notes v0.x.y .cache/release-notes.md
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "chore: release v0.x.y"
mise run check:pr   # omit if pre-push hook runs it
git push -u origin HEAD
gh pr create --draft --title "chore: release v0.x.y" --body-file .cache/release-notes.md
mise run e2e release   # Vitest Browser Mode + full local Playwright matrix (add --workers 6 on dedicated hosts)
gh pr ready <PR#>
gh pr checks <PR#>
mise run ci-status --branch release/v0.x.y
```

- Full browser suites run locally ([browser tests](docs/development-workflow.md#browser-tests)).
  When releasing a new patch, complete [§2 acceptance](#2-new-game-patch-pobr-lock-adoption)
  first and still run full `e2e release`.
- Because bumping root `Cargo.toml`/`Cargo.lock` changes `compiler_inputs_sha256`,
  the first `mise run e2e release` on the release branch rebuilds `pobr-pack`
  and refreshes ignored `generated/prepared-receipt.json` automatically.
- If `e2e release` fails, **never commit fixes to `release/v0.x.y`**: merge a
  separate fix PR into `origin/master` first, then recreate `release/v0.x.y` on
  updated `origin/master` and cite the fix PR in `CHANGELOG.md`.

**CHANGELOG format (English, reader-facing — players first, then WASM/CLI/data
developers):**
- Heading `## [0.x.y] - YYYY-MM-DD` followed by 2–3 sentences summarizing key
  changes.
- Subsections in order (omit empty ones except `### Breaking changes`, which is
  required and uses `- None.` when empty): `### Breaking changes`, `### Added`,
  `### Changed`, `### Fixed`, `### Data`, `### For developers`, `### Internal`.
- Cite every PR in range at least once (`(#587)`); omit the release PR itself.
- Keep each paragraph and bullet on a single line (no hard line wraps); add the
  compare link `[0.x.y]: https://github.com/ackness/pobr/compare/v<prev>...v0.x.y`
  at the bottom of `CHANGELOG.md`.

Merge with a merge commit once both local `e2e release` and cloud `PR gate` +
`PR integration / Full gate` pass, then push an annotated tag on the merge commit:

```sh
git fetch origin
git log -1 --format='%H %s' origin/master
git tag -a v0.x.y -m "Release v0.x.y" <merge-sha>
git push origin v0.x.y
```

If `origin/master` moved before merge so the merge tree differs, detach at
`<merge-sha>` and re-run `mise run e2e release` before tagging.

Pushing `v0.x.y` triggers [release.yml](.github/workflows/release.yml):
1. `release identity` checks tag == workspace version, `Cargo.lock`, CHANGELOG
   section, and commit reachability.
2. `release validation` runs full CI on the exact tagged commit.
3. `publish standalone WASM` creates GitHub Release `v0.x.y` with WASM SDK, CLI,
   and data tarballs, `wasm-size.{json,md}`, and `SHA256SUMS`.
4. `deploy stable v0 to Cloudflare Pages` deploys that exact run's `web-dist`
   to `pobr-web` `master` ([pobr.win](https://pobr.win) and
   [pobr-web.pages.dev](https://pobr-web.pages.dev))—only for the highest stable
   `v0.x.y` tag on `origin` (prerelease tags publish as prereleases without
   deploying).

Post-release verification:
- Confirm all 4 jobs in `release.yml` succeeded and the deploy job executed
  `cloudflare/wrangler-action`.
- Confirm Release assets exist, `git show v0.x.y:pipeline/data.lock.json` and
  `git show v0.x.y:web/art.lock.json` match expectations, and both sites display
  `v0.x.y`.
- Run strict display audit ([frontend display audit](docs/diagnostics.md#frontend-display-audit)):
  ```sh
  mise run builds:fetch .cache/ninja-<date>
  mise run audit:display --release v0.x.y --strict .cache/ninja-<date>
  ```
  Must exit 0 with empty `Errors`/`Raw ids` and 0 raw-ID gem names. (If
  `builds:fetch` hits upstream errors/429, fall back to the freshest cached
  `.cache/ninja-*` or `examples/reference-builds/current` and note it.)

Tags are immutable: never move or delete a pushed `v*` tag. Failed jobs on the
same tag may be rerun while artifacts remain (`web-dist` 3 days, `wasm-release`
14 days); code fixes ship as `v0.x.(y+1)`.

## 5. Rollback

Always roll **forward** (published tags never move, and only the highest stable
`v0.x.y` tag deploys):

1. **Data rollback**: revert the adoption merge commit on a new branch, run
   `mise run data:prepare` (which recomputes `generated/prepared-receipt.json`),
   and merge via PR + Full CI:
   ```sh
   git switch -c revert/data-adopt-<patch>-<n> origin/master
   git revert -m 1 <adopt-pr-merge-commit>
   mise run data:prepare
   ```
   The reverted lock must still satisfy current `CONTRACT_VERSION` (otherwise
   fix forward with a new owner Release). To preview an older lock locally first,
   extract it with `git show <merge-sha>^1:pipeline/data.lock.json > .cache/rollback.lock.json`
   and run `mise run data:update --lock .cache/rollback.lock.json --out .cache/rollback-review`.
2. **Code or art-lock rollback**: `git revert` the merge commit via PR.
3. **Ship**: cut the next version `v0.x.(y+1)` per §4. Do not use Cloudflare
   Pages dashboard rollbacks; production always follows the highest stable tag.
