import { useMemo, useRef } from "react";
import type { Locale } from "../i18n/types";
import { detectModLocale } from "./pobXmlMeta";
import { applyScenarioPatches, cloneBuildSpec } from "./presets";
import { setReward } from "./questRewards";
import {
  hasExplicitZero,
  type BuildSpec,
  type ConditionKey,
  type EngineAdapter,
  type ScenarioSpec,
} from "./types";
import type { useWorkspace } from "./useWorkspace";
import { createBlankStage } from "./workspaceStore";

export type EnemyTierId = "mapping" | "boss" | "pinnacle" | "uber";

const EXACT_RARITIES: readonly ConditionKey[] = ["enemy_magic", "enemy_rare", "enemy_unique"];

export const ENEMY_TIER_SCENARIOS: Record<
  EnemyTierId,
  {
    enemy_level: number;
    enemy_armour: number;
    enemy_evasion: number;
    enemy_accuracy: number;
    enemy_ailment_threshold: number;
    enemy_resists: [number, number, number, number, number];
    enemy_hit_damage: [number, number, number, number, number];
  }
> = {
  mapping: {
    enemy_level: 80,
    enemy_armour: 5500,
    enemy_evasion: 1100,
    enemy_accuracy: 1050,
    enemy_ailment_threshold: 45000,
    enemy_resists: [0, 0, 0, 0, 0],
    enemy_hit_damage: [1800, 0, 0, 0, 0],
  },
  boss: {
    enemy_level: 82,
    enemy_armour: 14000,
    enemy_evasion: 2400,
    enemy_accuracy: 1350,
    enemy_ailment_threshold: 180000,
    enemy_resists: [0, 40, 40, 40, 20],
    enemy_hit_damage: [2800, 0, 0, 0, 0],
  },
  pinnacle: {
    enemy_level: 84,
    enemy_armour: 24000,
    enemy_evasion: 3600,
    enemy_accuracy: 1650,
    enemy_ailment_threshold: 650000,
    enemy_resists: [0, 75, 75, 75, 30],
    enemy_hit_damage: [4200, 0, 0, 0, 0],
  },
  uber: {
    enemy_level: 85,
    enemy_armour: 34000,
    enemy_evasion: 4800,
    enemy_accuracy: 1950,
    enemy_ailment_threshold: 1200000,
    enemy_resists: [0, 75, 75, 75, 40],
    enemy_hit_damage: [6200, 0, 0, 0, 0],
  },
};

export function detectEnemyTier(sc: ScenarioSpec | undefined): EnemyTierId {
  const lv = sc?.enemy_level ?? 82;
  const fire = sc?.enemy_resists?.[1] ?? 0;
  if (lv >= 85 && (sc?.enemy_armour ?? 0) >= 30000) return "uber";
  if (lv >= 84 || fire >= 70) return "pinnacle";
  if (lv >= 82 || fire >= 30) return "boss";
  return "mapping";
}

