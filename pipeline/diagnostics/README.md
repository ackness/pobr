# Data diagnostics

Run these from the repository root under `mise exec --`. They compare explicit
inputs and write reports; none selects `data/CURRENT` or publishes a dataset.

| Tool | Purpose |
| --- | --- |
| `diff_data.py` | Compatibility entry for the semantic diff implementation in `devtools/diff_data.py`, also used by `mise run data:diff` |
| `modifier-audit.sh` | Audit the prepared modifier rules (`pobr-parity mod-audit --check`/`--audit`) and compare them with the pinned PoB2 parser unless `--offline`. Writes `.cache/modifier-audit/<version>/` and the prepared `generated/modifier-audit.json`; never extracts or rewrites rules. See [modifier audit](../README.md#词条审计) |

For Python argument help, use `python3 -m pipeline.diagnostics.diff_data --help`; the `data:diff` wrapper accepts the same flag without prepared data.
Keep reports under `.cache/`; an inventory or comparison does not establish game
semantics, upstream freshness or successful runtime consumption.
