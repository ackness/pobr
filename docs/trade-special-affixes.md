# Special Affixes in Weighted Trade Search

Trade search scores represent the official trade query's weighted Sum—not raw DPS. PoBR estimates each trade stat weight by swapping affixes and recalculating the build, then scores your current item with the exact same weights. Always paste the full listing into item comparison before purchasing.

## Data Sources

`overlay/trade_catalog.json` currently stays on the pinned `compat_seed` (its source revision is recorded in `_meta.vendor_commit`; originally implemented against `ce566eac45ea8a86477f513c7ee65a1ebe60014e` `TradeQueryGenerator.lua`, `ModItem.lua`, `ModVeiled.lua`, `ModCorrupted.lua`, `ModJewel.lua`, `Essence.lua`, and `TradeSiteStats.lua`).

Alongside normal spawn weights, PoB2 covers Perfect Essences, Genesis Tree crafts, and rune/influence pools, but lacks Alloy category overrides. PoBR reads game `EssenceMods`, `Essences`, and `EssenceTargetItemCategories` (including real `OutcomeMods` replacements and corrupted essences) published by RePoE, preserving modifier ID, source kind, item classes, required level, stat IDs, and value ranges in `trade_crafting_sources.json`; game recipe classes supersede PoB2 essence fallbacks.

For example, `AlloyCastSpeedDamageAsExtraColdHybridOneHand1` belongs to Wand/Focus while `AlloyCastSpeedDamageAsExtraColdHybrid1` belongs to Staff—both have zero normal spawn weight yet appear in item search, and categories are never guessed from names or applied to all weapons.

## Search and Scoring Rules

- `mods` holds the normal affix pool; optional `search_mods` appends alloy, essence, desecrated, breach, influence, and corrupted sources with category limits (legacy catalogs lacking `search_mods` still load).
- Each official trade hash recalculates once and emits one weight. Distinct hashes on a hybrid mod are independent stats; multiline exports sharing one hash merge and count once (`source_lines` also matches wrapped lines on equipped items).
- One variable placeholder uses its value, two use their mean, and zero uses presence `1`; fixed condition numbers are excluded via `value_indices`. Templates with `>2` variable placeholders or mismatched numeric shapes are excluded rather than guessed.
- `trade_line` retains official wording (including inverted wording/signs relative to PoB exports), matching both forms to the same ID and value. `|<option>` suffixes denote discrete options—never aliases—so queries and scoring preserve full IDs (e.g. Medium/Large/Very Large jewel radii match separately).
- Crafted, fractured, and desecrated explicits all map to `explicit.stat_*` without duplicate per-source entries; corruptions map to `enchant.stat_*`; rune enchants stay separate from ordinary implicits; passive-allocating enchants use their own trade IDs.
- Removing a hybrid stat deletes all associated lines, and deleting an implicit-counted enchant updates `Implicits:` so the next explicit never shifts into an implicit.

The current item's minimum score uses the **final emitted query weights** (after rounding and the 32-filter cap). When only part of the equipped item's lines match, PoBR still sets the minimum score from the recognized subset and displays a `partial-current-score` warning: because all emitted weights are positive, the recognized sum is a valid lower bound on the full matchable score (formula: `max(0, ceil((score - 1e-9) * 1000) / 1000)`, shipped in [#170](https://github.com/ackness/pobr/pull/170); see [tradeOptimizer.ts](../web/src/lib/tradeOptimizer.ts)).

Like PoB2, PoBR leaves PoE2 pseudo-stat mappings empty (pseudo totals can mix socketable contributions) and keeps namespaced hashes directly.

## Calculation Support Boundaries

Special affixes probe by adding/removing lines on blank and current items just like ordinary affixes. If unsupported-modifier diagnostics change during a probe—or removing an unknown line suddenly lets remaining lines inject—that probe is rejected to prevent inflated weights. Parsing alone never proves impact; zero weight does not prove an affix is useless in game, and trigger rates/stacks are never fabricated to force positive scores.

Pinned vendor `ModItem.lua` lacks `AlloyPuppetMasterChance1` and `EssenceGrantedPassive`, which PoBR resolves via unambiguous GGG stat IDs and official trade entries (unknown composite transforms remain unmapped; the current recipe pack has zero unmapped modifier IDs):

| Source | Search Mode and Limits |
| --- | --- |
| `AlloyPuppetMasterChance1` | Sceptre, level 25, 30–50% Surpassing Chance for Puppet Master stack on Command (`explicit.stat_2840930496`). Neither engine simulates trigger/stack uptime—exposed only as an optional required filter clearly labeled unmodelled, with no DPS weight |
| `EssenceGrantedPassive` | Body Armour, level 1; `[0, 0]` is a dynamic passive reference, not zero value. The `0.5.5.4.2` `compat_seed` catalog validates 875 historical `Allocates <name>` candidates (`explicit.stat_2954116742|<node>`, value 1) against `TreeData/0_5/tree.lua`—a trade candidate list, not crafting odds or full-support certification |

Passive-allocation probes use `GrantedPassive` (deduplicating already allocated/granted notables, replacing only the target slot's grant while preserving anoints on other slots), completing required single-stat probes before budgeted combination searches while preserving batching, progress, and cancellation. Reference combination search and the manual affix editor still use only base-compatible ordinary prefix/suffix pools—special catalogs are not crafting simulators and never certify multi-craft legality, cost, or market optimality.

## Data Import and Verification

`ackness/repoe` publishes neutral `crafting.json` (`repoe-native-crafting-facts/v1`) from client `BaseItemTypes`, `ItemClasses`, `Mods` (`Stat1`–`Stat8`, `StatNMin/Max`, hardmode channel), `Stats`, `Essences`, `EssenceTargetItemCategories`, and `EssenceMods` inside `facts/<patch>-<n>`. Under v3, `tools/pobr-pack` (`tools/pobr-pack/src/projections/crafting_catalog.rs`, implementing the policy in [RePoE's crafting catalog contract](https://github.com/ackness/repoe/blob/master/RePoE/docs/release/pobr_crafting_catalog.md)) projects `overlay/trade_crafting_sources.json` (`pobr-trade-crafting-catalog/v1`) into the runtime snapshot.

`Mod`, `DisplayMod`, ordered `OutcomeMods`, and original weights stay distinct; PoBR's policy prefers non-empty `OutcomeMods` over `Mod` (never substituting `DisplayMod`), retains zero/negative bounds on recognized slots, and records null-stat non-zero raw values and unprojected hardmode entries in diagnostics (e.g. `AlloyBallistaLimit1` `-20/-20` stays explicitly unexpressed rather than faked as effectless). Legacy raw extractors have been removed.

```sh
mise run data:prepare
mise run web test src/lib/tradeCatalog.test.ts src/lib/equipmentScore.test.ts src/lib/tradeOptimizer.test.ts
```

Note that `trade_catalog.json` (from `compat_seed`) is still PoB2-derived compatibility data whose text-to-trade-hash mapping is not yet regenerated purely from client facts.
