---
name: workflow
description: Route PoBR work across the pobr, repoe, and poe2-zh-cn-stats three-repository framework and to the documents owning PR, review, validation, CI, and release rules. Use when preparing or reviewing a PoBR PR, deciding which repository owns a fix, planning a cross-repo change, bumping data/art locks, or modifying CI automation.
---

# PoBR Workflow Adapter

Routes work across PoBR's three repositories and links to each rule's single
owner document. Read the owner document directly instead of duplicating rules.

| Need | Owner document |
| --- | --- |
| Concise hard rules, commands, and pitfalls | [AGENTS.md](../../../AGENTS.md) |
| Architecture, validation tiers, parity, diagnosis loop, and parallel agents | [docs/maintainer-guide.md](../../../docs/maintainer-guide.md) |
| External contributor expectations & ownership table | [CONTRIBUTING.md](../../../CONTRIBUTING.md) |
| Local three-repo testing (no publish permissions) & multi-repo PR ordering | [docs/cross-repo-guide.md](../../../docs/cross-repo-guide.md) |
| Daily commands, caches, CI routing, merge mechanics, and external PRs | [docs/development-workflow.md](../../../docs/development-workflow.md) |
| Data adoption, art lock updates, releases, deployment, and rollback | [RELEASING.md](../../../RELEASING.md) |
| Maintainer application release runbook (manual) | [release-pobr skill](../release-pobr/SKILL.md) |
| Data architecture & current gaps | [docs/data-architecture.md](../../../docs/data-architecture.md), [docs/data-status.md](../../../docs/data-status.md) |

## Three-Repository Routing

Put each fix in the repository that owns it:

- **`ackness/repoe`** (skill: `.agents/skills/repoe-workflow/`): client
  acquisition, DAT/PSG/CSD/`.it` decoding, neutral facts (`facts/<patch>-<n>`),
  WebP visual atlases (`art/<patch>-<n>`), async China text
  (`china-text/<patch>-<n>`), and standalone `trade2` snapshots.
- **`ackness/poe2-zh-cn-stats`** (skill: `.agents/skills/locale-workflow/`):
  `en` / `zh-CN` / `zh-TW` curation, templates, native pairing, and
  `locale/<patch>-<m>` Releases.
- **`ackness/pobr` (this repo)**: data contracts (`pobr-data`), evergreen rules
  (`rules/`), `pobr-pack` compiler, calculation engine, CLI/WASM/SDK, Web UI,
  `pipeline/data.lock.json` (+ review lock `pipeline/data.lock.v3.json`), and
  `web/art.lock.json`.

**Cross-repo changes:**
- **External contributors**: test end to end with local `.cache/` ZIPs and open
  separate, cross-linked PRs in dependency order (`repoe` -> `poe2-zh-cn-stats`
  -> `pobr`); never point locks at local paths or branches
  ([docs/cross-repo-guide.md](../../../docs/cross-repo-guide.md)).
- **Maintainers**: adopt owner Releases only through a reviewed
  `pipeline/data.lock.v3.json` PR (`mise run patch:sync:pr`), strict
  `patch:sync` replay, and `mise run data:adopt` (never branch pulls). Update
  `web/art.lock.json` only from published `art/<patch>-<n>` Releases.

## Workspace, CI, and Release Hygiene

- Keep one checkout per repo; use isolated worktrees/branches for parallel
  writers and never use `git stash`. Remove clean merged worktrees; preserve
  intentional retention refs (`refs/artifacts/*` in `poe2-zh-cn-stats`).
- **One axis per PR**: keep engine/code PRs, data-lock adoption PRs, and
  version-bump release PRs separate.
- **Workflow boundaries**: `pr.yml` owns PR routing and `PR gate` /
  `PR integration / Full gate`; `ci.yml` owns reusable/manual/nightly full CI;
  `release.yml` owns tag validation, GitHub Release publishing, and Cloudflare
  Pages deployment. Never dispatch a duplicate CI run when PR CI already runs.
- When changing process, update executable policy and tests first, then docs
  and templates, and run `mise run check:workflows` (`python3 -m devtools check-docs`).
- Report local, committed, pushed, and enforced GitHub state accurately; never
  claim remote enforcement from local files alone.
