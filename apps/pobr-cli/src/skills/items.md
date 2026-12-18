# pobr item: equipment, flasks, parsing, runes, uniques, and trade JSON

Canonical equipment slots: `weapon1`, `weapon2`, `helmet`, `bodyarmour`,
`gloves`, `boots`, `amulet`, `ring1`, `ring2`, `ring3`, `belt`, `coin1`, `coin2`
(plus limbs `arm1`..`leg2` and squire `squire_weapon1`..`squire_boots`).

## Equipped gear (`list`, `get`, `equip`, `unequip`)

```sh
pobr item list -b hero.pobr.json
pobr item get weapon1 -b hero.pobr.json
pobr item equip ring1 ring.txt -b hero.pobr.json
pobr item equip weapon1 bow.txt --set 2 -b hero.pobr.json --dry-run
pobr item unequip ring1 -b hero.pobr.json
```

`item list` defaults to CSV `slot,rarity,name,base,ilvl,runes`.

## Flasks and charms (`pobr item flask`)

```sh
pobr item flask list -b hero.pobr.json
pobr item flask toggle 1 -b hero.pobr.json
pobr item flask equip "Flask 1" flask.txt -b hero.pobr.json
pobr item flask unequip "Flask 1" -b hero.pobr.json
```

`flask list` defaults to CSV `index,active,name,base`.

## Parse, classify, and normalize raw item text

```sh
pobr item parse ring.txt
pobr item classify ring.txt
pobr item normalize ring.txt
```

`classify` defaults to CSV `line,kind,sources,affix,tier,text`.

## Augments, runes, uniques, and offline trade import

```sh
pobr item augment-info weapon1 -b hero.pobr.json
pobr item runes --item weapon1 -b hero.pobr.json --limit 20
pobr item reforge-runes weapon1 "Iron Rune" -b hero.pobr.json --dry-run

pobr item unique list --search Headhunter --limit 10
pobr item unique draft Headhunter
pobr item import-trade trade_items.json
```

- `unique list` defaults to CSV `name,base,category`.
- `import-trade` is 100% offline: pass pasted/piped trade JSON items (`-` for stdin).
