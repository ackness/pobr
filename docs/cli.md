<a id="pobr-guide"></a>

# PoBR CLI (`pobr`)

`pobr` is the standalone Path of Exile 2 build calculator and inspector CLI backed by PoBR's Rust engine and verified game data snapshot.

## Quick install

### Try with an AI agent

`pobr` ships a built-in guide (`pobr --skill`), one-command multi-host skill deployment (`pobr setup`), and CSV-first output so AI agents (Claude Code, Codex, Cursor, Antigravity, OpenCode, DSH) can install and drive it directly.

> **Architectural policy — strictly CLI-only (never MCP):**
> PoBR will **never** provide an MCP server or background daemon. All AI-agent integrations execute the standalone `pobr` CLI directly. See [AI Agent Setup Guide](agent-setup.md) ([简体中文](agent-setup.zh-CN.md)) and [AI Playbooks (ZH)](agent-playbooks.zh-CN.md).

Paste a prompt like this into your agent:

> Install `pobr` via `https://pobr.win/install.sh`, run `pobr setup --workspace .` and `pobr doctor`, then import my PoE2 build `<PoB2 code, .build file, pobb.in, or WeGame share link>` with `--use --intake` and run `pobr audit`.

### Install manually

Install the latest `pobr` release binary together with the matching all-locales game data snapshot:

```sh
curl -fsSL https://pobr.win/install.sh | sh
```

Then print the built-in CLI guide and confirm the installed data snapshot:

```sh
pobr --skill
pobr data verify
```

### Supported platforms

| OS | Architecture | Release target |
| --- | --- | --- |
| Linux | `x86_64` | `x86_64-unknown-linux-musl` |
| Linux | `aarch64` / `arm64` | `aarch64-unknown-linux-musl` |
| macOS | Apple Silicon (`arm64`) | `aarch64-apple-darwin` |
| macOS | Intel (`x86_64`) | `x86_64-apple-darwin` |

The installer uses POSIX `sh` (`curl` or `wget`, `tar`, and `sha256sum` or `shasum -a 256`).

## Installer options

Pass flags to `install.sh` via `sh -s -- ...` or set the corresponding environment variables:

| Flag | Environment variable | Default | Purpose |
| --- | --- | --- | --- |
| `--upgrade` | — | Off | Upgrade an existing `pobr` installation (skips download if already up to date) |
| `--clean` | — | Off | Remove leftover temporary staging, backup, and lock files without uninstalling |
| `--uninstall` | — | Off | Remove installed `pobr` binary, game data (unless `--no-data`), and leftover temp/lock files |
| `--force` | — | Off | Force reinstall during `--upgrade`, or force data directory removal during `--uninstall` |
| `--version <vX.Y.Z>` | `POBR_VERSION` | Latest GitHub release | Install or upgrade to a specific `v*` release tag |
| `--bin-dir <dir>` | `POBR_INSTALL_DIR` | `~/.local/bin` | Destination directory for the `pobr` binary |
| `--data-dir <dir>` | `POBR_DATA_DIR` | `${XDG_DATA_HOME:-~/.local/share}/pobr/data` | Destination directory for game data |
| `--no-data` | — | Off | Skip game data during install/upgrade, or keep game data during `--uninstall` |
| `--from-dir <dir>` | — | — | Offline install/upgrade from a local directory holding `SHA256SUMS` and release tarballs |
| `-h`, `--help` | — | — | Show installer usage |

Examples:

```sh
# Upgrade an existing installation to the latest release
curl -fsSL https://pobr.win/install.sh | sh -s -- --upgrade

# Pin a specific version
curl -fsSL https://pobr.win/install.sh | sh -s -- --version v0.1.9

# Upgrade only the binary in a custom directory
curl -fsSL https://pobr.win/install.sh | sh -s -- --upgrade --no-data --bin-dir /usr/local/bin

# Clean up leftover temporary staging, backup, and lock files
curl -fsSL https://pobr.win/install.sh | sh -s -- --clean

# Uninstall pobr and its game data (add --no-data to keep game data)
curl -fsSL https://pobr.win/install.sh | sh -s -- --uninstall

# Offline / air-gapped install from previously downloaded release assets
sh install.sh --from-dir ./pobr-release
```

## Verification and safety

