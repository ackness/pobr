import { SCENARIO_VARS } from "../../lib/scenarioFields";

export const ENEMY_FIELDS = [
  ["enemy_level", "scenario.enemyLevel"],
  ["enemy_distance", "scenario.enemyDistance", 10],
  ["enemy_armour", "scenario.enemyArmour"],
  ["enemy_evasion", "scenario.enemyEvasion"],
  ["enemy_accuracy", "scenario.enemyAccuracy"],
  ["enemy_ailment_threshold", "scenario.enemyAilmentThreshold"],
  ["base_resistance_penalty", "scenario.resPenalty"],
] as const;

export const ENEMY_DAMAGE = [
  ["enemy_hit_damage", "scenario.enemyHit"],
  ["enemy_resists", "scenario.enemyResists"],
  ["enemy_exposures", "scenario.enemyExposures"],
] as const;

export function scenarioFieldLabel(field: string) {
  if (field === "projectile") return "shot.path";
  if (field === "projectile.arrow") return "shot.arrow";
  if (field === "stolen_mods") return "var.stolen_mods";
  if (field === "conflux_element") return "var.conflux_element";
  const key = SCENARIO_VARS.find((id) => id === field);
  return key ? `var.${key}` as const : [...ENEMY_FIELDS, ...ENEMY_DAMAGE].find(([id]) => id === field)?.[1];
}