export function useBuildEdits(
  { updateStage, commitBuild, activeStageRef }: ReturnType<typeof useWorkspace>,
  decodeItemText: NonNullable<EngineAdapter["decodeItemText"]>,
) {
  const customSeq = useRef(0);
  return useMemo(() => {
    const edit = (mutate: (draft: BuildSpec) => void) =>
      commitBuild((prev) => {
        const draft = cloneBuildSpec(prev);
        mutate(draft);
        return draft;
      });
    return {
      applyCustomMods: async (text: string, language: Locale, signal?: AbortSignal) => {
        const current = ++customSeq.current;
        const source = activeStageRef.current;
        const clean = text.trim();
        const locale = detectModLocale(clean, language);
        const decoded = clean ? await decodeItemText(clean, locale, "jewellery", signal) : [];
        if (signal?.aborted || current !== customSeq.current || source !== activeStageRef.current) return null;

        const resolved = decoded.flatMap((line) =>
          line.status === "resolved" && line.slots.length ? [line.slots] : [],
        );
        const lines = clean.split("\n").filter((line) => line.trim()).length;
        const result = {
          count: resolved.length,
          skipped: Math.max(lines, decoded.length) - resolved.length,
        };
        if (clean && !result.count) return result;

        const instance_id = "ui_custom_mods";
        const keep = (entry: { instance_id: string }) => entry.instance_id !== instance_id;
        if (
          !clean && !source.customModsText &&
          (source.build.packets ?? []).every(keep) && (source.build.import_unsupported ?? []).every(keep)
        ) return result;

        updateStage((stage) => {
          const build = { ...stage.build, packets: (stage.build.packets ?? []).filter(keep) };
          if (build.import_unsupported) build.import_unsupported = build.import_unsupported.filter(keep);
          if (result.count) {
            build.packets.push({
              instance_id,
              domain: { kind: "clipboard", slot: "jewellery", locale },
              slots: resolved.flat(),
              provenance: { entity_id: "custom_mods", origin: "authored", raw_text: clean },
            });
          }
          if (result.skipped) {
            (build.import_unsupported ??= []).push({
              instance_id, stat_id: "custom_mods", value: result.skipped, reason: "unresolved_custom_mods",
            });
          }
          return { ...stage, customModsText: clean ? text : "", build };
        });
        return result;
      },

      setEnemyTier: (tier: EnemyTierId) => {
        const preset = ENEMY_TIER_SCENARIOS[tier];
        edit((next) => {
          next.scenario = { ...next.scenario, ...preset };
        });
      },

      replaceBuild: (next: BuildSpec, name?: string) => {
        updateStage(
          (stage) =>
            name === undefined
              ? { ...stage, build: cloneBuildSpec(next), importSummary: null }
              : { ...createBlankStage(next, stage.name), id: stage.id },
          { pushUndo: true, buildName: name },
        );
      },

      setClassName: (className: string) => {
        updateStage((stage) => {
          const next = cloneBuildSpec(stage.build);
          next.class_name = className;
          return { ...stage, ascendancyName: "", build: next };
        });
      },

      setMainSkill: (effectId: string | null, level?: number) => {
        edit((next) => {
          if (!effectId) {
            next.skill_level = null;
          } else {
            const lv = level ?? next.skill_level?.[1] ?? 20;
            next.skill_level = [effectId, Math.max(1, Math.min(40, Math.round(lv)))];
          }
        });
      },

      setSkillQuality: (quality: number) => {
        edit((next) => {
          next.skill_quality = Math.max(0, Math.min(30, Math.round(quality)));
        });
      },

      setSkillSetIndex: (index: number) => {
        edit((next) => {
          next.skill_set_index = Math.max(0, Math.round(index));
        });
      },

      toggleLinkedSupport: (effectId: string) => {
        edit((next) => {
          const list = next.linked_supports ?? [];
          const idx = list.indexOf(effectId);
          if (idx >= 0) {
            list.splice(idx, 1);
            if (next.linked_support_levels) {
              next.linked_support_levels = next.linked_support_levels.filter(
                ([id]) => id !== effectId,
              );
            }
          } else {
            list.push(effectId);
          }
          next.linked_supports = list;
        });
      },

      setLinkedSupportLevel: (effectId: string, level: number) => {
        edit((next) => {
          const lv = Math.max(1, Math.min(40, Math.round(level)));
          const list = (next.linked_support_levels ?? []).filter(([id]) => id !== effectId);
          list.push([effectId, lv]);
          next.linked_support_levels = list;
        });
      },

      toggleActiveBuff: (effectId: string, level = 20) => {
        edit((next) => {
          const list = next.active_buffs ?? [];
          const idx = list.findIndex(([id]) => id === effectId);
          if (idx >= 0) {
            list.splice(idx, 1);
            if (next.life_reserved_groups)
              next.life_reserved_groups = next.life_reserved_groups.filter(([id]) => id !== effectId);
            if (next.active_buff_qualities) {
              next.active_buff_qualities = next.active_buff_qualities.filter(
                ([id]) => id !== effectId,
              );
            }
            if (next.active_buff_supports) {
              next.active_buff_supports = next.active_buff_supports.filter(
                ([id]) => id !== effectId,
              );
            }
          } else {
            list.push([effectId, Math.max(1, Math.min(40, Math.round(level)))]);
          }
          next.active_buffs = list;
        });
      },

      setActiveBuffLevel: (effectId: string, level: number) => {
        edit((next) => {
          const lv = Math.max(1, Math.min(40, Math.round(level)));
          for (const group of next.life_reserved_groups ?? []) {
            if (group[0] === effectId) group[1] = lv;
          }
          next.active_buffs = (next.active_buffs ?? []).map(([id, cur]) =>
            id === effectId ? [id, lv] : [id, cur],
          );
        });
      },

      setActiveBuffQuality: (effectId: string, quality: number) => {
        edit((next) => {
          const q = Math.max(0, Math.min(30, Math.round(quality)));
          const list = (next.active_buff_qualities ?? []).filter(([id]) => id !== effectId);
          if (q > 0) list.push([effectId, q]);
          next.active_buff_qualities = list;
        });
      },

      setActiveMinion: (minion: [string, number, number] | null) => {
        edit((next) => {
          next.active_minion = minion;
        });
      },

      changeReward: (id: number, effect?: number) => {
        commitBuild((prev) => setReward(prev, id, effect));
      },

      setPassiveNodes: (nodes: number[], attrChoices?: Array<[number, string]>) => {
        updateStage((stage) => {
          const next = cloneBuildSpec(stage.build);
          const allocated = new Set(nodes);
          next.allocated_passives = [...allocated].sort((a, b) => a - b);
          const sets: [number[], number[], number[]] = structuredClone(stage.weaponSetNodes) ?? [
            [],
            [],
            [],
          ];
          const active = (stage.activeWeaponSet ?? 1) - 1;
          sets[active] = sets[active].filter((id) => allocated.has(id));
          const retained = new Set([...allocated, ...sets.flat()]);
          next.passive_attribute_choices = (
            attrChoices ??
            next.passive_attribute_choices ??
            []
          ).filter(([id]) => retained.has(id));
          return { ...stage, build: next, weaponSetNodes: sets };
        });
      },

      setAttributeChoice: (nodeId: number, attr: "str" | "dex" | "int") => {
        edit((next) => {
          const list = (next.passive_attribute_choices ?? []).filter(([id]) => id !== nodeId);
          list.push([nodeId, attr]);
          next.passive_attribute_choices = list;
        });
      },

      updateScenario: (patch: Partial<ScenarioSpec>) => {
        edit((next) => {
          next.scenario = { ...next.scenario, ...patch };
        });
      },

      updatePoolStats: (patch: {
        level?: number;
        base_life?: number;
        base_mana?: number;
        base_es?: number;
        enemy_level?: number;
        enemy_armour?: number;
      }) => {
        edit((next) => {
          if (patch.level !== undefined) next.level = patch.level;
          if (patch.base_life !== undefined) next.base_life = patch.base_life;
          if (patch.base_mana !== undefined) next.base_mana = patch.base_mana;
          if (patch.base_es !== undefined) next.base_es = patch.base_es;
          if (patch.enemy_level !== undefined || patch.enemy_armour !== undefined) {
            next.scenario = {
              ...next.scenario,
              ...(patch.enemy_level !== undefined ? { enemy_level: patch.enemy_level } : {}),
              ...(patch.enemy_armour !== undefined ? { enemy_armour: patch.enemy_armour } : {}),
            };
          }
        });
      },

      setScenarioVar: (key: string, value?: number) => {
        commitBuild((prev) => {
          const next = applyScenarioPatches(prev, [{ op: "set_scenario_var", var: key, value: value ?? 0 }]);
          if (value == null || (value === 0 && !hasExplicitZero(key))) {
            delete next.scenario?.vars?.[key];
          }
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
  }, [updateStage, commitBuild, activeStageRef, decodeItemText]);
}
