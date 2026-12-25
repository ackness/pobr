# RePoE Encyclopedia Unpacking Backlog

This backlog tracks **official client data tables** not yet unpacked in the
pinned PoBR `facts/*` snapshot (`data/1.0.0.5.3/`). Keeping all game data
extraction strictly inside `ackness/repoe` preserves PoBR's three-repo
ownership boundary (never deriving production tables from third-party wikis or
PoB2 Lua).

All existing PoBR AI-agent commands (`audit`, `what-if`, `verify`, `ablate`,
`solve`, `tree`, `lookup`, `ground`, `craft`, `regex`) already work 100%
offline against the current `data/1.0.0.5.3/` snapshot. Unpacking the tables
below in `ackness/repoe` will directly enrich those commands with zero CLI
redesign.

## Priority 1 — Directly enhances existing `pobr` solvers & lookups

| Priority | Target domain | GGG `.datc64` / client sources | Consumer in `pobr` |
| --- | --- | --- | --- |
| P1 | **Exact 3-Emotion Instill (Anoint) Recipes** | `BlightCraftingRecipes.datc64`, `BlightCraftingItems.datc64`, `BlightCraftingResults.datc64` (Distilled Emotion triples -> `PassiveSkills` notable) | `pobr solve instill` can display exact 3-emotion recipes alongside engine DPS/EHP delta and `pobr econ price` cost |
| P1 | **Official GGG Keyword Popups / Glossary** | `KeywordPopups.datc64` (EN + `zh-CN` / `zh-TW` via `poe2-zh-cn-stats`) | `pobr ground` and `pobr lookup mechanism` can quote verbatim official in-game mechanic prose |
| P1 | **Vaal Corruption & Sanctified Enchant Pools** | `Mods.datc64` (`GenerationType == 5` Vaal implicits + corruption outcome weights) | `pobr craft odds --lever vaal` and corruption risk calculators |
| P1 | **Omen Crafting Modifiers & Rules** | `Omen*` / `CurrencyItems.datc64` + tiered Exalt/Chaos `MinModLevel` columns | Replace hardcoded default `greater=35 / perfect=50` floor hints in `pobr craft odds` with data-driven patch-exact floors |

## Priority 2 — Endgame mapping, Atlas & progression encyclopedia

| Priority | Target domain | GGG `.datc64` / client sources | Consumer in `pobr` |
| --- | --- | --- | --- |
| P2 | **Waystone / Endgame Map Mod Table** | `Mods.datc64` (`Domain == Area / Waystone`), `MapTier*` | Data-driven `pobr regex waystone` hazard corpus auto-updated on every patch instead of curated constants |
| P2 | **Atlas & League Mechanic Passive Trees** | `AtlasSkillGraphs` / `PassiveSkillTrees.datc64` non-character trees | Future `pobr lookup atlas` and Atlas tree pathing |
| P2 | **Campaign Permanent Quest Rewards** | `QuestRewards*` / permanent Spirit, Life, Resist, and Skill-Point bonuses across Acts | `pobr audit` can verify whether permanent campaign Spirit/Resist bonuses are accounted for |
| P2 | **Pinnacle & Endgame Boss Drop Pools** | `Boss*` / `UniqueDrop*` / `WorldAreas.datc64` | `pobr lookup unique` source provenance and SSF farm targeting |

## Ownership reminder

1. Unpack raw tables cleanly in `ackness/repoe` (`facts/<patch>-<n>`).
2. Publish localized strings in `ackness/poe2-zh-cn-stats` (`locale/<patch>-<m>`).
3. Adapt and adopt into `ackness/pobr` via `tools/pobr-pack` + `mise run data:adopt`.
