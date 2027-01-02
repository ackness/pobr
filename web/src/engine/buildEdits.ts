import { useMemo, useRef } from "react";
import type { Locale } from "../i18n/types";
import type { CatalogIndex } from "./catalog";
import { resolveModifierLines } from "./equipment";
import { detectModLocale } from "./pobXmlMeta";
import { CHARGE_VARS, applyScenarioPatches, cloneBuildSpec, ENEMY_TIER_SCENARIOS, type EnemyTierId } from "./presets";
import { setReward } from "./questRewards";
import {
  enabledActiveGem,
  groupProjectsBuff,
  isGroupActiveInSet,
  recordBuffOrder,
  suppressionKey,
  syncDetachedMeta,
  syncSkillGroups,
  withBuffMeta,
} from "./skillGroups";
import type { BuildSpec, ConditionKey, EngineAdapter, ScenarioSpec, UiAscendancy } from "./types";
import { variableIsSet } from "../lib/scenarioFields";
import type { useWorkspace } from "./useWorkspace";
import { createBlankStage, type BuildStageEntry } from "./workspaceStore";

const EXACT_RARITIES: readonly ConditionKey[] = ["enemy_magic", "enemy_rare", "enemy_unique"];

function clearBuffSideFields(next: BuildSpec, effectId: string, set: number) {
  if (next.reservation_groups) {
    next.reservation_groups = next.reservation_groups.filter((g) => g.id !== `manual:${effectId}`);
  }
  for (const group of next.reservation_groups ?? []) {
    if (!isGroupActiveInSet(group, set)) continue;
    for (const gem of group.gems) if (gem.skillId === effectId) gem.enabled = false;
  }
  if (next.life_reserved_groups) {
    next.life_reserved_groups = next.life_reserved_groups.filter(([id]) => id !== effectId)
      .map(([id, level, links]) => [id, level, links.filter((link) => link !== effectId)]);
  }
  if (next.active_buff_qualities) {
    next.active_buff_qualities = next.active_buff_qualities.filter(([id]) => id !== effectId);
  }
  if (next.active_buff_supports) {
    next.active_buff_supports = next.active_buff_supports.filter(([id]) => id !== effectId);
  }
  if (next.corrupted_buffs) {
    next.corrupted_buffs = next.corrupted_buffs.filter((id) => id !== effectId);
    if (!next.corrupted_buffs.length) delete next.corrupted_buffs;
  }
  if (next.buff_group_actives && effectId in next.buff_group_actives) {
    delete next.buff_group_actives[effectId];
    if (!Object.keys(next.buff_group_actives).length) delete next.buff_group_actives;
  }
  if (next.duplicate_buff_groups && effectId in next.duplicate_buff_groups) {
    delete next.duplicate_buff_groups[effectId];
    if (!Object.keys(next.duplicate_buff_groups).length) delete next.duplicate_buff_groups;
  }
  if (next.meta_links && effectId in next.meta_links) {
    delete next.meta_links[effectId];
    if (next.skill_level?.[0] === effectId) delete next.skill_detached_from_meta;
  }
  if (Array.isArray(next.standalone_banners)) {
    next.standalone_banners = next.standalone_banners.filter((id) => id !== effectId);
    if (!next.standalone_banners.length) delete next.standalone_banners;
  } else if (next.standalone_banners && effectId in next.standalone_banners) {
    delete next.standalone_banners[effectId];
    if (!Object.keys(next.standalone_banners).length) delete next.standalone_banners;
  }
  if (next.import_unsupported) {
    next.import_unsupported = next.import_unsupported.filter(
      (u) =>
        !(
          u.reason === "conflicting_duplicate_buff" &&
          u.instance_id.startsWith("duplicate_buff:") &&
          u.stat_id === effectId
        ),
    );
  }
}

function resyncReaddedBuff(
  build: BuildSpec,
  stage: BuildStageEntry,
  effectId: string,
  catalog: CatalogIndex | null,
  buffOrder: readonly string[],
  suppressed: readonly string[],
): BuildSpec {
  const groups = stage.skillGroups;
  if (!catalog || !groups?.length) return build;
  const ws = stage.activeWeaponSet ?? 1;
  const matchingGroups = groups.filter((g) => groupProjectsBuff(g, effectId, catalog, ws));
  if (!matchingGroups.length) return build;
  const synced = syncSkillGroups(
    build, groups, matchingGroups, catalog, ws, buffOrder, suppressed, stage.activeSkillGroupId,
  );
  return syncDetachedMeta(synced, groups, stage.activeSkillGroupId, catalog);
}

