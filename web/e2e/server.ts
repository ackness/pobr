import { readFileSync } from 'node:fs';
import { availableParallelism, totalmem } from 'node:os';

const MAX_LOCAL_WORKERS = 14;
const RAM_HEADROOM_GIB = 2;
const GIB_PER_WORKER = 1.5;

/**
 * Address of a Playwright config's web server. `mise run e2e` passes a free port derived from the worktree path in
 * POBR_E2E_PORT (devtools/e2e.py); a plain `playwright test` uses the config's fixed port. Servers bind
 * 127.0.0.1 strictly to the assigned port, so a port another worktree already uses fails the run instead of testing its build.
 */
export function e2eServer(fallbackPort: number) {
  const port = Number(process.env.POBR_E2E_PORT ?? fallbackPort);
  return { port, baseURL: `http://127.0.0.1:${port}` };
}

function availableMemoryGiB(): number | null {
  try {
    const match = readFileSync('/proc/meminfo', 'utf8').match(/^MemAvailable:\s+(\d+)\s+kB$/m);
    if (match) return Number(match[1]) / (1024 * 1024);
  } catch { /* Non-Linux hosts fall back to total physical memory. */ }
  const total = totalmem();
  return total > 0 ? (total / (1024 ** 3)) * 0.5 : null;
}

/**
 * Default local Playwright worker count when neither CI nor `--workers` specifies one.
 * Honors `POBR_E2E_WORKERS` when set; otherwise scales with CPU cores and available RAM.
 */
export function defaultLocalWorkers(): number {
  const raw = process.env.POBR_E2E_WORKERS?.trim();
  if (raw) {
    const parsed = Number(raw);
    if (!Number.isInteger(parsed) || parsed < 1) {
      throw new Error(`POBR_E2E_WORKERS must be an integer >= 1, got ${JSON.stringify(raw)}`);
    }
    return parsed;
  }
  const cpus = availableParallelism();
  const availGiB = availableMemoryGiB();
  if (availGiB === null) return Math.min(8, Math.max(4, Math.floor(cpus / 4)));
  const cpuCap = Math.max(2, Math.floor(cpus / 2));
  const ramCap = Math.max(1, Math.floor((availGiB - RAM_HEADROOM_GIB) / GIB_PER_WORKER));
  return Math.min(MAX_LOCAL_WORKERS, cpuCap, ramCap);
}
