# Runtime data and upgrades

[Developer guide](developer-guide.md) · [PoBR Data](https://github.com/ackness/pobr-data) · [Release guide](../RELEASING.md)

## Choose the matching files

| You are using | Get the data from |
| --- | --- |
| A downloaded CLI | [The same application release](../README.md#download-the-cli). Extract its `pobr-data-v<version>.tar.gz` next to the executable. |
| A downloaded Web app | [The Web archive](../web/README.md#run-the-release-candidate). It already includes the runtime. |
| This source tree | Run `mise run data:prepare` to install the ZIP selected by [the runtime lock](../pipeline/data.lock.json). |

An application version, a client patch and a data revision are three separate identifiers. For example, `data/1.0.1.2.2-2` is revision 2 for international patch `1.0.1.2.2`. Even on the same patch, files from different builds can carry different projection digests.

[PoBR Data](https://github.com/ackness/pobr-data#runtime-contract) extracts international client values and assembles the language packs, workbench catalogs and verified art. It matches official China-realm text to international IDs. The international ruleset stays fixed across display languages. PoBR imports characters, evaluates rules and plans changes. Cargo pins the shared [Rust model](https://github.com/ackness/pobr-data/tree/main/crates/model) separately so that both repositories agree on the file format.

## Use the pinned data

```sh
mise run data:prepare
mise exec -- python3 -I scripts/prepare-data.py --offline
mise exec -- cargo run --locked -p pobr -- doctor --pack web/public/data/game-pack.json
```

[The installer](../scripts/prepare-data.py) downloads the locked ZIP from `ackness/pobr-data`, verifies its SHA-256, extracts it with path and size bounds, and validates pack, catalog, atlas and locale identities in staging before promoting the entire set to `web/public/data/`. Keep personal files outside this generated directory. The offline command revalidates the cached ZIP and fails if it is missing or damaged.

The archive digest identifies the full delivery. The projection digest in `facts_sha256` binds each locale and the catalog to the game pack. Keep native IDs and the international ruleset fixed when changing languages. Report extraction or translation issues to [the data repository](https://github.com/ackness/pobr-data/issues) with a native ID and a minimal example.

## Review a new revision

1. Inspect the [published release](https://github.com/ackness/pobr-data/releases), its input locks and checksum list. Use a newer patch or a higher revision on the same patch. Never repoint a released tag.
2. On a review branch, run `mise run data:adopt -- data/1.0.1.2.2-2` (replacing the tag with the target revision). This downloads and validates the candidate before updating the lock. Repeating the current tag only re-verifies the existing pin.
3. Review the lock diff. For a schema change, also update the exact model revision in Cargo, the lockfile, installer checks and affected readers. A text-only update can keep the same model.
4. Run `mise run check`. Compare the previous and proposed packs on the same builds. Check numeric results, coverage, translated clipboard lines and workspace restoration. Keep real builds and reports private.
5. Merge the reviewed change through the usual PR gate. Run the [manual Release](../RELEASING.md#deploy-the-website) from `master` when the updated website should go live.

The [review workflow](../.github/workflows/patch-sync-pr.yml) accepts a manual tag or a `pobr-data-published` repository dispatch with `tag` and `sha256`. It uploads a lock patch when the pin changes. Only a dispatch with the repository's `POBR_PATCH_PR_TOKEN` configured can also open a PR. No workflow automatically merges it.

## Retired legacy repositories

`ackness/pobr-data` is the sole active upstream data repository. The earlier `ackness/repoe` and `ackness/poe2-zh-cn-stats` repositories have been migrated into `ackness/pobr-data` and are retired (no longer used or maintained for current releases). Pre-migration releases keep their original inputs and compilers as frozen historical references; use the instructions at the corresponding Git tag if reproducing an older release.
