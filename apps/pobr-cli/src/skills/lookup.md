# pobr lookup & ground (PoE2 encyclopedia & fact cards)

100% offline cross-catalog encyclopedia over PoBR's official loaded game data,
plus verified PoE2 1.0 mechanics grounding cards checked against live engine constants.

## Cross-catalog mechanism search (EN / ZH)

```sh
# Search passives, uniques, skills, affixes, runes, and catalysts in parallel
pobr lookup mechanism spirit --scope all --limit 25
pobr lookup mechanism 精魂 --scope passives --limit 20
pobr lookup mechanism deflect --scope uniques --limit 15
```

## Skill 1–40 progression & ranking

```sh
# Show official progression table + forward/reverse support compatibility
pobr lookup skill-detail "Ice Shot" --levels 1,10,20,30,40 --supported-by
pobr lookup skill-detail "Ice Shot" --all-levels --csv

# Rank official active skills at level 20 by damage multiplier, crit, cost, speed, or Spirit
pobr lookup rank-skills --level 20 --sort multiplier --tag Attack --limit 25
```

## PoE2 mechanics grounding cards

```sh
# Batch-query PoE2 1.0 rules (eliminates PoE1 misconceptions)
pobr ground -q conversion -q armour -q penetration

# Live-verify quantitative constants against loaded BuildData (exit 2 on drift under --strict)
pobr ground --verify --strict

# Load extra custom rules from ~/.config/pobr/poe2-logic.md or --logic
pobr ground --logic custom-rules.md
```
