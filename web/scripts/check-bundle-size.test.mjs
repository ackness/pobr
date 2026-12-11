import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import {
  DEFAULT_BUDGETS_KB,
  checkBudgets,
  collectBundleStats,
  formatBundleSummary,
} from './check-bundle-size.mjs';

test('collectBundleStats measures raw/gzip bundle totals and rejects missing dist or entry chunk', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pobr-bundle-'));
  try {
    assert.throws(() => collectBundleStats(dir), /Missing built assets directory/);
    const assets = join(dir, 'assets');
    mkdirSync(assets, { recursive: true });
    writeFileSync(join(assets, 'app.css'), 'body{margin:0}');
    assert.throws(() => collectBundleStats(dir), /No JS entry bundle/);

    writeFileSync(join(assets, 'index-abc123.js'), 'console.log("hi");'.repeat(100));
    assert.throws(() => collectBundleStats(dir), /No JS worker bundle/);
    writeFileSync(join(assets, 'wasmWorker-xyz.js'), 'self.postMessage(1);'.repeat(80));
    assert.throws(() => collectBundleStats(dir), /No WASM binary/);
    writeFileSync(join(assets, 'pobr_wasm_bg-123.wasm'), Buffer.alloc(4096, 7));

    const stats = collectBundleStats(dir);
    assert.equal(stats.entry.name, 'index-abc123.js');
    assert.equal(stats.worker.name, 'wasmWorker-xyz.js');
    assert.equal(stats.totals.js.count, 2);
    assert.equal(stats.totals.css.count, 1);
    assert.equal(stats.totals.wasm.count, 1);
    assert.deepEqual(checkBudgets(stats, DEFAULT_BUDGETS_KB), []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('checkBudgets flags exceeded gzip budgets and formatBundleSummary includes table and failures', () => {
  const stats = {
    distDir: '/tmp/dist',
    files: [],
    entry: { name: 'index-abc.js', kind: 'js', bytes: 20480, gzipBytes: 10240 },
    worker: { name: 'wasmWorker-def.js', kind: 'js', bytes: 10240, gzipBytes: 6144 },
    totals: {
      js: { bytes: 30720, gzipBytes: 16384, count: 2 },
      css: { bytes: 4096, gzipBytes: 2048, count: 1 },
      wasm: { bytes: 81920, gzipBytes: 40960, count: 1 },
    },
  };
  const tightBudgets = { entryGzipKb: 5, workerGzipKb: 4, totalJsGzipKb: 10, totalCssGzipKb: 1, wasmGzipKb: 30 };
  const failures = checkBudgets(stats, tightBudgets);
  assert.equal(failures.length, 5);
  assert.match(failures[0], /entry JS gzip 10 KiB exceeds budget 5 KiB/);

  const summary = formatBundleSummary(stats, failures, tightBudgets);
  assert.match(summary, /### Web bundle size/);
  assert.match(summary, /Entry JS \(`index-abc\.js`\)/);
  assert.match(summary, /- FAIL: entry JS gzip/);
});
