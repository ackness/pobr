# PoBR

**English** · [简体中文](README.zh-CN.md) | [Open PoBR](https://pobr.win) · [Install the CLI](#download-the-cli) · [Player guide](docs/user-guide.md) · [Changelog](CHANGELOG.md)

Open [pobr.win](https://pobr.win), paste a Path of Exile 2 build and **preview your next ten passive points** before spending them. Check what a new ring would do to your damage, life and resistances before you buy it. Prefer a terminal? [Install the CLI on Linux or macOS](#download-the-cli).

<a href="https://pobr.win">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/arc-en.jpg">
    <img src="docs/assets/pobr-demo-en.gif" width="1000" alt="PoBR in ten seconds. Preview ten passives, compare two rings, equip a Squire and simulate a change with the CLI.">
  </picture>
</a>

The Rust engine runs as WebAssembly in your browser. You can start without installing a desktop app or unpacking a large archive. The compressed game data pack for patch `1.0.1.2.2` is **2.15 MiB**. The engine, interface and artwork load separately.

## What you can do

- **Pick up where you left off.** Import PoB2 codes, WeGame shares or in-game `.build` plans. Save separate stages for levelling and endgame. Switch between English, Simplified Chinese and Traditional Chinese.
- **Try a change without saving it.** Compare support gems, swap weapon sets, equip your Squire separately and preview passive refunds or reallocations. Remove one source at a time to see what it contributes.
- **Shop with your own stats.** Filter trade listings by realm, league, price and supported modifiers, or paste listings directly. Compare each replacement against your current gear and resistance targets. More filters are planned.
- **Give an AI agent a goal.** Ask a terminal-capable agent to find the biggest DPS gain that keeps fire resistance at 75%. The [CLI](docs/cli.md#work-with-an-ai-agent) lets it test options in one session, check your constraints and flag missing inputs before you edit the build.

### Speed and accuracy

In two local runs across 100 builds, a warm recalculation took a median of **1.0–1.1 ms in PoBR** and **13.0–13.4 ms in headless PoB2 0.26.0**. [Benchmark setup](docs/developer-guide.md#recalculation-benchmark).

PoBR models **Archmage on attacks** more accurately in this test. PoB2 0.26.0 left the tested quiver modifier unparsed. PoBR applies the bonus only when an item grants it. In the [Ice Shot example](docs/cli.md#check-an-archmage-quiver), 1,000 maximum mana adds 40% extra lightning damage, raising the average hit from 516 to 722.4.

Coverage varies by build. Check the [Coverage Ledger](docs/user-guide.md#read-calculation-coverage) before comparing DPS.

## Download the CLI

Run this in Bash on **Linux or macOS**, on x86-64 or ARM64. [Read the installer](install.sh) before running it.

```sh
# Latest stable v0.2+ release (default)
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash

# Latest beta or release candidate (RC); --channel rc is an alias for beta
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash -s -- --channel beta
```

The installer queries [GitHub Releases](https://github.com/ackness/pobr/releases) for the chosen channel (`stable`, `beta`, or `dev`, or an exact `--version <tag>`), verifies the CLI and matching game data against `SHA256SUMS`, and installs them under `~/.pobr/`. Re-running it updates in place using the remembered channel, skips downloading when already up to date (`--force` to re-verify), and cleans up old versions automatically. Until `v0.2.0` stable ships, use `--channel beta` for the latest Linux RC or `--version v0.2.0-rc.1` for macOS prebuilt binaries. It leaves your shell profile and v0.1 installation alone. Run `export PATH="$HOME/.pobr/bin:$PATH"` to use the installed CLI as `pobr` in this terminal. Windows users can use the [Web app](https://pobr.win).

<details>
<summary>Download and verify the archives manually</summary>

Choose one CLI archive and the [matching data archive](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-data-v0.2.0-rc.1.tar.gz). Check both against [SHA256SUMS](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/SHA256SUMS) and extract them into the same empty directory.

| Platform | Intel / AMD x64 | ARM64 |
| --- | --- | --- |
| Linux | [x86_64](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-x86_64-unknown-linux-musl.tar.gz) | [aarch64](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-aarch64-unknown-linux-musl.tar.gz) |
| macOS | [Intel](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-x86_64-apple-darwin.tar.gz) | [Apple silicon](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-v0.2.0-rc.1-aarch64-apple-darwin.tar.gz) |

</details>

### Calculate your first build

Save the raw [Arc Witch example](docs/examples/arc.txt) as `arc.txt`. After the one-line install, run the following in that folder. For manually extracted archives, use `./pobr` and set `export POBR_PACK="$PWD/game-pack.json"` first.

```sh
pobr doctor
pobr import-code @arc.txt --compact |
  pobr calc -b - --metrics combined_dps,max_life,fire_res --csv
```

The level 75 Witch starts with **235.34 Combined DPS**, **1,243 life** and **75% fire resistance**. Each CSV row reports whether the engine could account for every input. For JSON, batch evaluation and agent sessions, see the [CLI guide](docs/cli.md).

## Plan the next ten points

Try it [online](https://pobr.win) or [run the RC Web app locally](web/README.md#run-the-release-candidate).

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
