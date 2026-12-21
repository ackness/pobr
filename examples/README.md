# Current-Version Build Samples

[Current reference builds](reference-builds/README.md) are shared across import, calculation, display, performance, and browser tests. Only this corpus enters default regression measurements. On a new league/season, replace the entire set together while verifying passive tree versions, provenance, test assertions, and snapshots. Keep personal shares, raw captures, and diagnostic reports in gitignored `.cache/`.

[output-snapshot.json](output-snapshot.json) records PoBR's native calculation outputs for this corpus so regressions surface immediately. When investigating differences, cross-check the embedded exported values inside each build code, pinned PoB2 recalculations, and game data; see [Development and CI Workflow](../docs/development-workflow.md).
