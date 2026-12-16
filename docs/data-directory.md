# Data inputs and owned rules

PoBR Git tracks `CURRENT` and the owned rules in `overlay-common/`. Complete game,
language and other owner-produced inputs are prepared locally from immutable locks.
See the [pipeline guide](../pipeline/README.md) for the source and adoption boundaries.

| Path | Purpose |
| --- | --- |
| `CURRENT` | Selected local game-data version; not a claim of upstream freshness |
| Tracked `overlay-common/*.json` | PoBR-owned rules (`local_mods.json`, `special_mods.json`), kept byte-identical with `rules/common/` |
| Ignored `overlay-common/*.json` | Additional shared overlay files installed by `data:prepare` from `rules/common/` (v3) or the locked package (v2) |
| Ignored `<version>/` | Prepared runtime snapshot with a verified manifest |

Prepare the selected combination with `mise run data:prepare`. Under the active
`pobr-data-lock/v3` lock, this verifies the pinned external `facts` and `locale` releases
and fixed `compat_seed`, compiles them with tracked `rules/` via `tools/pobr-pack`, and
writes the derived manifest and identities into the ignored
`data/<patch>/generated/prepared-receipt.json`; it does not discover a new upstream release
or adopt a candidate.
The [build-data guide](../pipeline/runtime/build-data.md) describes explicit candidate and
historical-lock preparation. CI prepares only the version that
[`pipeline/data.lock.json`](../pipeline/data.lock.json) declares; a historical
snapshot never replaces `CURRENT`.

Edit owned rules in both `data/overlay-common/` and `rules/common/` (verified by
`mise run data:check` and `pobr-pack verify-rules`). Keep generated snapshots, source downloads
and validation reports out of Git. Temporary outputs belong in `.cache/`; preserve
source pins and receipts before removing material needed to explain an adoption.
