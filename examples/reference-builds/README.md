# Current-Season Reference Builds

[current/builds](current/builds/) contains 32 patch-1.0 builds covering 9 classes and 17 ascendancies; see [provenance and validation](current/validation.json). Each build stores a sanitized `code.txt` (account and character names stripped) and `meta.json`. Never fake a new season by editing only the tree version on old samples—review corpus size and class coverage together on each season refresh or follow-up capture.

To check a build's league/tree version, inspect each `Spec`'s `treeVersion` in the XML. These builds use the `1_0` passive tree; exporters still write `Build.targetVersion="0_1"`, so never use `targetVersion` to determine tree version.

## Interpreting Discrepancies

- `mise run accuracy` compares PoBR against the `PlayerStat` and `MinionStat` values embedded in each build code (0.05 absolute tolerance when `|ref| < 1`, 5% relative tolerance otherwise; primary offense uses player or selected minion `TotalDPS`).
- `mise run triage` recalculates every build with pinned PoB2 to compare exported stats, PoB2, and PoBR. `mise run compare <build-fragment> <stat>` expands per-source contributions. Verify main skill, mode, and config toggles first, then check the corresponding game tables, affixes, units, and rounding.
- `mise run snapshot:report` diffs PoBR's native output snapshot. Update the baseline only when every change is explained by evidence and reviewed; no single calculator's output proves accuracy on its own.

## Updating the Corpus

Fetch external candidates into a staging directory with `mise run builds:fetch .cache/reference-candidate`, verify current league, tree version, and code hashes, and then replace this directory. The default corpus is for regression and diagnostics—it does not estimate accuracy on unseen builds. Evaluate extra local builds with `mise run accuracy <local-builds-dir>`. Never commit raw account names, private shares, or local logs.

The [2026-12-15 poe.ninja sample set](ninja-20261215/README.md) can be rebuilt locally from its raw ZIP for standalone `accuracy` and `triage` runs.
