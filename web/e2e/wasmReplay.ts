import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect } from '@playwright/test';
import { loadDataPack, type DataManifest } from '../src/api/dataPack';
import * as wasmReplay from '../src/wasm/pkg/pobr_wasm.js';
import { dataVersion as version } from './gameData';

export type ReplayWasm = typeof wasmReplay;

const publicRoot = fileURLToPath(new URL('../public', import.meta.url));
const wasmPath = fileURLToPath(new URL('../src/wasm/pkg/pobr_wasm_bg.wasm', import.meta.url));
const sha256 = async (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex');

let replayPromise: Promise<ReplayWasm> | undefined;

/**
 * Separate Node WASM instance initialized once per Playwright worker against the shipped data
 * snapshot (`stageDataBytes` + native SHA-256 verification -> `initStagedDataVerified`).
 */
export function replayBackend(): Promise<ReplayWasm> {
  replayPromise ??= (async () => {
    await wasmReplay.default({ module_or_path: readFileSync(wasmPath) });
    const manifest = JSON.parse(readFileSync(join(publicRoot, 'data/manifest.json'), 'utf8')) as DataManifest;
    expect(manifest.version).toBe(version);
    const pack = await loadDataPack({
      manifest,
      fetchBytes: async url => new Uint8Array(readFileSync(join(publicRoot, url.replace(/^\//, '')))),
      stage: (rel, bytes) => wasmReplay.stageDataBytes(rel, bytes),
      digest: sha256,
    });
    if (pack.verified) wasmReplay.initStagedDataVerified();
    else wasmReplay.initStagedData();
    return wasmReplay;
  })().catch(error => {
    replayPromise = undefined;
    throw error;
  });
  return replayPromise;
}
