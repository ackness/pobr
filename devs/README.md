# Development and Verification Scripts

This directory holds CI/release policy scripts, Git hooks, and pinned test reference declarations.
Run commands from the repository root via [mise.toml](../mise.toml); see [Development and CI Workflow](../docs/development-workflow.md) for usage and validation scope.

| Path | Responsibility |
| --- | --- |
| `scripts/` | CI/release policy and tests, Rust test sharding, tool setup, data ownership checks, workflow validation, LuaJIT build, and known-differences registry (routine dev commands live in `devtools/`) |
| `hooks/` | Optional local pre-push hook; see the development workflow guide for installation and skipping |
| [reference-sources.json](reference-sources.json) | Independently pinned PoB2 test reference source (the LuaJIT source pin lives in `scripts/pob2-luajit.sh`) |

Write runtime audit, performance, diagnostic, and fetch outputs under the gitignored `.cache/` directory—never create new report directories inside `devs/`.
