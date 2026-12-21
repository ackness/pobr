# Contributing to PoBR

**English** | [简体中文](CONTRIBUTING.zh-CN.md)

Thanks for helping. This page covers what a pull request needs; detailed rules
live in the documents linked below.

## Before you start

Use the latest stable [mise](https://mise.jdx.dev/) for local tools.
`mise trust && mise bootstrap --only packages,tools,task` prepares the everyday
environment; run commands with `mise run` or `mise exec --`. Optional tools are
installed by the task that needs them. CI uses official/maintained Actions with
the same pinned versions.

- [AGENTS.md](AGENTS.md) (imported by [CLAUDE.md](CLAUDE.md)) is the concise
  rule entry point for contributors and coding agents.
- [Maintainer guide](docs/maintainer-guide.md) covers architecture, validation
  scope, and cross-cutting conventions;
  [Mechanics notes](docs/mechanics/README.md) record game-mechanic rules and
  assumptions.
- [Cross-repository contributor guide](docs/cross-repo-guide.md) explains how
  the three repositories connect, how external contributors test changes across
  all three repos locally without publish permissions, and how to order
  multi-repo PRs.
- [docs/](docs/README.md) indexes feature contracts and guides. To add or fix a
  modifier rule, start with [Contributing modifiers](docs/contributing-mods.md)
  and [Change recipes](docs/recipes.md).

## Which repository owns the fix

PoBR calculates and renders using packages published by two upstream
repositories. Open the issue or pull request where the fix belongs:

| Problem | Repository |
| --- | --- |
| Wrong or missing game facts (bases, affixes, skills, passive tree, stat values), client decoding, or visual WebP art atlases (`facts/*`, `art/*`, `china-text/*`) | [ackness/repoe](https://github.com/ackness/repoe) |
| Wrong or missing Chinese game text: affix/stat wording, item/skill names, gem descriptions (`locale/*`) | [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) |
| Runtime JSON projection (`tools/pobr-pack`, `rules/`), modifier rules, stat meaning, calculations, build import/export, CLI/WASM/SDK, the Web app, and UI copy | `ackness/pobr` (here) |

A data or art fix reaches PoBR when its owner publishes a new Release and a
maintainer updates the lock ([RELEASING.md](RELEASING.md)). Do not commit raw
game data or game translations to PoBR itself. If you are unsure where a fix
belongs, open an issue here and a maintainer will route it.

## Cross-repository changes (external contributors)

You do **not** need push or release permissions in any repository to develop
and test a change that spans `repoe`, `poe2-zh-cn-stats`, and `pobr`:

1. Place sibling checkouts in a plain workspace directory (no `.git` at the
   parent).
2. Rehearse upstream outputs locally under `.cache/` (`mise run facts:extract -- --patch latest --rehearsal`
   in `repoe`; `mise run locale:publish -- --facts /path/to/facts.zip --pobr-repo /path/to/pobr`
   in `poe2-zh-cn-stats`) and verify PoBR against them locally.
3. Open separate, cross-linked PRs in dependency order (`repoe` -> maintainer
   publishes `facts/*` or `art/*` -> `poe2-zh-cn-stats` -> maintainer publishes
   `locale/*` -> `pobr`). Never point `pipeline/data.lock.json` or
   `web/art.lock.json` at local paths or unpublished branches.

Full step-by-step commands and dependency patterns:
[docs/cross-repo-guide.md](docs/cross-repo-guide.md).

## What a good change looks like

- **Follow the game's own data.** Implement mechanics from game stat IDs and
  constants in `data/<version>/base/`, modifier text, and official patch notes
  (cite them in code and tests, e.g.
  `attack_damage_final_permyriad_per_rage = 100`). Path of Building 2 is a
  regression baseline and cross-check, not the authority; never cite PoB2 Lua
  line numbers. Document deliberate differences in
  [PoB2 differences](docs/pob2-differences.md). The PoB2 reference checkout is
  pinned in `devs/reference-sources.json` (`mise run vendor`).
- **Prefer a general rule to a per-skill entry.** Fix the shared mechanism once
  instead of adding one allow-list line per skill name, and check which other
  entries share the bug.
- **Reproduce changed behavior.** Logic and calculation fixes need focused
  regression assertions. Never lower a parity baseline to make a test pass.
- **Keep it focused.** One problem per pull request. Code, comments, PR
  descriptions, and developer docs are in English.

## Checks

Choose checks by risk and cost
([validation tiers](docs/maintainer-guide.md#validation-tiers)). Docs need
diff/link review (`python3 -m devtools check-docs`). Real-data tests require
`mise run data:prepare` first; Web builds needing local item/skill sprites
require `mise run art:prepare`.

```bash
mise exec -- cargo check --locked -p pobr-calc --lib  # Optional targeted compiler check
mise run verify build skills <filter>                # Focused tests, fmt, and Clippy
mise run schema:check                                # Check WASM TypeScript contract drift
mise run check:workflows                             # Automation & doc-link checks (no Rust build)
mise run web test <file>                             # Targeted Web unit test
mise run check:pr                                    # Before pushing: changed areas, offline
```

Working on a Rust-only fork PR without installing `web/node_modules`? Run
`mise exec -- cargo fmt --all --check`, targeted `cargo clippy` / `cargo test`
(plus `mise run schema:check` if touching `apps/pobr-wasm` or shared DTOs), and
state clearly in your PR what ran locally and what is deferred to PR CI.

Report what you inspected, exact commands/results, and anything left unrun. A
review or compiler check does not prove runtime assertions passed.

PRs that change Rust, active data, or the pipeline automatically run full CI
(first-time external contributors wait for maintainer approval to trigger GitHub
Actions). Check `PR gate` and `PR integration / Full gate` on the current head
before merging; do not dispatch a second manual CI run. See
[CI responsibilities and triggers](docs/development-workflow.md#ci-responsibilities-and-triggers).

## Pull requests and review

Use one PR for one problem. Describe the problem, resulting behavior, actual
validation, and remaining limits using `.github/pull_request_template.md`.
Include before/after captures for visible UI changes. Draft PRs are welcome.

For substantial or risky changes, use an independent reviewer and note the
checked commit plus any limits. Small fixes and documentation do not need an
extra agent or audit form. Keep follow-up fixes on the same PR and re-verify
affected evidence after updates.

Maintainers normally request changes on your PR. If a takeover is needed,
follow-up commits preserve your work and credit; a replacement PR links to
yours and explains its eventual closure. See
[handling external PRs](docs/development-workflow.md#handling-external-prs).
