export function formatMetricValue(metric: string, value: number | undefined): string {
  if (value === undefined || !Number.isFinite(value)) {
    return "—";
  }
  if (metric === "projectile_count") {
    return Math.abs(value - Math.round(value)) < 0.01
      ? value.toFixed(0)
      : value.toFixed(2);
  }
  if (
    metric === "spirit" ||
    metric === "max_rage" ||
    metric === "stun_threshold" ||
    metric === "ailment_threshold"
  ) {
    return Math.round(value).toLocaleString("en-US");
  }
  if (metric === "es_recharge_delay") {
    return `${value.toFixed(2)}s`;
  }
  if (
    metric.endsWith("_res") ||
    metric === "minion_elem_resist" ||
    metric === "minion_chaos_resist" ||
    metric === "evade_chance" ||
    metric === "block_chance" ||
    metric === "movement_speed" ||
    metric === "area_of_effect" ||
    metric === "skill_duration" ||
    metric === "mana_cost_efficiency" ||
    metric === "crit_damage_reduction" ||
    metric === "life_recoup" ||
    metric === "mana_recoup" ||
    metric === "life_leech_amount" ||
    metric === "stun_buildup" ||
    metric === "freeze_buildup" ||
    metric === "armour_break_amount" ||
    metric === "slow_potency"
  ) {
    return `${value.toFixed(0)}%`;
  }
  if (
    metric === "crit_chance" ||
    metric === "shock_effect" ||
    metric.endsWith("_chance")
  ) {
    return `${(value * 100).toFixed(1)}%`;
  }
  if (metric === "crit_mult") {
    return `${(value * 100).toFixed(0)}%`;
  }
  if (
    metric.endsWith("_aps") ||
    metric.endsWith("_rate") ||
    metric === "ignite_mult"
  ) {
    return value.toFixed(2);
  }
  if (metric.endsWith("_regen")) {
    return `${value.toFixed(1)}/s`;
  }
  if (Math.abs(value) >= 1_000_000) {
    return `${(value / 1_000_000).toFixed(2)}M`;
  }
  if (Math.abs(value) >= 1000) {
    return value.toLocaleString("en-US", { maximumFractionDigits: 1 });
  }
  return value.toFixed(1);
}

export function formatDelta(delta: number, metric?: string): string {
  if (!Number.isFinite(delta)) {
    return "—";
  }
  const sign = delta > 0 ? "+" : "";
  if (metric && (metric.endsWith("_res") || metric === "evade_chance" || metric === "block_chance" || metric === "minion_elem_resist" || metric === "minion_chaos_resist")) {
    return `${sign}${delta.toFixed(0)}%`;
  }
  if (metric && (metric === "crit_chance" || metric === "shock_effect" || metric.endsWith("_chance"))) {
    return `${sign}${(delta * 100).toFixed(1)}%`;
  }
  if (metric === "crit_mult") {
    return `${sign}${(delta * 100).toFixed(0)}%`;
  }
  if (Math.abs(delta) >= 1_000_000) {
    return `${sign}${(delta / 1_000_000).toFixed(2)}M`;
  }
  if (Math.abs(delta) >= 1000) {
    return `${sign}${delta.toLocaleString("en-US", { maximumFractionDigits: 1 })}`;
  }
  return `${sign}${delta.toFixed(Math.abs(delta) < 10 ? 2 : 1)}`;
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
