# pobr calc: calculation, breakdowns, usage, and mod/item parsing

## Full build calculation (`calculate-build`)

Accepts a PoB2 share code inline, via `--file <PATH>`, or from stdin:

```sh
pobr build export -b hero.pobr.json --format code --text \
  | pobr calculate-build --enemy-tier pinnacle --enemy-level 0

# Detailed breakdowns for display stats (or `all`, or `Minion:Life`)
pobr calculate-build --file hero.code.txt --breakdown TotalDPS,Life,TotalEHP --json

# Line-by-line usage ledger (applied, partial, inactive, unread, unparsed)
pobr calculate-build --file hero.code.txt --usage --json

# Include Full DPS across skills marked includeInFullDPS
pobr calculate-build --file hero.code.txt --full-dps
```

Key flags:
- `--enemy-tier none|boss|pinnacle|uber` (default `pinnacle`)
- `--enemy-level <N>` (`0` matches character level)
- `--panel` — panel numbers ignoring enemy mitigation (default: effective DPS)
- `--breakdown <STATS>` — comma-separated display stat IDs (`all` expands full panel set)
- `--usage` — ledger of every modifier line and why inactive/unparsed lines did not apply
- `--json` — JSON output (with `--breakdown`/`--usage`, default without `--json` is text)

Always inspect `unsupported_modifiers`, `missing_items`,
`tree_version.unknown_node_count`, and `provenance` in the output.

## Minimal calculation (`calculate`)

Stateless synthetic calculation from base stats + modifier lines:

```sh
pobr calculate --base-life 1000 --mod "+50 to maximum Life" --mod "50% increased maximum Life"
```

## Modifier & item inspection

```sh
# Parse a single mod line into ModSummary entries (or Unsupported)
pobr parse-mod "50% increased maximum Life"

# Dissect flags, keyword flags, and condition/scaling tags
pobr explain-mod "25% increased Fire Damage while on Full Life" --json

# Measure marginal before/after deltas of a candidate mod on a real build
pobr explain-mod "+50 to maximum Life" --build-file hero.code.txt --json

# Parse raw PoB or clipboard item text
pobr parse-item --file ring.txt
pobr --lang zh-CN parse-item --file ring_zh.txt

# Raw PoB2 share code <-> XML
pobr decode-code "<SHARE_CODE>" > build.xml
pobr encode-code --file build.xml
```
