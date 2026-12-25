# Stage 1 Architecture Verification Spec (E1–E5)

This document defines the exact inputs, rerun commands, and Go/No-Go criteria for
the Stage 1 vertical slice. Any missing, failed, or non-reproducible gate is a
**No-Go** for Stage 2 full rebuild.

## Locked Inputs (Read-Only `<workspace>/inputs/`)

| Input | Tag | SHA-256 |
|---|---|---|
| `repoe-facts-1.0.0.5.3.zip` | `facts/1.0.0.5.3-1` | `42cc21da982588c1ffc64cebf0f1ad91831b5c8d0b24b79488142f2997cb63fb` |
| `pobr-locale-1.0.0.5.3.zip` | `locale/1.0.0.5.3-2` | `3acd10c814940604f8dee15b42035651e2e2eac4889db3acb47a77dae9225f4d` |

Zero `compat_seed`, zero PoB2 production files, zero legacy fixtures.

## Experiment Matrix & Go/No-Go Gates

| ID | Scope | Pass Criteria |
|---|---|---|
| **E1** | Zero-seed pack compiler (`crates/pack`) | Compiles `facts/1.0.0.5.3-1` into one deterministic `game-pack` without `compat_seed`; pack loads cleanly and preserves ordered stat slots, local flags, and CSD branches. |
| **E2** | Item affix subset (`Domain=1, Gen∈{1,2}`: 2,703 rows / 555 ordered stat combos) + CSD reverse disambiguation | `>=95%` (`>=528/555` combos & `>=2,568/2,703` rows) covered by family/exact bindings with positive+negative behavior checks; unmapped slots remain explicit `Unsupported`; ambiguous clipboard text (`10% increased Attack Speed`) returns `Ambiguous` when slot/base context is absent. |
| **E3** | 9 stress mechanics on immutable stage pipeline + `<5%` pure plugins | All 9 pass with zero skill/unique dispatch inside core stages: local vs global attack speed, dual-wield alternating vs simultaneous cadence, dual-wield poison cap competition, 33ms server-tick cooldown quantization, chaos double ES loss, Frostfire grouped-additive More, Dark Effigy non-bootstrapping target count, Rally cross-actor snapshot, Blood Nova authored vs ignored stat provenance. |
| **E4** | Core-driven `planner` (`evalBatch`) + Agent/Human `cli` + `wasm` | Support ranking planner depends only on `core` public API (`evalBatch`); `cli` provides `--format auto` (CSV/KV), `--json`, `--fields`, `--max-output-bytes`, `--skill`, `doctor`, CoW `what-if`/`verify`, `serve --stdio`, deterministic exit codes `0..5`, propagating `coverage_gate`; `wasm32` builds cleanly under `<600 KiB` gzip. |
| **E5** | Locale independence check | Prototype extracts translatable keys directly from `facts/1.0.0.5.3-1` with zero Rust / `pobr-pack` / `compat_seed` dependency, diffed against `locale/1.0.0.5.3-2` to quantify exact remaining translation surface. |

## Sanitized Evidence Location

Store raw measurement reports outside worktrees in `<workspace>/.local/progress/`.
