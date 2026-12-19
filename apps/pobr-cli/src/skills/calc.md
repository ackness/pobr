# pobr calc: full calculation, breakdowns, attribution, usage, and skills

All `pobr calc` subcommands accept `.pobr.json`, `pobr-build`, `BuildWorkspace`,
a PoB2 share code, or `-` stdin via positional `[SOURCE]`, `-b/--build`, or `POBR_BUILD`.

## Full calculation (`pobr calc run`)

```sh
pobr calc run -b hero.pobr.json
pobr calc run -b hero.pobr.json --full-dps --skill 0 --part 1 --config usePowerCharges=true
pobr calc run -b hero.pobr.json --enemy-tier uber --panel
pobr calc run -b hero.pobr.json --csv
pobr calc run -b hero.pobr.json --json
```

Default output is a concise human-and-AI summary (`character`, `main_skill`,
`dps`, `offence`, `pools`, `defence`, `resists`, `diagnostics`, `provenance`).
`--csv` emits `stat_id,label,value`; `--json` emits the full `CalculateBuildResponse`.

## Breakdowns & descriptors

```sh
pobr calc breakdown -b hero.pobr.json --stat TotalDPS
pobr calc breakdown -b hero.pobr.json --stat Life --json
pobr calc descriptors --search DPS --limit 20
```

- `breakdown` defaults to CSV `source,category,value,note` (`--json` full `StatDetail`).
- `descriptors` works without game data and defaults to CSV `stat_id,label,section`.

## Attribution, line usage, and per-skill metrics

```sh
pobr calc attribution -b hero.pobr.json --fields TotalDPS,Life,TotalEHP
pobr calc usage -b hero.pobr.json --only-issues
pobr calc usage -b hero.pobr.json --status unparsed
pobr calc skills -b hero.pobr.json
```

- `attribution`: CSV `source,kind,delta,pct` (marginal impact of removing each item/group/flask).
- `usage`: CSV `slot,line,status,detail` (line-by-line applied/inactive/unread/unparsed ledger).
- `skills`: CSV `index,name,slot,enabled,main,dps,hit,crit,speed,mana_cost`.

## Side-by-side build comparison (`pobr calc compare`)

```sh
pobr calc compare hero.pobr.json upgraded.pobr.json
pobr calc compare hero.pobr.json upgraded.pobr.json --basis a --all-stats
pobr calc compare hero.pobr.json upgraded.pobr.json --text
pobr calc compare hero.pobr.json upgraded.pobr.json --json
```

- Default CSV: `stat_id,label,build_a,build_b,delta,delta_pct` (changed stats by default; pass `--all-stats` for all).
- `--basis own` compares each build under its own config; `--basis a` evaluates build B under build A's config.
- `--text` prints stat deltas plus a structural diff summary (items, weapons, skills, config, passive tree); `--json` emits the full `CompareBuildsResponse`.

## Minimal scalar calculation & legacy commands

```sh
pobr calc minimal --base-life 1000 --mod "+50 to maximum Life" --mod "50% increased maximum Life"
pobr calculate-build --file hero.code.txt --breakdown TotalDPS,Life --json
pobr calculate --base-life 1000 --mod "+50 to maximum Life"
```
