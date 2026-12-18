# pobr schemas: CSV columns, JSON contracts, errors, and exit codes

## Default CSV tables (`--format auto` / `--csv`)

- `pobr data locales`:
  `code,role,templates,fallback,chain`
- `pobr build workspace list`:
  `build_id,build_name,active_build,stage_id,stage_name,active_stage,level,class,ascendancy,data_version,drafts`
- Key-value commands with `--csv` (`data info`, `data verify`, `build show`):
  `key,value`

All CSV follows RFC-4180 quoting (`"`, `,`, `\n`, `\r` escaped with doubled `""`).
Pass `--json` (or `--compact`) to any command for full JSON output.

## Error envelope (stderr) and exit codes

`data`/`build` subcommands and any command invoked with `--json`/`--compact`
emit a single JSON object on stderr matching `pobr_build::api::ApiError`:

```json
{"code":"bad_request","message":"unknown equipment slot: ring9","slot":"ring9"}
```

`slot` is omitted when not applicable.

| Exit | Codes | Meaning |
| ---: | --- | --- |
| `0` | — | Success |
| `1` | `internal` | Unexpected calculation, I/O, or serialization error |
| `2` | `bad_request`, `usage`, `unknown_language` | Invalid flags, schema violation, invalid class/slot/name |
| `3` | `decode_error` | Corrupt PoB code, XML, JSON, `.build`, or WeGame input |
| `4` | `data_not_found`, `not_initialized`, `unknown_tree_version`, `tree_version_mismatch` | Missing/invalid game data or unsupported tree |
| `5` | `network_error`, `upstream_error` | Reserved for network/upstream failures |

## `.pobr.json` (`SavedSession` v1)

Exact schema shared with `pobr.win`:

```json
{
  "version": 1,
  "data_version": "1.0.0.5.3",
  "state": {
    "pobCode": null,
    "treeVersion": "1_0",
    "character": {"level": 90, "class_name": "Ranger", "ascendancy_name": "Deadeye"},
    "allocatedNodes": [],
    "attributeChoices": {},
    "variantOverrides": {},
    "weaponSwap": null,
    "socketGroups": [],
    "items": [],
    "flasks": [],
    "limbs": [],
    "jewels": [],
    "equipmentJewels": [],
    "tattooRunes": {},
    "annotations": {},
    "params": {"config_inputs": {}}
  },
  "notes": ""
}
```

Optional `state` fields preserved losslessly: `plannerSource`,
`sourceBackfillComplete`, `squireItems`, `beastCompanion`. Optional `params`
fields: `main_socket_group`, `enemy_tier`, `extra_modifiers`,
`custom_modifier_blocks`, `party`.

## `BuildWorkspace` v1

```json
{
  "version": 1,
  "activeBuild": "<build-id>",
  "builds": [
    {
      "id": "<build-id>",
      "name": "My Build",
      "activeStage": "<stage-id>",
      "stages": [{"id": "<stage-id>", "name": "", "saved": {"...": "SavedSession v1"}, "drafts": {}}],
      "baseline": {"saved": {"...": "SavedSession v1"}, "recordedAt": 1700000000000}
    }
  ]
}
```

Web backup files wrap this as `{ ...activeStage.saved, "workspace": { ... } }`;
`pobr build workspace` reads and preserves either form.

## Mandatory calculation diagnostics

Every `calculate-build` JSON report includes:
- `data_version` and `provenance` (`engine_version`, `data_version`, `data_sha256`)
- `unsupported_modifiers`: string[] (lines the engine could not model)
- `missing_items`: `{item_id, used_in, name, reason}[]` (unreadable gear skipped)
- `tree_version`: `{build_tree_version, unknown_node_count, unknown_nodes}`
