# pobr optimize: supports, passives, jewels, equipment, gems, affixes, and priority

All `pobr optimize` subcommands run 100% offline, default to ranked RFC-4180 CSV
for rapid scanning, and accept `--json` / `--compact` for full structured results
or `--text` for aligned summaries.

Objective flag (`--objective <OBJ>`): preset (`dps`, `balanced`, `dpsPerMana`,
`life`, `ehp`), any display stat ID (e.g. `CombinedDPS` for pure DoT builds,
`MainMinionDPS` for pure minion builds, `Life`, `TotalEHP`), or a JSON
`Objective` object.

## Support gems (`pobr optimize supports`)

```sh
pobr optimize supports -b hero.pobr.json --objective dps --limit 10
pobr optimize supports -b hero.pobr.json --group 0 --capacity 4 --exclude "Brutality"
pobr optimize supports -b hero.pobr.json --compare "Rapid Attacks,Elemental Armament"
```

- CSV (beam search and `--compare`): `rank,gems,dps,dps_pct,ehp,ehp_pct,feasible`

## Passives & joint jewel-passives (`passives`, `jewel-passives`)

```sh
pobr optimize passives -b hero.pobr.json --points 3 --objective balanced --limit 10
pobr optimize passives -b hero.pobr.json --points 3 --refund --objective dps
pobr optimize jewel-passives -b hero.pobr.json --file jewels.json --points 2 --limit 10
```

- `passives` CSV: `rank,action,add_nodes,remove_nodes,points,dps_pct,life_pct,ehp_pct,feasible`
- `jewel-passives` CSV: `rank,socket,jewel,add_nodes,remove_nodes,points,dps_pct,ehp_pct,feasible`
- Candidate jewels accept JSON array (`[{id,label,jewel:{socket_node,text}}]`) or raw item text (with `--socket <NODE_ID>`).

## Equipment & gem upgrades (`equipment`, `gems`)

```sh
pobr optimize equipment -b hero.pobr.json --file candidates.json --objective balanced --limit 10
pobr optimize gems -b hero.pobr.json --objective dps --limit 15
```

- `equipment` CSV: `rank,slots,items,dps_pct,ehp_pct,life_delta,feasible`
- `gems` CSV: `rank,group,gem,from_lvl,to_lvl,dps_pct`

## Slot affix search & upgrade priority (`affixes`, `priority`)

```sh
pobr optimize affixes -b hero.pobr.json --slot ring1 --objective dps --limit 10
pobr optimize priority -b hero.pobr.json --objective balanced --limit 10
pobr optimize priority -b hero.pobr.json --slots ring1,amulet,gems --objective dps
```

- `affixes` CSV: `rank,affixes,dps_pct,ehp_pct,score`
- `priority` CSV: `rank,slot,gain_pct,top_affix,note`

## Custom what-if variants (`pobr optimize variants`)

```sh
pobr optimize variants -b hero.pobr.json --mod "+100 to maximum Life" --mod "20% increased Attack Speed"
pobr optimize variants -b hero.pobr.json --file variants.json --sort ehp --limit 10
```

- `variants` CSV: `rank,label,dps,dps_pct,ehp,ehp_pct,life,es`
