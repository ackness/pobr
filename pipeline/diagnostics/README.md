# Data diagnostics

Run these from the repository root under `mise exec --`. They compare explicit
inputs and write reports; none selects `data/CURRENT` or publishes a dataset.

| Tool | Purpose |
| --- | --- |
| `modifier-audit.sh` | Audit the prepared modifier rules (`pobr-parity mod-audit --check`/`--audit`) and compare them with the pinned PoB2 parser unless `--offline`. Writes `.cache/modifier-audit/<version>/` and the prepared `generated/modifier-audit.json`; never extracts or rewrites rules. See [modifier audit](../README.md#modifier-audit) |

For data semantic diffs, use `python3 -m devtools data diff --help` (or `mise run data:diff -- --help`), which accepts `--help` without prepared data.
Keep reports under `.cache/`; an inventory or comparison does not establish game
semantics, upstream freshness or successful runtime consumption.
