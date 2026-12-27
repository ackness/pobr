# Release and recovery

Application releases, data adoption and production deployment have separate triggers. The [data guide](docs/cross-repo-guide.md) covers owner releases and lock review.

## Which trigger does what?

| Event | Checks and output | External changes |
| --- | --- | --- |
| Non-draft PR into `master` | `PR gate` builds from both locks and runs every workspace test | None |
| Push to `master` or manual **Contribution checks** | Same gate plus the data, WASM and Web archives | GitHub Actions artifacts only |
| Manual **Release** | Full gate, four CLI targets, archive checks and `SHA256SUMS` | GitHub Actions artifacts only |
| Annotated prerelease tag such as `v0.2.0-rc.1` | Same release build and matching changelog | GitHub prerelease |
| Annotated stable `v0.x.y` | Same build and changelog, then a freshness check under the Pages deployment lock | GitHub Release and production Pages for the newest stable tag |

[Contribution checks](.github/workflows/pr.yml) run [the same script](scripts/check.sh) as `mise run check`. On GitHub, downloads use only the public releases named by the locks. The job hashes cached inputs again on each run. Keep credentials, raw build codes, backups and private benchmark files out of artifacts and logs.

## Prepare a version

1. Confirm the application and any [data updates](docs/cross-repo-guide.md) have merged. Back up the current production deployment ID and its matching release. Check that the destination is Cloudflare Pages project `pobr-web`, production branch `master`, serving [pobr.win](https://pobr.win).
2. On a separate `release/v0.x.y` branch, change only `Cargo.toml`, `Cargo.lock` and `CHANGELOG.md`. Set the workspace version without `v`. Run `mise exec -- cargo check --workspace --offline` with dependencies already cached. Confirm the lock diff contains only workspace version changes.
3. Move the Unreleased entries into one `## [0.x.y] - YYYY-MM-DD` section. Include `### Breaking changes`, migration steps, known limitations and English and Simplified Chinese bullets. Start a fresh Unreleased section. The release workflow extracts the dated section verbatim.
4. Run `mise run check` and `mise exec -- actionlint .github/workflows/*.yml`. Review the diff, tags, archives and checksums. Merge the reviewed release PR with a merge commit. Use the manual **Release** workflow on that commit's branch to rehearse packaging without publishing. Verify the run SHA before proceeding.
5. With separate tag and publication approval, create an annotated tag on the reviewed merge commit. Check the version and existing remote tags first. Push only that new tag. Never move a published tag. A tag push triggers [Release](.github/workflows/release.yml).

The workflow checks the annotated tag object and peeled commit on the remote, membership in the fetched `master` history, the workspace and lock versions, and the bilingual notes. Only the publication job receives write access to Releases. The Pages step uses the existing Actions secrets `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`. Scope the token to the intended Pages account. No browser build needs either value.

## Inspect the candidate

The release bundle contains seven archives and `SHA256SUMS`. Verify with `sha256sum --check SHA256SUMS` or `shasum -a 256 -c SHA256SUMS` in a fresh directory containing the complete bundle.

| Archive | Contents |
| --- | --- |
| `pobr-v<version>-<target>.tar.gz` | `pobr`, `pobr-pack` and license for Linux musl or macOS on x86-64 or ARM64 |
| `pobr-data-v<version>.tar.gz` | Plain game pack and three locale packs |
| `pobr-wasm-v<version>-web.tar.gz` | Web bindings, TypeScript declarations and WASM binary |
| `pobr-web-v<version>.tar.gz` | Deployable site, compressed pack, atlas, Pages Worker, headers and revision metadata |

Each native runner unpacks and tests its CLI against the same data archive. The Intel macOS binary is cross-compiled on Apple Silicon and scanned, without a native execution test. Bundle verification compares the browser and CLI game packs byte for byte and checks the Web revision against the run SHA.

## Verify deployment and recover

Pages receives the exact Web archive from the checked bundle. Only the highest stable v0 tag on the remote may deploy, including on reruns. A newer stable tag blocks older deployments even if its own checks fail. Check the deployment log, `/version.json` revision and patch, then import a synthetic code and switch languages. Confirm local calculation, source inspection and backup restore. Exercise the public proxy only with non-personal examples.

For a failed check, inspect the failing step before retrying. If publication may have succeeded, inspect the Release and compare its files first. The workflow never overwrites an existing Release. Rerun only the failed jobs when the verified artifacts are still available. Fix incorrect released assets or code with a new version.

If production regresses, restore the previous known-good **deployment** in Pages after rollback approval. Recheck its site and CLI pairing. Keep the Git tags and release assets intact. Apply a forward fix and run the entire release process again.
