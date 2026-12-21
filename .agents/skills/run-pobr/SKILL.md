---
name: run-pobr
description: Choose and run PoBR development commands through mise—setup, data/art preparation, targeted Rust/Web/E2E checks, PR pre-push validation, and calculation diagnostics. Use whenever building, testing, linting, or diagnosing PoBR locally.
---

# Run PoBR Commands

Run all commands from the repository root via `mise run <task> [args]` (or
`mise exec -- <command>`); run `mise tasks` for the live list. Keep command
definitions in `mise.toml` and `devtools/` rather than duplicating versions or
CI policy here.

## Reference Guides (Read Only What Applies)

- [AGENTS.md](../../../AGENTS.md): hard rules and common environment pitfalls.
- [Maintainer guide](../../../docs/maintainer-guide.md): architecture and [validation tiers](../../../docs/maintainer-guide.md#validation-tiers).
- [Change recipes](../../../docs/recipes.md): exact files and focused check for common edits.
- [Development workflow](../../../docs/development-workflow.md): setup, [storage decisions](../../../docs/development-workflow.md#storage-decisions), CI, and browser tiers.
- [Diagnostics](../../../docs/diagnostics.md): triage, line usage, and build comparison.
- [Cross-repo guide](../../../docs/cross-repo-guide.md) & [RELEASING.md](../../../RELEASING.md): multi-repo local testing, data adoption, and releases.
- [Workflow skill](../workflow/SKILL.md): repo ownership and PR handoff rules.

## Everyday Command Menu

Choose only the commands that resolve the current uncertainty:

```bash
# Setup & local inputs
mise trust && mise run setup                         # Tools + frozen Web dependencies (no build)
mise run data:prepare                                # Compile & install pinned owner data (data/<ver>/)
mise run art:prepare                                 # Download & verify pinned RePoE visual art archive
mise run data:check                                  # Offline: tracked-data ownership & clean worktree

# Targeted Rust & contract checks (use `mise run targets` before compiling)
mise run targets                                     # List crates & test suites without compiling
mise run verify build skills <filter>                # Focused test suite + fmt + Clippy
mise run test rules parser mod_parser::              # One integration suite + filter
mise run schema:check                                # Check WASM TypeScript contract drift
mise run check:workflows                             # Shell/Actions/Python/doc-link checks (no Rust build)
mise run check:pr --quick                            # Fast edit loop: fmt, cargo check, web changed checks
mise run check:pr                                    # Full offline pre-push check for changed areas

# Web & local browser tests
mise run web test <file>                             # Targeted Vitest unit test
mise run web:preview                                 # Build and serve locally on loopback (--tunnel optional)
mise run e2e [browser|smoke|affected|default|release]

# Diagnostics & patch status
mise run patch:status                                # Read-only cross-repo patch handoff status
mise run triage                                      # Batch compare corpus vs. reference & pinned PoB2
mise run diagnose <build>                            # One build's dropped inputs & reference diffs
mise run compare <build> [Stat ...]                  # Stat-by-stat diff against pinned PoB2
mise run gaps                                        # Ranked game-text gaps across reference corpus
mise run gap "<modifier text>"                       # Full stats, sources, ledger & nearby rules for one line
mise run lookup <id-or-name>                         # Inspect game data records directly
mise run audit:display <corpus>                      # Check Web display errors/raw IDs without a browser
mise run cache                                       # Read-only cache sizes and file counts
```

## Execution Rules

- **No redundant builds**: running a test already compiles its target; do not
  prepend `cargo build` before `cargo test`.
- **One Cargo command at a time per worktree**: never share a writable
  `CARGO_TARGET_DIR` across worktrees.
- **Rust-only fork environments**: if `web/node_modules` is not installed, run
  `mise run data:prepare` plus targeted `cargo fmt --all --check`,
  `mise run verify ...`, and `mise run schema:check`, leaving Web suites for
  PR CI.
- **Honest reporting**: report exact commands run and anything skipped; never
  treat `cargo check`, a cached binary, or requesting CI as passing runtime
  tests.
