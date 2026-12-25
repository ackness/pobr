# pobr: Path of Building 2 CLI

`pobr` calculates, audits, simulates, edits, optimizes, and researches Path of
Exile 2 builds from the command line using PoBR's native Rust engine and
official game data. `pobr` is strictly CLI-only for all human and AI workflows.

## Mental model

- **Stateful `.pobr.json` + pinned default + undo.** Store builds in
  `.pobr.json` (`SavedSession` v1, lossless with `pobr.win`), `pobr-build`, or
  `BuildWorkspace`. Pin a default with `pobr build use <path>` (or `--use`),
  override one-shot with `-b <path>` or `POBR_BUILD`, and roll back any edit
  with `pobr build undo` / `pobr build checkpoint`.
- **CSV-first & token-hygienic output (`--format auto`).** Tabular/list/ranking
  commands emit compact RFC-4180 CSV by default; single-build summaries emit
  concise `key: value`. Use `--json`/`--compact`, `--fields a,b.c` (dot-path
  projection, preserves `coverage_gate`), and `--max-output-bytes <N>` to bound
  response size. Pass large payloads via `@<file>` or stdin `-`.
- **100% offline core + zero-cookie public live endpoints.** Core calculation,
  audit, CoW `what-if`/`verify`/`ablate`, `solve`, `tree`, `lookup`, `ground`,
  `craft`, `regex`, and `trade weights/score/url` run 100% offline. Optional
  public live queries (`econ`, `trade live-*`, `ninja`, `debug wegame`, public
  share URLs) are strictly **zero-cookie** (never accept session cookies), stop
  immediately on HTTP 403/429, and hard-block under `--offline` (exit code `5`).
- **Engine-native honesty & deterministic exit codes.** Always run `pobr audit`
  first to inspect Pinnacle dewatering (`raw` vs `pinnacle_sustained`),
  `unsupported_modifiers`, `item_errors`, and the `LineUsage` `coverage_gate`
  (`unparsed`, `unmodelled`, `inactive_config_hints`). Exit codes: `0` ok,
  `1` internal, `2` bad_request/gate/mismatch, `3` decode, `4` data/tree,
  `5` network/`--offline`.

## End-to-end AI workflow

```sh
# 1. Verify installation, game data, and route a user goal
pobr data verify
pobr doctor
pobr plan "audit my build and fix resistances"

# 2. Import (file, share code, local PoB2 discovery, or public URL) + intake audit
pobr build import --list-local
pobr build import share_code.txt -o hero.pobr.json --use --intake
pobr audit --hc --overcap 15 --chaos-floor 0

# 3. Explore safely with zero-residue CoW what-if, hypothesis verify, and ablation
pobr what-if --equip "Ring 1=@ring.txt"
pobr verify --equip "Ring 1=@ring.txt" --expect up --metric dps --fail-on-mismatch
pobr ablate --kind all --metric dps --top 15 --pairs 4
pobr build checkpoint save pre_upgrade

# 4. Run offline solvers & passive tree planners
pobr solve fix-gaps --overcap 15 --max-points 3
pobr solve spirit --objective balanced
pobr solve runes --slot "Weapon 1" --objective dps
pobr solve instill --objective balanced
pobr tree plan --metric balanced --points 5

# 5. Encyclopedia, PoE2 mechanics grounding, craft odds & <=50-char regex
pobr lookup mechanism spirit --scope all --limit 20
pobr lookup skill-detail "Ice Shot" --levels 1,10,20,30,40 --supported-by
pobr ground --verify --strict
pobr craft odds --base "Expert Dualstring Bow" --ilvl 82 --want "Physical Damage" --lever perfect
pobr regex waystone --from-build

# 6. Offline trade URLs & zero-cookie live upgrades (securable instant buyout)
pobr trade url --slot ring1 --realm intl --status securable
pobr trade live-upgrades --slot ring1 --league Standard --max-price 50 --top 5
pobr econ rates --league Standard --limit 20
```

## Global options

```text
--data-dir <PATH> | --data-pack <PATH>   Game data snapshot or single-file pack
--lang <LOCALE>                          Input/display locale (e.g. zh-CN, en-US)
--format <auto|csv|json|text>            Output format (or --csv/--json/--compact/--text)
--fields <PATHS>                         Case-insensitive JSON dot-path projection
--max-output-bytes <BYTES>               Refuse oversized output with narrowing hints
--offline                                Hard-block all network calls (exit 5)
-b, --build <TARGET>                     One-shot build target override
--skill [TOPIC]                          Print this guide or drill-down topic (no data needed)
```

## Command groups

- `pobr audit` — Pinnacle dewatering, `LineUsage` coverage gate, defense layers, HC check
- `pobr what-if` | `pobr verify` | `pobr ablate` — CoW simulation, assertions, ablation + pairs
- `pobr solve <fix-gaps|spirit|runes|instill>` — zero-buy gap, Spirit, legal rune & anoint solvers
- `pobr tree <show|search|preview|allocate|deallocate|set-attr|connectivity|jewel|power|plan|prune|steiner|radius-jewels>`
- `pobr lookup <mechanism|skill-detail|rank-skills>` | `pobr ground` — encyclopedia & live-verified fact cards
- `pobr craft <inspect|odds|sweetspot>` | `pobr regex <waystone|item|vendor>` — pure-Rust crafting & regex
- `pobr build <new|import|export|show|use|unuse|status|notes|patch|set-character|loadout|workspace|checkpoint|undo|redo>`
- `pobr calc <run|compare|breakdown|descriptors|attribution|usage|skills|minimal>`
- `pobr optimize <supports|passives|jewel-passives|equipment|gems|affixes|priority|variants>`
- `pobr trade <weights|score|url|live-search|live-upgrades|price-check>`
- `pobr econ <rates|price|scan>` | `pobr ninja <snapshots|search|character>` — zero-cookie public live APIs
- `pobr item` | `pobr skill` | `pobr config` | `pobr catalog` | `pobr mod` | `pobr i18n` | `pobr debug wegame`
- `pobr setup` | `pobr doctor` | `pobr plan` — multi-host skill installer, health check, intent router

## PoE2 & PoBR critical rules

- **Never equalize resistances.** Target `cap + overcap` (+15%..30% for PoE2 Exposure) per element independently.
- **Socketables (`runes`/`soul cores`/`idols`).** Respect build-wide `limit=1` / `AncientAugment` and never count `Bonded:` lines unless Shaman (or Fox Idol in Body Armour).
- **Waystone regex.** Put `!` OUTSIDE double quotes (`!"term1|term2"`), `<= 50` chars.
- **Enemy basis & coverage.** Check `pobr audit` dewatering + `coverage_gate` before advising changes.

## Drill-down topics

Run `pobr --skill list` or `pobr --skill <topic>`:
`audit`, `whatif`, `solve`, `lookup`, `craft`, `live`, `data`, `build`, `calc`,
`optimize`, `trade`, `edit`, `items`, `tree`, `skills`, `catalog`, `debug`, `schemas`.
