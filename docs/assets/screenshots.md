# Live UI Screenshots

The screenshots listed here were captured on **2026-10-30 (UTC)** from [pobr.win](https://pobr.win) running **v0.0.43** with game data **0.5.5.4.2**, Simplified Chinese UI, dark theme, default 16 px font size, and desktop viewport **1686 × 839 px**.

No page content or calculated values were altered—import, navigation, display settings, and item comparison ran directly in the app. Screenshots preserve "uncalculated" and "partial" notices; displayed numbers do not claim full mechanic verification.

## Views

| Screenshot | Route and State |
| --- | --- |
| [Equipment overview](equipment.png) | `/items`, default grouped view showing gear slots and item library |
| [Skills and supports](support-upgrades.png) | `/skills`, Frost Bomb group selected showing gems, level/quality, and support controls (no support optimization run) |
| [Passive tree](passive-tree.png) | `/tree`, allocated nodes visible, heatmap off, no route applied |
| [Item comparison](item-comparison.png) | `/trade`, example ring below pasted against both equipped rings (unapplied) |
| [Display settings](settings-live.png) | Top-bar **Settings** showing display modes, theme, language, and font size |
| [Equipment game-card mode](equipment-game-live.png) | `/items`, global Game Card mode inspecting body armour |
| [Calcs page](calcs-live.png) | `/calcs`, Game Card mode |
| [Config page](config-live.png) | `/config`, Game Card mode |

Root English and Chinese READMEs use the first four images.

## Input Provenance

The current images capture a June 2026 Frost Bomb sample. For future recaptures, import the [current-season Ice Nova sample](../../examples/reference-builds/current/builds/user-2026-12-14-sorceress-chronomancer-ice-nova-b3502949c4dc/meta.json) via its [build code](../../examples/reference-builds/current/builds/user-2026-12-14-sorceress-chronomancer-ice-nova-b3502949c4dc/code.txt) (regression sample, not a build guide).

Item comparison uses a synthetic demo item named `Documentation Example` (not a live listing or guaranteed roll combination) to illustrate full-text parsing and swap recalculation:

```text
Rarity: Rare
Documentation Example
Gold Ring
--------
Item Level: 80
--------
30% increased Rarity of Items found
--------
+100 to maximum Mana
+40% to Fire Resistance
+40% to Cold Resistance
+40% to Lightning Resistance
40% increased Energy Shield
```

## Recapture Checklist

1. Open `https://pobr.win` and note the top-bar app version and loaded data version.
2. Paste the sample build code in **Build Library**, import as a new build, and wait for calculation to finish.
3. Open each view above, waiting for transitions and comparison results before capturing.
4. Record exact dimensions, capture date, app version, data version, locale, and input provenance before updating READMEs.

Remember that `pobr.win` and `pobr-web.pages.dev` keep separate browser storage—importing on one does not populate the other.
