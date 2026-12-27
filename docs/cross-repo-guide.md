# Data ownership and updates

Start from an application checkout. You do not need a local game installation or sibling repositories to build the locked version.

| Owner | Published input | Consumer |
| --- | --- | --- |
| [RePoE](https://github.com/ackness/repoe) | `facts/<patch>-<n>` and `art/<patch>-<n>` | Native client tables, stat descriptions and WebP atlases |
| [China locale](https://github.com/ackness/poe2-zh-cn-stats) | `locale/<patch>-<m>` built against a specific facts digest | Chinese names, templates and display text |
| PoBR | [Active facts and locale](../pipeline/data.lock.json) and [art](../web/art.lock.json) | Pack compiler, simulation rules, editors, adapters and release archives |

Keep realm and display language separate. The international ruleset and canonical IDs stay fixed when the player switches language. Use the client data for mechanics. A saved output or another calculator provides a comparison, never a production data source.

## Reproduce the locked build

Run `mise run data:prepare` from the root. [The verifier](../scripts/prepare-data.py) checks owner, tag, asset name, target, size, SHA-256, archive members and the locale's source facts. Cached ZIPs live in `.cache/data-import-downloads/` under their digest. With a built release compiler and cached inputs, run `mise exec -- python3 -I scripts/prepare-data.py --offline` to disallow input downloads.

Each compile uses a fresh directory. It builds the game pack, three locale packs, UI catalog and [browser dictionaries](../web/scripts/build-catalogs.py) before promoting generated files to `web/public/data/`. Keep generated files out of Git. The [developer guide](developer-guide.md) covers the test environment.

## Review a new patch

1. Confirm published owner tags and `SHA256SUMS`. [The review workflow](../.github/workflows/patch-sync-pr.yml) accepts the locale repository's `pobr-locale-published` dispatch. A manual run needs the patch, full facts tag and full locale tag. It only creates a review artifact when the pair changes.
2. On an upstream notification, the existing `POBR_PATCH_PR_TOKEN` lets the workflow open a review PR for `pipeline/data.lock.v3.json`. Without it, apply the downloaded `data-lock.patch` in a clean worktree after reviewing it. The manual trigger always stops at the patch. To reproduce locally, use the commands below.
3. Review the candidate hashes, input versions and catalog counts. The candidate compiles separately. The application and normal test suite keep using the active lock. Review changes in stats, skill levels, native IDs and localized descriptions before approving the candidate.
4. After the review PR merges, use a separate adoption branch. Run `mise run data:adopt -- "art/$PATCH-$ART_SEQUENCE"` with the published matching atlas. The command rebuilds the candidate and promotes the review file to the active lock. Review the removal of the pending file, the active lock and any art changes. Run `mise run check` and the private build comparison before merging. Leave application version changes to the [release PR](../RELEASING.md).

```sh
mise exec -- cargo build --locked --release -p pobr-pack
mise exec -- python3 -I scripts/prepare-data.py --review \
  "${PATCH:?}" "${FACTS_TAG:?}" "${LOCALE_TAG:?}"
```

For a same-patch art-only correction, verify the newer published tag and update only the art lock. Never repoint a published tag. If an owner digest differs, stop and investigate the release before changing a lock. A blocked download or challenge requires investigation without retries or workarounds.
