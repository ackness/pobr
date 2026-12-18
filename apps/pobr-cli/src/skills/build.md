# pobr build: stateful .pobr.json files and workspaces

`pobr build` manages `.pobr.json` (`SavedSession` v1) and `BuildWorkspace` JSON
files using the exact schema of `pobr.win` for lossless round-trip interchange.
All in-place updates write atomically (temp file + rename) and support
`--dry-run` and `-o/--out <PATH>`.

Target selection for `show`, `export`, `notes`, and `workspace`:
positional `[BUILD]` -> `-b/--build <TARGET>` -> `POBR_BUILD` env var.
Use `-` to read from stdin.

## Create and import

```sh
# Blank build (validates class/ascendancy when data is available)
pobr build new --class Ranger --ascendancy Deadeye --level 90 -o hero.pobr.json

# Import offline sources: PoB2 share code, .pobr.json, .build planner file, WeGame JSON, or stdin '-'
pobr build import share_code.txt -o hero.pobr.json
cat share_code.txt | pobr build import - -o hero.pobr.json
pobr build import planner.build -o hero.pobr.json
pobr build import wegame.json --lang zh-CN -o hero.pobr.json
```

Omit `-o/--out` to emit the resulting `.pobr.json` (`SavedSession` v1 JSON)
directly on stdout.

## Inspect, edit notes, and export

```sh
pobr build show -b hero.pobr.json               # concise structured summary
pobr build show -b hero.pobr.json --csv         # key,value CSV summary
pobr build show -b hero.pobr.json --json        # full summary JSON
pobr build show -b hero.pobr.json --full        # raw SavedSession v1 JSON

pobr build notes -b hero.pobr.json              # read notes (--json includes annotations)
pobr build notes -b hero.pobr.json --set "Updated bossing notes"
pobr build notes -b hero.pobr.json --file notes.md --dry-run

# Export to PoB2 share code, .pobr.json, or Build Planner v1 .build
pobr build export -b hero.pobr.json --format code             # raw share code (pipeable)
pobr build export -b hero.pobr.json --format code --json      # {"format":"code","code":"..."}
pobr build export -b hero.pobr.json --format code -o hero.code.txt
pobr build export -b hero.pobr.json --format pobr -o copy.pobr.json
pobr build export -b hero.pobr.json --format build-file --name "Hero" -o hero.build
```

Annotations stored in `state.annotations` round-trip automatically inside the
`===== PoBR Annotations =====` section of PoB `<Notes>`. When `state.pobCode`
is present, `--format code` merges edits into the active set while preserving
other loadouts.

## Multi-build workspaces (`pobr build workspace`)

Accepts both bare `BuildWorkspace` JSON and `pobr.win` workspace backup
envelopes (`{ ...activeSaved, workspace }`), preserving the input wrapper format
and keeping the active top-level session synced.

```sh
pobr build workspace list -b workspace.json                    # RFC-4180 CSV (--json / --text)
pobr build workspace select -b workspace.json "<build>" --stage "<stage>"
pobr build workspace add -b workspace.json --name "League Starter" --from hero.pobr.json
pobr build workspace dup -b workspace.json "<build>" --name "Bossing Variant"
pobr build workspace dup -b workspace.json --stage --name "Endgame Stage"
pobr build workspace rename -b workspace.json "<build>" --name "Main"
pobr build workspace rename -b workspace.json --stage --name "Act 10"
pobr build workspace rm -b workspace.json "<build>"
pobr build workspace rm -b workspace.json --stage "<stage>"
```

Removing the last remaining build in a workspace or the last remaining stage of
a build is rejected with exit code `2` (`bad_request`).
