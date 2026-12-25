# pobr solve & passive tree planning

Deterministic, 100% offline PoE2 solvers driven directly by PoBR's Rust engine.

## High-value solvers

```sh
# Zero-buy multi-stage solver: attribute travel swaps -> overwriteable runes -> shortest nodes
pobr solve fix-gaps --overcap 15 --chaos-floor 0 --max-points 3
pobr solve fix-gaps --overcap 15 --apply

# Weapon-set Spirit audit & persistent Spirit gem combination ranking
pobr solve spirit --objective balanced --extra-spirit 30

# Legal slot rune / soul core / idol ranking (enforces limit=1, socket_bound, Shaman Bonded)
pobr solve runes --slot "Weapon 1" --objective dps --limit 15

# Real-engine amulet Instill (`Allocates <Notable>`) ranking
pobr solve instill --objective balanced --limit 15
```

## Passive tree planning upgrades

```sh
# Composite tree plan: safe prunes + near/mid/far upgrade notables + jewel socket ROI
pobr tree plan --metric balanced --points 5 --limit 8

# Rank lowest-loss refundable branches while guarding resist/attribute/Spirit floors
pobr tree prune --metric balanced --max-cluster 12 --limit 10

# Shortest connected Steiner route linking multiple target node IDs
pobr tree steiner --targets 1001,2002,3003

# Planar jewel radius scanner for Controlled Metamorphosis / Against the Darkness
pobr tree radius-jewels --radius large --stat life --limit 10
```

## PoE2 socketable guardrails

- Build-wide `limit=1` and shared `limit_id="AncientAugment"` caps are enforced
  automatically across all equipped slots.
- `Bonded:` modifier lines are active only for Shaman (or Idols paired with
  Fox Idol in Body Armour); non-Shaman rankings never count inactive Bonded lines.
