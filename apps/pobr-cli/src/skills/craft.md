# pobr craft & regex (pure-Rust crafting odds & <=50-char PoE2 regex)

## Crafting inspection, affix odds & ilvl sweetspot

100% offline over PoBR's official `overlay/trade_catalog.json` mod pools and weights.

```sh
# Inspect open prefixes/suffixes, blocked affix families, quality, and corruption locks
pobr craft inspect item.txt

# Exact conditional affix hit probability & expected tries (normal / greater / perfect levers)
pobr craft odds --base "Expert Dualstring Bow" --ilvl 82 --want "Physical Damage" --kind prefix --lever perfect

# Pipe an existing item to auto-inherit base/ilvl and exclude already-present affix groups
pobr craft odds --item item.txt --want "Movement Speed" --kind suffix

# Sweep ilvl range to locate peak hit chance before higher-ilvl dilution
pobr craft sweetspot --base "Expert Dualstring Bow" --want "Physical Damage" --min-ilvl 50 --max-ilvl 84
```

## Verified PoE2 Waystone, item & vendor regex

Strictly enforces PoE2 search syntax: **`!` OUTSIDE double quotes** (`!"term1|term2"`),
`<= 50` chars per pass, and zero false-positive/false-negative self-checking.

```sh
# List built-in Waystone hazards and tokens
pobr regex waystone --list-hazards

# Compile explicit hazard filter
pobr regex waystone --avoid ele_pen,minus_max_res,less_recovery,extra_chaos

# Auto-select Waystone hazards from the pinned build's defense audit
pobr regex waystone --from-build

# Compile stash item or vendor shopping filters
pobr regex item --include "movement speed,life" --exclude "corrupted"
pobr regex vendor --include "spirit,gem"
```
