# PoBR — Path of Exile 2 Build Planner

**English** | [简体中文](README.zh-CN.md)

[![PoBR: lightweight, fast Path of Exile 2 build planning in your browser. Compare gear and support gems, and plan passive upgrades. Open source, powered by Rust and WebAssembly.](.assets/pobr-preview-en.jpg)](https://pobr.win)

**Compare gear, support gems and passive upgrades before changing your build.**

PoBR (Path of Building in Rust) is an open-source **Path of Exile 2 build planner
that runs in your browser**. Import a PoB2 build code or WeGame share link, inspect
your damage and defences, and preview your next upgrade. Powered by Rust and
WebAssembly, with English, Simplified Chinese and Traditional Chinese interfaces.

**[Try PoBR in your browser](https://pobr.win)** ·
[Pages fallback](https://pobr-web.pages.dev) ·
[Release notes](https://github.com/ackness/pobr/releases) ·
[Report a problem](https://github.com/ackness/pobr/issues)

> **Beta:** ready to try, with incomplete game-mechanic coverage. Check unsupported
> effects and combat settings before relying on an upgrade comparison.

## The current app

| Equipment and live character stats | Compare complete items |
| --- | --- |
| [![Equipment layout with live damage, defence and resistance stats](docs/screenshots/equipment.png)](docs/screenshots/equipment.png) | [![An example ring compared against both equipped rings](docs/screenshots/item-comparison.png)](docs/screenshots/item-comparison.png) |
| **Inspect skill groups and support gems** | **Inspect the allocated passive tree** |
| [![Current skill groups and support controls](docs/screenshots/support-upgrades.png)](docs/screenshots/support-upgrades.png) | [![Current passive tree with allocated nodes](docs/screenshots/passive-tree.png)](docs/screenshots/passive-tree.png) |

Captured from the live site with ego-lite on October 30, 2026, using release
v0.0.43 and a public regression build. The screenshots show the Simplified Chinese
interface. They illustrate the app, not a recommended build.
[Capture details and more views](docs/screenshots/README.md).

## What you can do

- **Compare an item before buying.** Paste a complete item copied from the market
  and see its effect on damage per second (DPS), effective hit pool (EHP) and
  resistances across compatible equipped slots and allocated jewel sockets.
- **Find support combinations for your skill.** Compare evaluated gem sets,
  exclude supports you do not want to use, and preview level or quality upgrades.
- **Plan your next passive points.** Explore connected routes that include travel
  costs, preview node changes, then apply a plan when you choose.
- **Search the market for your build.** Generate official PoE2 market links with
  relevant affix weights, character-level requirements and a budget filter.
- **Understand the numbers.** Inspect damage breakdowns and modifier sources while
  editing equipment, skills and combat configuration.

## Try it with your build

1. [Open the web app](https://pobr.win), then choose **Build library** in the top
   bar, or **Import or create a build** on the empty Overview.
2. Open **Import a build** and paste a **PoB2 build code** or a supported share
   link such as **WeGame PoE2** or a poe.ninja build-share page. Use **Import from
   file** for a game planner or older China-client `.build` file, or a PoBR save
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

The calculation engine is written in Rust and shared by the WebAssembly app and
CLI. Modifier parsing supports offline precompilation; calculation tracing and
source attribution are exposed through `TraceGraph` and `AttributionReport`.
Stable IDs separate calculation from translated display text. PoB2 parity tests
guard the recorded regression baseline; they do not imply complete mechanic
coverage.

Game and language data are not stored in this repository. Two companion
repositories publish them as versioned GitHub Releases:
[ackness/repoe](https://github.com/ackness/repoe) the game package decoded from
the PoE2 client (including its English text), and
[ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) the
Simplified and Traditional Chinese language package. PoBR pins both
in `pipeline/data.lock.json` and imports them with `mise run data:prepare`
([data architecture](docs/data-architecture.md)).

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
[WASM package guide](docs/wasm-package.md#runtime-performance-comparison) for
optional performance measurements and their limits.

Rust **edition 2024**; apps and tools inherit the workspace release version.
The seven internal libraries keep independent versions.

## Documentation

| I want to… | Start here |
| --- | --- |
| Find a guide | [Documentation index](docs/README.md) |
| Understand the folders | [Source, data and local artifacts](docs/development-workflow.md#repository-layout) |
| Contribute code | [CONTRIBUTING.md](CONTRIBUTING.md), [AGENTS.md](AGENTS.md), [maintainer guide](docs/maintainer-guide.md) |
| Update game data or ship a release | [Release runbook](RELEASING.md) (Chinese) |
| Add or fix a modifier | [Modifier guide](docs/contributing-mods.md), [change recipes](docs/recipes.md) |
| Understand the API | [Build model](docs/build-model.md), [calculation outputs](docs/calc-outputs.md), [WASM package](docs/wasm-package.md) |
| Check mechanics | [Mechanics](docs/mechanics/README.md), [deliberate differences](docs/pob2-differences.md) |

The workspace has seven Rust libraries, two apps and one Rust tool. The React /
TypeScript app lives in `web/`. The maintainer guide describes the architecture
and data flow. Historical research in `agent-docs/` needs checking against current
game data and tests; it is not the current behavior contract.

## References & acknowledgements

- [PathOfBuildingCommunity/PathOfBuilding-PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
  (MIT) is the test reference: a pinned Lua checkout under `vendor/` runs the
  parity comparisons and the calculation oracle. Game data and item wording
  define the intended rules; the Lua checkout is a cross-check, not the
  authority when it disagrees with game evidence. Fields still derived from PoB2
  reach PoBR only as frozen files inside the RePoE game package
  ([remaining dependencies](docs/pob2-differences.md)).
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
