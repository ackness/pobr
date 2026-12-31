# Release and recovery

[Download a published version](README.md#download-the-cli) · [Adopt a runtime](docs/cross-repo-guide.md) · [Check a source build](docs/developer-guide.md#verify-and-document-changes)

## Deploy the website

Open [Actions → Release](https://github.com/ackness/pobr/actions/workflows/release.yml), choose **Run workflow**, select `master` and leave **Deploy the checked master build to pobr.win (including RCs)** enabled. This works even if the Cargo version is an RC already on GitHub. With repository permission, you can also start the same workflow from a terminal.

```sh
gh workflow run release.yml -R ackness/pobr --ref master -f deploy_site=true
```

Check the run commit before proceeding. The workflow tests the application, builds the two Linux binaries and verifies the whole bundle. It deploys the exact Web archive from that run to Cloudflare Pages project `pobr-web`, production branch `master`. Updating the site leaves all GitHub releases and tags intact. To rehearse packaging, turn off the checkbox or use `-f deploy_site=false`.

| Event | Output | Public changes |
| --- | --- | --- |
| Non-draft PR into `master` | `PR gate` with the pinned runtime and all workspace tests | None |
| Push to `master` or manual **Contribution checks** | Same gate plus the data, WASM and Web archives | None |
| Manual **Release** with deployment disabled | Checked release bundle and `SHA256SUMS` | None |
| Manual **Release** with deployment enabled | Same bundle, deployed under the production lock | [pobr.win](https://pobr.win) updates to the checked `master` revision |
| Annotated version tag | Release bundle and matching bilingual changelog | GitHub Release or prerelease, according to the tag |

[Contribution checks](.github/workflows/pr.yml) fan out the same stages defined in [scripts/check.sh](scripts/check.sh) across parallel runners and sharded Rust test jobs behind the required `PR gate` check, while `mise run check` runs the complete script locally. On GitHub, downloads use the pinned public data release and reuse verified caches (version tags force a fresh WASM build). Each job re-verifies cached inputs on every run. Keep credentials, raw build codes, backups and private benchmark files out of artifacts and logs.

## Prepare a downloadable version

1. Confirm the application and any [data updates](docs/cross-repo-guide.md) have merged.
2. On a separate `release/v0.x.y` branch, change only `Cargo.toml`, `Cargo.lock` and `CHANGELOG.md`. Set the workspace version without `v`. Run `mise exec -- cargo check --workspace --offline` with dependencies already cached. Confirm the lock diff contains only workspace version changes.
3. Move the Unreleased entries into one `## [0.x.y] - YYYY-MM-DD` section. Include `### Breaking changes`, migration steps, known limitations and English and Simplified Chinese bullets. Start a fresh Unreleased section. The release workflow extracts the dated section verbatim.
   For each release, select the most important changes to supported mechanics, calculations or compatibility. Write a few short, single-line plain-text bullets under `### Highlights`, with translations under `### 更新要点` and `### 更新重點`. The Web build takes these highlights from dated sections for `/updates` and links each version to its full GitHub changelog entry. Missing translations fall back to English.
4. Run `mise run release:preflight`, `mise run check` and `mise exec -- actionlint .github/workflows/*.yml`. Review the diff, tags, archives and checksums. Merge the reviewed release PR with a merge commit. For a rehearsal, run **Release** on that branch with `deploy_site=false` (which also runs `scripts/release.py preflight`). Verify the run SHA before proceeding.
5. With separate tag and publication approval, create an annotated tag on the reviewed merge commit. Check the version and existing remote tags first. Push only that new tag. Never move a published tag. A tag push triggers [Release](.github/workflows/release.yml).

The workflow checks the annotated tag object and peeled commit on the remote, membership in the fetched `master` history, the workspace and lock versions, and the bilingual notes, then attaches GitHub build provenance attestations (`actions/attest-build-provenance`) to `SHA256SUMS` before creating the GitHub Release. Only the publication job receives write access to Releases and attestations. The Pages step uses the existing Actions secrets `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`. Scope the token to the intended Pages account. No browser build needs either value.

## Inspect the candidate

New Linux release builds produce five archives (two Linux CLI tarballs plus data, WASM, and Web) and `SHA256SUMS`. The published `v0.2.0-rc.1` release predates this change and includes two additional macOS CLI archives. Verify with `sha256sum --check SHA256SUMS` or `shasum -a 256 -c SHA256SUMS` in a fresh directory containing the complete bundle.

| Archive | Contents |
| --- | --- |
| `pobr-v<version>-<target>.tar.gz` | `pobr` and license for Linux musl on x86-64 or ARM64 |
| `pobr-data-v<version>.tar.gz` | Plain game pack and three locale packs |
| `pobr-wasm-v<version>-web.tar.gz` | Web bindings, TypeScript declarations and WASM binary |
| `pobr-web-v<version>.tar.gz` | Deployable site, compressed pack, atlas, Pages Worker, headers and revision metadata |

Each native runner builds in parallel with the verification workflow and smoke-tests its unpacked CLI against the locked `game-pack.json`. Bundle verification waits for both `verify` and `cli`, compares the browser and CLI game packs byte for byte and checks the Web revision against the run SHA. Under both dash and Bash, it installs the public CLI alongside a v0.1 fixture, runs the original v0.1 uninstaller and checks that `~/.pobr/bin/pobr doctor` still loads its own data.

## Check the published downloads

1. Confirm the release is public and the prerelease flag matches the version. Compare the tag target with the reviewed commit.
2. Download the assets into a fresh directory, verify the checksums and compare them to the reviewed bundle. Run the [CLI example](docs/cli.md#import-and-calculate) and [local Web example](web/README.md#run-the-release-candidate) using this release’s filenames.
3. In a separate documentation change, refresh the direct links in both [English](README.md) and [Simplified Chinese](README.zh-CN.md), the Web guide and any version-specific outputs. Keep historical links tied to their original tags. The [installer](install.sh) resolves published `v0.2+` releases dynamically from GitHub Releases by channel (`stable` for `vX.Y.Z`, `beta` for `-rc.*`/`-beta.*` and newer `stable`, `dev` for `-dev.*`/`-alpha.*`/`-nightly.*`/`-canary.*` and newer `beta`/`stable`), remembers the selected channel for subsequent in-place updates, skips redundant downloads when already current, prunes clean older version directories, and verifies `SHA256SUMS` for the resolved release, so no manual installer pin update is needed after publishing a tag.

## Verify deployment and recover

The [production check](scripts/pages.sh) verifies the Pages project, domain and production branch and records the previous deployment ID in the run summary. The [release guard](scripts/release.py) checks the selected SHA against the current remote `master` before the build and again under the Pages deployment lock. If the branch advances, start a new manual Release. After upload, it retries up to 75 seconds until both the canonical production revision and the unauthenticated public `https://pobr.win/version.json` match the run SHA (and `/install-cli.sh` serves HTTP 200), stopping immediately on HTTP 403/429.

Check the run summary, [live revision](https://pobr.win/version.json) and game patch. Import the [Arc example](docs/examples/arc.txt), switch languages and inspect **Calcs**. Confirm that the install command can be copied and that `/install-cli.sh` matches the reviewed source. Keep `/install.sh` [redirected to the original v0.1 script](web/public/_redirects) for existing lifecycle commands. Use synthetic data for public proxy checks.

If a run fails after upload, check the active deployment first. A failed verification can leave the new site live. To roll back after approval, open **Cloudflare → Workers & Pages → pobr-web → Deployments**, find the previous production ID recorded by the job and choose **Rollback to this deployment**. Verify the restored site, then fix forward on `master` and run Release again.

For a failed tag publication, check the GitHub Release and compare any existing files before retrying. Rerun only failed jobs while their verified artifacts remain available. Correct published files in a new version. Never replace a released asset or move its tag.
