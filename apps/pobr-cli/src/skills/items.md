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

- `parse` expects in-game clipboard item text (`--------` separators); `--csv` emits `section,line,status`.
- `classify` handles both PoB and clipboard formats and defaults to CSV `line,kind,sources,affix,tier,text`.

## Fit check, base crafting, and lossless line editing (`fit`, `craft-base`, `edit-lines`)

```sh
pobr item fit ring.txt -b hero.pobr.json
pobr item fit ring.txt -b hero.pobr.json --slots ring1,ring2
pobr item craft-base "Iron Ring" --rarity RARE --ilvl 82
pobr item edit-lines ring1 -b hero.pobr.json
pobr item edit-lines ring1 --set "4=+70 to maximum Life" --add "+30% to Cold Resistance" -b hero.pobr.json --dry-run
pobr item edit-lines ring.txt --delete 5 -o edited.txt
```

- `fit`: checks valid slots, augment/weapon-pair constraints, and DPS/EHP delta (CSV `slot,fits,dps_pct,ehp_pct,reason`).
- `craft-base`: outputs canonical PoB item draft text for a base item (`--json` returns `{kind,text}`).
- `edit-lines`: with no edit flags, lists editable rows as CSV `index,end,kind,text`; with `--set`/`--delete`/`--add`/`--edits-json`, preserves `{tags}` and formatting, and saves `.pobr.json` atomically when targeting a build slot.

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
