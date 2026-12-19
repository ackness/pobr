# pobr debug: WeGame PoE2 debugging workflow

Core `pobr` commands are 100% offline. `pobr debug wegame` is the explicit
networked debug workflow for reproducing public WeGame PoE2 builds and checking
import warnings, unsupported modifiers, and item errors.

## Safety, privacy, and `--offline`

- **Global `--offline` hard-block:** passing `--offline` fails immediately with
  exit code `5` (`network_error`) before opening any socket.
- **Strict PII stripping:** `account_name`, `role_id`, and `role_name` are never
  emitted in CSV, text, JSON, or `--raw` output. Equipment/skill items are
  filtered through the exact calculation-only field allowlist.
- **Transport safety:** HTTPS-only (custom `--endpoint` overrides also allow
  loopback `http://127.0.0.1` / `localhost` / `[::1]` for local tests), 15s
  timeout, redirects disabled, zero cookies, strict size caps (512 KiB leagues /
  4 MiB Profile RPCs), and immediate stop on HTTP 403/429 without retrying.

## Commands

```sh
# 1. List WeGame PoE2 leagues (CSV: league_id,name_zh,name_en,server,mode)
pobr debug wegame leagues
pobr debug wegame leagues --server current --mode normal

# 2. List public ladder builds (CSV: rank,class,level,main_skill,dps,summary,url)
pobr debug wegame build list --limit 20
pobr debug wegame build list --league auto --class Ranger --ascendancy Deadeye --limit 10

# 3. Fetch, privacy-strip, decode, save, optionally pin (`--use`), and calculate a share
pobr debug wegame build fetch AbCdEfGh12345678 -o wg.pobr.json --use --raw wg.raw.json --calc
pobr debug wegame build fetch "https://www.wegame.com.cn/helper/poe2/#/share/AbCdEfGh12345678" --calc --json
```

`build fetch --calc` reports character, item/skill/node counts, DPS/`minion_dps`/Life/ES/EHP/resists,
`import_warnings`, `unsupported_modifiers`, and `item_errors`. Pass `--use` with `-o <PATH>` to pin
the saved build as your default target (`pobr build status`).
