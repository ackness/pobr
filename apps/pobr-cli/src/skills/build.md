# pobr build: stateful .pobr.json sessions, loadouts, and workspaces

`pobr build` manages `.pobr.json` (`SavedSession` v1), `pobr-build` exports,
and `BuildWorkspace` JSON files using the exact schema of `pobr.win`. All
in-place writes are atomic (temp file + rename) and preserve the document's
wrapper shape, with `-o/--out <PATH>` and `--dry-run` support.

Target order: positional `[BUILD]` -> `-b/--build <TARGET>` -> `POBR_BUILD` -> pinned default (`pobr build use <PATH>`, stored in `${XDG_CONFIG_HOME:-$HOME/.config}/pobr/active-build`). Positional, `-b`, and `POBR_BUILD` are one-shot/per-shell overrides and never overwrite the pinned default.

## Pinning a default build and checking status

```sh
pobr build use hero.pobr.json          # Pin canonical path as default target
pobr build status                      # Show active target, source, character & counts
pobr build status --calc               # Also run calc (DPS/minion_dps/Life/ES/EHP/resists)
pobr build status other.pobr.json      # Inspect another build one-shot without changing pin
pobr build unuse                       # Clear pinned default (idempotent)
```

## Create, import, inspect, notes, and export

```sh
pobr build new --class Ranger --ascendancy Deadeye --level 90 -o hero.pobr.json --use
pobr build import share_code.txt -o hero.pobr.json --use --calc
pobr build import wegame.json --lang zh-CN -o hero.pobr.json --calc
pobr build show
pobr build show -b hero.pobr.json --full
pobr build notes --set "League starter; check mana sustain"
pobr build export --format code
pobr build export --format pobr -o copy.pobr.json
pobr build export --format build-file --name Hero -o hero.build
```

## Patch and character updates

```sh
pobr build patch -b hero.pobr.json '{"op":"config_input","key":"usePowerCharges","value":true}'
pobr build patch -b hero.pobr.json --file patch.json --dry-run
pobr build set-character -b hero.pobr.json --level 95 --class Ranger --ascendancy Deadeye
```

## Loadouts (`pobr build loadout`)

```sh
pobr build loadout list -b hero.pobr.json
pobr build loadout copy "Bossing" -b hero.pobr.json
pobr build loadout switch 0 -b hero.pobr.json
pobr build loadout rename "Mapping" --target 0 -b hero.pobr.json
pobr build loadout delete 1 -b hero.pobr.json --dry-run
```

`loadout list` emits RFC-4180 CSV `index,name,active` by default (`--json` adds
`tree`/`item`/`skill`/`config` set indices).

## Multi-build workspaces (`pobr build workspace`)

```sh
pobr build workspace list -b workspace.json
pobr build workspace select -b workspace.json Starter --stage Act10
pobr build workspace add -b workspace.json --name "Endgame" --from hero.pobr.json
pobr build workspace dup -b workspace.json Starter --name "Bossing"
pobr build workspace rename -b workspace.json --stage --name "Maps"
pobr build workspace rm -b workspace.json Bossing
```
