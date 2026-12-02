# PoBR Evergreen Rules (`rules/`)

This directory holds version-agnostic rules, engine presets, and domain policies owned by `ackness/pobr` and consumed by `tools/pobr-pack` when compiling raw client `facts` into a runtime snapshot.

## Layout

- `common/`: Shared overlay rules (`special_mods.json`, `local_mods.json`, `buff_definitions.json`, etc.) applied across all patches.
- `engine/`: PoBR-owned engine presets, parser grammar, config option definitions, and static codec tables (`base/` and `overlay/`).
- `policies/`: Evergreen domain projection policies (one file per domain).

## Invariants

1. **No patch stamps, manifest hash pins, or local machine paths**: Files under `rules/policies/` must never embed `target.game_patch`, `facts_manifest_sha256`, or per-patch input `sha256`/`bytes` locks, and no file under `rules/` may embed local machine paths (`/Users/...`, `/home/...`, `C:\...`).
2. **No bulk game data snapshots**: Historical compatibility baselines (`passive_trees/0_1..0_4`, legacy `0.5.5.4.2` codec seeds, `trade_catalog`, `mod_scalability`, `special_vendor`, `trigger_configs`, `uniques`) stay outside Git in the immutable `--compat-seed` archive, never committed here.
