# PoBR Evergreen Rules (`rules/`)

This directory holds version-agnostic rules, engine presets, and domain policies owned by `ackness/pobr` and consumed by `tools/pobr-pack` when compiling raw client `facts` into a runtime snapshot.

## Layout

- `common/`: Four shared overlay tables applied across all patches: `special_mods.json` and `local_mods.json` (kept byte-identical with `data/overlay-common/`, enforced by `data:check` and `data:prepare`), plus `buff_definitions.json` and `high_precision_mods.json` (installed into `data/overlay-common/` by `data:prepare`).
- `engine/`: Five PoBR-owned engine presets and parser/rule tables: `base/enemy_presets.json`, `overlay/config_options.json`, `overlay/curse_priority.json`, `overlay/mod_parser_rules.json`, and `overlay/skill_stat_map.json`.
- `policies/`: Evergreen domain projection policies (20 files, one per domain).

## Invariants

1. **No patch stamps, manifest hash pins, or local machine paths**: Files under `rules/policies/` must never embed `game_patch`, `facts_manifest_sha256`, `source_audit`, or per-patch input `sha256`/`bytes` locks; `rules/policies/passive-tree.json` must retain a valid 64-hex `qualification.context_sha256` (verified by `pobr-pack verify-rules`); and no file under `rules/` may embed local machine paths (`/Users/...`, `/home/...`, `C:\...`).
2. **No bulk game data snapshots**: The remaining three compatibility seed files (`generated/special_vendor.json` and `overlay/trade_catalog.json` copied verbatim via `COMPAT_SEED_FROZEN`, plus `overlay/uniques.json` as the 435-item compatibility baseline merged with projected diamonds and curated 1.0/Abyssal uniques) stay outside Git in the immutable `--compat-seed` archive, never committed here.
