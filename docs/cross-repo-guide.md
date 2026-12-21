# Cross-Repository Contributor Guide

**English** | [简体中文](cross-repo-guide.zh-CN.md)

PoBR is built from **three independent Git repositories** that communicate only
through immutable, SHA-256-pinned GitHub Releases. This guide explains how all
three fit together, how external contributors (human or AI agent, with no push
or release permissions) can develop and verify cross-repo changes locally, and
how multi-repo PRs are ordered and merged.

## 1. Architecture at a Glance

```mermaid
flowchart LR
  Client["PoE2 Client / CDN / China Capture"] --> Repoe["ackness/repoe (Python)"]
  Repoe -- "facts/<patch>-<n>\n(repoe-facts-<patch>.zip)" --> Locale["ackness/poe2-zh-cn-stats (Node)"]
  Repoe -- "china-text/<patch>-<n>\n(async zh-CN text)" --> Locale
  Repoe -- "facts/<patch>-<n>" --> Pobr["ackness/pobr (Rust + Web)"]
  Repoe -- "art/<patch>-<n>\n(repoe-art-<patch>.zip)" --> PobrWeb["pobr Web (web/art.lock.json)"]
  Locale -- "locale/<patch>-<m>\n(pobr-locale-<patch>.zip)" --> Pobr
  Pobr -- "tools/pobr-pack + rules/" --> Runtime["Schema-3 Runtime Snapshot & Web Pack"]
  Runtime --> Ship["v0.x.y Release (CLI, WASM SDK, pobr.win)"]
```

