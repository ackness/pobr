import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

// Playwright collects specs before filtering by tag. Read from the same snapshot
// as the browser even when a spec only needs data to construct its test cases.
const root = process.env.POBR_DATA_ROOT ?? fileURLToPath(new URL('../../data/', import.meta.url));
export const dataVersion = readFileSync(join(root, 'CURRENT'), 'utf8').trim();
export function dataFile(member: string) {
  return join(root, dataVersion, member);
}

const jsonCache = new Map<string, unknown>();
export function readDataJson<T>(member: string): T {
  const path = dataFile(member);
  if (!jsonCache.has(path)) {
    jsonCache.set(path, JSON.parse(readFileSync(path, 'utf8')));
  }
  return jsonCache.get(path) as T;
}
