# PoBR User Guide

## Import and evaluate a build

1. Copy your export code from Path of Building 2.
2. In **Overview**, select **Import PoB2**, paste the code, and choose **Import & Evaluate**.
3. Review the class, main skill, and unmatched item line count in the import summary. Check the results rail for the calculated metrics and **Coverage Gate** for missing mechanics.

Use the workbench with a configured engine. If it shows **Offline** or HTTP 503, open **Theme & Layout** and check **Engine API Endpoint**. Leave it blank when the workbench and API share an origin. Reference builds appear when the preview host provides them.

## Edit and compare

**Skills** exposes skill multipliers and support candidates. **Items & Bases** edits base-item IDs, and **Passives** edits node IDs. In **Config**, set the enemy and combat conditions for the encounter you want to compare.

In **Tree → N-Point Route**, choose a metric and **Refund** to compare connected branches by the change per point. **Reallocate** searches for a net gain with exactly the same number of shared points removed and added. The search samples routes and may miss a better combination. Select a row to center it. Dashed amber marks (−) show refunds, solid green marks (+) show additions, and the dashed blue line previews the hovered path. Apply the preview to save it as one undoable edit.

In **Tree → Jewels**, select a radius jewel. Violet circles show equipped ranges. The table counts allocated and total nodes by type. Select a socket ID to preview a dashed comparison circle without changing equipment. From Nothing uses its named keystone as the center. Counts describe geometry only and do not predict Timeless Jewel seed effects.

In **Config → Quest Rewards**, toggle campaign rewards and Expedition logbook boons or choose one effect per quest. Imported choices use the same controls. PoB2 configuration sets default omitted campaign checkboxes to on when the tree has no reward nodes. Clearing the tree preserves these rewards.

For a trial change, stage an operation in **Config** and select **Simulate What-If**. Read the before and after results, and check whether the simulation reports incomplete coverage before choosing **Apply to Baseline**. **JSON → Export .json** downloads the editor buffer as written; select **Revert** first if you want to export the currently applied `BuildSpec`.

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
