# Documentation Index

Choose an entry point by task. `mise.toml`, API types, and regression tests
are authoritative where prose lags.

<a id="current-guides-and-contracts"></a>

## Using PoBR

| Goal | Guide |
| --- | --- |
| Overview and importing your build | [Project README (English)](../README.md) / [简体中文](../README.zh-CN.md) |
| Install and use the standalone CLI (`pobr`) | [CLI Guide](cli.md) |
| Connect AI coding agents (`pobr setup`, CLI-only, 12 prompts, playbooks) | [AI Agent Setup](agent-setup.md) / [简体中文](agent-setup.zh-CN.md) · [Playbooks (ZH)](agent-playbooks.zh-CN.md) · [PoE2 Build Logic (ZH)](poe2-build-logic.zh-CN.md) |
| Run the Web app locally | [Web README (English)](../web/README.md) / [简体中文](../web/README.zh-CN.md) |
| Paste share codes, import files, or move builds across devices | [Import and Share Formats](import-formats.md), [Web Build Workspace](web-contracts.md#web-build-workspace), [WeGame Import](wegame-import.md) |
| Upgrade planners, trade search, and jewel search | [Web Feature Contracts](web-contracts.md#upgrade-guidance), [Trade Special Affixes](trade-special-affixes.md), [Jewel Search](jewel-search.md) |
| UI screenshots and sample inputs | [Screenshots and Sources](assets/screenshots.md) |
| Report an issue or contribute | [Contributing](../CONTRIBUTING.md) / [简体中文](../CONTRIBUTING.zh-CN.md), [Security Policy](../SECURITY.md) |

## Embedding the Calculation Engine

| Topic | Document |
| --- | --- |
| Standalone WASM package & Developer SDK (`sdk.mjs`) | [Download, Verify, Run, and Measure](wasm-package.md) |
| Build state, import, saved sessions, snapshots, and calculation sessions | [Build Model](build-model.md) |
| JSON / CLI outputs, units, and explanation fields | [Calculation Outputs](calc-outputs.md) |
| Web UI actions, persistence, and API consumer contracts | [Web Contracts](web-contracts.md) |
| Supported calculation scope and assumptions | [Mechanics Notes](mechanics/README.md), [PoB2 Differences](pob2-differences.md) |

## Development and Maintenance

Start with [CONTRIBUTING.md](../CONTRIBUTING.md) and [AGENTS.md](../AGENTS.md)
(concise rules for humans and agents). Deeper architecture, dependency
direction, and cross-cutting policies live in
[Maintainer Guide](maintainer-guide.md).

| Task | Document |
| --- | --- |
| Multi-repo architecture, local 3-repo testing, and cross-repo PR ordering | [Cross-Repository Contributor Guide](cross-repo-guide.md) / [简体中文](cross-repo-guide.zh-CN.md) |
| Environment setup, focused tests, caches, CI, review, and deployment | [Development and CI Workflow](development-workflow.md) |
| Source vs. data vs. reference vs. rebuildable paths | [Repository Layout](development-workflow.md#repository-layout) |
| Add a modifier rule, Calcs field, or mechanic | [Change Recipes](recipes.md), [Contributing Modifiers](contributing-mods.md) |
| Investigate numeric diffs, dropped inputs, or unsupported lines | [Diagnostics and Line Usage](diagnostics.md) |
| Adopt game/locale/art packages, cut a release, or roll back | [RELEASING.md](../RELEASING.md) |
| Data lock, import, runtime bundles, and local selection | [Data Pipeline](../pipeline/README.md), [Domain Policies & Rules](../rules/README.md), [Data Directory](data-directory.md), [Version-Bump Architecture](version-bump-architecture.md) |
| Data provenance, three-repo ownership, and storage boundaries | [Data Architecture](data-architecture.md) |
| Active package status, domain gaps, and current priorities | [Data Status](data-status.md), [RePoE Encyclopedia Backlog](repoe-encyclopedia-backlog.md) |
| Cross-check against pinned PoB2 Lua | [PoB2 Oracle](../tools/pob2-oracle/README.md) |
| Measure build performance or WASM bundle size | [Slow Builds and On-Demand Reports](development-workflow.md#slow-builds-and-on-demand-reports), [WASM Package](wasm-package.md) |

## Reference Material and Documentation Upkeep

[Legacy Mechanics Reference](mechanics/reference/README.md) preserves early
PoE2 0.5.0 Chinese derivation notes referenced by source comments and tests; it
is not a current behavior contract. Check [Mechanics Notes](mechanics/README.md),
game data, and regression tests for current behavior. Images for docs and
READMEs live under [docs/assets/](assets/README.md).

Keep conventions organized by topic and update affected paragraphs in place
when behavior changes. Keep personal research, implementation plans, and
one-off benchmarks in ignored local directories (`.cache/` or `study/`).
