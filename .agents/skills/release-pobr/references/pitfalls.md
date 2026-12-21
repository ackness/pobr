# Release Pitfalls & Recovery

Reference companion to [release-pobr](../SKILL.md).

1. **Outdated version examples in docs:** Always read `Cargo.toml`, `git tag`,
   `data/CURRENT`, `pipeline/data.lock.json`, and `web/art.lock.json` directly.
2. **Untracked files block the E2E receipt and leak into `web/dist/`:**
   `e2e.py` requires `git status --porcelain --untracked-files=normal == ""`
   before and after the run. Move unrelated untracked directories (especially
   under `web/public/`) to `.cache/` before Step 4 and restore them in Step 7.
3. **Locked Playwright Chromium missing (`STOP ... setup:e2e`):** Run
   `mise run setup:e2e` during preflight before starting `e2e release`.
4. **Missing follow-up commits in `CHANGELOG.md`:** PR descriptions go stale
   when follow-up commits are pushed; always review `git log --no-merges` and
   `git diff --stat`.
5. **E2E failure during release:** Never commit fixes directly to
   `release/v0.x.y`. Keep or park the draft PR, inspect
   `.cache/e2e/runs/<suite>/report.json`, land the fix in a separate PR against
   `origin/master`, then reset `git fetch origin && git switch -C release/v0.x.y origin/master`,
   re-apply the bump + `CHANGELOG.md` (citing the fix PR), push, check the new
   automatic CI run, and re-run `mise run e2e release`.
6. **Extra WASM rebuilds when flipping branches:** Changing `[workspace.package].version`
   invalidates WASM build inputs; run quick UI checks before bumping
   `Cargo.toml` or develop a fix PR in a separate worktree.
7. **macOS Playwright keyboard shortcuts:** Browser-native paste/select must use
   `ControlOrMeta+...`, never hardcoded `Control+...`.
8. **Missing Full CI gate on release PR:** `Cargo.toml`/`Cargo.lock` edits
   automatically select `PR integration / Full gate` on the current head. Never
   dispatch a duplicate manual CI run.
9. **Transient GitHub API HTTP 502 during `gh run watch`:** Simply re-run
   `gh run watch <run-id> --exit-status`; do not treat a watch drop as CI
   failure.
10. **`builds:fetch` fails upstream (`missing or ambiguous latest-season snapshot` or HTTP 429):**
    Fall back to the freshest cached `.cache/ninja-*` directory with
    `builds/*/code.txt` (or `examples/reference-builds/current`) for
    `mise run audit:display --release v0.x.y --strict`, and record the fallback
    in the release report.
11. **macOS sandbox `xcode-select` error on `/usr/bin/git`:** On macOS agent
    hosts where `/var/db/xcode_select_link` is sandbox-restricted, run `git`,
    `gh`, and Playwright outside the sandbox.
12. **`origin/master` advanced before merging the release PR:** If the merge
    tree differs from the tested PR head, run
    `git switch --detach <merge-sha>` and re-run `mise run e2e release` before
    tagging `v0.x.y`.