Before modifying `--bin-dir` or `--data-dir`, `install.sh`:

1. Downloads (or reads from `--from-dir`) `SHA256SUMS`, `pobr-<tag>-<target>.tar.gz`, and `pobr-data-<tag>.tar.gz` (unless `--no-data`).
2. Verifies SHA-256 digests for every required archive against `SHA256SUMS` and aborts immediately on a missing entry or mismatch.
3. Validates tar entry paths (rejecting absolute paths, `..`, symlinks, and hardlinks) and extracts into temporary staging directories before performing an atomic binary move and atomic data-directory swap with rollback on failure (restoring prior files on upgrade, or removing unverified files on failed fresh install).
4. Runs `pobr --data-dir <dir> data verify` (or `pobr --skill` when `--no-data`) to verify the installed executable and data integrity.

For lifecycle maintenance:

- `--upgrade` checks the installed `pobr --version` and data `.pobr-release` marker, skips downloads when both match and pass verification (unless `--force`), and rolls back cleanly if upgrade verification fails.
- `--clean` works offline and removes only leftover temporary staging, backup, and lock directories without touching the active binary or game data.
- `--uninstall` works offline, is idempotent, refuses to delete directories that do not look like a PoBR data directory (unless `--force`), and always refuses `HOME`, `XDG_DATA_HOME`, or `/`.

## Offline / manual installation

Every GitHub Release attaches:

- `pobr-<tag>-<target>.tar.gz` — standalone `pobr` executable and `LICENSE`
- `pobr-data-<tag>.tar.gz` — all-locales game data snapshot (`CURRENT`, `overlay-common/`, `<patch>/`, and `manifest.json`)
- `SHA256SUMS` — unified SHA-256 checksums for all release assets

To verify and install manually:

```sh
sha256sum -c SHA256SUMS --ignore-missing
mkdir -p ~/.local/bin "${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data"
tar -xzf pobr-<tag>-<target>.tar.gz -C ~/.local/bin pobr
tar -xzf pobr-data-<tag>.tar.gz -C "${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data"
pobr data verify
```

## Getting started with `pobr`

`pobr` ships its own structured command reference via `--skill` (works even without game data installed):

```sh
pobr --skill            # Concise overview and end-to-end workflow
pobr --skill list       # List all drill-down topics
pobr --skill optimize   # Supports, passives, jewels, equipment, gems, affixes, priority, variants
pobr --skill trade      # 100% offline trade weights, item scoring, and intl/cn search URLs
pobr --skill calc       # Calculation, compare, breakdowns, attribution, usage, skills
pobr --skill items      # Gear, fit, craft-base, edit-lines, flasks, runes, uniques
pobr --skill debug      # Public WeGame PoE2 ladder inspection & --offline mode
```

## Output conventions

- **CSV-first by default (`--format auto`)**: tabular, search, catalog, ranking, diff, and list commands output clean RFC-4180 CSV so humans and scripts can scan results immediately without giant nested JSON blobs.
- **Full structured JSON on demand**: pass `--json` (pretty) or `--compact` (single-line) to any command for full engine payloads; pass `--text` for aligned human summaries or `--csv` to force CSV.
- **Atomic `.pobr.json` persistence + pinned default**: builds live in Web-compatible `.pobr.json` (`SavedSession` v1), `pobr-build` export, or `BuildWorkspace` files. Pin a default build once with `pobr build use <path>` (or `--use` on import/new/WeGame fetch), inspect it with `pobr build status [--calc]`, and override one-shot with a positional path, `-b <path>`, or `POBR_BUILD` without altering the pinned default. Every mutating command supports `--dry-run` and `-o <path>` and writes atomically while preserving the wrapper shape.
- **Token hygiene & output budgets**: pass `--fields path1,path2` for case-insensitive dot-path JSON projection (always preserves top-level `coverage_gate`), `--max-output-bytes <N>` to enforce a hard stdout cap with narrowing hints, and `@<file>` or `-` for large item/code payloads (`--inline` > 4 KB and bare build args > 64 KB are rejected).
- **100% offline core + zero-cookie public live endpoints**: every calculation, audit, CoW `what-if`/`verify`/`ablate`, `solve`, `tree`, `lookup`, `ground`, `craft`, `regex`, `optimize`, and `trade weights|score|url` command runs strictly offline. Public live commands (`econ`, `trade live-search|live-upgrades|price-check`, `ninja`, `debug wegame`, and public share URL imports) are strictly **zero-cookie** (`--cookie`/`--poesessid` flags are rejected, HTTPS-only, no redirects, immediate stop on HTTP 403/429 without retry). Global `--offline` hard-blocks every network call with exit code `5`.

