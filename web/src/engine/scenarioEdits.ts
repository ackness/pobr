import { variableIsSet } from "../lib/scenarioFields";
import { CHARGE_VARS, applyScenarioPatches, cloneBuildSpec, ENEMY_TIER_SCENARIOS, type EnemyTierId } from "./presets";
import type { BuildSpec, ConditionKey, ScenarioSpec } from "./types";
import type { CommitBuild } from "./useWorkspace";

const EXACT_RARITIES: readonly ConditionKey[] = ["enemy_magic", "enemy_rare", "enemy_unique"];

// The same edits apply to a disposable preview or an undoable workspace change.
export function scenarioEdits(commitBuild: CommitBuild) {
  const edit = (mutate: (draft: BuildSpec) => void) =>
    commitBuild((prev) => {
      const draft = cloneBuildSpec(prev);
      mutate(draft);
      return draft;
    });
  return {
    setEnemyTier: (tier: EnemyTierId) => {
      const preset = ENEMY_TIER_SCENARIOS[tier];
      edit((next) => {
        next.scenario = { ...next.scenario, ...preset };
      });
    },

    updateScenario: (patch: Partial<ScenarioSpec>) => {
      edit((next) => {
        next.scenario = { ...next.scenario, ...patch };
      });
    },

    setChargeMaximum: (key: typeof CHARGE_VARS[number], enabled: boolean) => edit((next) => {
      (next.use_max_charges ??= [false, false, false])[CHARGE_VARS.indexOf(key)] = enabled;
      delete next.scenario?.vars?.[key];
    }),

    setScenarioVar: (key: string, value?: number) => {
      commitBuild((prev) => {
        if (value === undefined && (key === "current_mana" || key === "missing_mana_pct")) {
          const next = cloneBuildSpec(prev);
          delete next.scenario?.vars?.[key];
          return next;
        }
        const next = applyScenarioPatches(prev, [{ op: "set_scenario_var", var: key, value: value ?? 0 }]);
        if (!variableIsSet(key, value)) delete next.scenario?.vars?.[key];
        return next;
      });
    },

    setCondition: (condition: ConditionKey, active: boolean) => {
      const keys = active && EXACT_RARITIES.includes(condition) ? EXACT_RARITIES : [condition];
      commitBuild((prev) =>
        applyScenarioPatches(prev, keys.map((key) => ({
          op: "set_condition", condition: key, active: active && key === condition,
        }))),
      );
    },
  };
}
