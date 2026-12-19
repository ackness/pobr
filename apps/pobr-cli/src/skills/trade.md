# pobr trade: offline trade weights, item scoring, and search URLs

All `pobr trade` commands are **100% pure offline** — zero network requests,
working identically with or without `--offline`. Live market search stays
deferred; copy/paste item texts or use generated official trade URLs directly.

## Slot affix weights (`pobr trade weights`)

```sh
pobr trade weights -b hero.pobr.json --slot ring1 --objective dps --limit 20
pobr trade weights -b hero.pobr.json --slot weapon1 --objective balanced --json
```

- CSV: `rank,stat_id,affix,weight,dps_pct,ehp_pct`
- Save `--json` output to reuse weights across multiple `score` and `url` runs.

## Score candidate items offline (`pobr trade score`)

```sh
pobr trade score -b hero.pobr.json --slot ring1 candidates.txt
pobr trade score -b hero.pobr.json --slot ring1 - --objective balanced
pobr trade score --weights ring1-weights.json candidates.txt
```

- CSV: `rank,name,base,score,dps_pct,ehp_pct`
- Accepts raw pasted item text(s) (split by `Rarity:` headers), JSON string arrays, or `-` stdin.
- When `-b <BUILD>` and `--slot` are provided, candidate items are also evaluated against the live build for exact `dps_pct` and `ehp_pct` deltas.

## Generate official trade search URLs (`pobr trade url`)

```sh
pobr trade url -b hero.pobr.json --slot ring1 --realm intl
pobr trade url -b hero.pobr.json --slot weapon1 --realm cn --league "Forbidden Rites"
pobr trade url --gem "Ice Shot" --level 20 --quality 20 --realm intl
pobr trade url --gem "Ice Shot" --level 20 --quality 20 --realm cn --json
```

- `--slot` generates a weighted-sum search URL (`intl`: `pathofexile.com`, `cn`: `poe.game.qq.com`).
- `--gem` generates a gem filter search URL with `--level` and `--quality`.
- Default output is concise key-value lines (`realm`, `league`, `url`); `--json` returns `{kind, url, query}` for `--slot` and `{kind, url}` for `--gem`.
