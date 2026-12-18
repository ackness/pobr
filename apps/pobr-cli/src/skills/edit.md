# pobr edit: patches, config, custom mods, party, optimize, mod, and i18n

## Atomic `BuildPatchInput` patches & character edits

```sh
pobr build patch -b hero.pobr.json '{"op":"config_input","key":"enemyIsBoss","value":"Uber"}'
pobr build patch -b hero.pobr.json --file patch.json --dry-run
pobr build set-character -b hero.pobr.json --level 98 --bandit none --pantheon none
```

`build patch` validates via the shared `EditSession` calculation engine before
persisting `.pobr.json` atomically; failed patches roll back cleanly.

## Configuration, custom modifiers, and party members (`pobr config`)

```sh
pobr config list -b hero.pobr.json --search Charge
pobr config get usePowerCharges -b hero.pobr.json
pobr config set usePowerCharges true -b hero.pobr.json
pobr config unset usePowerCharges -b hero.pobr.json

pobr config custom-mod list -b hero.pobr.json
pobr config custom-mod add "+100 to maximum Life" --title Buffs -b hero.pobr.json
pobr config custom-mod remove 0 -b hero.pobr.json
pobr config custom-mod clear -b hero.pobr.json --dry-run

pobr config party list -b hero.pobr.json
pobr config party import aurabot.code.txt --name Aurabot -b hero.pobr.json
pobr config party remove 1 -b hero.pobr.json
```

`config list` defaults to CSV `key,value,default,label,section`.

## Variant optimization (`pobr optimize variants`)

```sh
pobr optimize variants -b hero.pobr.json --mod "+100 to maximum Life" --mod "20% increased Attack Speed"
pobr optimize variants -b hero.pobr.json --file variants.json --sort ehp --limit 10
```

Defaults to ranked CSV `rank,label,dps,dps_pct,ehp,ehp_pct,life,es`.

## Modifier anatomy (`pobr mod`) & localization (`pobr i18n`)

```sh
pobr mod parse "50% increased maximum Life"
pobr mod explain "25% increased Fire Damage while on Full Life"
pobr mod explain "+50 to maximum Life" -b hero.pobr.json --json

pobr i18n translate "+50 to maximum Life" --to zh-CN
pobr i18n parse "+50 生命上限" --from zh-CN
pobr i18n name base_item Metadata/Items/Rings/Ring1 --lang zh-CN
```
