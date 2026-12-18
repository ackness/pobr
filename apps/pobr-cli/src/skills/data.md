# pobr data: game data discovery, packs, and verification

`pobr` separates engine logic from game data snapshots. Every calculation
reports `provenance` (`engine_version`, `data_version`, `data_sha256`) so
results stay reproducible.

## Resolution priority

First matching source wins; explicit flags/env never silently fall back:

1. `--data-pack <FILE>` -> `data_source: "pack"` (single-file `pobr-data.json.gz`,
   loaded in memory via gzip + `GameData::from_memory` with full manifest and
   SHA-256 verification). Conflicts with `--data-dir`.
2. `--data-dir <PATH>` -> `data_source: "flag"` (accepts either a data root
   containing `CURRENT` or a direct version directory containing `manifest.json`).
3. `POBR_DATA_ROOT` env var -> `data_source: "env"` (same root/version rules).
4. `<current_exe_dir>/../share/pobr/data` -> `data_source: "portable"`.
5. `${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data` (Unix) or
   `%LOCALAPPDATA%\pobr\data` (Windows) -> `data_source: "xdg"`.
6. Dev checkout `CARGO_MANIFEST_DIR/../../data` -> `data_source: "repo"`
   (only if `CURRENT` exists).

`POBR_DATA_VERSION` overrides the version selected inside a data root.

## Commands

```sh
pobr data info                  # concise key: value summary (--csv / --json supported)
pobr data locales               # RFC-4180 CSV of source language + locale chains (--json / --text)
pobr data path                  # bare resolved path (--csv / --json include source/root/version)
pobr data verify                # validates CURRENT, manifest SHA-256s, GameData, BuildData
pobr --data-pack pobr-data.json.gz data verify --json
```

## Troubleshooting exit code 4

Exit code `4` covers `data_not_found`, `not_initialized`, `unknown_tree_version`,
and `tree_version_mismatch`:

- **No data installed**: pass `--data-dir <path>`, `--data-pack <pobr-data.json.gz>`,
  or set `POBR_DATA_ROOT`. In a repo checkout, run `mise run data:prepare`.
- **Integrity / contract mismatch**: `manifest.json` SHA-256 digests or
  `contract_version` disagree with this `pobr` binary; update the data snapshot.
- **Tree version mismatch**: the build targets an unsupported PoE2 tree family.
