# pobr build: stateful .pobr.json sessions, loadouts, and workspaces

`pobr build` manages `.pobr.json` (`SavedSession` v1), `pobr-build` exports,
and `BuildWorkspace` JSON files using the exact schema of `pobr.win`. All
in-place writes are atomic (temp file + rename) and preserve the document's
wrapper shape, with `-o/--out <PATH>` and `--dry-run` support.

Target order: positional `[BUILD]` -> `-b/--build <TARGET>` -> `POBR_BUILD`.

## Create, import, inspect, notes, and export

```sh
pobr build new --class Ranger --ascendancy Deadeye --level 90 -o hero.pobr.json
pobr build import share_code.txt -o hero.pobr.json
pobr build import wegame.json --lang zh-CN -o hero.pobr.json
pobr build show -b hero.pobr.json
pobr build show -b hero.pobr.json --full
pobr build notes -b hero.pobr.json --set "League starter; check mana sustain"
pobr build export -b hero.pobr.json --format code
pobr build export -b hero.pobr.json --format pobr -o copy.pobr.json
pobr build export -b hero.pobr.json --format build-file --name Hero -o hero.build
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
