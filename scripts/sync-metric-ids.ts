// Keep both TypeScript packages standalone. Only the wire type is generated.
import { readFileSync, writeFileSync } from "node:fs";

const root = new URL("../", import.meta.url);

export function syncMetricIds(write = false) {
  const rust = readFileSync(new URL("crates/core/src/session.rs", root), "utf8");
  const body = rust.match(/#\[serde\(rename_all = "snake_case"\)\]\s*pub enum MetricId \{([^}]+)\}/)?.[1];
  if (!body) throw new Error("Expected a snake_case MetricId enum");
  const variants = body.replace(/\/\/.*$/gm, "").trim().replace(/,$/, "").split(",");
  const members = variants.map((variant) => {
    const name = variant.trim();
    if (!/^[A-Z][a-zA-Z0-9]*$/.test(name)) {
      throw new Error(`Unsupported MetricId variant: ${name}`);
    }
    const id = name.replace(/(?!^)[A-Z]/g, "_$&").toLowerCase();
    return `  | "${id}"`;
  });
  const type = `export type MetricId =\n${members.join("\n")};`;
  for (const path of ["packages/sdk/src/index.ts", "web/src/engine/types.ts"]) {
    const file = new URL(path, root);
    const source = readFileSync(file, "utf8");
    const current = source.match(/^export type MetricId =[^;]+;/m)?.[0];
    if (!current) throw new Error(`Missing MetricId in ${path}`);
    if (current === type) continue;
    if (!write) throw new Error(`Stale MetricId in ${path}. Run bun scripts/sync-metric-ids.ts`);
    writeFileSync(file, source.replace(current, type));
  }
}

if (import.meta.main) syncMetricIds(true);
