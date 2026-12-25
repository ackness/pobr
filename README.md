# PoBR — Path of Exile 2 Build Planner

**English** | [简体中文](README.zh-CN.md)

**Try your next upgrade before changing your build in game.**

PoBR is an open-source **Path of Exile 2 build planner that runs in your browser**.
Import a PoB2 build code or a WeGame PoE2 share link without installing a desktop
app. Try different gear, support gems and passive routes, and see what each
change does to your damage and defences.

**[Open the build planner](https://pobr.win)** ·
[Pages fallback](https://pobr-web.pages.dev) ·
[Release notes](https://github.com/ackness/pobr/releases) ·
[Report a problem](https://github.com/ackness/pobr/issues)

[![PoBR: Plan Path of Exile 2 builds in your browser with fast recalculation. Import PoB2 build codes, WeGame share links or .build files.](docs/assets/pobr-preview-en.webp)](https://pobr.win)

> **Beta:** Game-mechanic coverage is still incomplete. Check the combat settings
> and any effects left out of the calculation before relying on a comparison.

## What you can do

- **Try gear before you buy it.** Paste complete item text from the trade site
  to compare damage per second (DPS), effective hit pool (EHP) and resistances
  across compatible equipped slots and allocated jewel sockets.
- **Try a different support setup.** Compare evaluated gem combinations, exclude
  supports you don't want to use, and preview level or quality upgrades.
- **Make your passive points count.** See which nodes you need to reach a target,
  what the route costs and how it changes your stats before applying it.
- **Narrow the trade search to your build and budget.** Generate links to the
  official PoE2 trade site with affix weights, level requirements and a price limit.
- **See where your stats come from.** Inspect damage breakdowns and modifier
  sources as you edit gear, skills and combat settings.

[![Animated tour: import a build, compare a ring, rank support gem combinations and preview a passive route, with combined DPS updating after each change.](docs/assets/pobr-demo-en.gif)](https://pobr.win)

<sub>A short tour drawn in the app's own style. The ring and gem names are real game text; the stat numbers are illustrative, not calculated results.</sub>

## The current app

| Equipment and live character stats | Compare complete items |
| --- | --- |
| [![Equipment layout with live damage, defence and resistance stats](docs/assets/equipment.png)](docs/assets/equipment.png) | [![An example ring compared against both equipped rings](docs/assets/item-comparison.png)](docs/assets/item-comparison.png) |
| **Inspect skill groups and support gems** | **Inspect the allocated passive tree** |
| [![Current skill groups and support controls](docs/assets/support-upgrades.png)](docs/assets/support-upgrades.png) | [![Current passive tree with allocated nodes](docs/assets/passive-tree.png)](docs/assets/passive-tree.png) |

These screenshots show v0.0.43 in Simplified Chinese, using a public regression
build rather than a build recommendation. [Capture details and more views](docs/assets/screenshots.md).

## Try it with your build

1. [Open the web app](https://pobr.win), then choose **Build library** in the top
   bar, or **Import or create a build** on the empty Overview.
2. Open **Import a build** and paste a **PoB2 build code** or a supported share
   link such as **WeGame PoE2** or a poe.ninja build-share page. Use **Import from
   file** for a current game planner `.build` file, or a PoBR save
   or backup. You can also start a new character.
3. Check your main skill, combat configuration and unsupported effects, then use
   **Upgrades**, **Skills** or **Tree** to compare changes.

The site root opens the workbench. **Settings** offers game-style, grouped and
compact displays, with page-specific overrides, language, theme and spacing
controls. Display choices do not change the calculation.

Edits are saved in your browser, with separate builds and stages. Importing a
build code adds a new build by default; choose the current stage as the import
destination only when you want to replace that stage. Tabs on the same origin
coordinate library changes. **`pobr.win` and `pobr-web.pages.dev` keep separate
local saves**; use a file to move builds between them.

**Download this build (all stages)** includes stage notes and any recorded
comparison baseline, which can contain older notes. A PoB2 code carries only the
current stage and its imported PoB loadouts. **Back up local builds** includes
all builds, stages, baselines and unapplied drafts. Restoring it replaces your
local build library after confirmation. Keep your item, jewel and reusable skill
template libraries separately when moving devices.

Import formats carry different information: an in-game planner file does not
contain a complete equipped character. [See what each format preserves](docs/import-formats.md).

PoBR calculates a build under your selected conditions. It does not replay a fight
or infer rotations, trigger history or buff uptime. EHP depends on the configured
enemy and incoming damage. [Mechanics and assumptions](docs/mechanics/README.md)
explain the limits.

PoBR is an independent implementation using
[Path of Building for PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
as its calculation reference. It does not yet reproduce every PoB2 mechanic.
Recommendations cover evaluated candidates and modeled effects; market weights
help shortlist items and do not guarantee the best purchase. Compare the complete
item before buying.

## Command-line interface (`pobr`)

### Try it with an AI agent

`pobr` ships a built-in guide (`pobr --skill`), one-command multi-host skill installer (`pobr setup`), and concise CSV-first output so AI agents (Claude Code, Codex, Cursor, Antigravity, OpenCode, DSH) can drive PoBR directly via the CLI (strictly CLI-only, never MCP). See the [AI Agent Setup Guide](docs/agent-setup.md) ([简体中文](docs/agent-setup.zh-CN.md)) for 12 ready-to-paste prompts, or try:

> Install the `pobr` CLI via `https://pobr.win/install.sh`, run `pobr setup --workspace .`
> and `pobr doctor`, then import my PoE2 build `<paste your PoB2 code,
> .build file path, pobb.in, or WeGame share link>` (`--use --intake`) and
> run `pobr audit` plus `pobr solve fix-gaps` and `pobr tree plan`.

### Install manually

Install the standalone `pobr` CLI with verified PoE2 game data (Linux `x86_64`/`aarch64`, macOS Apple Silicon/Intel):

```sh
curl -fsSL https://pobr.win/install.sh | sh
```

Print the built-in CLI guide and verify the installed data snapshot:

```sh
pobr --skill
pobr data verify
```

See the [CLI installation & usage guide](docs/cli.md) for installer flags (`--upgrade`, `--clean`, `--uninstall`, `--version`, `--bin-dir`, `--data-dir`, `--no-data`, `--from-dir`), checksum verification, and offline installs.

## Contribute and follow along

Found a calculation mismatch or an unsupported modifier?
[Open an issue](https://github.com/ackness/pobr/issues/new) with a minimal build
you can share publicly, the relevant item or skill, and expected versus actual
results. UI feedback is welcome too. Corrections to Chinese game text (affix
wording, item and skill names) belong in
[poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats/issues), which
publishes PoBR's translations; see
[which repository owns a fix](CONTRIBUTING.md#which-repository-owns-the-fix).

For implementation work, start with [the contributor guide](CONTRIBUTING.md) or
[adding modifier rules](docs/contributing-mods.md). If PoBR is useful to you,
**star the repository** to bookmark it, or use **Watch → Custom → Releases** for
release notifications.

## For developers

PoBR stands for Path of Building in Rust. The Rust calculation engine is shared by
its WebAssembly app and CLI. The web interface is available in English, Simplified
Chinese and Traditional Chinese. Modifier parsing supports offline precompilation;
calculation tracing and source attribution are exposed through `TraceGraph` and
`AttributionReport`.
Stable IDs separate calculation from translated display text. PoB2 parity tests
guard the recorded regression baseline; they do not imply complete mechanic
coverage.

Game, visual art, and language data are not stored in this repository. Two
companion repositories publish them as versioned GitHub Releases:
[ackness/repoe](https://github.com/ackness/repoe) publishes neutral game facts
(`facts/*`) decoded from the PoE2 client (including English and Traditional
Chinese text) plus WebP visual art atlases (`art/*`), and
[ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats)
publishes the Simplified and Traditional Chinese language package (`locale/*`).
PoBR pins facts and locale in `pipeline/data.lock.json` (compiled locally with
`mise run data:prepare` via `tools/pobr-pack` and `rules/`) and visual art in
`web/art.lock.json` (`mise run art:prepare`). See the
[three-repository guide](docs/cross-repo-guide.md) and
[data architecture](docs/data-architecture.md).

Calculation runs locally in the browser; WeGame and market HTTP adapters use a
Pages Worker. The WASM/JSON API and CLI are still evolving and may change
between releases.

### Run locally

Use the latest stable [mise](https://mise.jdx.dev/getting-started.html) to install
and run the project-pinned tools. From the repository root:

```bash
mise trust
mise bootstrap --only packages,tools,task
mise run data:prepare                 # Import the pinned game and language data
mise exec -- cargo run -p pobr-cli -- calculate --base-life 1000 --mod "+50 to maximum Life"
mise run verify build codec           # Optional focused test/lint check
mise run targets                      # List suites without compiling
```

For the web app, follow the [web setup guide](web/README.md) to prepare WASM and
game data and start Vite. The [maintainer guide](docs/maintainer-guide.md) sets
the validation and review rules, the [development workflow](docs/development-workflow.md)
covers commands and CI, and [RELEASING.md](RELEASING.md) the data-bump and release
steps. See the
[WASM package guide](docs/wasm-package.md) for
optional performance measurements and their limits.

Rust **edition 2024**; apps and tools inherit the workspace release version.
The eight internal libraries keep independent versions.

## Documentation

| I want to… | Start here |
| --- | --- |
| Find a guide | [Documentation index](docs/README.md) |
| Install and use the CLI | [CLI guide](docs/cli.md) |
| Understand the folders | [Source, data and local artifacts](docs/development-workflow.md#repository-layout) |
| Contribute code | [CONTRIBUTING.md](CONTRIBUTING.md), [AGENTS.md](AGENTS.md), [three-repository guide](docs/cross-repo-guide.md), [maintainer guide](docs/maintainer-guide.md) |
| Update game data or ship a release | [Release runbook](RELEASING.md) |
| Add or fix a modifier | [Modifier guide](docs/contributing-mods.md), [change recipes](docs/recipes.md) |
| Understand the API | [Build model](docs/build-model.md), [calculation outputs](docs/calc-outputs.md), [WASM package](docs/wasm-package.md) |
| Check mechanics | [Mechanics](docs/mechanics/README.md), [deliberate differences](docs/pob2-differences.md) |

The workspace has eight Rust libraries, two apps and two Rust tools. The React /
TypeScript app lives in `web/`. The maintainer guide describes the architecture
and data flow. Historical research in `docs/mechanics/reference/` needs checking against current
game data and tests; it is not the current behavior contract.

## References & acknowledgements

- [PathOfBuildingCommunity/PathOfBuilding-PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
  (MIT) is the test reference: a pinned Lua checkout under `vendor/` runs the
  parity comparisons and the calculation oracle. Game data and item wording
  define the intended rules; the Lua checkout is a cross-check, not the
  authority when it disagrees with game evidence. Fields still derived from PoB2
  reach PoBR only as frozen files in the pinned `compat_seed` or in PoBR's
  `rules/engine/` ([remaining dependencies](docs/pob2-differences.md)).
- [ackness/repoe](https://github.com/ackness/repoe), a fork of RePoE, and
  [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) —
  the game and language data packages PoBR consumes.
- [poe2db.tw](https://poe2db.tw/) and the PoE2 Wiki — sources for game
  mechanics and text translations.

## License

The code is released under the [MIT](LICENSE) license.

This project is not affiliated with or endorsed by Grinding Gear Games. The
game data the application consumes is derived from Path of Exile 2 client
assets and is copyrighted by Grinding Gear Games; it is distributed solely for
build-calculation interoperability, in line with Path of Building community
practice.
