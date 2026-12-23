# Time-Lost Jewel Search and Passive Tree Jewels

Originally implemented on 2026-09-17 against PoB2 `ce566eac45ea8a86477f513c7ee65a1ebe60014e` (pinned links below preserve that historical reference; current calculations follow active game data and code). Time-Lost radius affix search is **not** Timeless seed search and never applies PoE1 seed algorithms.

## Usage

On the **Upgrades** page, select an allocated jewel socket and pick a target mode under **Jewel type**: **Base Jewel**, **Time-Lost Jewel Search**, or dedicated unique jewel search (**Megalomaniac**, **Pale Sovereign's Demand**, **Heart of the Well**, **Against the Darkness**). Equipped jewels auto-detect their mode. Each mode supports bilingual keyword + build-archetype chip filtering (including 0%-DPS minion, companion, aura, and survival utility mods), an interactive filter basket (`Weighted Sum` / `Count >= K` / `Required` / `Blocked`) within the official 200-complexity budget, and official international or CN trade links.

Click any jewel socket on the passive tree (or pick it in the allocated-socket selector—top of sidebar on desktop, above the canvas on narrow screens) to paste full item text, pick a unique jewel with variant/roll sliders (**Select Unique Jewel**), or craft a base with affixes (**Craft Jewel**). Clicking **Fill jewel draft** then **Apply changes** replaces the socketed jewel (item-library picks and unequip also stage through the draft; **Cancel** preserves the original and failed applies remain retryable; PoB import preserves original jewel text).

Selecting a socket highlights its affected circle or ring and any independently allocatable nodes inside it; transformed node names and stats feed search, tooltips, and calculation. Pure radius-stat jewels with unknown radius estimate Large for rendering and calculation without granting independent allocation rights. Alternate class start nodes cost 0 points, and disconnected ring nodes cannot act as pathing roots. Removing or replacing a jewel refunds dependent nodes that lose support while preserving normally connected nodes, nodes backed by another jewel, and unexplained imported nodes; **Undo tree edit** restores both the jewel and refunded passives in one step.

New-jewel affix probing uses Small radius (matching PoB2's Radius search reference), while equipped same-base jewels keep their real radius and radius upgrades. Weighted sums cannot capture every cross-affix interaction—paste full listing text into item comparison before buying. When an equipped jewel is only partially recognized, PoBR still sets the trade minimum score from recognized lines and surfaces an incomplete-score warning; see [Search and Scoring Rules](trade-special-affixes.md#search-and-scoring-rules).

The image below is a historical v0.0.26 synthetic build illustration showing the jewel ring (not a current UI screenshot):

![Jewel ring and editor on a synthetic build](assets/jewel-ring-v0.0.26.png)

## Implementation Notes

- [TradeQueryGenerator.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Classes/TradeQueryGenerator.lua): Base/Radius filtering, Small-radius reference jewel, goal-driven affix probing.
- [Data.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Modules/Data.lua): `ModJewel` `nodeType` selecting small vs. notable grant prefixes.
- [ModParser.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Modules/ModParser.lua) and [CalcSetup.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Modules/CalcSetup.lua): grant targets, radius upgrades, and additive global + local small/notable effect scaling before rounding.

Bases, spawn weights, roll values, and trade IDs come from `trade_catalog.json`; radii and distance multipliers from `jewel_radii.json` (selected numerically as latest version `<= target`, never string-sorted or forward-applied); node coordinates from the active passive tree. Grants parse into structured modifiers and scale per term (reusing `high_precision_mods.json` for decimals and scaling both damage-range endpoints). Parsing alone never guarantees numeric impact—actual readers and verification are still required.

`overlay/passive_jewels.json` is projected by `tools/pobr-pack` directly from client `PassiveSkills`, `Characters`, `AlternateTreeVersions`, `AlternatePassiveSkills`, `AlternatePassiveAdditions`, `PassiveJewelRadii`, `Stats`, and passive-tree CSD (evergreen policy in `rules/policies/passive-jewels.json`). `base/jewel_tables.json` supplies the 97 pre-parsed `affinities` (consumed by `calc_orchestrator/affinity.rs` for `Pale Sovereign's Demand`) and 7 raw timeless tables; the 3 table-driven diamond jewels (`From Nothing`, `Pale Sovereign's Demand`, `Prism of Belief`) are projected into `overlay/uniques.json` from target `facts`. Class starts match by stable IDs; rings, conquerors, keystones, and lines come strictly from data. Older packs lacking this file still load with new allocation/conquest features disabled; ambiguous `Variable` radii are never guessed. Replacement, attribute-addition, and `radius_grant` payloads all enter modifier auditing with distinct provenance.

Calculation views filter lines by Variant, Alt Variant, Version, and group selection before roll evaluation while keeping raw item text for editing and export.

## Unique Jewel Support Scope

| Jewel / Family | PoB2 Mechanic | PoBR Current Scope |
| --- | --- | --- |
| Against the Darkness / Time-Lost grants | Add modifiers to matching passive types in radius | Expands over allocated nodes with small/notable effect, radius upgrades, and overlap; Time-Lost search covers standard pool and dedicated **Against the Darkness** search scores all 23 Small/Notable radius grants (Small default, Medium/Large selectable for legacy drops) |
| Voices | Extra Sinister jewel sockets | Enabled by active tree stable ID and allocated count (no hardcoded version node arrays); shared across import and manual editing |
| The Adorned | Scales corrupted Magic or corrupted Rare jewels | Supported (both corrupted Magic and Rare variants); Crystalline Phylactery excluded; other special sockets verified individually |
| Grand Spectrum | Scales by count of socketed Grand Spectrums | Counted across implicits, explicits, and enchants |
| Controlled Metamorphosis | Disconnected allocation inside variable ring | Ring geometry, single-node allocation, pathing restrictions, refunding, and auto-planner wired |
| Split Personality / From Nothing | Allocate from alternate class start or around target keystone | Alternate start / keystone-radius allocation wired (`From Nothing` variants projected from `facts`), toggled with the jewel |
| Pale Sovereign's Demand | Sequential Affinity bonuses unlocked by matching equipped gear tags | All 97 affinities projected from `facts`, calculated in `calc_orchestrator/affinity.rs`, and searchable with live 19-tag equipped gear counts + Current vs Full-Stack (`3/5/7`) scoring |
| Megalomaniac / Heart of the Well | Allocated notables (`enchant.stat_2954116742|<skill>`) / 68 spawnable desecrated mods | Dedicated unique jewel search evaluates candidates against a blank socket and builds `Weighted Sum` / `Count` / `Required` / `Blocked` trade queries |
| Prism of Belief | Extra gem levels for a specific active skill | All variants projected from `facts` (`SkillGemsForUniqueStat`) into standard gem-level bonus channel |
| Heroic Tragedy | Conquest, keystone swap, seed notables (small passives unchanged) | All 3 keystones calculated (including removing inherent attribute bonuses); small passives unchanged (`replaces_small_normal = false`); conquered notables selectable via `timeless_choices` (`<Socket pobrTimeless="..."/>`), only unselected notables report `unresolved` |
| Undying Hate | Abyssal keystone swap, Tribute, seed notables | Fixed keystones, small-passive Tribute replacement, and attribute-node Tribute additions wired; conquered notables selectable via `timeless_choices`, unselected notables report `unresolved` |

In pinned PoB2 ([PassiveSpec.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Classes/PassiveSpec.lua), [TreeTab.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Classes/TreeTab.lua)), notable seed tables and `Find Timeless Jewel` are likewise disabled pending seed data. PoBR implements Circular Teachings' Dexterity accuracy removal via `NoDexBonusToAccuracy` even though that older PoB2 revision omitted parsing the line.

Unselected (`unresolved`) conquered notables cannot be auto-allocated or refunded by planners and retain diagnostics rather than pretending original passives apply. Limit-1 enforcement across multiple simultaneously equipped limited unique jewels is not yet checked. Search currently enumerates allocated standard tree sockets (special granted sockets calculate imported jewels but are not yet enumerated in search UI).

Code entry points: `pobr-build::jewel_tree`, `pobr-tree::allocation`, `crates/pobr-build/tests/skills/passive_jewels.rs`, `web/src/lib/tradeOptimizer.ts`.
