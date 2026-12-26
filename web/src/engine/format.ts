import { METRIC_UNITS } from "./types";

function formatValue(metric: string, value: number, delta = false): string {
  switch (METRIC_UNITS.get(metric)) {
    case "percent": return `${Number(value.toFixed(2))}%`;
    case "fraction": return `${(value * 100).toFixed(1)}%`;
    case "ratio": return `${(value * 100).toFixed(0)}%`;
    case "seconds": return `${value.toFixed(2)}s`;
    case "decimetres": return `${(value / 10).toFixed(1)} m`;
    case "perSecond": return `${value.toFixed(1)}/s`;
    case "perMinute": return `${Number(value.toFixed(2))}/min`;
    case "decimal": return value.toFixed(2);
    case "count": return value.toFixed(Math.abs(value - Math.round(value)) < 0.01 ? 0 : 2);
    case "integer":
      if (!delta) return Math.round(value).toLocaleString("en-US");
  }
  if (Math.abs(value) >= 1_000_000) return `${(value / 1_000_000).toFixed(2)}M`;
  if (Math.abs(value) >= 1000) {
    return value.toLocaleString("en-US", { maximumFractionDigits: 1 });
  }
  return value.toFixed(delta && Math.abs(value) < 10 ? 2 : 1);
}

export function formatMetricValue(metric: string, value: number | undefined): string {
  return value === undefined || !Number.isFinite(value) ? "—" : formatValue(metric, value);
}

export function formatDelta(delta: number, metric = ""): string {
  if (!Number.isFinite(delta)) return "—";
  return (delta > 0 ? "+" : "") + formatValue(metric, delta, true);
}

export function formatPct(pct: number): string {
  if (!Number.isFinite(pct)) {
    return "—";
  }
  const sign = pct > 0 ? "+" : "";
  return `${sign}${pct.toFixed(1)}%`;
}

/** Strips PoE2 inline hyperlink/keyword markup like `[Projectile|Projectiles]` -> `Projectiles`. */
export function cleanPoeMarkup(text: string): string {
  return text
    .replace(/\[[^\]|]+\|([^\]]+)\]/g, "$1")
    .replace(/\[([^\]]+)\]/g, "$1");
}
