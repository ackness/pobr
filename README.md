# PoBR

**English** · [简体中文](README.zh-CN.md) | [Open the app](https://pobr.win) · [Download the CLI](#download-the-cli) · [Player guide](docs/user-guide.md) · [Changelog](CHANGELOG.md)

**Plan a Path of Exile 2 build before spending the points.** Import your character, choose a skill and an enemy, then preview a passive route or see what a ring swap costs in resistances. The browser calculates locally by default, and the CLI works offline.

## Download the CLI

**[v0.2.0-rc.1](https://github.com/ackness/pobr/releases/tag/v0.2.0-rc.1)** · International patch `1.0.1.2.2`. Download one binary below and the [matching game data](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-data-v0.2.0-rc.1.tar.gz). Check both files against [SHA256SUMS](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/SHA256SUMS) and extract them into the same empty directory.

| Platform | Intel / AMD x64 | ARM64 |
| --- | --- | --- |
| Linux | [x86_64](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-x86_64-unknown-linux-musl.tar.gz) | [aarch64](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-aarch64-unknown-linux-musl.tar.gz) |
| macOS | [Intel](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-x86_64-apple-darwin.tar.gz) | [Apple silicon](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-aarch64-apple-darwin.tar.gz) |

On Windows, run a Linux build in WSL 2. `v0.2.0-rc.1` includes both macOS binaries. Future prebuilt releases target Linux only.

<details>
<summary>Download and verify both files from your terminal</summary>

Run this from the parent directory. It creates `pobr-rc` and stops if that directory already exists.

```sh
(
  set -eu
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) target=x86_64-unknown-linux-musl ;;
    Linux-aarch64) target=aarch64-unknown-linux-musl ;;
    Darwin-x86_64) target=x86_64-apple-darwin ;;
    Darwin-arm64) target=aarch64-apple-darwin ;;
    *) echo "Unsupported platform" >&2; exit 1 ;;
  esac
  mkdir pobr-rc
  cd pobr-rc
  tag=v0.2.0-rc.1
  url="https://github.com/ackness/pobr/releases/download/$tag"
  curl -fsSLO "$url/SHA256SUMS"
  cli="pobr-$tag-$target.tar.gz"
  for file in "$cli" "pobr-data-$tag.tar.gz"; do
    curl -fsSLO "$url/$file"
    awk -v file="$file" '$2 == file' SHA256SUMS > check.txt
    if command -v sha256sum >/dev/null; then
      sha256sum -c check.txt
    else
      shasum -a 256 -c check.txt
    fi
  done
  tar -xzf "$cli" pobr
  tar -xzf "pobr-data-$tag.tar.gz"
  ./pobr doctor --pack game-pack.json
)
```

Look for `status: ok` and the patch number, then run `cd pobr-rc`.

</details>

### Calculate your first build

Save the raw [Arc Witch example](docs/examples/arc.txt) as `arc.txt` next to the executable. Run these commands in the same directory.

```sh
export POBR_PACK="$PWD/game-pack.json"
./pobr import-code @arc.txt --locale-pack locale-en.json --compact |
  ./pobr calc -b - --metrics combined_dps,max_life,fire_res --csv
```

The level 75 Witch starts with **235.34 Combined DPS**, **1,243 life** and **75% fire resistance**. Each CSV row reports whether the engine could account for every input. For JSON, batch evaluation and agent sessions, see the [CLI guide](docs/cli.md).

## Plan the next ten points

The [live site](https://pobr.win) follows stable releases. For the interface below, [run the RC Web app locally](web/README.md#run-the-release-candidate) or [build from source](docs/developer-guide.md).

1. Paste the [example code](docs/examples/arc.txt) into **Overview** and press **Ctrl+Enter** or **⌘+Enter**. Keep **Arc** selected.
2. Open **Tree → N-Point Route**, choose **Combined DPS**, set the budget to 10, and click **Plan 10-pt route**. Inspect the preview before clicking **Allocate 10-pt route**.
3. Allocate three ten-point routes in succession, then preview a fourth to reproduce the comparison below.

![Passive tree with 31 allocated nodes. The next ten points would raise Arc DPS from 821.4 to 1,027.](docs/assets/arc-en.jpg)

The green path adds **205.6 DPS** in this example. Change the enemy or choose a defensive target and the planner can recommend a different route.

**Check coverage before comparing builds.** Open **Calcs → Coverage Ledger** to review unmatched lines and missing combat inputs. A triggered spell can have a known hit but no reliable DPS without a trigger rate. [How to read a partial result](docs/user-guide.md#read-calculation-coverage).

## Find your next step

| I want to… | Start here |
| --- | --- |
| Import a PoB2 code or WeGame share, swap gear or back up builds | [Player guide](docs/user-guide.md) |
| Use JSON, compare changes or connect an agent | [CLI guide](docs/cli.md) · [Session example](docs/session.ndjson) |
| Work on Rust, WebAssembly or the TypeScript SDK | [Developer guide](docs/developer-guide.md) · [Web app](web/README.md) |
| Update game data or translations | [Data guide](docs/cross-repo-guide.md) · [PoBR Data](https://github.com/ackness/pobr-data) |
| Upgrade or publish a version | [Migration notes](CHANGELOG.md) · [Release guide](RELEASING.md) |

Use a synthetic example in [bug reports](https://github.com/ackness/pobr/issues/new/choose). Keep accounts, private build codes, backups and credentials out of public issues. [Report a security issue privately](https://github.com/ackness/pobr/security/advisories/new).

PoBR is an independent project. The [MIT license](LICENSE) covers the code. Game data and artwork belong to their respective owners.
