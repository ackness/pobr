# PoBR User Guide

## Import and evaluate a build

1. In **Build Library**, choose **New Build** or **Replace current stage**.
2. Paste a PoB2 code, share link, WeGame bundle or in-game Build Planner v1 JSON. Choose **Open .build or JSON** to read a local file.
3. Review the class, main skill and unmatched item count. Check **Coverage Gate** for missing mechanics.

For local calculations, leave **Theme & Layout → Engine API Endpoint** blank. This runs the WASM engine. The optional HTTP adapter does not provide batch evaluation.

With the local WASM engine, **Copy PoB2 code** shares the current stage including notes, skill groups, equipment text, jewel sockets, passive choices and encounter settings. PoBR stores extra calculation inputs in a `PoBR` XML section. Other tools may discard that section when saving. Use English item text for interoperability with PoB2.

**Export .build** downloads a game plan. The format carries passive and gem IDs, weapon sets and inventory recommendations. The character starts at level 1. Select the class after importing a plan without an ascendancy. Gem level and quality default to 1 and 0 unless a hint such as `Level 18, 12% Quality` specifies them. Equipment suggestions stay in the file and do not contribute stats. Check the export warning for omitted variants, jewels and unsupported gems.

## Edit and compare

**Skills** exposes skill multipliers and support candidates. **Items & Bases** edits base-item IDs, and **Passives** edits node IDs. In **Config**, set the enemy and combat conditions for the encounter you want to compare.

In **Tree → N-Point Route**, choose a metric and **Refund** to compare connected branches by the change per point. **Reallocate** searches for a net gain with exactly the same number of shared points removed and added. The search samples routes and may miss a better combination. Select a row to center it. Dashed amber marks (−) show refunds, solid green marks (+) show additions, and the dashed blue line previews the hovered path. Apply the preview to save it as one undoable edit.

In **Tree → Jewels**, select a radius jewel. Violet circles show equipped ranges. The table counts allocated and total nodes by type. Select a socket ID to preview a dashed comparison circle without changing equipment. From Nothing uses its named keystone as the center. Counts describe geometry only and do not predict Timeless Jewel seed effects.

In **Config → Quest Rewards**, toggle campaign rewards and Expedition logbook boons or choose one effect per quest. Imported choices use the same controls. PoB2 configuration sets default omitted campaign checkboxes to on when the tree has no reward nodes. Clearing the tree preserves these rewards.

For a trial change, stage an operation in **Config** and select **Simulate What-If**. Read the before and after results, and check whether the simulation reports incomplete coverage before choosing **Apply to Baseline**. **JSON → Export .json** downloads the editor buffer as written; select **Revert** first if you want to export the currently applied `BuildSpec`.

## Inspect damage and sources

In **Calcs → Full DPS**, check the enabled damage groups to include. Imported PoB2 selections are preserved. Changing a checkbox leaves the calculated skill unchanged and supports undo and redo. The total sums the engine’s Combined DPS for the selected groups on the current weapon set. It excludes minion DPS and does not simulate rotations or shared ailment limits. Hit and ailment columns do not necessarily add up to Combined DPS.

In **Calcs → Attribution**, expand an equipment slot, the passive tree, a support, a buff or a jewel to inspect resolved stats and unsupported inputs. Each delta is the engine’s result after removing that source alone, minus the current value. A negative delta means a loss. The tree comparison keeps occupied jewel sockets allocated. Effects can overlap, so do not sum these deltas. Sources without a removal operation show diagnostics only.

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
