# PoBR User Guide

## Import and evaluate a build

1. Copy your export code from Path of Building 2.
2. In **Overview**, select **Import PoB2**, paste the code, and choose **Import & Evaluate**.
3. Review the class, main skill, and unmatched item line count in the import summary. Check the results rail for the calculated metrics and **Coverage Gate** for missing mechanics.

For local calculations, leave **Theme & Layout → Engine API Endpoint** blank. This runs the WASM engine. The optional HTTP adapter does not provide batch evaluation.

## Edit and compare

**Skills** exposes skill multipliers and support candidates. **Items & Bases** edits base-item IDs, and **Passives** edits node IDs. In **Config**, set the enemy and combat conditions for the encounter you want to compare.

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
