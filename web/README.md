# PoBR Web

[Player guide](../docs/user-guide.md) · [Developer guide](../docs/developer-guide.md) · [Release guide](../RELEASING.md)

## Use the hosted workbench

[Open PoBR](https://pobr.win) to use the latest manually deployed `master` build. Open **Appearance & Engine** to copy the [CLI installation command](../docs/cli.md#install-on-linux-or-macos) or download the script. It also appears below the checklist on an empty **Overview**. Desktop downloads have their own version.

## Run the release candidate

Download the [Web archive](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/pobr-web-v0.2.0-rc.1.tar.gz) and [SHA256SUMS](https://github.com/ackness/pobr/releases/download/v0.2.0-rc.1/SHA256SUMS) into a new directory. This archive includes the workbench, game data, translations, images and WebAssembly. A local static server is enough to try a pasted build code.

```sh
(
  set -eu
  file=pobr-web-v0.2.0-rc.1.tar.gz
  awk -v file="$file" '$2 == file' SHA256SUMS | sha256sum -c -
  mkdir site
  tar -xzf "$file" -C site
  python3 -I -m http.server 4173 --bind 127.0.0.1 --directory site
)
```

On macOS, use `shasum -a 256 -c -` in the verification step. Proceed only if the checksum matches. Open [http://127.0.0.1:4173/](http://127.0.0.1:4173/), paste the [Arc Witch example](../docs/examples/arc.txt) in **Overview**, and press **Ctrl+Enter** or **⌘+Enter**. Stop the server with **Ctrl+C**.

A plain static server cannot handle public share resolution or trade searches. Use the local development server or Cloudflare Pages for those routes. Keep the same host and port to reopen a browser workspace. Back up your builds before switching origins.

## Local development

The React workbench imports the [TypeScript SDK](../packages/sdk/src/index.ts) and runs the Rust engine in a [Web Worker](src/engine/wasmWorker.ts). Keep the repository together while building. The resulting `web/dist/` directory works independently.

Start in the repository root with [mise and Rust installed](../docs/developer-guide.md#toolchain-and-pack-inputs).

```sh
mise run data:prepare
mise exec -- cargo fetch --locked
mise exec -- scripts/build-wasm.sh
mise exec -- pnpm --dir web install --frozen-lockfile
mise exec -- pnpm --dir web run dev
```

After an engine change, rebuild WASM. After a data lock change, run `mise run data:prepare` to install the new [runtime archive](../docs/cross-repo-guide.md). Run tests with `mise exec -- bun test --cwd web`, and test the production bundle locally with `mise exec -- pnpm --dir web run build` followed by `mise exec -- pnpm --dir web run preview`.

Vite reads the [release highlights](../RELEASING.md#write-the-highlights) when it starts. Restart the dev server after editing the changelog or its [archives](../CHANGELOG.md#earlier-releases). Open `/updates` and expand an older series to check its JSON response and GitHub links.

## Runtime boundaries

- [BuildProvider](src/engine/BuildProvider.tsx) coordinates edits and worker requests. Keep formulas and planning inside Rust. The [message table](src/i18n/locales/messages.ts) includes [scenario fields](src/lib/scenarioFields.ts) in panel order. Define each field once with its input options and English, Simplified Chinese and Traditional Chinese labels. Preserve placeholders across all three.
- The default worker downloads the pack and loads locale templates on demand. A local import stays in the browser. The [workspace store](src/engine/workspaceStore.ts) persists edits locally. Use **Builds → Back up workspace** for a portable copy.
- Vite and [the Pages Worker](public/_worker.js) serve public share and trade requests through `/api/import/*` and `/api/trade/*`. These requests contact third parties. A static host without this worker still supports local files and pasted build codes.
- The optional [HTTP calculation service](../apps/worker/src/index.ts) is a separate deployment. Configure its trusted base URL in **Appearance & Engine**. It receives build data and must provide `/health` and the [adapter routes](src/engine/httpAdapter.ts). Use the local engine for file exchange features that need WASM.

## Hosting

Serve the contents of `web/dist/` at the origin root over HTTPS or local HTTP. Keep `_worker.js`, its two imported modules, `_headers`, `_redirects` and `_routes.json` together for Pages. Vite preview mounts the API handlers but does not apply the Pages headers or redirects.

The workbench downloads the [current installer](../install.sh) from `/install-cli.sh`. A [Pages redirect](public/_redirects) keeps published `curl -fsSL https://pobr.win/install.sh | sh` commands on the original v0.1 installer, including its upgrade, cleanup and uninstall options.

The [finalizer](scripts/finalize.mjs) loads the production bindings, checks the game patch, locale and atlas metadata, evaluates a session and writes `version.json`. Development loads `/data/game-pack.json`. Production uses `/data/game-pack.gz`. The worker accepts gzip bytes or a response already decoded by the host. Serve WASM as `application/wasm`. Revalidate mutable data and WASM URLs on every deployment. Only fingerprinted assets get immutable caching.

After an upgrade, check `/version.json`, import a synthetic code, switch languages and inspect **Calcs**. If the pack does not match the deployed revision, follow the [recovery guide](../RELEASING.md#verify-deployment-and-recover).
