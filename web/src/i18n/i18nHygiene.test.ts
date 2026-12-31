import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { REASON_LABELS } from "../features/calcs/sourceLabels";
import { PARSE_REASONS } from "../features/overview/wegameDiagnostics";
import { messages } from "./locales/messages";

const WEB_SRC = join(import.meta.dir, "..");
const FEATURES_DIR = join(WEB_SRC, "features");

function walkTsx(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walkTsx(full));
    else if (entry.name.endsWith(".tsx") && !entry.name.endsWith(".test.tsx")) out.push(full);
  }
  return out;
}

describe("i18n and raw-ID UI hygiene", () => {
  test("every translation key has non-empty en, zh-CN, and zh-TW strings", () => {
    const missing: string[] = [];
    for (const [key, tuple] of Object.entries(messages)) {
      if (!Array.isArray(tuple) || tuple.length !== 3) {
        missing.push(`${key}: invalid tuple`);
        continue;
      }
      for (const [idx, val] of tuple.entries()) {
        if (typeof val !== "string" || val.trim().length === 0) {
          missing.push(`${key}[${idx}]`);
        }
      }
    }
    expect(missing).toEqual([]);
  });

  test("every WeGame parse diagnostic reason has trilingual REASON_LABELS coverage", () => {
    const missing: string[] = [];
    for (const reason of PARSE_REASONS) {
      const tuple = REASON_LABELS[reason];
      if (!tuple || tuple.some((s) => !s.trim())) missing.push(reason);
    }
    expect(missing).toEqual([]);
  });

  test("feature TSX components never render raw untranslated item mods, base names, or diagnostic reasons", () => {
    const violations: string[] = [];
    const forbiddenPatterns: Array<{ name: string; re: RegExp }> = [
      {
        name: "raw {mod.text} without translateMod()",
        re: /\{\s*mod\.text\s*\}/g,
      },
      {
        name: "raw {entry.rawLine} without formatStat()/translateMod()",
        re: /\{\s*entry\.rawLine\s*\}/g,
      },
      {
        name: "raw {entry.reason} without labels.reason()",
        re: /\{\s*entry\.reason\s*\}/g,
      },
      {
        name: "raw item.baseName fallback without translateName()",
        re: /:\s*item\.baseName\s*\}/g,
      },
      {
        name: "raw {timelessFilter.id} Trade stat ID instead of human label",
        re: /\{\s*timelessFilter\.id\s*\}/g,
      },
    ];

    for (const file of walkTsx(FEATURES_DIR)) {
      const rel = relative(WEB_SRC, file);
      const src = readFileSync(file, "utf8");
      for (const rule of forbiddenPatterns) {
        for (const m of src.matchAll(rule.re)) {
          const line = src.slice(0, m.index).split("\n").length;
          violations.push(`${rel}:${line} — ${rule.name}`);
        }
      }
    }

    expect(violations).toEqual([]);
  });
});
