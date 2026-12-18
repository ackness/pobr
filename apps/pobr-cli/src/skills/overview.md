# pobr: Path of Building 2 calculator CLI

`pobr` calculates, inspects, and manages Path of Exile 2 builds from the
command line using PoBR's Rust engine and verified game data.

## Mental model

- **Stateful build files vs. stateless commands.** Work on builds in
  `.pobr.json` (`SavedSession` v1, lossless round-trip with `pobr.win`) or
  `BuildWorkspace` JSON files via `pobr build`. Pass `-b <path>` or set
  `POBR_BUILD=<path>`. Stateless commands (`calculate-build`, `calculate`,
  `parse-mod`, `explain-mod`, `parse-item`, `decode-code`, `encode-code`) take
  direct inputs and never mutate files.
- **CSV-first & concise output by default (`--format auto`).**
  - Tabular/list commands (`data locales`, `build workspace list`) emit clean
    RFC-4180 CSV (`col1,col2,...`) for low-token scanning.
  - Summary/receipt commands (`data info`, `data verify`, `build show`) emit
    concise `key: value` summaries; `data path` prints the bare path.
  - Pass `--json` (or `--compact`) whenever you want full machine-readable JSON,
    `--csv` for CSV, or `--text` for plain text. File payloads (`.pobr.json`)
    always stay exact `SavedSession` v1 JSON.
- **Structured errors & exit codes.** `data`/`build` commands (and any command
  with `--json`/`--compact`) emit `{"code":"...","message":"...","slot":...}`
  to stderr. Exit codes: `0` ok, `1` internal, `2` bad_request/usage,
  `3` decode_error, `4` data_not_found/not_initialized/tree_version,
  `5` network/upstream.
- **Stable IDs everywhere.** Engine logic uses canonical IDs: display stats
  (`TotalDPS`, `CombinedDPS`, `FullDPS`, `Life`, `TotalEHP`), granted-effect
  `skill_id` (`IceShotPlayer`), equipment slots (`weapon1`, `weapon2`,
  `helmet`, `bodyarmour`, `gloves`, `boots`, `amulet`, `ring1`, `ring2`,
  `ring3`, `belt`, `coin1`, `coin2`), utility slots (`Flask 1..2`, `Charm 1..6`),
  limbs (`arm1`..`leg2`), squire slots (`squire_weapon1`..`squire_boots`).
  `--lang <code>` translates text boundaries only.
- **Mandatory diagnostic preservation.** Never report numbers as complete
  without checking and surfacing `unsupported_modifiers`, `item_errors`,
  `missing_items`, `tree_version.unknown_node_count`, and `provenance`
  (`engine_version`, `data_version`, `data_sha256`).

## End-to-end workflow

```sh
# 1. Verify installed game data (exits 4 if missing or corrupt)
pobr data verify

# 2. Import an offline build source into a .pobr.json file
pobr build import share_code.txt -o hero.pobr.json
# Or create a blank build from scratch
pobr build new --class Ranger --ascendancy Deadeye --level 90 -o hero.pobr.json

# 3. Inspect summary and update notes (atomic write; add --dry-run to preview)
export POBR_BUILD=hero.pobr.json
pobr build show
pobr build notes --set "League starter; check mana sustain"

# 4. Export raw PoB2 share code and run full calculation + diagnostics
pobr build export --format code \
  | pobr calculate-build --enemy-tier pinnacle --breakdown TotalDPS,Life --usage --json

# 5. Dissect a candidate mod and its marginal impact on a build code
pobr build export --format code -o hero.code.txt
pobr explain-mod "+50 to maximum Life" --build-file hero.code.txt --json

# 6. Inspect a raw item block or single mod line
pobr parse-item --file ring.txt
pobr parse-mod "25% increased Fire Damage while on Full Life"
```

## Global options