## Command reference

### Build sessions, pinned profiles, calculation, and comparison

```sh
# Create or import a build into .pobr.json, pin it as default, and show status
pobr build import share_code.txt -o hero.pobr.json --use --calc
pobr build status --calc
pobr build new --class Ranger --ascendancy Deadeye --level 90 -o starter.pobr.json

# Switch or clear the pinned default (passing a path or `-b` overrides one-shot without changing the pin)
pobr build use starter.pobr.json
pobr calc run hero.pobr.json        # one-shot override; starter.pobr.json stays pinned
pobr build unuse

# Calculate, break down stats, inspect active skills & line usage (uses pinned build when `-b` omitted)
pobr calc run -b hero.pobr.json
pobr calc breakdown -b hero.pobr.json --stat TotalDPS
pobr calc skills -b hero.pobr.json
pobr calc usage -b hero.pobr.json --only-issues

# Compare two builds side-by-side (CSV stat deltas + `--text` structural diff)
pobr calc compare hero.pobr.json upgraded.pobr.json --basis own
pobr calc compare hero.pobr.json upgraded.pobr.json --basis a --text
```

### Items, tree, skills, and context-aware config

```sh
# Equipment, fit checking, base crafting, and lossless line editing
pobr item list -b hero.pobr.json
pobr item fit candidate_ring.txt -b hero.pobr.json
pobr item craft-base "Iron Ring" --rarity RARE --ilvl 82
pobr item edit-lines ring1 -b hero.pobr.json
pobr item edit-lines ring1 --set "4=+70 to maximum Life" --add "+30% to Cold Resistance" -b hero.pobr.json --dry-run

# Passive tree & socket groups
pobr tree search "Lightning" --limit 10
pobr tree power -b hero.pobr.json --metric dps --limit 10
pobr skill list -b hero.pobr.json

# Build-relevant configuration (powered by resolve_config)
pobr config list -b hero.pobr.json --relevant
pobr config set usePowerCharges true -b hero.pobr.json
```

### Offline optimization planners (`pobr optimize`)

All `pobr optimize` subcommands run 100% offline and emit ranked CSV by default (`--objective` accepts `dps`, `balanced`, `dpsPerMana`, `life`, `ehp`, a stat ID, or JSON):

```sh
pobr optimize supports -b hero.pobr.json --objective dps --limit 10
pobr optimize supports -b hero.pobr.json --compare "Rapid Attacks,Elemental Armament"
pobr optimize passives -b hero.pobr.json --points 3 --objective balanced --limit 10
pobr optimize passives -b hero.pobr.json --points 3 --refund --objective dps
pobr optimize jewel-passives -b hero.pobr.json --file jewels.json --points 2
pobr optimize equipment -b hero.pobr.json --file candidates.json --objective balanced
pobr optimize gems -b hero.pobr.json --objective dps --limit 15
pobr optimize affixes -b hero.pobr.json --slot ring1 --objective dps --limit 10
pobr optimize priority -b hero.pobr.json --objective balanced --limit 10
pobr optimize variants -b hero.pobr.json --mod "+100 to maximum Life" --mod "20% increased Attack Speed"
```

### Audit, CoW what-if, ablation, solvers, and checkpoints

