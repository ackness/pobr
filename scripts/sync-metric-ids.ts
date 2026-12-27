import { readFileSync, writeFileSync } from "node:fs";

const root = new URL("../", import.meta.url);

export function syncMetricIds(write = false) {
  const rust = readFileSync(new URL("crates/core/src/session.rs", root), "utf8").replace(/\/\/.*$/gm, "");
  if (!/#\[serde\(rename_all = "snake_case"\)\]\s*pub enum MetricId \{/.test(rust)) {
    throw new Error("Expected a snake_case MetricId enum");
  }
  // rustfmt puts each top-level assignment at four spaces, even for multiline projections.
  const body = rust.match(/^define_metrics!\((.+?)^\);/ms)?.[1];
  if (!body) throw new Error("Missing define_metrics! invocation");
  const variants = new Set<string>();
  for (const [, name] of body.matchAll(/^    ([^\s=]+)\s*=(?![=>])/gm)) {
    if (!/^[A-Z][a-zA-Z0-9]*$/.test(name)) {
      throw new Error(`Unsupported MetricId variant: ${name}`);
    }
    if (variants.has(name)) throw new Error(`Duplicate MetricId variant: ${name}`);
    variants.add(name);
  }
  if (!variants.size) throw new Error("Missing MetricId variants");
  const ids = [...variants].map((name) => name.replace(/(?!^)[A-Z]/g, "_$&").toLowerCase());
  const type = `export type MetricId =\n${ids.map((id) => `  | "${id}"`).join("\n")};`;
  const file = new URL("packages/sdk/src/index.ts", root);
  const source = readFileSync(file, "utf8");
  const current = source.match(/^export type MetricId =[^;]+;/m)?.[0];
  if (!current) throw new Error("Missing SDK MetricId");
  if (current !== type) {
    if (!write) throw new Error("Stale MetricId. Run bun scripts/sync-metric-ids.ts");
    writeFileSync(file, source.replace(current, type));
  }
  return ids;
}

if (import.meta.main) syncMetricIds(true);
