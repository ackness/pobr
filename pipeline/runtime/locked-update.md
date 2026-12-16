# Locked data candidates and explicit local selection

`mise run data:update` is a local tool: it prepares a complete candidate from a
[build-data lock](build-data.md) you name, or explicitly selects it in this
checkout's `data/`, for example to rehearse a rollback or compare two locks. It
never edits `pipeline/data.lock.json`. Adopting new owner data goes through a reviewed
`pipeline/data.lock.v3.json` PR (`mise run patch:sync:pr`) followed by strict replay and
`mise run data:adopt` instead (historical v2 locks used `mise run data:bump`); the steps are
in [RELEASING.md](../../RELEASING.md).
A patch number alone is insufficient: under `pobr-data-lock/v3`, the lock pins exact
immutable external inputs (`facts`, `locale`, `compat_seed`, optional `test_fixtures`),
compiled reproducibly with `rules/` and `tools/pobr-pack` and sealed into
`generated/prepared-receipt.json` (historical v2 locks pinned snapshot and runtime identities
directly); PoBR has no table exporter or vendor-based upgrade path.

```sh
# Prepare a fresh complete candidate. CURRENT and installed data remain unchanged.
mise run data:update --lock pipeline/data.lock.json --out .cache/update-review
# Optional --patch only checks the lock's target; it cannot relabel old data.
mise run data:update --lock pipeline/data.lock.json \
  --patch 1.0.0.4.3 --out .cache/update-review-2 --offline
# Explicit local selection, including a same-version refresh:
mise run data:update --lock pipeline/data.lock.json --out .cache/update-select \
  --activate --expected-current 1.0.0.4.3
```

`--lock` and a fresh `--out` are required. `--activate` and `--expected-current`
must occur together. Before preparation, a mismatched requested patch or current
marker fails. The prepared bundle is retained for review even if later validation
or selection fails (for v3 locks, a sibling `<out>.prepared-receipt.json` sidecar is also
written and installed into `data/<patch>/generated/prepared-receipt.json` upon activation).
`--offline` uses the same byte/hash checks as normal preparation; explicit `--game` /
`--language` local owner inputs apply only to historical v2 locks (v3 locks require formal
inputs). There is no discovery or old-snapshot fallback. `data:version` reports the selected
local marker; official version observation runs in the independent RePoE checkout with
`mise run client:version`. An observed version never edits PoBR locks or selects CURRENT.

Selection requires an installed, hash-valid schema-3 previous snapshot. It verifies the
candidate and requires the entire shared layer to match the installed one. A custom
`--data-root` names that installed directory directly, regardless of its basename.
A change to shared rules/facts requires a separate reviewed migration; this command
does not overwrite them or claim arbitrary cross-version shared compatibility.

The isolated validation root includes the target, common layer and read-only
historical snapshot links. Sequential version (`python3 -m devtools dev versions`), GameData
(`pobr-gamedata` lib/tests), and L2 parity (`cargo test -p pobr-build --test parity
output_snapshot::output_snapshot_matches -- --exact`, asserting at least one test passes with
a temporary candidate `POBR_SNAPSHOT_LOCK`) gates run on that root before publication.
`POBR_BLESS_PINS` and `POBR_OUTPUT_SNAPSHOT` are removed; the command cannot bless counts or
numeric goldens. Gate logs go to stderr and the final result to stdout. The new runtime
identity and original installed files are checked again before the existing
publication/rollback transaction replaces the target (and installs `prepared-receipt.json`
when present) and atomically changes CURRENT. A failed publication restores the old target; a
failed rollback retains the recoverable backup and reports its path.

A local `patch/` already belonging to the target directory survives a same-version
refresh. It stays outside the sealed runtime identity and must pass the normal
consumer gates. An old version's patch is not inferred to apply to another patch.
Ordinary pinned installs also preserve that explicit local layer and recognized
maintenance caches, while rejecting unknown extra runtime files or changed pins.

For a selection based on a previously observed installed runtime, also pass
`--expected-runtime <64-hex-runtime-identity>`. It requires `--activate`, checks
the previous snapshot before preparation, and checks it again under the selection
lock before validation/publication. This distinguishes two installed compositions
with the same patch number: a late candidate cannot replace a different runtime
that was selected first. The selection receipt records the previous runtime.
It does not replace the separate comparison of default lock/composition metadata
when adopting a candidate in Git.

This operation selects local data only. Source acceptance, interpretation review,
CI, app assets/deployment and rollback of application code remain separate. After
an authorized target/lock update, `mise run data:prepare --lock <lock>` prepares
its fixed build assets and test inputs; `mise run web sync-data` updates the local
browser data. No complete snapshot or archive is committed to PoBR or published
in its data refs. User patches are not silently included in owner packages.