```sh
# Single-shot intake audit (Pinnacle dewatering + LineUsage coverage gate + HC Max Hits)
pobr build import share_code.txt -o hero.pobr.json --use --intake
pobr audit --hc --overcap 20 --chaos-floor 60

# Zero-residue CoW what-if, hypothesis verification, and marginal ablation (+ synergy pairs)
pobr what-if --equip "Ring 1=@ring.txt"
pobr what-if --borrow-from ladder.pobr.json --borrow-slot "Weapon 1"
pobr verify --equip "Ring 1=@ring.txt" --expect up --metric dps --fail-on-mismatch
pobr ablate --kind all --metric dps --top 15 --pairs 4

# Named checkpoints & 30-step undo/redo (stored outside .pobr.json)
pobr build checkpoint save baseline
pobr build checkpoint diff baseline
pobr build undo
pobr build redo

# Deterministic offline solvers & passive tree planning
pobr solve fix-gaps --overcap 15 --chaos-floor 0 --max-points 3
pobr solve spirit --objective balanced --extra-spirit 30
pobr solve runes --slot "Weapon 1" --objective dps --limit 15
pobr solve instill --objective balanced --limit 15
pobr tree plan --metric balanced --points 5
pobr tree prune --metric balanced --max-cluster 12
pobr tree steiner --targets 1001,2002,3003
pobr tree radius-jewels --radius large --stat life
```

### Cross-catalog encyclopedia, mechanics grounding, crafting odds & PoE2 regex

```sh
# Cross-catalog EN/ZH search, 1–40 skill progression + forward/reverse support compatibility
pobr lookup mechanism spirit --scope all --limit 25
pobr lookup skill-detail "Ice Shot" --levels 1,10,20,30,40 --supported-by
pobr lookup rank-skills --level 20 --sort multiplier --tag Attack

# Verified PoE2 1.0 mechanics grounding cards (live constant probe against BuildData)
pobr ground -q conversion -q armour -q penetration
pobr ground --verify --strict

# Pure-Rust crafting pool odds & ilvl sweetspot + verified <=50-char PoE2 regex
pobr craft inspect item.txt
pobr craft odds --base "Expert Dualstring Bow" --ilvl 82 --want "Physical Damage" --kind prefix --lever perfect
pobr craft sweetspot --base "Expert Dualstring Bow" --want "Physical Damage" --min-ilvl 50 --max-ilvl 84
pobr regex waystone --from-build
```

### Offline & zero-cookie live trade, economy, and `poe.ninja`

Offline trade commands (`weights`, `score`, `url`) make zero network calls (`url` defaults to `--status securable` instant buyout and supports `intl`, `tw`, `cn`). Live trade, economy, and `poe.ninja` commands are strictly **zero-cookie** and hard-blocked under `--offline` (exit code `5`):

```sh
# Offline marginal weights, scoring, and PoE2 trade URLs (intl / tw / cn, securable instant buyout)
pobr trade weights -b hero.pobr.json --slot ring1 --objective dps --limit 20
pobr trade score -b hero.pobr.json --slot ring1 candidates.txt
pobr trade url -b hero.pobr.json --slot ring1 --realm intl --status securable
pobr trade url --gem "Ice Shot" --level 20 --quality 20 --realm tw

# Zero-cookie live international Trade2 (securable) evaluated directly in PoBR's Rust engine
pobr trade live-upgrades --slot ring1 --league Standard --max-price 50 --currency exalted --top 5
pobr trade price-check item.txt --league Standard --top 10

# Zero-cookie live poe2scout exchange rates & poe.ninja PoE2 ladder snapshots
pobr econ rates --league Standard --limit 25
pobr econ price "Divine Orb" --league Standard
pobr ninja snapshots
pobr ninja search --league Standard --class Deadeye --skill "Ice Shot"

# Multi-host AI skill deployment, environment health check, and deterministic intent router
pobr setup --workspace . --dry-run
pobr doctor
pobr plan "audit my build and fix resistances"
```

### Public WeGame ladder debugging (`pobr debug wegame`)

Inspect public WeGame PoE2 ladder builds directly into `.pobr.json` (strictly PII-stripped: never prints `account_name`, `role_id`, or `role_name`; pass `--offline` to hard-block with exit code `5`):

```sh
pobr debug wegame leagues --server current --mode normal
pobr debug wegame build list --limit 10
pobr debug wegame build fetch AbCdEfGh12345678 -o wg.pobr.json --use --calc
```

### Game data discovery order

`pobr` resolves game data in the following priority order (first match wins):

1. `--data-pack <pobr-data.json.gz>` or `--data-dir <path>`
2. `POBR_DATA_ROOT` environment variable
3. `<exe-dir>/../share/pobr/data` (portable layout)
4. `${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data` on Unix (`%LOCALAPPDATA%\pobr\data` on Windows)
5. Repository checkout `data/` when `CURRENT` is present
