# pobr tree: passive tree inspection, editing, jewels, and node power

All mutating `pobr tree` commands write `.pobr.json` atomically and support
`-o/--out <PATH>` and `--dry-run`.

## Inspect, search, and check connectivity

```sh
pobr tree show -b hero.pobr.json
pobr tree show -b hero.pobr.json --csv
pobr tree search "Lightning Damage" --limit 25
pobr tree connectivity -b hero.pobr.json
```

- `tree show --csv` emits `id,name,kind` for allocated nodes.
- `tree search` defaults to CSV `id,name,kind,stats`.

## Preview, allocate, deallocate, and set attributes

```sh
pobr tree preview -b hero.pobr.json --add 12345 --remove 67890
pobr tree allocate -b hero.pobr.json 12345
pobr tree allocate -b hero.pobr.json 12345 --force --dry-run
pobr tree deallocate -b hero.pobr.json 12345
pobr tree set-attr -b hero.pobr.json 12345 dex
```

Without `--force`, `allocate` and `deallocate` validate connectivity and pathing
through `previewTreeEdit` (`--mode 0` shared, `1..3` weapon-set exclusive).

## Passive tree jewels (`pobr tree jewel`)

```sh
pobr tree jewel list -b hero.pobr.json
pobr tree jewel set 26725 jewel.txt -b hero.pobr.json
pobr tree jewel remove 26725 --reconcile -b hero.pobr.json
pobr tree jewel reconcile -b hero.pobr.json
```

`jewel list` defaults to CSV `socket_id,name,base,rarity`.

## Node power ranking (`pobr tree power`)

```sh
pobr tree power -b hero.pobr.json --metric dps --limit 20
pobr tree power -b hero.pobr.json --metric ehp --depth 4 --limit 15
```

Defaults to CSV `rank,node_id,name,dps_pct,life_pct,ehp_pct`.
