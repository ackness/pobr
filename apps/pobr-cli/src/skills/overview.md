# pobr: Path of Building 2 CLI

`pobr` calculates, inspects, edits, optimizes, and debugs Path of Exile 2 builds
from the command line using PoBR's Rust engine and verified game data.

## Mental model

- **Stateful `.pobr.json` files (Web-compatible).** Store builds in `.pobr.json`
  (`SavedSession` v1, lossless round-trip with `pobr.win`) or `BuildWorkspace`
  files. Pass `-b <path>` or set `POBR_BUILD=<path>`. Every mutating command
  writes atomically (temp file + rename) and supports `-o <path>` and `--dry-run`.
- **CSV-first & concise output by default (`--format auto`).**
  - Tabular, list, catalog, search, ranking, and debug-list commands default to
    clean RFC-4180 CSV (`col1,col2,...`) for human and AI low-token scanning.
  - Single-build and calc summaries default to concise `key: value` lines.
  - Pass `--json` (or `--compact`) whenever full structured JSON is needed;
    `--csv` forces CSV; `--text` forces plain text.
- **100% offline core + explicit debug network.** All core commands run strictly
  offline. Only `pobr debug wegame` makes HTTPS calls (strictly privacy-stripped,
  zero cookies/redirects, immediate stop on HTTP 403/429). Global `--offline`
  hard-blocks every network call with exit code `5`.
- **Structured errors & deterministic exit codes.** All structured commands (and
  any command with `--json`/`--compact`) emit `{"code":"...","message":"..."}`
  to stderr. Exit codes: `0` ok, `1` internal, `2` bad_request/usage,
  `3` decode_error, `4` data/tree error, `5` network/upstream/`--offline`.
- **Stable IDs & diagnostics.** Engine logic uses canonical IDs (`TotalDPS`,
  `Life`, `TotalEHP`, `weapon1`, `bodyarmour`, `IceShotPlayer`); `--lang <code>`
  translates text boundaries only. Always inspect and surface
  `unsupported_modifiers`, `item_errors`, `import_warnings`, and `provenance`.

## End-to-end workflow

```sh
# 1. Verify game data (exits 4 if missing or corrupt)
pobr data verify

# 2. Import an offline build (or create a blank one) into .pobr.json
pobr build import share_code.txt -o hero.pobr.json
pobr build new --class Ranger --ascendancy Deadeye --level 90 -o starter.pobr.json

# 3. Calculate, inspect breakdown, skill table, and line usage
pobr calc run -b hero.pobr.json
pobr calc breakdown -b hero.pobr.json --stat TotalDPS
pobr calc skills -b hero.pobr.json
pobr calc usage -b hero.pobr.json --only-issues

# 4. Edit gear, skills, tree, and config atomically (--dry-run previews)
pobr item list -b hero.pobr.json
pobr item equip ring1 ring.txt -b hero.pobr.json --dry-run
pobr skill list -b hero.pobr.json
pobr tree search "Lightning" --limit 10
pobr config set -b hero.pobr.json usePowerCharges true

# 5. Rank passive nodes and compare candidate variants
pobr tree power -b hero.pobr.json --metric dps --limit 10
pobr optimize variants -b hero.pobr.json --mod "+50 to maximum Life" --mod "20% increased Attack Speed"

# 6. Debug a public WeGame PoE2 ladder build (strictly PII-stripped)
pobr debug wegame leagues --server current --mode normal
pobr debug wegame build list --limit 10
pobr debug wegame build fetch AbCdEfGh12345678 -o wg.pobr.json --calc
```

## Global options

```text
--data-dir <PATH>               Explicit data root or version dir (source: flag)
--data-pack <PATH>              Single-file pobr-data.json.gz (source: pack)
--lang <LOCALE>                 Input/display locale (e.g. zh-CN, en-US)
--format <auto|csv|json|text>   Output format (default: auto)
--csv | --json | --compact | --text   Shorthand output overrides
--offline                       Hard-block all network calls (exit 5)
-b, --build <TARGET>            Build file, share code, or '-' (env: POBR_BUILD)
--skill [TOPIC]                 Print this guide or a topic (works without data)
```

Data discovery: `--data-pack` / `--data-dir` -> `POBR_DATA_ROOT` ->
`<exe>/../share/pobr/data` -> `${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data`
-> dev repo `data/` (if `CURRENT` exists).

## Command groups

- `pobr data <info|locales|path|verify>` — data location, locales (CSV), integrity
- `pobr build <new|import|export|show|notes|patch|set-character|loadout|workspace>`
- `pobr calc <run|breakdown|descriptors|attribution|usage|skills|minimal>`
- `pobr tree <show|search|preview|allocate|deallocate|set-attr|connectivity|jewel|power>`
- `pobr item <list|get|equip|unequip|flask|parse|classify|normalize|augment-info|runes|reforge-runes|unique|import-trade>`
- `pobr skill <list|add-group|remove-group|toggle-group|set-main|gem|compatible>`
- `pobr config <list|get|set|unset|custom-mod|party>`
- `pobr optimize variants` — rank what-if variants (CSV)
- `pobr catalog <gems|uniques|runes|bases|crafting|minions|display-stats|classes|enemies|gem-descriptions|trade>`
- `pobr mod <parse|explain>` | `pobr i18n <translate|parse|name>`
- `pobr debug wegame <leagues|build list|build fetch>` — public WeGame debug flow
- Legacy stateless commands preserved: `calculate-build`, `calculate`,
  `parse-mod`, `explain-mod`, `parse-item`, `decode-code`, `encode-code`.

## PoE2 & PoBR pitfalls

- **Enemy basis defaults to Pinnacle effective DPS.** Pass `--panel` for raw
  panel numbers or `--enemy-tier none|boss|pinnacle|uber`.
- **Unrecognized mods never crash calculation.** Always check `pobr calc usage`
  and `unsupported_modifiers` / `item_errors` before trusting totals.
- **Connected passive edits.** `pobr tree allocate` / `deallocate` validate
  graph connectivity via the engine planner unless `--force` is passed.
- **WeGame debug privacy.** `pobr debug wegame` never outputs `account_name`,
  `role_id`, or `role_name`, and stops immediately on HTTP 403/429 without retry.

## Drill-down topics

Run `pobr --skill list` or `pobr --skill <topic>`:
- `data` — data discovery, `--data-pack`, verification
- `build` — `.pobr.json`, import/export, notes, loadouts, workspaces
- `calc` — run, breakdown, descriptors, attribution, usage, skills, minimal
- `edit` — `build patch`, `set-character`, `config`, `optimize`, `mod`, `i18n`
- `items` — gear, flasks, parse/classify/normalize, runes, uniques, trade JSON
- `tree` — search, preview, allocate/deallocate, jewels, connectivity, power
- `skills` — socket groups, gem add/edit/remove, support compatibility
- `catalog` — all 11 read-only CSV catalogs with `--search` and `--limit`
- `debug` — `pobr debug wegame` leagues, ladder listing, share fetch & `--offline`
- `schemas` — CSV headers, JSON contracts, error envelopes, exit codes
