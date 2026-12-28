# PoBR Web

The React workbench imports the [TypeScript SDK](../packages/sdk/src/index.ts) and runs the Rust engine in a [Web Worker](src/engine/wasmWorker.ts). Keep the repository together while building. The resulting `web/dist/` directory works independently.

## Local development

Start in the repository root with [mise and Rust installed](../docs/developer-guide.md#toolchain-and-pack-inputs).

```sh
mise run data:prepare
mise exec -- cargo fetch --locked
mise exec -- scripts/build-wasm.sh
mise exec -- pnpm --dir web install --frozen-lockfile
mise exec -- pnpm --dir web run dev
```

After an engine change, rebuild WASM. After a data lock change, run `mise run data:prepare` to install the new [runtime archive](../docs/cross-repo-guide.md). Test with `mise exec -- bun test --cwd web`. Use `mise exec -- pnpm --dir web run build` then `mise exec -- pnpm --dir web run preview` to test production files locally.

## Runtime boundaries

- [BuildProvider](src/engine/BuildProvider.tsx) coordinates edits and worker requests. Keep formulas and planning inside Rust. The [message table](src/i18n/locales/messages.ts) uses English, Simplified Chinese and Traditional Chinese columns. Preserve placeholders across all three.
- The default worker downloads the pack and loads locale templates on demand. A local import stays in the browser. The [workspace store](src/engine/workspaceStore.ts) persists edits locally. Use **Builds → Back up workspace** for a portable copy.
- Vite and [the Pages Worker](public/_worker.js) serve public share and trade requests through `/api/import/*` and `/api/trade/*`. These requests contact third parties. A static host without this worker still supports local files and pasted build codes.
- The optional [HTTP calculation service](../apps/worker/src/index.ts) is a separate deployment. Configure its trusted base URL in **Appearance & Engine**. It receives build data and must provide `/health` and the [adapter routes](src/engine/httpAdapter.ts). Use the local engine for file exchange features that need WASM.

## Hosting

Serve the contents of `web/dist/` at the origin root over HTTPS or local HTTP. Keep `_worker.js`, its two imported modules, `_headers` and `_routes.json` together for Pages. Vite preview mounts the API handlers but does not apply the Pages headers.

The [finalizer](scripts/finalize.mjs) loads the production bindings, checks the game patch, locale and atlas metadata, evaluates a session and writes `version.json`. Development loads `/data/game-pack.json`. Production uses `/data/game-pack.gz`. The worker accepts gzip bytes or a response already decoded by the host. Serve WASM as `application/wasm`. Revalidate mutable data and WASM URLs on every deployment. Only fingerprinted assets get immutable caching.

After an upgrade, check `/version.json`, import a synthetic code, switch languages and inspect **Calcs**. For a pack mismatch, verify the release checksums and redeploy the entire verified archive.
