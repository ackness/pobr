# pobr: Path of Building 2 CLI

`pobr` calculates, inspects, edits, optimizes, and debugs Path of Exile 2 builds
from the command line using PoBR's Rust engine and verified game data.

## Mental model

- **Stateful `.pobr.json` files (Web-compatible) + pinned default.** Store
  builds in `.pobr.json` (`SavedSession` v1, lossless round-trip with
  `pobr.win`), `pobr-build` exports, or `BuildWorkspace` files. Pin a default
  with `pobr build use <path>` (or `--use` on `build import`/`build new`/`debug wegame build fetch`),
  check it with `pobr build status [--calc]`, or override one-shot with a
  positional path, `-b <path>`, or `POBR_BUILD` without changing the pin. Every
  mutating command writes atomically (temp file + rename) and supports `-o <path>`
  and `--dry-run`.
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

# 2. Import an offline build (or create a blank one), pin it, and check status
pobr build import share_code.txt -o hero.pobr.json --use --calc
pobr build status --calc
pobr build new --class Ranger --ascendancy Deadeye --level 90 -o starter.pobr.json

# 3. Calculate, compare builds, inspect breakdown, skills, and line usage (uses pinned build)
pobr calc run
pobr calc compare hero.pobr.json upgraded.pobr.json --basis own
pobr calc breakdown --stat TotalDPS
pobr calc skills
pobr calc usage --only-issues

# 4. Edit gear, item lines, skills, tree, and relevant config atomically
pobr item list
pobr item fit ring.txt
pobr item edit-lines ring1 --add "+50 to maximum Life" --dry-run
pobr config list --relevant

# 5. Optimize supports, passives, gear, gems, and offline trade searches (CSV)
pobr optimize supports --objective dps --limit 10
pobr optimize passives --points 3 --objective balanced
pobr optimize priority --objective balanced
pobr trade weights --slot ring1 --objective dps
pobr trade url --slot ring1 --realm intl

# 6. Debug a public WeGame PoE2 ladder build (strictly PII-stripped)
pobr debug wegame leagues --server current --mode normal
pobr debug wegame build list --limit 10
pobr debug wegame build fetch AbCdEfGh12345678 -o wg.pobr.json --use --calc
```

## Global options

```text
--data-dir <PATH>               Explicit data root or version dir (source: flag)
--data-pack <PATH>              Single-file pobr-data.json.gz (source: pack)
--lang <LOCALE>                 Input/display locale (e.g. zh-CN, en-US)
--format <auto|csv|json|text>   Output format (default: auto; pass before or on subcommands)
--csv | --json | --compact | --text   Shorthand overrides (`--text` avoids `-t` clash with subcommands)
--offline                       Hard-block all network calls (exit 5)
-b, --build <TARGET>            One-shot build target (overrides POBR_BUILD & pinned default)
--skill [TOPIC]                 Print this guide or a topic (works without data)
```

Data discovery: `--data-pack` / `--data-dir` -> `POBR_DATA_ROOT` ->
`<exe>/../share/pobr/data` -> `${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data`
-> dev repo `data/` (if `CURRENT` exists).

## Command groups

- `pobr data <info|locales|path|verify>` — data location, locales (CSV), integrity
- `pobr build <new|import|export|show|use|unuse|status|notes|patch|set-character|loadout|workspace>`
- `pobr calc <run|compare|breakdown|descriptors|attribution|usage|skills|minimal>`
- `pobr tree <show|search|preview|allocate|deallocate|set-attr|connectivity|jewel|power>`
- `pobr item <list|get|equip|unequip|fit|craft-base|edit-lines|flask|parse|classify|normalize|augment-info|runes|reforge-runes|unique|import-trade>`
- `pobr skill <list|add-group|remove-group|toggle-group|set-main|gem|compatible>`
- `pobr config <list|get|set|unset|custom-mod|party>` (`list --relevant` uses `resolve_config`)
- `pobr optimize <supports|passives|jewel-passives|equipment|gems|affixes|priority|variants>` — offline planners (CSV)
- `pobr trade <weights|score|url>` — 100% offline trade weights, item scoring, and intl/cn URLs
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
- `calc` — run, compare, breakdown, descriptors, attribution, usage, skills, minimal
- `optimize` — supports, passives, jewel-passives, equipment, gems, affixes, priority, variants
- `trade` — 100% offline trade weights, candidate scoring, and intl/cn search URLs
- `edit` — `build patch`, `set-character`, `config --relevant`, `mod`, `i18n`
- `items` — gear, fit, craft-base, edit-lines, flasks, runes, uniques, trade JSON
- `tree` — search, preview, allocate/deallocate, jewels, connectivity, power
- `skills` — socket groups, gem add/edit/remove, support compatibility
- `catalog` — all 11 read-only CSV catalogs with `--search` and `--limit`
- `debug` — `pobr debug wegame` leagues, ladder listing, share fetch & `--offline`
- `schemas` — CSV headers, JSON contracts, error envelopes, exit codes
