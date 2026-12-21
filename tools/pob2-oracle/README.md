# pob2-oracle — Headless PoB2 Calculation Oracle

Bootstraps the vendored **PathOfBuilding-PoE2** (Lua) in headless mode, loads a build, and dumps PoB2's full calculation breakdown (intermediates + final outputs) as JSON. Used to pin down component-by-component discrepancies between PoBR and PoB2 and to serve as a continuous intermediate reference.

**Never modifies any vendored source**—it is a standalone wrapper that injects pure-Lua runtime libraries via `LUA_PATH`.

## Dependencies and Why `LUA_PATH` Is Needed

Running `luajit -e "dofile('HeadlessWrapper.lua')"` directly from `src/` fails on `require 'xml'`. This is **not** a missing native module: the PoB2 repo ships pure-Lua `xml`, `base64`, `sha1`, `dkjson`, and `lua-utf8` under `vendor/PathOfBuilding-PoE2/runtime/lua/`, which is simply outside the default `package.path` (PoB's own `.busted` config sets `lpath = "../runtime/lua/?.lua"`).

**Solution**: prepend `runtime/lua/` to `LUA_PATH`—no luarocks needed. `shim/` contains a pure-Lua `lua-utf8` ordered ahead of the vendor runtime to replace the platform-specific native module. `run-parsemod.sh` (used for modifier-audit comparison against PoB2) uses the same `LUA_PATH`; omitting `shim/` fails PoB2 bootstrap with `modLib.parseMod missing after bootstrap`. `HeadlessWrapper.lua` already stubs `lcurl.safe` as a no-op, so `lcurl` is not required.

From the repository root, run `mise run setup:oracle` to prepare both the pinned vendor checkout and the `+=`-capable LuaJIT automatically. The PoB2 repo, full commit SHA, and output protocol are pinned independently in [reference-sources.json](../../devs/reference-sources.json), never derived from the active game snapshot's parser metadata (`vendor/.pob2-version.txt` is only a local install record). The LuaJIT source pin lives in `devs/scripts/pob2-luajit.sh`; mise prepends `.cache/runtime/bin` to `PATH` and resolves the compatible runtime automatically (`POBR_LUAJIT` / `LUAJIT` remain available as explicit overrides), so no system LuaJIT install is required. `mise run status` checks status read-only without installing. Invoke the runners below through `mise exec --` so they inherit the exact same environment and Lua paths.

In a separate worktree, set `POBR_VENDOR_ROOT=/path/to/main/repo/vendor` to reuse an existing vendor checkout.

## Usage

```bash
# Run from the repository root:
mise exec -- bash tools/pob2-oracle/run.sh <decoded.xml> [out.json]

# Example: decode a current-season Ice Nova sample
mkdir -p .cache
mise exec -- cargo run -q -p pobr-cli -- decode-code "$(cat examples/reference-builds/current/builds/user-2026-12-14-sorceress-chronomancer-ice-nova-b3502949c4dc/code.txt)" > .cache/current-build.xml
mise exec -- bash tools/pob2-oracle/run.sh .cache/current-build.xml .cache/current-oracle.json
```

If `[out.json]` is omitted, JSON is written to stdout.

## Output Fields (JSON)

- `mainOutput`: All scalars from `build.calcsTab.mainEnv.player.output` (final PoB2 panel values: `AverageDamage`, `TotalDPS`, `CritChance`, `Speed`, `<Type>StoredCombinedAvg`, resistances, defences, etc.).
- `calcsOutput`: All scalars from `calcsEnv.player.output` (breakdown environment).
- `minionOutput`: All scalars from `mainEnv.minion.output` when a minion is active in `mainEnv`.
- `fullDPSSkills` / `calcsFullDPSSkills`: `mainOutput.SkillDPS` and `calcsOutput.SkillDPS` (per-skill Full DPS details).
- `intermediates`: Aggregated queries on the main skill's `skillModList`—per-type increased/more, conversions (`Convert_<From>To<To>`), gain-as-extra (`DamageGainAs_<To>`, etc.), and crit.
- `components`: `mainOutput[<Type>Min/Max/HitAverage]` (may be empty for some skill parts; check `StoredCombinedAvg`).
- `summedBase` / `conversionTable` / `damageAgg`: Conversion-chain intermediates (some visible only in `CALCS` env).
- `mainHandOutput` / `offHandOutput` / `calcsMainHandOutput` / `calcsOffHandOutput`: Per-hand outputs.
- `damageModList` / `critModList` / `defenceModList` / `auraEffectList` / `enemyMitigation` / `spiritReservations` / `spiritReservedBreakdown`: Per-source modifier and reservation lists for pinpointing discrepancies.
- `skillInfo`: Main active gem name, **effective level**, quality, and supports (useful for checking `+N` gem levels).

## Verification

Compare outputs against build reference values under the same data version and vendor pin, verifying the active main skill and calculation conventions. L2 native output snapshots are updated via `mise run snapshot:record`, and live comparisons run via `mise run triage` / `mise run compare`; do not hardcode pinned numbers in this README. PoB2 is a regression reference—game data and modifier wording define intended mechanics.

## Modifier Parsing Comparison

`run-parsemod.sh` feeds modifier lines into PoB2's vendored `parseMod` and writes JSONL per line to cross-check PoBR parsing:

```bash
echo "20% increased Fire Damage" | mise exec -- bash tools/pob2-oracle/run-parsemod.sh
mise exec -- bash tools/pob2-oracle/run-parsemod.sh --lines-file lines.txt > out.jsonl
```
