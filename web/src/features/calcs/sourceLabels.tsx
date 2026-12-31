import { useMemo } from "react";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import type { SkillDescriptionScope } from "../../engine/statDescriptions";
import { useI18n } from "../../i18n";
import { scenarioFieldLabel } from "../scenario/fields";
import { inspectSources, type Source } from "./attribution";

export const REASON_LABELS: Record<string, [string, string, string]> = {
  in_game_random_effect: ["Cannot model an unknown in-game roll", "无法建模，游戏内随机结果未知", "無法建模，遊戲內隨機結果未知"],
  complex_mechanic: ["Complex to model, requires combat history", "比较复杂的建模，需追踪战斗过程", "較複雜的建模，需追蹤戰鬥過程"],
  inhibited_infusion: ["A support prevents the infusion this part requires", "辅助效果禁止消耗此技能阶段所需的灌注", "輔助效果禁止消耗此技能階段所需的灌注"],
  inhibited_life_cost: ["Eternal Life prevents paying life costs while you have Energy Shield", "拥有能量护盾时，永恒的生命阻止支付生命消耗", "擁有能量護盾時，永生阻止支付生命消耗"],
  unmodeled_full_es_bypass: ["Eternal Life with 100% Energy Shield bypass is not modeled", "暂未建模永恒的生命搭配 100% 穿透能量护盾", "暫未建模永生搭配 100% 穿透能量護盾"],
  missing_shade_source: ["No active Shade skill to take redirected damage", "缺少可分担伤害的幽影技能", "缺少可分擔傷害的幽影技能"],
  ambiguous_shade_redirect: ["Multiple Shade skills cannot share one damage redirect", "多个幽影技能同时存在，无法确定伤害分担目标", "多個幽影技能同時存在，無法確定傷害分擔目標"],
  missing_companion_source: ["No active Companion to take redirected damage", "缺少可分担伤害的伙伴", "缺少可分擔傷害的夥伴"],
  unmodeled_companion_redirect: ["Damage redirect to this Companion is not modeled", "暂未建模向该伙伴分担的伤害", "暫未建模向該夥伴分擔的傷害"],
  ambiguous_companion_redirect: ["Multiple Companions cannot share one damage redirect", "多个伙伴同时存在，无法确定伤害分担目标", "多個夥伴同時存在，無法確定傷害分擔目標"],
  unmapped_stat_id: ["Unmapped stat", "未建规则映射", "未建規則映射"],
  unallocatable_passive: ["Decorative or unallocatable passive node", "装饰性或不可分配的天赋节点", "裝飾性或不可配置的天賦節點"],
  ambiguous_affinity_tags: ["Item tags cannot confirm the next Affinity tier", "装备标签不足以确认下一档亲和", "裝備標籤不足以確認下一階親和"],
  missing_affinity_selection: ["Reimport to recover the Affinity selection", "请重新导入以恢复亲和选择", "請重新匯入以還原親和選擇"],
  invalid_affinity_selection: ["Invalid or duplicate Affinity", "亲和选择无效或重复", "親和選擇無效或重複"],
  missing_mote_limit: ["Missing Essence of Virtue", "缺少美德壁垒的升华来源", "缺少高尚禦盾的昇華來源"],
  orphan_socket_grants: ["Augments have no equipped base", "增幅物缺少已装备的底材", "增幅物缺少已裝備的基底"],
  unknown_socket_grants: ["Cannot verify socket bonuses", "无法确认插槽加成", "無法確認插槽加成"],
  unverified_socket_grants: ["Cannot verify socketed augment bonuses", "无法验证插槽增幅物加成", "無法驗證插槽增幅物加成"],
  missing_flask_source: ["Required flask missing", "缺少对应药剂", "缺少對應藥劑"],
  missing_flask_rarity: ["Life Flask rarity is unknown", "缺少生命药剂的稀有度", "缺少生命藥劑的稀有度"],
  conflicting_flask_rarity: ["Conflicting Life Flask rarities", "生命药剂稀有度信息冲突", "生命藥劑稀有度資訊衝突"],
  orphan_flask_rarity: ["Rarity has no matching equipped flask", "找不到与稀有度记录对应的已装备药剂", "找不到與稀有度紀錄對應的已裝備藥劑"],
  missing_sceptre_spirit: ["Missing displayed Sceptre Spirit", "缺少权杖上显示的精魂值", "缺少權杖上顯示的精魂值"],
  invalid_sceptre_spirit: ["Invalid or duplicate Sceptre Spirit", "权杖精魂值无效或重复", "權杖精魂值無效或重複"],
  requires_lord_of_the_wilds: ["Equipping a Sceptre with a Talisman requires Lord of the Wilds", "同时装备权杖和魔符需要荒野之主", "同時裝備權杖和魔符需要荒野領主"],
  requires_instruments_of_power: ["Equipping a Focus with a Staff requires Instruments of Power", "同时装备法器与长杖需要力量法器", "同時裝備法器與長杖需要力量之器"],
  requires_arcane_archery: ["Equipping a Wand with a Bow requires Arcane Archery", "同时装备法杖与弓需要奥法箭术", "同時裝備法杖與弓需要秘能箭術"],
  requires_giants_blood: ["Wielding this two-handed weapon in one hand requires Giant's Blood", "单手挥舞该双手武器需要巨人之血", "單手揮舞該雙手武器需要巨人之血"],
  two_handed_weapon_offhand: ["A two-handed weapon cannot be paired with this off-hand item", "双手武器不能搭配该副手装备", "雙手武器不能搭配該副手裝備"],
  two_handed_weapon_in_off_hand: ["A two-handed weapon cannot be equipped in the off-hand slot", "双手武器不能装备在副手槽位", "雙手武器不能裝備在副手欄位"],
  quiver_requires_bow: ["Equipping a Quiver requires a Bow in the main hand", "装备箭袋需要主手装备弓", "裝備箭袋需要主手裝備弓"],
  unique_sceptre_with_talisman: ["A Talisman cannot be paired with a unique Sceptre", "魔符不能搭配传奇权杖", "魔符不能搭配傳奇權杖"],
  cannot_dual_wield: ["Cannot Dual Wield while Feral is active", "野性生效时无法双持武器", "野性生效時無法雙持武器"],
  missing_sceptre_rarity: ["Sceptre rarity is unknown", "缺少权杖稀有度", "缺少權杖稀有度"],
  conflicting_sceptre_rarity: ["Conflicting Sceptre rarities", "权杖稀有度信息冲突", "權杖稀有度資訊衝突"],
  ambiguous_flask_base: ["Cannot identify a unique flask or charm", "无法确定对应药剂或咒符", "無法確定對應藥劑或護符"],
  no_control_hit: ["No hit builds up this effect", "当前没有能累积此效果的击中", "目前沒有能累積此效果的擊中"],
  no_active_offering: ["No active Offering", "当前没有生效的奉献", "目前沒有生效的奉獻"],
  no_active_minion: ["No active minion", "当前没有召唤物", "目前沒有召喚物"],
  no_active_shade: ["No active skill creates Shades", "当前没有技能生成幽影", "目前沒有技能生成幽影"],
  no_projectile: ["The selected skill has no projectile", "所选技能没有投射物", "所選技能沒有投射物"],
  no_matching_limit: ["No matching skill has an instance limit", "没有符合条件且有数量上限的技能", "沒有符合條件且有數量上限的技能"],
  no_damaging_action: ["The selected skill deals no damage", "所选技能不造成伤害", "所選技能不造成傷害"],
  missing_control_source: ["No hit can build up this effect", "没有能累积此效果的击中", "沒有能累積此效果的擊中"],
  missing_skill_target: ["No skill to modify", "缺少可应用的技能", "缺少可套用的技能"],
  missing_buff_source: ["No eligible buff source", "缺少可生效的增益来源", "缺少可生效的增益來源"],
  missing_mark_source: ["No matching Mark", "缺少对应的印记", "缺少對應的印記"],
  unexecuted_mod_key: ["Unmodeled mechanic", "机制未参与计算", "機制未參與計算"],
  inapplicable_support: ["No linked skill meets this support's requirements", "没有符合该辅助要求的关联技能", "沒有符合該輔助需求的連結技能"],
  conflicting_support_types: ["The linked supports have conflicting skill requirements", "关联辅助的技能要求互相冲突", "連結輔助的技能需求互相衝突"],
  duplicate_support_family: ["Multiple linked supports belong to the same mutually exclusive family", "多个关联辅助属于同一互斥家族", "多個連結輔助屬於同一互斥家族"],
  jewel_limit_exceeded: ["Socketed jewels exceed this unique or Historic limit", "镶嵌的珠宝超过该传奇或史实上限", "鑲嵌的珠寶超過該傳奇或威宏史觀上限"],
  enemy_above_level_limit: ["Target enemy level exceeds this skill's maximum level limit", "目标敌人等级超过该技能的最高等级限制", "目標敵人等級超過此技能的最高等級限制"],
  missing_debuff_source: ["Encounter debuff input is set without the matching skill or buff", "场景配置了减益参数，但当前未启用对应技能或增益", "場景配置了減益參數，但目前未啟用對應技能或增益"],
  duplicate_global_support: ["Multiple skills grant the same global support effect", "多个技能提供了相同的全局辅助效果", "多個技能提供了相同的全域輔助效果"],
  conflicting_duplicate_buff: ["Multiple versions of this buff have different levels or links", "同一增益的多个来源使用了不同等级或辅助", "同一增益的多個來源使用了不同等級或輔助"],
  unmodeled_buff_support: [
    "Cannot verify how this support applies to the buff or its granted skill",
    "无法确认该辅助如何作用于增益或其授予的技能",
    "無法確認該輔助如何作用於增益或其賦予的技能",
  ],
  unmodeled_buff_stat: ["Buff mechanic", "常驻增益机制", "常駐增益機制"],
  unmodeled_alternate_tree: ["Jewel changes to the passive tree are not simulated", "尚未模拟该珠宝对天赋树的改写", "尚未模擬此珠寶對天賦樹的改寫"],
  unmodeled_nightguard_mana_order: ["Nightguard excluded when mana also takes damage before life", "魔力先于生命承伤时，暂不计入夜卫防护", "魔力先於生命承受傷害時，暫不計入夜禦防護"],
  invalid_event_input: ["Invalid event amount or elapsed time", "事件数值或经过的时间无效", "事件數值或經過的時間無效"],
  invalid_cull_threshold: ["Guaranteed culling threshold reaches 100% of enemy life", "必杀斩杀阈值达到敌人 100% 生命，缺少血量输入时稳态 DPS 无界", "必殺斬殺門檻達到敵人 100% 生命，缺少血量輸入時穩態 DPS 無界"],
  unverified_cost_conversion: ["Both Life and Energy Shield replace Mana. The cost is unknown.", "生命与能量护盾同时替代魔力，消耗尚未确定", "生命與能量護盾同時替代魔力，消耗尚未確定"],
  unverified_armour_overlap: ["Multiple armour defence values apply. Preview uses the highest.", "多种护甲防御比例同时生效，暂按最高值预览", "多種護甲防禦比例同時生效，暫以最高值預覽"],
  unmodeled_curse_stat: ["Curse stat", "诅咒额外属性", "詛咒額外屬性"],
  unmatched_item_line: ["Unmatched text", "文本未匹配", "文字未匹配"],
  ambiguous_base_item: ["Cannot distinguish same-name bases from item defences", "无法根据装备防御值区分同名底材", "無法根據裝備防禦值區分同名基底"],
  ambiguous_item_line: ["Ambiguous text", "文本有歧义", "文字有歧義"],
  unresolved_item_lines: ["Unresolved item lines", "装备存在未解析词缀", "裝備存在未解析詞綴"],
  unknown_base_item: ["Unknown base item", "未知装备底材", "未知裝備基底"],
  unknown_skill: ["Unknown skill gem", "未知技能宝石", "未知技能寶石"],
};

