# AI Agent Setup Guide (`pobr` CLI)

[English](agent-setup.md) | [简体中文](agent-setup.zh-CN.md)

PoBR delivers every AI-agent capability through the standalone **`pobr` CLI** and
its bundled skill manuals (`pobr --skill` / `pobr setup`).

> **Architectural policy — strictly CLI-only (never MCP):**
> PoBR will **never** ship an MCP server or daemon. Every AI host invokes
> `pobr` directly as a deterministic command-line binary with CSV-first output,
> `--fields` dot-path projection, `--max-output-bytes` budgets, structured JSON
> errors, and zero-cookie network boundaries.

## 1. Install `pobr` and verified PoE2 data

```sh
curl -fsSL https://pobr.win/install.sh | sh
pobr doctor
```

## 2. Deploy bundled skills to your AI coding host

`pobr setup` deploys `SKILL.md` + `references/*.md` + `references/poe2-build-logic.md`
+ `.pobr-skill-manifest.json` cleanly, backing up any manually modified skill
files before updating.

Supported hosts (`--client`): `claude`, `codex`, `agents`, `cursor`,
`antigravity`, `opencode`, `dsh`, or `all`.

```sh
# Preview without writing
pobr setup --workspace . --dry-run

# Install into the current workspace (.claude/skills, .agents/skills, .cursor/skills, ...)
pobr setup --workspace .

# Install into global user host directories (~/.claude, ~/.agents, ~/.codex, ~/.cursor, ...)
pobr setup --global --client claude,codex,cursor

# Refresh only hosts where pobr skills are already installed
pobr setup --refresh-existing
```

Verify health, game data integrity, pinned build, and skill drift at any time:

```sh
pobr doctor
```

## 3. Offline vs. zero-cookie live boundary

- **100% offline core**: `audit`, `what-if`, `verify`, `ablate`, `solve`, `tree`,
  `lookup`, `ground`, `craft`, `regex`, `optimize`, `calc`, `build`, `item`,
  `skill`, `config`, `catalog`, and `trade weights|score|url`.
- **Zero-cookie public live endpoints**: `econ`, `trade live-search|live-upgrades|price-check`
  (`securable` instant buyout by default), `ninja`, `debug wegame`, and public
  share URL imports (`pobb.in`, `pastebin.com`, `poe2db.tw`, `wegame.com.cn`).
- **No account cookies ever**: `pobr` rejects `--cookie`, `--poesessid`, and any
  session cookie flag, stops immediately on HTTP 403/429 without retrying, and
  hard-blocks every network call under global `--offline` (exit code `5`).

## 4. 12 ready-to-paste prompts

1. **Single-shot build intake & dewatering audit**
   > Import my PoE2 build `<PoB2 code or pobb.in/WeGame URL>` with `pobr build import --use --intake`, run `pobr audit`, report Raw vs. Pinnacle Sustained DPS inflation, surface any `coverage_gate` unmodelled lines, and list my top 3 bottlenecks.
2. **Fix resistance & attribute gaps for free**
   > Run `pobr solve fix-gaps --overcap 15 --chaos-floor 0 --max-points 3` on my pinned build (never equalize resistances), verify with `pobr what-if`, and show before/after DPS and EHP before applying.
3. **Zero-cookie instant-buyout upgrade hunt**
   > Use `pobr trade live-upgrades --slot ring1 --league Standard --max-price 50 --currency exalted --top 5` to find real-engine verified upgrades under 50 Exalted Orbs and rank them by DPS/EHP gain per Exalt.
4. **Offline gear comparison before buying**
   > Save a checkpoint with `pobr build checkpoint save pre_buy`, test this pasted item in `Weapon 1` via `pobr what-if --equip "Weapon 1=@item.txt"`, and tell me exact DPS, EHP, Life, Spirit, and resistance deltas without modifying my build file.
5. **Borrow gear from a top ladder build**
   > Run `pobr what-if --borrow-from ladder.pobr.json` to attribute which single piece of gear accounts for the biggest DPS/EHP gap between my character and the reference build.
6. **Passive tree respec & jewel socket radar**
   > Run `pobr tree plan --metric balanced --points 5`, `pobr tree prune --metric balanced`, and `pobr tree radius-jewels --radius large` to find low-value points to reclaim and the highest-density jewel sockets.
7. **Legal Rune / Soul Core / Idol optimization**
   > Run `pobr solve runes --slot "Body Armour" --objective balanced` while enforcing build-wide `limit=1` / `AncientAugment` caps and checking whether `Bonded:` modifiers actually activate for my ascendancy.
8. **Amulet Instill (Anoint) ranking**
   > Run `pobr solve instill --objective balanced --limit 10` to rank the top unallocated main-tree Notables by exact engine DPS/EHP gain over my current amulet anoint.
9. **Spirit budget & persistent aura combinations**
   > Run `pobr solve spirit --objective balanced --extra-spirit 30` to audit my Spirit reservations, flag any overflow or duplicate buffs, and show what +30 extra Spirit unlocks.
10. **Support gem & build ablation with synergy pairs**
    > Run `pobr ablate --kind gem --metric dps --pairs 4` and `pobr optimize supports --objective dps` to see each support's true marginal contribution and pairwise synergy.
11. **Crafting odds & ilvl sweetspot**
    > Run `pobr craft odds --base "Expert Dualstring Bow" --ilvl 82 --want "Physical Damage" --kind prefix --lever perfect` and `pobr craft sweetspot` to find the optimal base ilvl and expected orb count.
12. **Build-specific Waystone regex & HC survival audit**
    > Run `pobr audit --hc --overcap 20 --chaos-floor 60` and `pobr regex waystone --from-build` to inspect my Pinnacle Max Hits and compile a verified <=50-character Waystone filter (`!` outside quotes).

See also: [CLI Guide](cli.md) · [Chinese Playbooks](agent-playbooks.zh-CN.md) · [PoE2 Build Logic (ZH)](poe2-build-logic.zh-CN.md).