```text
--data-dir <PATH>               Explicit data root or version dir (source: flag)
--data-pack <PATH>              Single-file pobr-data.json.gz (source: pack)
--lang <LOCALE>                 Input/display locale (e.g. zh-CN, en-US)
--format <auto|csv|json|text>   Output format (default: auto)
--csv | --json | --compact | --text   Shorthand output overrides
-b, --build <TARGET>            Build file, inline code/JSON, or '-' (env: POBR_BUILD)
--skill [TOPIC]                 Print this guide or a topic (works without data)
```

Data discovery order: `--data-pack` / `--data-dir` (`flag`) ->
`POBR_DATA_ROOT` (`env`) -> `<exe>/../share/pobr/data` (`portable`) ->
`${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data` (`xdg`; `%LOCALAPPDATA%\pobr\data`
on Windows) -> dev repo `data/` if `CURRENT` exists (`repo`).

## Command reference

- `pobr data info` — version, patch, schema, tree version, source, path, locales
- `pobr data locales` — CSV table of source language and locale chains/templates
- `pobr data path` — resolved data path (`--json` / `--csv` include provenance)
- `pobr data verify` — verify `CURRENT`, manifest digests, `GameData`, `BuildData`
- `pobr build new [--class C] [--ascendancy A] [--level N] [-o FILE] [--dry-run]`
- `pobr build import [SOURCE] [-o FILE] [--dry-run]` — PoB code, `.pobr.json`, `.build`, WeGame JSON, or `-`
- `pobr build export [--format code|pobr|build-file] [--name N] [--all-loadouts] [-o FILE] [--dry-run]`
- `pobr build show [--full]` — concise summary (`--json` for JSON, `--full` for raw `.pobr.json`)
- `pobr build notes [--set TEXT | --file PATH] [-o FILE] [--dry-run]` — get/set notes (preserves annotations)
- `pobr build workspace <list|select|add|dup|rename|rm>` — manage workspaces (`list` defaults to CSV)
- `pobr calculate-build [CODE] [--file F] [--enemy-level N] [--enemy-tier T] [--panel] [--full-dps] [--breakdown STATS] [--usage]`
- `pobr calculate [--base-life N ...] [--mod TEXT]... [--mods-file F]`
- `pobr parse-mod <TEXT>` | `pobr explain-mod <TEXT> [--build CODE | --build-file F]`
- `pobr parse-item [--text ITEM | --file F]` | `pobr decode-code <CODE>` | `pobr encode-code [--text XML | --file F]`

## PoE2 & PoBR pitfalls

- **Enemy basis defaults to Pinnacle effective DPS.** `calculate-build` uses
  `--enemy-tier pinnacle` and effective mitigation unless `--panel` is passed.
  `--enemy-level 0` (default) tracks the character's level.
- **Unrecognized mods never crash calculation.** Both `calculate` and
  `calculate-build` collect unparsed lines in `unsupported_modifiers` and skip
  unreadable gear into `missing_items`. Always inspect them (use `--usage` for
  line-by-line attribution and inactive reasons).
- **Weapon sets & passive trees.** PoE2 builds support up to 3 weapon sets and
  exclusive passives; `pobr build export --format code` preserves all inactive
  sets via `base_code` when `state.pobCode` is present.
- **No silent env fallback.** Setting `POBR_DATA_ROOT` or `--data-dir` to a
  missing path fails with exit `4` instead of silently reading another checkout.
- **Pipeable exports.** `pobr build export --format code` emits the raw share
  code by default (`auto`/`--text`); pass `--json` to wrap as `{"format":"code","code":"..."}`.

## Drill-down topics

Run `pobr --skill list` or `pobr --skill <topic>`:
- `pobr --skill data` — data discovery, `--data-pack`, verification
- `pobr --skill build` — `.pobr.json`, import/export, notes, workspaces
- `pobr --skill calc` — full/minimal calculation, breakdowns, usage, mod anatomy
- `pobr --skill schemas` — JSON contracts, CSV columns, error envelopes, exit codes
