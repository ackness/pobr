# Development tools

These are maintained programs, with their own source and tests. Everyday commands
enter through [mise tasks](../mise.toml); game-facing commands live in `apps/`.

| Directory | Responsibility |
| --- | --- |
| `pobr-pack/` | Offline fact/locale compiler and config-relevance tool (`pobr-pack build` / `config-relevance` / `verify-rules`) shared by production `data:prepare`, `data:migrate`, and `patch:sync` workflows |
| `pobr-parity/` | Offline PoB2 parity diagnostics, L2 snapshots, `pob-keys`, and modifier rule audit (`mod-audit`) |
| [pob2-oracle/](pob2-oracle/README.md) | Run the pinned Lua reference through a headless bridge |

Client data acquisition and neutral `facts/*` publication belong to `ackness/repoe`
(and `locale/*` language packages to `ackness/poe2-zh-cn-stats`). Here in PoBR,
`tools/pobr-pack/` compiles those pinned inputs together with `rules/` and the three
remaining frozen/seed files from `--compat-seed` (`generated/special_vendor.json` and
`overlay/trade_catalog.json` copied verbatim via `COMPAT_SEED_FROZEN`, plus
`overlay/uniques.json` as baseline seed) into the runtime snapshot. PoBR import
does not certify a new source release. See the
[maintainer guide](../docs/maintainer-guide.md#workspace-layout) for tool boundaries
and the [pipeline guide](../pipeline/README.md) for the data lock and compatibility
seed inputs.

Put generated reports and temporary outputs in `.cache/`. Keep reproducible fixtures,
source declarations and regression expectations alongside the program that reads them.
