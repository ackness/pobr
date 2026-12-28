# Runtime data and upgrades

[PoBR Data](https://github.com/ackness/pobr-data) owns the native table reader, translations, pack compiler, catalogs and asset verification. PoBR owns the simulation, importers, planner and interfaces. The shared [Rust model](https://github.com/ackness/pobr-data/tree/main/crates/model) is pinned by commit in Cargo. The [runtime lock](../pipeline/data.lock.json) selects one immutable data release. Both dependencies point from the application to the data repository.

## Use the pinned data

```sh
mise run data:prepare
mise exec -- python3 -I scripts/prepare-data.py --offline
mise exec -- cargo run --locked -p pobr -- doctor --pack web/public/data/game-pack.json
```

[The installer](../scripts/prepare-data.py) downloads the locked ZIP from `ackness/pobr-data`, checks its SHA-256, bounds extraction and checks pack, catalog, atlas and locale identities in staging. It promotes the entire set to `web/public/data/`. Keep personal files outside this generated directory. The offline command revalidates the cached ZIP and fails if it is missing or damaged.

The archive digest identifies the full delivery. The projection digest in `facts_sha256` binds each locale and the catalog to the game pack. Keep native IDs and the international ruleset fixed when changing languages. Report extraction or translation issues to [the data repository](https://github.com/ackness/pobr-data/issues) with a native ID and a minimal example.

## Review a new revision

1. Inspect the [published release](https://github.com/ackness/pobr-data/releases), its input locks and checksum list. Use a newer patch or a higher revision on the same patch. Never repoint a released tag.
2. On a review branch, run `mise run data:adopt -- data/1.0.1.2.2-1` with the intended tag. This downloads and validates the candidate before writing the lock. Repeating the current tag only verifies the existing pin.
3. Review the lock diff. For a schema change, also update the exact model revision in Cargo, the lockfile, installer checks and affected readers. A text-only update can keep the same model.
4. Run `mise run check`. Compare the previous and proposed packs on the same builds. Check numeric results, coverage, translated clipboard lines and workspace restoration. Keep real builds and reports private.
5. Merge the reviewed change through the usual PR gate. The application [release process](../RELEASING.md) controls production deployment separately.

The [review workflow](../.github/workflows/patch-sync-pr.yml) accepts a manual tag or a `pobr-data-published` repository dispatch with `tag` and `sha256`. It uploads a lock patch when the pin changes. Only a dispatch with the repository's `POBR_PATCH_PR_TOKEN` configured can also open a PR. No workflow automatically merges it.

Old releases keep their original inputs and compilers. Use the instructions at the corresponding Git tag to reproduce them.
