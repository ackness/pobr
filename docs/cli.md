<a id="pobr-guide"></a>

# PoBR CLI (`pobr`)

`pobr` is the standalone Path of Exile 2 build calculator and inspector CLI backed by PoBR's Rust engine and verified game data snapshot.

## Quick install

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
| `--version <vX.Y.Z>` | `POBR_VERSION` | Latest GitHub release | Install a specific `v*` release tag |
| `--bin-dir <dir>` | `POBR_INSTALL_DIR` | `~/.local/bin` | Destination directory for the `pobr` binary |
| `--data-dir <dir>` | `POBR_DATA_DIR` | `${XDG_DATA_HOME:-~/.local/share}/pobr/data` | Destination directory for game data |
| `--no-data` | — | Off | Install or upgrade only the `pobr` binary without touching game data |
| `--from-dir <dir>` | — | — | Offline install from a local directory holding `SHA256SUMS` and release tarballs |
| `-h`, `--help` | — | — | Show installer usage |

Examples:

```sh
# Pin a specific version
curl -fsSL https://pobr.win/install.sh | sh -s -- --version v0.1.8

# Upgrade only the binary in a custom directory
curl -fsSL https://pobr.win/install.sh | sh -s -- --no-data --bin-dir /usr/local/bin

# Offline / air-gapped install from previously downloaded release assets
sh install.sh --from-dir ./pobr-release
```

## Verification and safety

Before modifying `--bin-dir` or `--data-dir`, `install.sh`:

1. Downloads (or reads from `--from-dir`) `SHA256SUMS`, `pobr-<tag>-<target>.tar.gz`, and `pobr-data-<tag>.tar.gz` (unless `--no-data`).
2. Verifies SHA-256 digests for every required archive against `SHA256SUMS` and aborts immediately on a missing entry or mismatch.
3. Validates tar entry paths and extracts into temporary staging directories before performing an atomic binary move and atomic data-directory swap with rollback on failure.
4. Runs `pobr --data-dir <dir> data verify` (or `pobr --skill` when `--no-data`) to verify the installed executable and data integrity.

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
pobr --skill list       # List drill-down topics
pobr --skill data       # Game data discovery and verification
pobr --skill build      # .pobr.json build sessions and workspaces
pobr --skill calc       # Build calculation, breakdowns, and mod inspection
```

### Game data discovery order

`pobr` resolves game data in the following priority order (first match wins):

1. `--data-pack <pobr-data.json.gz>` or `--data-dir <path>`
2. `POBR_DATA_ROOT` environment variable
3. `<exe-dir>/../share/pobr/data` (portable layout)
4. `${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data` on Unix (`%LOCALAPPDATA%\pobr\data` on Windows)
5. Repository checkout `data/` when `CURRENT` is present
