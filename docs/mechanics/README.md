# Mechanics Contracts

This directory documents how PoBR currently calculates each game mechanic, the game-data evidence behind it, and where configuration or modeling assumptions apply. The [Maintainer Guide](../maintainer-guide.md) keeps only cross-cutting rules; individual mechanic contracts live here so you can open the matching topic file or search directly by stat ID or function name.

| File | Topics |
| --- | --- |
| [offence.md](offence.md) | Hits and skill types, non-damaging effects, damage conversion and gain-as-extra, enemy resistances and exposure, Culling Strike, conditions and buffs, use rates, energy-driven meta gems and invocations, ammo, and AoE |
| [defence.md](defence.md) | Resource pools and conversions (Runic Ward, Widow's Reign), resistances and mitigation, recovery and leech, recoup, Energy Shield recharge, charge events, self-debuffs, and slows |
| [ailments.md](ailments.md) | Damaging ailments, Chill / Shock / Freeze, Stun and Pin, poise, Armour Break, and on-hit effect views |
| [minions.md](minions.md) | Minion creation, skills, counts, and curses; auras and ally sharing; companions; totems and ballistae |
| [items.md](items.md) | Equipment conditions, Bonded and tattoo runes, uniques and affinity/timeless jewels, gem levels and quality channels, granted skills, attribute requirements and costs, flasks and charms |
| [snapshots.md](snapshots.md) | Config options and enemy settings, plus explicit event snapshots (Ancestral Boost, Archon, ground and charm events, quivers, remnants, pre-1.0 Volatility, Combo) |

Historical PoE2 0.5.0 research notes are preserved under [reference/](reference/README.md) with their original sources and baseline caveats; they are **not** the active behavior contract.

Intentional differences from PoB2 are recorded in [pob2-differences.md](../pob2-differences.md); output field definitions live in [calc-outputs.md](../calc-outputs.md).

These pages track the active dataset (`data/CURRENT` and `pipeline/data.lock.json`). External game wikis can drift; version-specific conclusions prioritize prepared game stats, skill tables, and official patch notes, with PoB2 used only as a cross-check. Existing comparison numbers retain their original investigation date and sample—they do not imply a rerun.

Common terms: `BASE` is flat added value, `INC` is additive increased/reduced, and `MORE` is multiplicative more/less. A "reader" is a calculation step that actually consumes a modifier. `exporter: absent` means the pinned PoB2 exporter lacks the rule (so reference-basis comparisons exclude it); `differs` means the two sides interpret it differently; `unmodelled` means recognized in text but not yet calculated (never treated as zero effect).

## Adding a Contract Entry

- Confirm the mechanic fits PoBR's [Static Simulation Scope and Trade-offs](../maintainer-guide.md#static-simulation-scope-and-trade-offs) first.
- Place it in the closest file and section—one paragraph per mechanic—never inside the Maintainer Guide.
- Separate three facts cleanly: what the game text/data states, what current code computes, and what user config or modeling assumptions apply. Cite the game source (stat ID, verbatim modifier text, game table, or official patch note), implementation location (module/function), any assumptions—explicitly noting **no in-game test** when unverified in client—any uninferred event frequencies/uptimes/histories, and the rule's `exporter` status (`absent` / `differs`).
- When PoBR differs from PoB2 with per-build numbers, document the rule in [pob2-differences.md](../pob2-differences.md) and register affected build/stat pairs in `devs/scripts/known-differences.json`.
- Update or delete outdated paragraphs whenever mechanics change; never keep prose superseded by code.
