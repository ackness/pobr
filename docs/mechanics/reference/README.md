# Historical Game Mechanics Reference (PoE2 0.5.0)

> **Language & Authority Notice:** The 18 reference files linked below were authored in **Simplified Chinese** during PoE2 **0.5.0** and are intentionally kept in their original Chinese as non-authoritative historical background (some paths are still referenced by code comments and regression tests). They are **not** the current behavior contract or a backlog of missing features.
>
> For PoBR's active mechanics contracts and calculation assumptions, always use [docs/mechanics/README.md](../README.md); for the developer documentation index, see [docs/README.md](../../README.md). Verify any formula or claim below against current game data, live modifier text, and regression tests before relying on it; first-hand game evidence takes precedence whenever sources disagree.

These files originated in the repository-root `agent-docs/` directory and preserve their research baseline version and source links. Any mentions of `pobr-core` or "implementation implications for pobr" are early design notes from that snapshot.

## Index

### Core Damage Mechanics

| File (zh-CN) | Topic |
| --- | --- |
| [damage-types.md](damage-types.md) | Five damage types (Physical, Fire, Cold, Lightning, Chaos), attribute ties, mitigation, and related ailments |
| [damage-scaling.md](damage-scaling.md) | Scaling details: added/increased/more order, damage effectiveness, conversion chains & double-dipping, Gain as Extra, lucky/unlucky, double/triple damage, overwhelm vs. penetration vs. exposure, Hit vs. DoT, culling, with PoB2 formulas |
| [ailments.md](ailments.md) | Ailment system: ailment/stance thresholds, magnitude & chance derivation, Ignite/Bleed/Poison DoT formulas, Chill/Freeze/Shock/Electrocute buildup, avoidance/immunity, stacking & proliferation, including 0.5.0 changes |
| [critical-hits.md](critical-hits.md) | Critical strikes: crit chance calculation/caps, base crit sources, crit damage bonus, lucky/unlucky, rerolls, bifurcated crit, guaranteed crit, Critical Weakness (Malice), evasion downgrade, with PoB2 `CalcOffence` notes |
| [skill-speed.md](skill-speed.md) | Skill speed: generic vs. specific skill speed, formula, and server tick cap (30.3 APS) |

### Defence Mechanics

| File (zh-CN) | Topic |
| --- | --- |
| [armour.md](armour.md) | Armour mitigation (`AR / (AR + 10 * DMG)`), PDR, Armour Break, 0.5.0 tuning, PoB formula differences |
| [energy-shield.md](energy-shield.md) | Energy Shield recharge, 2x Chaos damage, 0.5.0 leech rework, tuning |
| [block.md](block.md) | Passive/active block, block recovery, unblockable boss skills (noting Spell Suppression removal) |
| [active-defences.md](active-defences.md) | Dodge roll i-frames, Guard absorption, avoidance vs. resistance, reduced extra crit damage, defensive keystones (CI/EB/MoM…), noting removed PoE1 mechanics |
| [accuracy-and-enemy.md](accuracy-and-enemy.md) | Accuracy & hit chance, spell auto-hit, monster level scaling tables, four Boss tiers (Pinnacle default), enemy config options, effective vs. tooltip DPS (`mode_effective`) |

### Debuffs & Control

| File (zh-CN) | Topic |
| --- | --- |
| [debuffs.md](debuffs.md) | Curses (Hex vs. Mark, Doom, caps, boss effect), Exposure (strongest wins), Withered, Armour Break, Maim/Blind/Pin/Daze, Intimidate/Unnerve/Crushed, and enemy `ModDB` modeling |

### Recovery, Charges & Buffs

| File (zh-CN) | Topic |
| --- | --- |
| [recovery-charges-buffs.md](recovery-charges-buffs.md) | Charges (Power/Frenzy/Endurance—no inherent bonuses in PoE2), leech (0.5.0 rework)/regen/recoup, buffs & BuffEffect, damage-taken multipliers, Max Hit/EHP, Spirit reservation & Presence |

### Skill Mechanics

| File (zh-CN) | Topic |
| --- | --- |
| [skill-mechanics.md](skill-mechanics.md) | Skill tags/types, AoE (`sqrt(area)` scaling), projectiles (Split -> Pierce -> Fork -> Chain), duration, cooldown & uses, costs/reservations, Echo repeats, channeling/sustained, with `SkillType` & `ModName` lists |
| [triggers.md](triggers.md) | Triggers: on Hit/Crit/Kill/Ailment/Block, Meta-gem Energy quantization, trigger cooldown & server-tick cap (~30.3/s), CoC/CWC equivalents, multi-skill rotation modeling, Spirit/cooldown interaction |
| [minions.md](minions.md) | Minions: independent Actor reusing calc, monster-style level scaling, player -> minion modifier channels (`MinionModifier`, ally buffs, attribute infusion), inherent auto-hit & +70% crit bonus, virtual weapon damage, caps/survival/Spirit |

### Items & Character Systems

| File (zh-CN) | Topic |
| --- | --- |
| [item-character-systems.md](item-character-systems.md) | IIR/IIQ, item level & affix pools, requirements, sockets/runes/soul cores (no PoE2 links), quality, gem level/quality, passive points/respec, jewels, flasks/charms |

### Character Basics

| File (zh-CN) | Topic |
| --- | --- |
| [campaign-rewards.md](campaign-rewards.md) | Permanent campaign rewards, Seven Pillars/Qimah choices, resistance progression penalties, Venom/Shark Fin/tattoo rewards |

## Sources & Cross-Checking

Primary reference sources consulted at the time of writing:
- https://www.poe2wiki.net/wiki/Path_of_Exile_2_Wiki
- https://poe2db.tw/
- https://mobalytics.gg/poe-2/guides
- https://maxroll.gg/poe2/resources
- https://www.sportskeeda.com/mmo

**Path of Building cross-check:** [PathOfBuildingCommunity/PathOfBuilding-PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) is used for cross-checking, not as a substitute for game rules. Legacy [PathOfBuildingCommunity/PathOfBuilding](https://github.com/PathOfBuildingCommunity/PathOfBuilding) serves only as historical PoE1 architecture/diff context.

**Local PoB2 source:** `mise run vendor` prepares the pinned local checkout at `vendor/PathOfBuilding-PoE2/` (gitignored). Use `mise run vendor:lua "<pattern>"` to search its data and calculation code.

## Baseline Notes

- Research baseline: **PoE2 0.5.0 Return of the Ancients**; these files are not continuously updated for later patches.
- Notable 0.5.0 shifts captured in these notes include deprecation of the generic "Defences" keyword, ~+33% armour/evasion scaling around level 65, single-instance leech rework (40,000 cap), 95% deflection cap, removal of moving bleed bonus on players, multiplicative Divine/Vaal orb adjustments, Runes of Aldur mechanics, and permanent/respecable campaign rewards.
- Subsequent patches (including 1.0+) have changed formulas and numbers—always verify against active game data.