export function useBuildEdits(
  { updateStage, commitBuild, activeStageRef }: ReturnType<typeof useWorkspace>,
  decodeItemText: NonNullable<EngineAdapter["decodeItemText"]>,
  variant: UiAscendancy["variant"],
  catalog: CatalogIndex | null,
) {
  const customSeq = useRef(0);
  return useMemo(() => {
    const changeCharacter = (ascendancyName: string, className?: string) =>
      updateStage((stage) => {
        if (className == null && stage.ascendancyName === ascendancyName) return stage;
        const build = { ...stage.build, class_name: className ?? stage.build.class_name };
        // An imported build may already contain the previous ascendancy's native effects.
        if (variant && build.passive_variant_overrides) {
          build.passive_variant_overrides = build.passive_variant_overrides.filter(
            ([id, effect]) => variant.overrides[id]?.[0] !== effect,
          );
        }
        return { ...stage, ascendancyName, build };
      });
    const edit = (mutate: (draft: BuildSpec) => void) =>
      commitBuild((prev) => {
        const draft = cloneBuildSpec(prev);
        mutate(draft);
        return draft;
      });
    const editBuff = (effectId: string, change: { level?: number; quality?: number }) =>
      updateStage((stage) => {
        const next = cloneBuildSpec(stage.build);
        const ws = stage.activeWeaponSet ?? 1;
        const groups = stage.skillGroups?.map((group) => {
          if (!isGroupActiveInSet(group, ws)) return group;
          return { ...group, gems: group.gems.map((gem) =>
            gem.enabled && gem.skillId === effectId ? { ...gem, ...change } : gem) };
        });
        for (const group of next.reservation_groups ?? []) {
          if (!isGroupActiveInSet(group, ws)) continue;
          for (const gem of group.gems) if (gem.skillId === effectId) Object.assign(gem, change);
        }
        const { level, quality } = change;
        if (level !== undefined) {
          for (const group of next.life_reserved_groups ?? []) {
            if (group[0] === effectId) group[1] = level;
          }
          next.active_buffs = (next.active_buffs ?? []).map(([id, cur]) =>
            id === effectId ? [id, level] : [id, cur]);
          if (next.skill_level?.[0] === effectId) next.skill_level[1] = level;
        }
        if (quality !== undefined) {
          const list = (next.active_buff_qualities ?? []).filter(([id]) => id !== effectId);
          if (quality > 0) list.push([effectId, quality]);
          next.active_buff_qualities = list;
          if (next.skill_level?.[0] === effectId) next.skill_quality = quality;
        }
        return { ...stage, build: next, skillGroups: groups };
      });
    return {
      applyCustomMods: async (text: string, language: Locale, signal?: AbortSignal) => {
        const current = ++customSeq.current;
        const source = activeStageRef.current;
        const clean = text.trim();
        const locale = detectModLocale(clean, language);
        const decoded = clean ? await decodeItemText(clean, locale, "jewellery", signal) : [];
        if (signal?.aborted || current !== customSeq.current || source !== activeStageRef.current) return null;

        const lines = clean.split("\n").filter((line) => line.trim()).length;
        const { slots, resolved: count, omitted: skipped } = resolveModifierLines(decoded, lines);
        const result = { count, skipped };
        if (clean && !count) return result;

        const instance_id = "ui_custom_mods";
        const keep = (entry: { instance_id: string }) => entry.instance_id !== instance_id;
        if (
          !clean && !source.customModsText &&
          (source.build.packets ?? []).every(keep) && (source.build.import_unsupported ?? []).every(keep)
        ) return result;

        updateStage((stage) => {
          const build = { ...stage.build, packets: (stage.build.packets ?? []).filter(keep) };
          if (build.import_unsupported) build.import_unsupported = build.import_unsupported.filter(keep);
          if (count) {
            build.packets.push({
              instance_id,
              domain: { kind: "clipboard", slot: "jewellery", locale },
              slots,
              provenance: { entity_id: "custom_mods", origin: "authored", raw_text: clean },
            });
          }
          if (skipped) {
            (build.import_unsupported ??= []).push({
              instance_id, stat_id: "custom_mods", value: skipped, reason: "unresolved_custom_mods",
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
              ? withBuffMeta({ ...stage, build: cloneBuildSpec(next), importSummary: null })
              : { ...createBlankStage(next, stage.name), id: stage.id },
          { pushUndo: true, buildName: name },
        );
      },

      setClassName: (name: string) => changeCharacter("", name),
      setAscendancyName: (name: string) => changeCharacter(name),

      setMainSkill: (effectId: string | null, level?: number) => {
        edit((next) => {
          if (effectId !== next.skill_level?.[0]) {
            delete next.skill_set_index;
            delete next.skill_corrupted;
            delete next.skill_parent;
            delete next.linked_group_active_gems;
            delete next.linked_group_actives;
            delete next.linked_group_supports;
            delete next.meta_totem_host;
            delete next.trigger_group;
            delete next.skill_detached_from_meta;
          }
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
        updateStage((stage) => {
          let next = cloneBuildSpec(stage.build);
          const list = next.active_buffs ?? [];
          const idx = list.findIndex(([id]) => id === effectId);
          const ws = stage.activeWeaponSet ?? 1;
          const groups = stage.skillGroups ?? [];
          const projectingGroups = groups.filter((g) =>
            catalog
              ? groupProjectsBuff(g, effectId, catalog, ws)
              : isGroupActiveInSet(g, ws) &&
                g.gems.some((gem) => !gem.isSupport && gem.enabled && gem.skillId === effectId),
          );
          const inAnyGroup = groups.some((g) =>
            g.gems.some((gem) => !gem.isSupport && gem.skillId === effectId),
          );
          const suppressed = new Set(stage.suppressedBuffs ?? []);
          let buffOrder = recordBuffOrder(stage.buffOrder, list, stage.skillGroups);
          if (idx >= 0) {
            list.splice(idx, 1);
            clearBuffSideFields(next, effectId, ws);
            // Only suppress buffs projected by an active group in this weapon set.
            for (const g of projectingGroups) {
              suppressed.add(suppressionKey(g.id, effectId));
            }
            if (!inAnyGroup) buffOrder = buffOrder.filter((id) => id !== effectId);
            next.active_buffs = list;
          } else {
            const lv = Math.max(1, Math.min(40, Math.round(level)));
            if (!inAnyGroup && (next.reservation_groups || (!list.length && !next.skill_level))) {
              (next.reservation_groups ??= []).push({
                id: `manual:${effectId}`, label: "", enabled: true, mainActiveSkill: 1,
                gems: [{ skillId: effectId, nameSpec: "", level: lv, quality: 0,
                  statSetIndex: 0, enabled: true, isSupport: false }],
              });
            }
            list.push([effectId, lv]);
            next.active_buffs = list;
            for (const g of projectingGroups) {
              suppressed.delete(suppressionKey(g.id, effectId));
            }
            suppressed.delete(effectId);
            buffOrder = recordBuffOrder(
              buffOrder.filter((id) => id !== effectId),
              list,
              stage.skillGroups,
            );
            next = resyncReaddedBuff(next, stage, effectId, catalog, buffOrder, [...suppressed]);
            buffOrder = recordBuffOrder(buffOrder, next.active_buffs, stage.skillGroups);
          }
          return withBuffMeta({ ...stage, build: next }, buffOrder, [...suppressed]);
        });
      },

      setActiveBuffLevel: (effectId: string, level: number) =>
        editBuff(effectId, { level: Math.max(1, Math.min(40, Math.round(level))) }),

      setActiveBuffQuality: (effectId: string, quality: number) =>
        editBuff(effectId, { quality: Math.max(0, Math.min(30, Math.round(quality))) }),

      setActiveMinion: (minion: [string, number, number] | null) => {
        updateStage((stage) => {
          const build = { ...stage.build, active_minion: minion };
          const group = stage.skillGroups?.find((g) => g.id === stage.activeSkillGroupId);
          const selected = group && enabledActiveGem(group, catalog);
          if (!group || !selected || selected.skillId !== build.skill_level?.[0]) return { ...stage, build };
          const owner = selected.sourceGem ?? selected;
          const index = group.gems.indexOf(owner);
          const sync = (groups: typeof stage.skillGroups) => groups?.map((row) => {
            if (row.id !== group.id || row.gems[index]?.skillId !== owner.skillId) return row;
            const gems = row.gems.map((gem, i) => i !== index ? gem : {
              ...gem,
              skillMinion: minion?.[0],
              skillMinionSkill: minion?.[2],
              pobMinionKey: minion && gem.skillMinion === minion[0] ? gem.pobMinionKey : undefined,
            });
            return { ...row, gems };
          });
          const skillGroups = sync(stage.skillGroups);
          build.reservation_groups = sync(build.reservation_groups);
          return { ...stage, build, skillGroups };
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

      setAttributeChoices: (choices: Array<[number, "str" | "dex" | "int"]>) => {
        if (!choices.length) return;
        edit((next) => {
          const updates = new Map(choices);
          const list = (next.passive_attribute_choices ?? []).filter(([id]) => !updates.has(id));
          for (const [id, attr] of updates) list.push([id, attr]);
          next.passive_attribute_choices = list;
        });
      },

      updateScenario: (patch: Partial<ScenarioSpec>) => {
        edit((next) => {
          next.scenario = { ...next.scenario, ...patch };
        });
      },

      setLevel: (level: number) => edit((next) => {
        next.level = level;
      }),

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
  }, [updateStage, commitBuild, activeStageRef, decodeItemText, variant, catalog]);
}