| Repository | Default branch | Owns | Published artifacts |
| --- | --- | --- | --- |
| [ackness/repoe](https://github.com/ackness/repoe) | `master` | Client acquisition, DAT/PSG/CSD/`.it` decoding, neutral facts, WebP sprite atlases, async China capture text, standalone `trade2` snapshots | `facts/<patch>-<n>`, `art/<patch>-<n>`, `china-text/<patch>-<n>` |
| [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) | `main` | `en` / `zh-CN` / `zh-TW` curation, trade dictionary, native catalog pairing, PoBR locale assembly | `locale/<patch>-<m>` |
| [ackness/pobr](https://github.com/ackness/pobr) | `master` | Data contracts (`pobr-data`), evergreen domain policies (`rules/`), `pobr-pack` compiler, calculation engine, CLI (`pobr`), WASM + Developer SDK, Web UI | `v0.x.y` (CLI tarballs, WASM SDK tarball, data tarball, `pobr.win`) |

**Key boundary rules:**
- Fix every bug in its owning repository (never patch raw client facts or game
  translations inside `pobr`; never add PoBR gameplay formulas inside `repoe`
  or `poe2-zh-cn-stats`).
- Never commit `.cache/`, `data/<patch>/`, `web/src/fixtures/*.json`, or raw
  PoE2 client files.
- Published release tags (`facts/*`, `art/*`, `china-text/*`, `locale/*`, `v*`)
  are immutable; mistakes are always fixed forward with `<n+1>`.

## 2. Recommended Multi-Repo Workspace Layout

Place all three forks side by side inside a **plain directory** (do not run
`git init` in the parent directory):

```text
pobr-workspace/          # plain directory (no .git)
├── repoe/               # your fork of ackness/repoe
├── poe2-zh-cn-stats/    # your fork of ackness/poe2-zh-cn-stats
├── pobr/                # your fork of ackness/pobr
└── wt/                  # optional git worktrees for parallel branches/agents
```

Initialize each repository with its own `mise` environment:

```sh
# 1. RePoE (Python + uv)
(cd repoe && mise trust && mise install --locked && mise bootstrap --only packages && mise run setup && mise run check)

# 2. Translations (Node)
(cd poe2-zh-cn-stats && mise trust && mise install --locked && mise run setup && mise run check)

# 3. PoBR (Rust + Node/pnpm + Python + wasm-pack)
(cd pobr && mise trust && mise bootstrap --only packages,tools,task && mise run data:prepare)
```

For `pobr` Web builds that include item/skill sprites, also run `mise run art:prepare`.

## 3. Decision Guide: Single-Repo vs. Cross-Repo Change

| What you want to change | Repo(s) touched | Need local cross-repo wiring? |
| --- | --- | --- |
| Engine formula, skill/support/trigger logic, modifier rule (`rules/common/special_mods.json`), CLI/WASM/SDK, Web UI or UI copy (`web/src/locales/`) | `pobr` only | No — run `mise run data:prepare` and work directly in `pobr` |
| Chinese game text (stat lines, gem/base/unique/monster names, display supplements) | `poe2-zh-cn-stats` only | Optional — local rehearsal verifies display in `pobr` |
| Missing/broken DAT/PSG/CSD decoding, new table exported in `facts/*`, or new WebP sprite extraction in `art/*` | `repoe` (+ `pobr`, optionally `poe2-zh-cn-stats`) | **Yes** — follow Section 4 |
| New `pobr-pack` field requiring a newly exported `repoe` table + new `zh-CN` labels | All three repos | **Yes** — follow Section 4 |

## 4. External Contributor End-to-End Local Workflow

You do **not** need push rights, release tags, or GitHub Actions dispatch
secrets to test a change across all three repositories. Everything rehearses
cleanly under each repo's gitignored `.cache/` directory.

### Step 1: Produce a local facts (or art) archive in `repoe`

```sh
cd repoe
mise run check   # offline unit tests, schema checksums, Ruff, doc/architecture checks

# Rehearsal extraction from live CDN (or pass --client-ggpk /path/to/PoE2):
mise run facts:extract -- --patch latest --rehearsal
# Output: .cache/release/facts-<patch>/repoe-facts-<patch>.zip + SHA256SUMS
```

If you changed visual atlas extraction:

```sh
mise run art:extract -- --patch <patch> \
  --facts .cache/release/facts-<patch>/repoe-facts-<patch>.zip
# Output: .cache/release/art-<patch>/repoe-art-<patch>.zip + SHA256SUMS
```

### Step 2: Rehearse the locale package in `poe2-zh-cn-stats` (if locale changes are involved)

First build `pobr-pack` in your sibling `pobr` checkout (`cd ../pobr && mise exec -- cargo build --locked --release -p pobr-pack`), then run a local dry run in `poe2-zh-cn-stats`:

```sh
cd poe2-zh-cn-stats
mise run check   # offline tests, curation schema checks, doc checks

# Uses your local facts ZIP and local pobr checkout (writes only under .cache/):
mise run locale:publish -- \
  --facts ../repoe/.cache/release/facts-<patch>/repoe-facts-<patch>.zip \
  --pobr-repo ../pobr
# Fully offline alternative: add --offline --china-text none --compat-seed /path/to/seed.zip
# Output: .cache/release/locale-publish/.../pobr-locale-<patch>.zip + receipt.json
```

### Step 3: Verify consumption locally in `pobr`

Compile your local facts/locale ZIPs into a temporary directory under
`pobr/.cache/` using `pobr-pack` (without touching tracked `pipeline/data.lock.json`):

```sh
cd pobr
mise exec -- cargo build --locked --release -p pobr-pack

# Build an isolated schema-3 snapshot + web pack under .cache/local-e2e/:
# (reuse cached compat_seed from .cache/ or pass the pinned seed ZIP)
./target/release/pobr-pack build \
  --facts ../repoe/.cache/release/facts-<patch>/repoe-facts-<patch>.zip \
  --locale ../poe2-zh-cn-stats/.cache/release/locale-publish/<run>/pobr-locale-<patch>.zip \
  --rules rules \
  --compat-seed <path-to-compat-seed.zip> \
  --out-data .cache/local-e2e/data \
  --out-web .cache/local-e2e/web-pack \
  --strict
```

Point tests or CLI commands at the local snapshot via `POBR_DATA_ROOT`:

```sh
POBR_DATA_ROOT="$PWD/.cache/local-e2e/data" mise run test build skills <filter>
```

For local art archive verification, pass a temporary lock under `.cache/` plus
`--archive` to `web/scripts/prepare-art.mjs` (without mutating tracked
`web/art.lock.json`):

```sh
mise exec -- node web/scripts/prepare-art.mjs \
  --lock .cache/local-art.lock.json \
  --archive ../repoe/.cache/release/art-<patch>/repoe-art-<patch>.zip
```

Then sync it into `web/public/data/` via `mise run web sync-data` (keeping
`git status` clean of `.cache/` and untracked fixtures).

### Step 4: PR ordering and avoiding circular dependencies

Because PoBR's lock files (`pipeline/data.lock.json`, `web/art.lock.json`) pin
immutable GitHub Releases by SHA-256, **never** commit local file paths or
unreleased branch URLs into locks. Instead, split and order PRs like this:

1. **PR 1 — `ackness/repoe`**: land decoder / exporter / art changes (passes
   `verify.yml`). Mention the downstream consumer PR(s) in the description.
2. **Maintainer Release 1**: after PR 1 merges to `master`, a maintainer
   publishes `facts/<patch>-<n>` (or `art/<patch>-<n>`).
3. **PR 2 — `ackness/poe2-zh-cn-stats`** (if needed): land translation or
   producer updates referencing the published `facts/<patch>-<n>` digest.
4. **Maintainer Release 2**: after PR 2 merges to `main`, a maintainer
   publishes `locale/<patch>-<m>`.
5. **PR 3 — `ackness/pobr`**:
   - **Recommended decoupling pattern**: design `pobr-pack` and engine readers
     to tolerate an absent optional table cleanly (falling back or omitting the
     optional domain) so **PR 3 can be reviewed and merged independently of the
     data lock bump**, even in parallel with PR 1.
   - Once the upstream Releases exist, maintainers update `pipeline/data.lock.v3.json`
     / `pipeline/data.lock.json` (via `patch:sync:pr` + `mise run data:adopt`)
     or `web/art.lock.json` in a dedicated data-adoption PR (one axis per PR:
     never mix engine code changes and data lock updates in the same PR).

## 5. Fork PR & CI Practicalities for External Contributors

- **First-time CI approval**: GitHub Actions workflows on external fork PRs
  wait for a maintainer to approve the workflow run.
- **No repository secrets**: Fork PRs never receive dispatch or Cloudflare
  deploy tokens (`LOCALE_DISPATCH_TOKEN`, `POBR_DISPATCH_TOKEN`, Cloudflare
  credentials). All verification workflows run purely offline/public checks.
- **Rust-only `pobr` PRs without Node/Web setup**: If you are only editing
  Rust crates/rules and do not want to install `web/node_modules`, run:
  ```sh
  mise run data:prepare
  mise exec -- cargo fmt --all --check
  mise exec -- cargo clippy --locked -p <touched-crates> --all-targets -- -D warnings
  mise run verify <short-crate-name> <suite> [filter]
  mise run schema:check   # whenever apps/pobr-wasm or shared DTOs change
  ```
  State explicitly in your PR validation section what ran locally and that Web
  checks are deferred to automatic PR CI (`Contribution checks / PR integration / Full gate`).
- **`gh` commands in `repoe`**: `ackness/repoe` is itself a GitHub fork, so
  always pass `-R ackness/repoe` to `gh` commands.

## 6. Maintainer Routine Rollout Summary

Maintainers with publish rights follow the automated v3 pipeline (full step-by-step
runbooks live in each repository's `RELEASING.md`):

1. **RePoE** ([repoe/RELEASING.md](https://github.com/ackness/repoe/blob/master/RELEASING.md)):
   run `publish-facts.yml` (`dry_run=true`, then formal) -> publishes
   `facts/<patch>-<n>` and dispatches `repoe-facts-published` to
   `poe2-zh-cn-stats`. Separately run `mise run art:extract` and tag
   `art/<patch>-<n>` when visual atlases change.
2. **Translations** ([poe2-zh-cn-stats/RELEASING.md](https://github.com/ackness/poe2-zh-cn-stats/blob/main/RELEASING.md)):
   `publish-locale.yml` runs on dispatch (or manually) -> publishes
   `locale/<patch>-<m>` and dispatches `pobr-locale-published` to `pobr`.
3. **PoBR** ([RELEASING.md](../RELEASING.md)):
   `patch-sync-pr.yml` opens the `pipeline/data.lock.v3.json` review PR ->
   after merge, run `mise run patch:sync` + `mise run data:adopt` +
   `mise run data:accept` in a data-adoption PR -> update `web/art.lock.json`
   if art changed -> ship a separate `release/v0.x.y` PR + annotated `v0.x.y`
   tag.
4. **Status check at any time**: run `mise run patch:status` in `pobr` for a
   read-only cross-repo handoff summary.
