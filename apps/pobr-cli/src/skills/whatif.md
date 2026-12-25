# pobr what-if, verify, ablate & checkpoints

All exploration runs in memory with zero disk residue until `--apply` is passed.
Every persisted mutation saves an undo snapshot outside `.pobr.json`.

## CoW what-if simulation

```sh
# Preview equipping a candidate item without editing disk
pobr what-if --equip "Ring 1=@ring.txt"

# Borrow one or all slots from a reference build with per-piece attribution
pobr what-if --borrow-from ladder.pobr.json --borrow-slot "Weapon 1"

# Combine tree, gem, level, config, and hypothetical custom mods
pobr what-if --alloc-node 12345 --gem-level 0:0=21 --set-config enemyIsBoss=Pinnacle

# Persist a verified change (creates automatic undo snapshot)
pobr what-if --equip "Ring 1=@ring.txt" --apply
```

## Hypothesis verification & ablation

```sh
# Assert expected direction before trusting a build theory
pobr verify --equip "Ring 1=@ring.txt" --expect up --metric dps --fail-on-mismatch

# Rank marginal contribution loss across items, gems, notables, configs
pobr ablate --kind all --metric dps --top 15

# Measure top-4 pairwise synergy interaction (positive = synergy, negative = overlap)
pobr ablate --kind gem --metric dps --top 10 --pairs 4
```

## Checkpoints & 30-step undo/redo

```sh
pobr build checkpoint save baseline
pobr build checkpoint list
pobr build checkpoint diff baseline
pobr build checkpoint restore baseline
pobr build undo
pobr build redo
```
