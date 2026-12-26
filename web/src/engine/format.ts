const percentagePoints = new Set([
  "minion_elem_resist", "minion_chaos_resist", "evade_chance", "block_chance",
  "movement_speed", "area_of_effect", "skill_duration", "mana_cost_efficiency",
  "crit_damage_reduction", "life_recoup", "mana_recoup", "life_leech_amount",
  "stun_buildup", "freeze_buildup", "armour_break_amount", "slow_potency",
  "life_recovery_rate_mult", "mana_recovery_rate_mult",
  "knockback_distance_mult", "curse_delay_mult", "curse_effect_on_self",
  "es_recharge_rate_mult", "dodge_roll_speed_mult", "hit_damage_taken_mult",
  "dot_damage_taken_mult", "chaos_dot_damage_taken_mult",
]);
const isPercent = (id: string) => id.endsWith("_res") || percentagePoints.has(id);
const isFraction = (id: string) => id === "shock_effect" || id.endsWith("_chance");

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
  if (metric === "dodge_roll_distance_bonus") return `${(value / 10).toFixed(1)} m`;
  if (metric === "es_recharge_delay") {
    return `${value.toFixed(2)}s`;
  }
  if (isPercent(metric)) return `${value.toFixed(0)}%`;
  if (isFraction(metric)) {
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
  if (metric === "dodge_roll_distance_bonus") return sign + formatMetricValue(metric, delta);
  if (metric && isPercent(metric)) {
    return `${sign}${delta.toFixed(0)}%`;
  }
  if (metric && isFraction(metric)) {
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
