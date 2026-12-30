import type { CoverageGate, UnsupportedEntry } from "./types";
import type { TranslationKey } from "../i18n";

export type LedgerEntry = UnsupportedEntry & { bucket: "unsupported" | "excluded" | "inactive" };

export function coverageEntries(gate?: CoverageGate): LedgerEntry[] {
  return (["unsupported", "excluded", "inactive"] as const).flatMap((bucket) =>
    (gate?.[bucket] ?? []).map((entry) => ({ ...entry, bucket })),
  );
}

export function coverageCounts(gate?: CoverageGate | null) {
  const unsupported = (gate?.unsupported.length ?? 0) + (gate?.ambiguous.length ?? 0);
  const excluded = gate?.excluded?.length ?? 0;
  const inactive = gate?.inactive?.length ?? 0;
  return { unsupported, excluded, inactive, total: unsupported + excluded };
}

export function coverageTone(
  complete: boolean | undefined,
  unsupported: number,
  excluded: number,
): "positive" | "neutral" | "warning" {
  if (complete && unsupported === 0 && excluded === 0) return "positive";
  if (excluded > 0 && unsupported === 0) return "neutral";
  return "warning";
}

export function formatCoverageLabel(
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string,
  complete: boolean | undefined,
  unsupported: number,
  excluded: number,
): string {
  if (complete && unsupported === 0 && excluded === 0) return t("topbar.coverageComplete");
  if (unsupported > 0 && excluded > 0) {
    return t("topbar.coverageMixed", { unsupported, excluded });
  }
  if (excluded > 0) return t("topbar.coverageExcluded", { count: excluded });
  if (unsupported > 0) return t("topbar.coverageIncomplete", { count: unsupported });
  return t("plan.incomplete");
}
