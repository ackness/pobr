# pobr skill: socket groups, gems, main skill selection, and compatibility

Socket groups use 0-based indices (`--group 0`, `1`, ...). Gem names accept
either canonical `skill_id` (`IceShotPlayer`) or display names (`Ice Shot`,
or localized Chinese names).

## List and edit socket groups

```sh
pobr skill list -b hero.pobr.json
pobr skill add-group -b hero.pobr.json --gem "Ice Shot" --slot "Weapon 1"
pobr skill toggle-group 0 --enabled true -b hero.pobr.json
pobr skill toggle-group 0 --full-dps true -b hero.pobr.json
pobr skill set-main 0 --part 1 -b hero.pobr.json
pobr skill remove-group 1 -b hero.pobr.json --dry-run
```

`skill list` defaults to CSV `group,slot,enabled,main,gems`.

## Add, edit, and remove individual gems (`pobr skill gem`)

```sh
pobr skill gem add -b hero.pobr.json --group 0 --name "Ice Shot" --level 20 --quality 20
pobr skill gem edit -b hero.pobr.json --group 0 --index 0 --level 21 --corrupted true
pobr skill gem remove -b hero.pobr.json --group 0 --index 1 --dry-run
```

## Check support compatibility (`pobr skill compatible`)

```sh
pobr skill compatible -b hero.pobr.json
pobr skill compatible -b hero.pobr.json --group 0
pobr skill compatible --gems IceShotPlayer,SupportAddedColdDamagePlayer
```

Defaults to CSV `group,compatible,gems` (`--json` returns the exact boolean array).
