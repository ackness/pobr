---
name: release-pobr
disable-model-invocation: true
description: >-
  Maintainer-only PoBR application release runbook (`v0.x.y`): preflight live
  state and UI health, draft CHANGELOG.md from commit/PR history, overlap local
  `e2e release` with cloud PR Full CI, tag and verify GitHub Release, Cloudflare
  Pages deployment, and strict display audit. Invoke manually when cutting a
  PoBR release or troubleshooting deployment.
---

# Release PoBR (`v0.x.y`)

Repeatable maintainer runbook for shipping a PoBR application release. Canonical
policy lives in [RELEASING.md](../../../RELEASING.md#4-application-release-and-deployment)
and [docs/development-workflow.md](../../../docs/development-workflow.md#release-and-deployment).
Load [references/pitfalls.md](references/pitfalls.md) whenever troubleshooting
E2E, CI, fetch, or platform failures.

## Hard Guardrails

- **Live truth only:** Read current versions directly from `Cargo.toml`
  (`[workspace.package].version`), `git tag --sort=-v:refname | head -n 5`,
  `data/CURRENT`, `pipeline/data.lock.json`, and `web/art.lock.json`. Never
  infer versions from prose.
- **Release PR purity:** A release PR touches ONLY `Cargo.toml`, `Cargo.lock`,
  and `CHANGELOG.md`. Land any bug or test fix in a separate PR against
  `origin/master` first, then reset `release/v0.x.y` onto updated `origin/master`
  and cite the fix PR in `CHANGELOG.md`.
- **Immutable tags & merge commits:** Merge release PRs with `--merge` and
  `--match-head-commit`; never move or delete a pushed `v*` tag.

## Fast-Release Runbook (Target: 30 min)

Budget: 3 min prep, 15 min parallel PR Full CI + local `e2e release`, 12 min
merge/tag/publish/site verification. The tag workflow always builds its own
artifacts; never publish PR artifacts.

### 1. Single-Shot Preflight

```bash
git fetch origin
git tag --sort=-v:refname | head -n 5
cat data/CURRENT
cat web/art.lock.json
git status --porcelain --untracked-files=normal
gh run list --branch master --limit 5
pnpm --dir web exec playwright install --dry-run chromium
```

Done when:
- Next SemVer (`v0.x.y`), active `pipeline/data.lock.json` / `web/art.lock.json`,
  and green `master` CI are confirmed.
- Tree is clean (temporarily move unrelated untracked dirs under `web/public/`
  to `.cache/` and restore in Step 7).
- Locked Chromium exists on disk (otherwise run `mise run setup:e2e`), and art
  cache is ready (`mise run art:prepare` if Web/art changed).
- If Web/CSS/E2E changed since `v<prev>`, run `mise run e2e smoke` (~35 s)
  before bumping `Cargo.toml` to catch UI regressions without triggering two
  WASM rebuilds.

### 2. Inspect Complete Change Scope Since `v<prev>`

Inspect BOTH merge commits (PR numbers) AND individual commits / API diffs:

```bash
git log --first-parent --format='=== %h %s ===%n%b' v<prev>..origin/master
git log --no-merges --oneline v<prev>..origin/master
git diff --stat v<prev>..origin/master -- apps/ crates/pobr-data/ pipeline/data.lock.json web/art.lock.json
```

Check for breaking changes (WASM exports, `SCHEMA_VERSION`, `CONTRACT_VERSION`,
CLI flags/subcommands, or saved-build compatibility).

### 3. Bump Version, Draft `CHANGELOG.md`, Validate & Commit

```bash
git switch -c release/v0.x.y origin/master
# Edit Cargo.toml ([workspace.package].version) and CHANGELOG.md:
# - English, single line per paragraph/bullet (no manual line wraps)
# - Order: Breaking changes (required; "- None." if none), Added, Changed, Fixed, Data, For developers, Internal
# - Cite every PR in v<prev>..origin/master at least once; add bottom compare link
mise exec -- cargo metadata --offline --format-version 1 > /dev/null || mise exec -- cargo metadata --format-version 1 > /dev/null
mise exec -- bash devs/scripts/release-check.sh origin/master   # must print release=true
mise exec -- python3 devs/scripts/release-policy.py notes v0.x.y .cache/release-notes.md
git diff --stat   # MUST list ONLY Cargo.toml, Cargo.lock, CHANGELOG.md
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "chore: release v0.x.y"
```

### 4. Overlap Cloud CI with Local `e2e release`

```bash
mise run check:pr   # omit if pre-push hook already runs it
git push -u origin HEAD
gh pr create --draft --title "chore: release v0.x.y" --body-file .cache/release-notes.md
mise run e2e release --workers 6   # adjust workers for host cores
```

Done when BOTH local `mise run e2e release` AND cloud `Contribution checks`
(`PR gate` + `PR integration / Full gate`) pass on the exact same head SHA.
If `e2e release` fails, see [references/pitfalls.md](references/pitfalls.md).

### 5. Verify Gates, Merge, and Push Annotated Tag

```bash
gh pr ready <PR#>
gh pr checks <PR#>
mise run ci-status --branch release/v0.x.y
gh pr merge <PR#> --merge --match-head-commit <head-sha> --delete-branch
git fetch origin
git log -1 --format='%H %s' origin/master   # must be the release merge commit
git tag -a v0.x.y -m "Release v0.x.y" <merge-sha>
git push origin v0.x.y
```

### 6. Verify `Release` Workflow, Assets, Deployment & Strict Display Audit

- Watch `release.yml` (`gh run list --workflow release.yml --limit 5`,
  `gh run watch <run-id> --exit-status`).
- Confirm via `gh run view <run-id> --json jobs` that all 4 jobs passed AND
  `deploy stable v0 to Cloudflare Pages` ran `cloudflare/wrangler-action` (not
  skipped).
- Confirm `gh release view v0.x.y --json tagName,url,assets` includes
  `pobr-wasm-*-web.tar.gz`, CLI tarballs, data tarball, `SHA256SUMS`,
  `wasm-size.json`, `wasm-size.md`, and that `git show v0.x.y:pipeline/data.lock.json`
  and `git show v0.x.y:web/art.lock.json` pin the expected packages.
- Run strict display audit (must exit 0 with empty `Errors`/`Raw ids` and 0
  raw-ID gem names across `en-US`, `zh-CN`, `zh-TW`):
  ```bash
  mise run builds:fetch .cache/ninja-$(date +%F)
  mise run audit:display --release v0.x.y --strict .cache/ninja-$(date +%F)
  ```

### 7. Cleanup

Switch to `master`, `git merge --ff-only origin/master`, remove temporary
branches, and restore any untracked files moved to `.cache/` in Step 1.
