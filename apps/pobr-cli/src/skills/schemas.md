# pobr schemas: CSV columns, JSON contracts, errors, and exit codes

## Default CSV tables (`--format auto` / `--csv`)

- `pobr data locales`: `code,role,templates,fallback,chain`
- `pobr build workspace list`: `build_id,build_name,active_build,stage_id,stage_name,active_stage,level,class,ascendancy,data_version,drafts`
- `pobr build loadout list`: `index,name,active`
- `pobr calc run --csv`: `stat_id,label,value`
- `pobr calc compare`: `stat_id,label,build_a,build_b,delta,delta_pct`
- `pobr calc breakdown`: `source,category,value,note`
- `pobr calc descriptors`: `stat_id,label,section`
- `pobr calc attribution`: `source,kind,delta,pct`
- `pobr calc usage`: `slot,line,status,detail`
- `pobr calc skills`: `index,name,slot,enabled,main,dps,hit,crit,speed,mana_cost`
- `pobr tree show --csv`: `id,name,kind`
- `pobr tree search`: `id,name,kind,stats`
- `pobr tree jewel list`: `socket_id,name,base,rarity`
- `pobr tree power`: `rank,node_id,name,dps_pct,life_pct,ehp_pct`
- `pobr item list`: `slot,rarity,name,base,ilvl,runes`
- `pobr item fit`: `slot,fits,dps_pct,ehp_pct,reason`
- `pobr item edit-lines` (inspect): `index,end,kind,text`
- `pobr item flask list`: `index,active,name,base`
- `pobr item parse --csv`: `section,line,status`
- `pobr item classify`: `line,kind,sources,affix,tier,text`
- `pobr item unique list`: `name,base,category`
- `pobr skill list`: `group,slot,enabled,main,gems`
- `pobr skill compatible`: `group,compatible,gems`
- `pobr config list`: `key,value,default,label,section,applicable`
- `pobr optimize supports`: `rank,gems,dps,dps_pct,ehp,ehp_pct,feasible`
- `pobr optimize passives`: `rank,action,add_nodes,remove_nodes,points,dps_pct,life_pct,ehp_pct,feasible`
- `pobr optimize jewel-passives`: `rank,socket,jewel,add_nodes,remove_nodes,points,dps_pct,ehp_pct,feasible`
- `pobr optimize equipment`: `rank,slots,items,dps_pct,ehp_pct,life_delta,feasible`
- `pobr optimize gems`: `rank,group,gem,from_lvl,to_lvl,dps_pct`
- `pobr optimize affixes`: `rank,affixes,dps_pct,ehp_pct,score`
- `pobr optimize priority`: `rank,slot,gain_pct,top_affix,note`
- `pobr optimize variants`: `rank,label,dps,dps_pct,ehp,ehp_pct,life,es`
- `pobr trade weights`: `rank,stat_id,affix,weight,dps_pct,ehp_pct`
- `pobr trade score`: `rank,name,base,score,dps_pct,ehp_pct`
- `pobr debug wegame leagues`: `league_id,name_zh,name_en,server,mode`
- `pobr debug wegame build list`: `rank,class,level,main_skill,dps,summary,url`
- Key-value summaries with `--csv`: `key,value`

All CSV follows RFC-4180 quoting (`"`, `,`, `\n`, `\r` escaped with doubled `""`).
Pass `--json` or `--compact` to any command for full JSON output.

## Error envelope (stderr) and exit codes

All structured commands (and any command with `--json`/`--compact`) emit a
single JSON object on stderr matching `pobr_build::api::ApiError`:

```json
{"code":"bad_request","message":"unknown equipment slot: ring9","slot":"ring9"}
```

| Exit | Codes | Meaning |
| ---: | --- | --- |
| `0` | — | Success |
| `1` | `internal` | Unexpected calculation, I/O, or serialization error |
| `2` | `bad_request`, `usage`, `unknown_language` | Invalid flags, schema violation, invalid class/slot/URL |
| `3` | `decode_error` | Corrupt PoB code, XML, JSON, `.build`, or WeGame input |
| `4` | `data_not_found`, `not_initialized`, `unknown_tree_version`, `tree_version_mismatch` | Missing/invalid game data or unsupported tree |
| `5` | `network_error`, `upstream_error` | `--offline` block, HTTP 403/429, or upstream failure |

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
