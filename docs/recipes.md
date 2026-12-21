<a id="change-recipes"></a>

# Change Recipes

Exact files to edit and optional focused checks for common PoBR changes. General
rules live in [Maintainer Guide](maintainer-guide.md), mechanic specs in
[Mechanics Notes](mechanics/README.md), and modifier rule syntax in
[Contributing Modifiers](contributing-mods.md).

Select checks using [validation tiers](maintainer-guide.md#validation-tiers)
and report what you inspected, ran, and left unrun. Coordinators verify batches
primarily via automatic PR Full CI
([CI responsibilities and triggers](development-workflow.md#ci-responsibilities-and-triggers)).

<a id="find-what-already-exists-no-compilation"></a>

## Find What Already Exists (No Compilation)

| What to look up | Command |
| --- | --- |
| Game stat IDs, full source text, line usage ledger, and nearby rules for one line | `mise run gap "<line or template>"` (set `POBR_BIN` / `POBR_CACHE_DIR` in a fresh worktree to avoid compiling) |
| Skills, stats, base items, passive nodes, or uniques in game data | `mise run lookup <id or name>` |
| Code reading modifier name `X` | `rg -n '"X"' crates/pobr-calc/src crates/pobr-rules/src crates/pobr-build/src` (commonly `named("X")`, `sum(.., "X")`, `flag(.., "X")`) |
| Existing modifier rules for similar wording | `rg -n -i '<distinctive word>' data/overlay-common/special_mods.json` |
| Existing skill stat-ID mappings | `rg -n '<stat_id>' crates/pobr-rules/src/rules/skill_stats.rs` |
| Available Rust test suites | `mise run targets` |

<a id="add-one-game-line-item-passive-jewel-flaskcharm-text"></a>

## Add One Game Line (Item, Passive, Jewel, Flask, or Charm Text)

1. Look up the game stat ID and existing modifier readers using the table above.
2. Choose the right layer:

   | Situation | Where to edit |
   | --- | --- |
   | Existing modifier name just needs a value or condition | `rules/common/special_mods.json` AND `data/overlay-common/special_mods.json` (must stay byte-identical) |
   | Skill or support gem stat | Stat-ID -> modifier mapping in `crates/pobr-rules/src/rules/skill_stats.rs` (record provenance via `exporter_rule`) |
   | Logic JSON cannot express | Handler in `crates/pobr-rules/src/rules/handlers/`, referenced by `handler_id` |
   | Recognized text that never affects any calculation output | `"mods": []`, `"batch": "S0"` |
   | Recognized text whose mechanic is not yet implemented | `"mods": []`, `"batch": "unmodelled"`, explaining what is missing in `source_note` |

3. Populate `id`, `pattern` (lowercase full-line Rust regex), `mods`, `batch`
   (`S2` for new manual rules), `verified: false`, `game_source` (game stat ID),
   `exporter` (`"absent"` if PoB2 omits it, `"differs"` if semantics differ,
   omitted if identical), `examples` (verbatim game lines, used as regression
   fixtures), and `source_note`.
4. After integrating a rule batch, run `mise run data:prepare` (refreshes
   `generated/prepared-receipt.json`),
   `mise exec -- cargo run -p pobr-parity -- mod-audit --data "data/$(cat data/CURRENT)" --check`,
   and `mise exec -- cargo test -p pobr-parity --test real_data`.
5. Add reader code only if no reader exists or new behavior is required, and add
   a regression test in the nearest file under `crates/pobr-calc/tests/<suite>/`
   or `crates/pobr-rules/tests/<suite>/` (`mise exec -- cargo test -q -p pobr-calc --test <suite> <test>`).
6. Document new assumptions or mechanic rules in
   [docs/mechanics/](mechanics/README.md); record deliberate PoB2 differences in
   [pob2-differences.md](pob2-differences.md) and
   `devs/scripts/known-differences.json`.

<a id="add-one-calcs-display-field"></a>

## Add One Calcs Display Field

1. Confirm the value already exists on `OutputTable`
   (`crates/pobr-calc/src/calc/output.rs`) or derives from retained calculation
   intermediates (never recompute independently).
2. Update:
   - `crates/pobr-build/src/display/catalog.rs`: add
     `computed("<Id>", Cat::..., Vt::...)` and `"<Id>" => output.<field>` (and
     register PoB2 key mapping in `tools/pobr-parity/src/pob_keys.rs` if
     needed).
   - Breakdown view: add derived formula in
     `crates/pobr-build/src/display/detail_views.rs`, list the ID in
     `DERIVED_STATS`, and keep `pobr_build::breakdown::detail::detail_kind` in
     sync.
   - Labels: add keys under `detail` in `web/src/locales/<lang>.json` (and run
     `mise run i18n:check`).
3. Add a regression test verifying the value and breakdown inputs
   (`mise exec -- cargo test -q -p pobr-build --test display display_catalog`).
4. Cross-check PoB2 on a few builds if needed using
   `target/debug/pobr-parity calculate-build --file <code.txt> --reference-basis --json`
   against `.cache/pob2-oracle/<code-hash>-<inputs-hash>.json`.

<a id="implement-a-missing-mechanic"></a>

## Implement a Missing Mechanic

Confirm scope under
[static simulation scope and trade-offs](maintainer-guide.md#static-simulation-scope-and-trade-offs),
then follow the steps above. Base rules on `data/<version>/base/` stat IDs,
constants, item/gem text, and official patch notes, and document them under
[docs/mechanics/](mechanics/README.md). Use vendored PoB2 only as a cross-check
(never cite Lua line numbers), and explicitly note any unverified in-game
assumptions.

<a id="batches-and-the-gate"></a>

## Batches and the Gate

Group related entries in one branch and validate once at the end of the batch:
`mise run data:prepare`, `pobr-parity mod-audit --check`, and
`cargo test -p pobr-parity --test real_data` (no edits to
`pipeline/data.lock.json`). For pure refactors to `tools/pobr-pack/` or
`crates/pobr-data/` expected to produce byte-identical snapshots, also verify:

```bash
mise exec -- python3 -B -m devtools patch:sync --lock pipeline/data.lock.json --baseline-data data
```

Confirm `snapshot_byte_identical` is true. Before pushing:

```bash
mise run check:pr                         # Pre-push changed-area check (or via `mise run hooks:install`)
mise run ci-status --branch <pushed-ref>  # Inspect triggered CI runs
mise run gate                             # Optional local batch validation (includes accuracy)
mise run gate --only core,parity          # Re-run failed steps only
```

<a id="working-in-a-new-worktree"></a>

## Working in a New Worktree

Fresh worktrees start with empty `target/` and `.cache/` directories. Prepare
data with `mise run data:prepare` (and `mise run setup` if running Web checks).
To avoid cold builds or recomputing diagnostic caches when needed:

```bash
mise run warm /path/to/warm/checkout                              # Copy target/debug (CoW if supported, else cp -a)
export POBR_BIN=/path/to/warm/checkout/target/debug/pobr-parity   # Reuse an existing parity CLI for read-only analysis
export POBR_CACHE_DIR=/path/to/warm/checkout/.cache               # Share line-usage & oracle caches
```

`POBR_BIN` runs the other checkout's engine—use it only for read-only lookups
and baseline comparisons; always validate your worktree's changes against its
own compiled code.