export function useSourceLabels(active: boolean) {
  const { t, locale } = useI18n();
  const {
    build,
    catalog,
    evalReport: report,
    slotItemIds,
    slotItemTexts,
    jewelSocketItemIds,
    vaultItems,
    translateName,
    localizeSkill,
    localizePassive,
    formatStat,
    formatStatGroup,
  } = useBuild();
  const index = useMemo(
    () =>
      active && report
        ? inspectSources({ build, catalog, slotItemIds, slotItemTexts, jewelSocketItemIds }, report)
        : null,
    [active, report, build, catalog, slotItemIds, slotItemTexts, jewelSocketItemIds],
  );
  const vault = useMemo(() => new Map(vaultItems.map((item) => [item.id, item])), [vaultItems]);
  function label({ category, id, itemId }: Source) {
    const item = itemId ? vault.get(itemId) : undefined;
    const title = item ? ` · ${translateName(item.title)}` : "";
    if (category === "gear") return t(PAPER_SLOT_MAP.get(id as PaperSlotId)!.labelKey) + title;
    if (category === "jewels" && /^\d+$/.test(id))
      return t("tree.jewelSocketTitle", { id }) + title;
    if (category === "tree") return t("calcs.tree");
    if (category === "supports" || category === "buffs") return localizeSkill(id);
    if (id.startsWith("active_skill:")) return localizeSkill(id.split(":")[1]);
    return id;
  }
  function instanceLabel(id: string) {
    const node = /^passive:(\d+)/.exec(id);
    if (node) return localizePassive(Number(node[1]));
    const s = index?.byInstance.get(id);
    return s ? label(s) : id;
  }
  function reason(key: string) {
    if (key === "impossible_projectile_path") return <a className="underline" href="#/config?field=projectile">{t("shot.invalid")}</a>;
    const prefix = "missing_scenario_input:";
    if (key.startsWith(prefix)) {
      const field = key.slice(prefix.length);
      const label = scenarioFieldLabel(field);
      if (!label) return key;
      return (
        <a href={`#/config?field=${field}`} className="inline-block py-1 underline underline-offset-2 hover:text-primary">
          {t("calcs.requiredInput", { field: t(label) })}
        </a>
      );
    }
    return REASON_LABELS[key]?.[locale === "en" ? 0 : locale === "zh-CN" ? 1 : 2] ?? key;
  }
  function effectScope(effectId?: string): SkillDescriptionScope | undefined {
    if (!effectId) return undefined;
    const activeId = catalog?.skillById.get(effectId)?.active_id;
    if (!activeId) return undefined;
    return effectId === build.skill_level?.[0]
      ? { activeId, statSetIndex: build.skill_set_index ?? 0 }
      : { activeId };
  }
  function skillScope(instanceId: string): SkillDescriptionScope | undefined {
    const [kind, key] = instanceId.split(":");
    if (kind === "active_skill" || kind === "active_buff" || kind === "active_buff_q") {
      return effectScope(key);
    }
    return undefined;
  }
  function sourceScope({ category, id }: Source): SkillDescriptionScope | undefined {
    if (category === "buffs") return effectScope(id);
    if (id.startsWith("active_skill:")) return effectScope(id.split(":")[1]);
    return undefined;
  }
  return {
    index,
    report,
    label,
    instanceLabel,
    reason,
    formatStat,
    formatStatGroup,
    effectScope,
    skillScope,
    sourceScope,
  };
}
