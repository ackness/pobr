#!/usr/bin/env node
// Measure vite build JS/CSS/WASM bundle sizes (raw and level-9 gzip) and fail
// when configured gzip budgets are exceeded. Writes a concise summary table to
// stdout and appends it to $GITHUB_STEP_SUMMARY in GitHub Actions.
import { appendFileSync, existsSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { gzipSync } from 'node:zlib';

export const DEFAULT_BUDGETS_KB = {
  entryGzipKb: 650,
  workerGzipKb: 100,
  totalJsGzipKb: 2000,
  totalCssGzipKb: 100,
  wasmGzipKb: 3200,
};

const toKb = bytes => Number((bytes / 1024).toFixed(2));
const sum = (items, field) => items.reduce((total, item) => total + item[field], 0);

/** Collect raw and level-9 gzip sizes for `.js`, `.css`, and `.wasm` files under `dist/assets`. */
export function collectBundleStats(distDir) {
  const assetsDir = join(distDir, 'assets');
  if (!existsSync(assetsDir)) {
    throw new Error(`Missing built assets directory: ${assetsDir} (run \`vite build\` first)`);
  }
  const files = readdirSync(assetsDir).sort().flatMap(name => {
    const ext = name.endsWith('.js') ? 'js' : name.endsWith('.css') ? 'css' : name.endsWith('.wasm') ? 'wasm' : null;
    if (!ext) return [];
    const buf = readFileSync(join(assetsDir, name));
    const gzipBytes = gzipSync(buf, { level: 9 }).length;
    return [{ name, kind: ext, bytes: buf.length, gzipBytes }];
  });
  const jsFiles = files.filter(file => file.kind === 'js');
  const cssFiles = files.filter(file => file.kind === 'css');
  const wasmFiles = files.filter(file => file.kind === 'wasm');
  const entry = jsFiles.find(file => /^index-.*\.js$/.test(file.name)) ?? null;
  if (!entry) {
    throw new Error(`No JS entry bundle (index-*.js) found in ${assetsDir}`);
  }
  const worker = jsFiles.find(file => /^wasmWorker-.*\.js$/.test(file.name)) ?? null;
  if (!worker) {
    throw new Error(`No JS worker bundle (wasmWorker-*.js) found in ${assetsDir}`);
  }
  if (!cssFiles.length) {
    throw new Error(`No CSS bundle (*.css) found in ${assetsDir}`);
  }
  if (!wasmFiles.length) {
    throw new Error(`No WASM binary (*.wasm) found in ${assetsDir}`);
  }
  return {
    distDir,
    files: [...files].sort((a, b) => b.gzipBytes - a.gzipBytes),
    entry,
    worker,
    totals: {
      js: { bytes: sum(jsFiles, 'bytes'), gzipBytes: sum(jsFiles, 'gzipBytes'), count: jsFiles.length },
      css: { bytes: sum(cssFiles, 'bytes'), gzipBytes: sum(cssFiles, 'gzipBytes'), count: cssFiles.length },
      wasm: { bytes: sum(wasmFiles, 'bytes'), gzipBytes: sum(wasmFiles, 'gzipBytes'), count: wasmFiles.length },
    },
  };
}

/** Check bundle stats against gzip budgets (in KiB). Returns human-readable failure descriptions. */
export function checkBudgets(stats, budgets = DEFAULT_BUDGETS_KB) {
  const checks = [
    ['entry JS', stats.entry.gzipBytes, budgets.entryGzipKb],
    ['worker JS', stats.worker?.gzipBytes ?? 0, budgets.workerGzipKb],
    ['total JS', stats.totals.js.gzipBytes, budgets.totalJsGzipKb],
    ['total CSS', stats.totals.css.gzipBytes, budgets.totalCssGzipKb],
    ['WASM binary', stats.totals.wasm.gzipBytes, budgets.wasmGzipKb],
  ];
  const failures = [];
  for (const [label, actualBytes, limitKb] of checks) {
    if (limitKb == null) continue;
    const actualKb = toKb(actualBytes);
    if (actualKb > limitKb) {
      failures.push(`${label} gzip ${actualKb} KiB exceeds budget ${limitKb} KiB`);
    }
  }
  return failures;
}

/** Render a concise Markdown summary table for CLI output and $GITHUB_STEP_SUMMARY. */
export function formatBundleSummary(stats, failures = [], budgets = DEFAULT_BUDGETS_KB) {
  const rows = [
    ['Entry JS (`' + stats.entry.name + '`)', stats.entry.bytes, stats.entry.gzipBytes, budgets.entryGzipKb],
    ...(stats.worker ? [['Worker JS (`' + stats.worker.name + '`)', stats.worker.bytes, stats.worker.gzipBytes, budgets.workerGzipKb]] : []),
    ['Total JS (' + stats.totals.js.count + ' files)', stats.totals.js.bytes, stats.totals.js.gzipBytes, budgets.totalJsGzipKb],
    ['Total CSS (' + stats.totals.css.count + ' files)', stats.totals.css.bytes, stats.totals.css.gzipBytes, budgets.totalCssGzipKb],
    ['WASM (' + stats.totals.wasm.count + ' files)', stats.totals.wasm.bytes, stats.totals.wasm.gzipBytes, budgets.wasmGzipKb],
  ];
  const lines = [
    '### Web bundle size',
    '',
    '| Asset | Raw (KiB) | Gzip (KiB) | Budget (KiB) |',
    '| --- | ---: | ---: | ---: |',
    ...rows.map(([label, bytes, gzipBytes, budget]) =>
      `| ${label} | ${toKb(bytes).toFixed(2)} | ${toKb(gzipBytes).toFixed(2)} | ${budget ?? '-'} |`),
  ];
  if (failures.length) {
    lines.push('', ...failures.map(failure => `- FAIL: ${failure}`));
  }
  return lines.join('\n') + '\n';
}

function parseKbOption(value, flag) {
  if (value === undefined) return undefined;
  const parsed = Number(value);
  if (!Number.isFinite(parsed) || parsed < 0) {
    throw new Error(`${flag} must be a non-negative number, got ${value}`);
  }
  return parsed;
}

export function runCli(argv = process.argv.slice(2)) {
  const { values } = parseArgs({
    args: argv,
    allowPositionals: false,
    options: {
      dist: { type: 'string' },
      'max-entry-gzip-kb': { type: 'string' },
      'max-worker-gzip-kb': { type: 'string' },
      'max-total-js-gzip-kb': { type: 'string' },
      'max-css-gzip-kb': { type: 'string' },
      'max-wasm-gzip-kb': { type: 'string' },
    },
  });
  const defaultDist = join(dirname(fileURLToPath(import.meta.url)), '../dist');
  const distDir = resolve(values.dist ?? defaultDist);
  const budgets = {
    entryGzipKb: parseKbOption(values['max-entry-gzip-kb'], '--max-entry-gzip-kb') ?? DEFAULT_BUDGETS_KB.entryGzipKb,
    workerGzipKb: parseKbOption(values['max-worker-gzip-kb'], '--max-worker-gzip-kb') ?? DEFAULT_BUDGETS_KB.workerGzipKb,
    totalJsGzipKb: parseKbOption(values['max-total-js-gzip-kb'], '--max-total-js-gzip-kb') ?? DEFAULT_BUDGETS_KB.totalJsGzipKb,
    totalCssGzipKb: parseKbOption(values['max-css-gzip-kb'], '--max-css-gzip-kb') ?? DEFAULT_BUDGETS_KB.totalCssGzipKb,
    wasmGzipKb: parseKbOption(values['max-wasm-gzip-kb'], '--max-wasm-gzip-kb') ?? DEFAULT_BUDGETS_KB.wasmGzipKb,
  };
  const stats = collectBundleStats(distDir);
  const failures = checkBudgets(stats, budgets);
  const summary = formatBundleSummary(stats, failures, budgets);
  process.stdout.write(summary);
  if (process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\n${summary}`);
  }
  if (failures.length) {
    process.exitCode = 1;
  }
}

if (process.argv[1] && realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url))) {
  runCli();
}
