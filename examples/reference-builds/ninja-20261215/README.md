# December 15, 2026 poe.ninja corpus

This opt-in diagnostic corpus comes from a user-supplied poe.ninja capture of
Conquerors of Wraeclast. It contains 53 selected builds across 10 ascendancies.
The archive contains 63 PoE2 builds with `Spec.treeVersion=1_0`. The exporter
writes `Build.targetVersion=0_1`. The exact poe.ninja client patch is unknown.
The [32 default reference builds](../current/builds/)
continue to serve as the L2 and L3 regression corpus.

## Rebuild locally

From the repository root, pass the supplied ZIP as `ARCHIVE` and choose a new
output directory under `.cache/`. The staging script pins the archive digest,
checks its inventory and CRCs, and decodes each build code in memory. It checks
the XML bytes, recorder metadata, league and source identities against the archive
index. It assigns local build IDs from the sorted archive directories and keeps
the original build-code content for parity. All generated files belong in private
local storage.

```bash
mise exec -- python3 -I -B examples/reference-builds/ninja-20261215/stage.py \
  "$ARCHIVE" .cache/ninja-1215/rebuilt
```

`validation.json` records decisions against the 32 current builds (validated
against `current/validation.json`). Against the initial 21 current builds, code
hashes, XML hashes and calculation input fingerprints had no matches, while ten
archived builds shared an ascendancy and multiple rare item identities with
existing builds. The matching slots or jewel sockets have the same rare names and bases
and at least three matching item lines. At least one rare item per pair has
identical full text. This similarity heuristic places probable alternate
snapshots under `excluded/`, which can be passed directly to `accuracy` or `triage`.
The old corpus has redacted character identity. Similar trees, skills or common
items alone leave a sample eligible.

## Run the corpus

Use the prepared runtime data matching the active lock. For this capture the
measured runtime was `1.0.0.2.5`. Put the pinned PoB2 checkout under `vendor/`
and configure a compatible LuaJIT as described in the [oracle setup](../../../tools/pob2-oracle/README.md).
The [reference pin](../../../devs/reference-sources.json) is PoB2 `0.26.0`,
commit `3d6df1a6600976d50131baa5698e606f31e51db5`.

```bash
export POBR_DATA_ROOT="$PWD/data"
mise exec -- cargo build --locked -p pobr-parity
export POBR_BIN="$PWD/target/debug/pobr-parity"
ROOT=.cache/ninja-1215/rebuilt
mise exec -- "$POBR_BIN" calculate-build --file "$ROOT/builds/ninja-02/code.txt" --json
mise exec -- "$POBR_BIN" accuracy "$ROOT/builds"
mise exec -- python3 -m devtools diag triage "$ROOT/builds" --jobs 4 --json "$ROOT/triage.json"
```

To reuse a `pobr-parity` binary built from the same PoBR revision, assign its
absolute path to `POBR_BIN` and skip the Cargo command.

After building the Web client, run the WASM import and display checks on
both sets. Each enabled effect is evaluated independently. Static thorns
and explosion events are counted separately from skills with a rate.

```bash
mise exec -- node web/scripts/display-audit.mjs --strict --skill-metrics \
  --json "$ROOT/display.json" "$ROOT/builds" "$ROOT/excluded"
POBR_NINJA_1215="$PWD/$ROOT" mise exec -- pnpm --dir web run test:wasm-contract
```

Inspect `results[].skillMetrics` for the calculated, event and failure counts.
Untranslated text and unsupported modifiers are reported separately from
calculation errors.

`accuracy` and `triage` compare the saved XML `PlayerStat` and `MinionStat`
values. `triage` recalculates those builds with the PoB2 pin. Use these runs to
identify calculation differences for investigation.

## poe.ninja values

Each local `meta.json` retains the capture time, build-code and XML hashes, and
SHA-256 of the companion `stats.json`. The separate `ninja-reference.json`
retains `defensiveStats` and `skills` from that member. The archive digest,
local ID, and the two member hashes let a reader verify the source offline.
The skill mapping matches the selected XML socket group's ordered gem names and
looks for a unique DPS row with the main gem's name within that group. The XML
socket group is one-based. The `ninja_group_indices` and `[group, row]` pair in
`ninja_dps_row` are zero-based. A `null` row leaves the corresponding DPS
unassigned. Intimidate, Purity of Ice and Malice have no mapped DPS row.

For `ninja-59`, the Despair socket group selects `mainActiveSkill=3` and contains
the enabled support `SupportDoedresUndoingPlayer`. The staging script records the
granted effect ID `ChaosFrogExplosionPlayer` and maps the row named Dark
Consequences within the same group. The original XML gem name remains Despair.
After triage, check the selected IDs and their display name against the current data.

```bash
jq -e 'any(.results[]; .build == "ninja-59" and
  .main_skill == "ChaosFrogExplosionPlayer" and .pob2_main_skill == .main_skill)' "$ROOT/triage.json"
jq -e 'any(.[]; .id == "ChaosFrogExplosionPlayer" and .displayed_name == "Dark Consequences")' \
  "$POBR_DATA_ROOT/$(cat "$POBR_DATA_ROOT/CURRENT")/base/granted_effects.json"
```

| poe.ninja field | Comparable XML field and unit |
| --- | --- |
| `life`, `energyShield`, `mana`, `spirit` | `Life`, `EnergyShield`, `Mana`, `Spirit` in points |
| `armour`, `evasionRating` | `Armour`, `Evasion` in rating points |
| `*Resistance`, `blockChance` | `*Resist`, `EffectiveBlockChance` in percentage points |
| `lifeRegen` | `LifeRegenRecovery` in points per second, rounded down |
| `effectiveHealthPool`, `*MaximumHitTaken` | `TotalEHP`, `*MaximumHitTaken` in damage units |
| Skill `dps`, `dotDps` | `TotalDPS`, `TotalDotDPS` in damage per second, rounded down |
| Skill `rate`, `critChance`, `critMultiplier`, `hitChance` | `Speed` in actions per second, `CritChance` and `HitChance` in percentage points, `CritMultiplier` as a multiplier |
| Skill `aoeRadius`, `cooldown` | `AreaOfEffectRadiusMetres` in metres and `Cooldown` in seconds |

Use `MinionStat` for the selected Wardbound Minions damage rows. In this capture,
poe.ninja uses `2147483647` for the infinite chaos max hit and `100` for chaos
resistance when chaos immunity applies. Keep unassigned and absent values empty.
The exact matches and systematic rounding between the captured metrics and XML
indicate a shared calculation source for the mapped rows. Count them as a
single reference observation. The additional poe.ninja fields retain their
original units and are available for inspection when their meaning is confirmed.
