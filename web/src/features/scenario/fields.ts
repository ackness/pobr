import { SCENARIO_VARS, type ConditionKey } from "../../lib/scenarioFields";

export const COMMON_SCENARIO_VARS = new Set<string>([
  "power_charges",
  "frenzy_charges",
  "endurance_charges",
  "rage",
  "withered_stacks",
  "enemy_shock_effect",
  "curses_on_enemy",
  "nearby_enemies",
  "poison_stacks_on_enemy",
  "critical_weakness_stacks",
] satisfies readonly (typeof SCENARIO_VARS)[number][]);

export const COMMON_CONDS = new Set<string>([
  "on_full_life",
  "on_low_life",
  "on_low_mana",
  "onslaught",
  "during_flask",
  "while_leeching",
  "while_moving",
  "bonded",
  "effective_mode",
  "on_full_es",
  "not_hit_recently",
  "killed_recently",
  "crit_recently",
  "banner_planted",
  "arcane_surge",
  "has_rage",
  "has_ally_in_presence",
  "enemy_magic",
  "enemy_rare",
  "enemy_unique",
  "enemy_rare_or_unique",
  "enemy_cursed",
  "enemy_ignited",
  "enemy_shocked",
  "enemy_frozen",
  "enemy_bleeding",
  "enemy_armour_broken",
  "enemy_blinded",
  "enemy_intimidated",
] satisfies readonly ConditionKey[]);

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
  if (field === "conflux_element") return "var.conflux_element";
  if (field === "random_gain_element") return "var.random_gain_element";
  const key = SCENARIO_VARS.find((id) => id === field);
  return key ? `var.${key}` as const : [...ENEMY_FIELDS, ...ENEMY_DAMAGE].find(([id]) => id === field)?.[1];
}
