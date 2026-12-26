# PoBR User Guide

## Import and evaluate a build

1. Copy your export code from Path of Building 2.
2. In **Overview**, select **Import PoB2**, paste the code, and choose **Import & Evaluate**.
3. Review the class, main skill, and unmatched item line count in the import summary. Check the results rail for the calculated metrics and **Coverage Gate** for missing mechanics.

Use the workbench with a configured engine. If it shows **Offline** or HTTP 503, open **Theme & Layout** and check **Engine API Endpoint**. Leave it blank when the workbench and API share an origin. Reference builds appear when the preview host provides them.

## Edit and compare

**Skills** exposes skill multipliers and support candidates. **Items** lets you change equipment. **Tree** lets you edit passives and socket jewels. In **Config**, set the enemy and combat conditions for the encounter you want to compare.

For a trial change, stage an operation in **Config** and select **Simulate What-If**. Read the before and after results, and check whether the simulation reports incomplete coverage before choosing **Apply to Baseline**. **JSON → Export .json** downloads the editor buffer as written; select **Revert** first if you want to export the currently applied `BuildSpec`.

## Compare equipment

- In **Items**, choose a metric under **Unequip impact**. Each row shows the change after removing that piece alone. A positive value means the metric improved. Select a row to inspect the slot. A dash means the metric is unavailable in this scenario.
- **Uniques** combines eight fixed examples from patch 1.0.1.2.2 with unique items in the vault. Adjust the sample roll, expand an item to inspect it, and save it or equip it. For other items, use **Trade** with **Uniques only**. **Swap Base** and **Edit Mods** let you build a custom item. Pick a prefix or suffix, an eligible tier and roll, then add a rune and preview before applying edits.
- **Trade** accepts one item, an array or a fetch response containing item details (up to 30 items and 1 MB). Search IDs alone have no item stats. Each replacement is compared with the same equipped build. The resistance target defaults to 75% and can be changed. Requirements show the old and new item values when supplied. A dash means the requirement was unavailable. The comparison does not certify that the character meets those requirements.
- For a live search, select a realm, load or enter a league, then choose optional price and stat filters. **Jewel search** lets you save results for **Tree**. Anonymous searches fetch up to ten items. Access challenges and rate limits stop the request. You can still paste a result from the official site.

Treat incomplete comparisons as estimates. The engine can supply base implicits itself. In that case the preview skips separate implicit rolls to avoid counting the same bonus twice. Unresolved lines and conditional effects can also be excluded.

## Read calculation coverage

The preview implements part of the PoE2 ruleset. An import can succeed while leaving item lines, skills, or effects unresolved. Treat numbers from incomplete evaluations as partial estimates, and check both the baseline and the candidate before interpreting a ranking or what-if delta.

`coverage_gate` lists unsupported and ambiguous inputs. Its counters describe what reached the engine. Check the import summary separately for unmatched item lines. The draft's [parity status](https://github.com/ackness/pobr/pull/604) describes known gaps.

## Use the CLI

After [building the CLI](developer-guide.md#toolchain-and-pack-inputs), invoke the built binary directly (for example `./target/debug/pobr`, or `cargo run --locked -p pobr --`):

```sh
./target/debug/pobr --skill list
./target/debug/pobr --skill calc
./target/debug/pobr doctor --pack game-pack.json
```

Pass `--json` on calculation commands for machine-readable reports. The [developer guide](developer-guide.md#try-a-session) shows a complete session example.
