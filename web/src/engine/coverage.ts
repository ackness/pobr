import type { CoverageGate } from "./types";
import type { TranslationKey } from "../i18n";

export function coverageCounts(gate?: CoverageGate | null) {
  const unsupported = (gate?.unsupported.length ?? 0) + (gate?.ambiguous.length ?? 0);
  const excluded = gate?.excluded?.length ?? 0;
  return { unsupported, excluded, total: unsupported + excluded };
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
  return t("topbar.coverageIncomplete", { count: unsupported });
}
