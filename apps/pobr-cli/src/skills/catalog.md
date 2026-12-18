# pobr catalog: read-only game data catalogs (CSV-first)

Every `pobr catalog` subcommand defaults to clean RFC-4180 CSV and supports:
- `--search <QUERY>` — case-insensitive substring search
- `--limit <N>` — max rows (default `50`; `--limit 0` returns every row)
- `--json` / `--compact` — full structured JSON from the engine API

## Available catalogs

```sh
pobr catalog gems --search Ice --limit 20
pobr catalog gems --support --limit 20
pobr catalog uniques --search Headhunter --limit 20
pobr catalog runes --search Iron --limit 20
pobr catalog bases --search Bow --limit 20
pobr catalog bases --jewels --limit 20
pobr catalog crafting --kind mods --search Life --limit 20
pobr catalog crafting --kind bases --search Ring --limit 20
pobr catalog minions --search Skeleton --limit 20
pobr catalog display-stats --search DPS --limit 20
pobr catalog classes
pobr catalog enemies
pobr catalog gem-descriptions --search Ice --limit 20
pobr catalog trade --section mods --search Life --limit 20
```

`pobr catalog display-stats` works with zero game data installed.
