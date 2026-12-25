# Zero-cookie live trade, econ, ninja & setup/doctor/plan

## Zero-cookie & offline policy

- All live commands (`pobr econ`, `pobr trade live-*`, `pobr ninja`, public share URLs)
  are **strictly zero-cookie**: `pobr` rejects any `--cookie`/`--poesessid` flag
  and never reads or sends session cookies.
- Every live call honors global `--offline` (exits immediately with code `5`),
  uses HTTPS-only endpoints, stops immediately on HTTP 403/429 without retrying,
  and applies short-TTL local caching (`--no-cache` to bypass).

## Live economy, Trade2 & poe.ninja

```sh
# Public poe2scout exchange rates (normalized to Exalted Orb) & item prices
pobr econ rates --league Standard --limit 25
pobr econ price "Divine Orb" --league Standard
pobr econ scan --league Standard --category currency --min-ex 5 --max-ex 200

# Live zero-cookie international Trade2 (`securable` instant buyout by default)
pobr trade live-upgrades --slot ring1 --league Standard --max-price 50 --currency exalted --top 5
pobr trade live-search query.json --league Standard --status securable --top 10
pobr trade price-check item.txt --league Standard --top 10

# Public poe.ninja PoE2 snapshots, ladder build search, and character overview
pobr ninja snapshots
pobr ninja search --league Standard --class Deadeye --skill "Ice Shot" --limit 15

# Local PoB2 desktop discovery & public share URL import
pobr build import --list-local
pobr build import https://pobb.in/AbCdEfGh -o hero.pobr.json --use --intake
```

## Multi-host skill setup, diagnostics & routing

```sh
pobr setup --workspace . --dry-run
pobr setup --global --client claude,codex,cursor
pobr doctor
pobr plan "audit my build and find ring upgrades under 50ex"
```
