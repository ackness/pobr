// IDs and input semantics are locale independent. Property order is the panel order.
type Labels = [english: string, simplified: string, traditional: string];
type Options = { keepZero?: boolean; max?: number; step?: number };
type Field = [...Labels, options?: Options];

const observed = { keepZero: true };
const count = { ...observed, step: 1 };

const player = {
  on_full_life: ["On Full Life", "满血时", "滿血時"],
  on_low_life: ["On Low Life", "低血时", "低血時"],
  on_low_mana: ["On Low Mana", "低蓝时", "低魔時"],
  onslaught: ["Onslaught", "猛攻", "猛攻"],
  during_flask: ["During Flask", "药剂生效中", "藥劑生效中"],
  during_mana_flask: ["During Mana Flask", "魔药生效中", "魔藥生效中"],
  while_leeching: ["While Leeching", "偷取时", "偷取時"],
  while_life_leeching: ["Leeching life", "正在偷取生命", "正在偷取生命"],
  while_mana_leeching: ["Leeching mana", "正在偷取魔力", "正在偷取魔力"],
  while_es_leeching: ["Leeching energy shield", "正在偷取能量护盾", "正在偷取能量護盾"],
  while_moving: ["While Moving", "移动中", "移動中"],
  sprinting: ["Sprinting", "冲刺中", "衝刺中"],
  shapeshifted: ["Currently shapeshifted", "处于变形状态", "處於變形狀態"],
  bonded: ["Enable Bonded modifiers", "启用纽带词缀", "啟用羈絆詞綴"],
  on_leyline: ["Standing on a Leyline", "站在地脉上", "站在地脈上"],
  changed_to_animal_recently: ["Changed to animal form recently", "近期变形为动物", "近期變形為動物"],
  majority_red_supports: [
    "Red supports most numerous (including ties)",
    "红色辅助数量最多（含并列）",
    "紅色輔助數量最多（含並列）",
  ],
  majority_green_supports: [
    "Green supports most numerous (including ties)",
    "绿色辅助数量最多（含并列）",
    "綠色輔助數量最多（含並列）",
  ],
  majority_blue_supports: [
    "Blue supports most numerous (including ties)",
    "蓝色辅助数量最多（含并列）",
    "藍色輔助數量最多（含並列）",
  ],
  dodge_rolling: ["Dodge rolling", "正在翻滚", "正在翻滾"],
  dodge_rolled_recently: ["Dodge rolled recently", "近期翻滚过", "近期翻滾過"],
  used_travel_skill_recently: ["Used a Travel skill recently", "近期用过旅行技能", "近期使用過快行技能"],
  channelling: ["Channelling", "正在引导", "正在引導"],
  while_surrounded: ["While Surrounded", "被包围时", "被包圍時"],
  weapon_set_one: ["Weapon Set 1", "武器组 1", "武器組 1"],
  weapon_set_two: ["Weapon Set 2", "武器组 2", "武器組 2"],
  while_frozen: ["While Frozen", "处于冻结中", "處於冰凍中"],
  while_shocked: ["While Shocked", "处于感电中", "處於感電中"],
  while_bleeding: ["You are bleeding", "你正在流血", "你正在流血"],
  while_poisoned: ["While poisoned", "处于中毒状态", "處於中毒狀態"],
  on_elemental_ground: ["On Elemental Ground", "处于元素地面", "處於元素地面"],
} satisfies Record<string, Labels>;

const combat = {
  ambushing: ["Ambushing with this skill", "使用此技能伏击", "使用此技能伏擊"],
  used_from_readied: ["Using this skill from Ready Stance", "从预备姿态使用此技能", "從準備姿態使用此技能"],
  used_from_readied_recently: ["Used a skill from Ready Stance recently", "近期从预备姿态使用过技能", "近期從準備姿態使用過技能"],
  empowered_attack: ["Empowered attack", "攻击已强化", "攻擊已賦能"],
  boosted: ["Boosted skill", "技能已获得加持", "技能已受強化"],
  effective_mode: ["Assume prior hits for guaranteed effects", "假设已击中，计入必定触发的效果", "假設已擊中，計入必定觸發的效果"],
  on_full_es: ["On Full Energy Shield", "满能量护盾", "滿能量護盾"],
  charm_active: ["Charm Active", "咒符生效中", "護符生效中"],
  guard_active: ["Guard Active", "防卫生效中", "守護生效中"],
  not_hit_recently: ["Not Hit Recently", "近期未被击中", "近期未被擊中"],
  been_hit_recently: ["Been Hit Recently", "近期被击中过", "近期被擊中過"],
  lost_ghost_shroud_recently: ["Lost a Ghost Shroud recently", "近期失去过鬼影缠身", "近期失去過幽魂屍布"],
  blocked_recently: ["Blocked Recently", "近期格挡过", "近期格擋過"],
  killed_recently: ["Killed Recently", "近期击杀过敌人", "近期擊殺過敵人"],
  critical_kill: ["Killing blow is a critical hit", "以暴击击杀敌人", "以暴擊擊殺敵人"],
  melee_hit_recently: ["Melee Hit Recently", "近期近战击中", "近期近戰擊中"],
  crit_recently: ["Crit Recently", "近期暴击过", "近期暴擊過"],
  triggered_skill_recently: ["Triggered a skill recently", "近期触发过技能", "近期觸發過技能"],
  banner_planted: ["Banner planted", "已放置旗帜", "已放置鬥旗"],
  arcane_surge: ["Arcane Surge", "秘术增强", "秘能波動"],
  used_warcry_recently: ["Used Warcry Recently", "近期使用战吼", "近期使用戰吼"],
  infernal_cry_empowered: ["This attack is empowered by Infernal Cry", "本次攻击受炽焰战吼强化", "本次攻擊受煉獄戰吼賦能"],
  whispers_empowered: ["This attack is empowered by Whispers of the Damned", "本次攻击受亡者低语强化", "本次攻擊受詛亡低語賦能"],
  has_rage: ["Has Rage", "拥有怒火", "擁有盛怒"],
  gained_rage_recently: ["Gained Rage recently", "近期获得过怒火", "近期獲得過盛怒"],
  have_momentum: ["Have Momentum", "拥有动量", "擁有動量"],
  has_ice_bite: ["Has Ice Bite", "拥有冰霜之咬", "擁有霜咬"],
  buff_lifetap: ["Lifetap Active", "活力分流生效", "活栓生效"],
  impaled_recently: ["Impaled Recently", "近期穿刺过", "近期穿刺過"],
  shield_wall_slammed: ["Shield Wall Slammed", "盾墙被猛击引爆", "盾牆被猛擊引爆"],
  lightning_infused: ["Use a Lightning Infusion", "本次施法使用闪电灌注", "本次施法使用閃電灌注"],
  consumed_infusion_recently: ["Consumed an infusion recently", "近期消耗过灌注", "近期消耗過灌注"],
  consumed_corpse_recently: ["Consumed a corpse recently", "近期消耗过尸体", "近期消耗過屍體"],
  has_ally_in_presence: ["Ally in your Presence", "友军在你的存在范围内", "友方在你的存在範圍內"],
  companion_in_presence: ["Companion in your Presence", "伙伴在你的存在范围内", "盟友在你的存在範圍內"],
  pack_commanded: ["Pack ordered to attack", "已指挥兽群攻击", "已指揮獸群攻擊"],
  all_minions_are_companions: ["All active minions are companions", "所有在场的召唤生物都是伙伴", "所有在場的召喚物都是夥伴"],
  hit_enemy_recently: ["Hit an enemy recently", "近期击中过敌人", "近期擊中過敵人"],
  stunned_recently: ["Stunned recently", "近期被晕眩", "近期被暈眩"],
  heavy_stunned_recently: ["Heavy Stunned recently", "近期受到重度晕眩", "近期受到沉重暈眩"],
  stunned_enemy_recently: ["Stunned an enemy recently", "近期晕眩过敌人", "近期暈眩過敵人"],
  stunned_with_two_handed_melee_recently: [
    "Stunned with a two-handed melee weapon recently",
    "近期用双手近战武器晕眩过敌人",
    "近期用雙手近戰武器暈眩過敵人",
  ],
  heavy_stunned_enemy_recently: [
    "Heavy stunned an enemy recently",
    "近期重度晕眩过敌人",
    "近期沉重暈眩過敵人",
  ],
  chilled_enemy_recently: ["Chilled an enemy recently", "近期冰缓过敌人", "近期冰緩過敵人"],
  ignited_enemy_recently: ["Ignited an enemy recently", "近期点燃过敌人", "近期點燃過敵人"],
  shocked_enemy_recently: ["Shocked an enemy recently", "近期感电过敌人", "近期感電過敵人"],
} satisfies Record<string, Labels>;

const enemy = {
  enemy_magic: ["Magic enemy", "魔法敌人", "魔法敵人"],
  enemy_rare: ["Rare enemy", "稀有敌人", "稀有敵人"],
  enemy_rare_or_unique: ["Enemy Rare / Unique", "稀有/传奇敌人", "稀有/傳奇敵人"],
  enemy_in_banner: ["Enemy in banner radius", "敌人在旗帜范围内", "敵人在鬥旗範圍內"],
  enemy_cursed: ["Enemy Cursed", "敌人被诅咒", "敵人被詛咒"],
  enemy_always_decayed: ["Enemy always has Decay", "敌人始终有腐蚀", "敵人持續受到衰敗"],
  enemy_outside_cursed_ground: ["Enemy outside Cursed Ground", "敌人在诅咒地面之外", "敵人在詛咒地面之外"],
  enemy_marked: ["Enemy Marked", "敌人被印记", "敵人被印記"],
  enemy_bleeding: ["Enemy Bleeding", "敌人流血", "敵人流血"],
  enemy_moving: ["Enemy moving", "敌人正在移动", "敵人正在移動"],
  bleed_aggravated: ["Bleed aggravated", "流血已变为恶性", "流血已加劇"],
  enemy_ignited: ["Enemy Ignited", "敌人被点燃", "敵人被點燃"],
  enemy_intimidated: ["Enemy Intimidated", "敌人被恐吓", "敵人被恐嚇"],
  enemy_blinded: ["Enemy Blinded", "敌人被致盲", "敵人被致盲"],
  enemy_hindered: ["Enemy Hindered", "敌人被缓速", "敵人被緩速"],
  enemy_armour_broken: ["Armour Break active", "敌人护甲已破损", "敵人已破甲"],
  enemy_armour_sundered: ["Enemy already has Sundered Armour", "敌人已受护甲撕裂影响", "敵人已受破碎護甲影響"],
  enemy_low_life: ["Enemy Low Life", "敌人低血", "敵人低血"],
  enemy_full_life: ["Enemy on full life", "敌人满血", "敵人滿血"],
  enemy_maimed: ["Enemy maimed", "敌人瘫痪", "敵人癱瘓"],
  enemy_frozen: ["Enemy Frozen", "敌人被冻结", "敵人被冰凍"],
  enemy_pinned: ["Enemy pinned", "敌人被定身", "敵人被釘身"],
  enemy_shocked: ["Enemy shocked", "敌人被感电", "敵人被感電"],
  enemy_electrocuted: ["Enemy electrocuted", "敌人被触电", "敵人被觸電"],
  enemy_electrocuted_by_you: ["You electrocuted the enemy", "敌人被你触电", "敵人被你觸電"],
  enemy_immobilised: ["Enemy immobilised", "敌人不可移动", "敵人遭禁錮"],
  enemy_dazed: ["Enemy dazed", "敌人陷入恍惚", "敵人陷入目眩"],
  enemy_debilitated: ["Enemy is Debilitated", "敌人处于疲惫状态", "敵人處於虛弱狀態"],
  enemy_crushed: ["Enemy is Crushed", "敌人受到碾压", "敵人受到壓碎"],
  enemy_isolated: ["Enemy Isolated", "孤立敌人", "孤立敵人"],
  enemy_stunned: ["Enemy stunned", "敌人被晕眩", "敵人被暈眩"],
  enemy_heavy_stunned: ["Enemy heavy stunned", "敌人被重度晕眩", "敵人被沉重暈眩"],
  enemy_unique: ["Unique enemy", "传奇敌人", "傳奇敵人"],
} satisfies Record<string, Labels>;

const variables = {
  power_charges: ["Power Charges", "暴击球", "暴擊球"],
  frenzy_charges: ["Frenzy Charges", "狂怒球", "狂怒球"],
  channelling_seconds: ["Time channelling this skill (s)", "本次技能已引导时间（秒）", "本次技能已引導時間（秒）", observed],
  stoicism_seconds: ["Time building Stoicism since reset (s)", "坚忍重置后已累积时间（秒）", "堅忍重置後已累積時間（秒）", observed],
  metres_moved_during_skill: [
    "Distance moved this use (m)",
    "本次技能已移动距离（米）",
    "本次技能已移動距離（公尺）",
    observed,
  ],
  melee_attacks_used_recently: [
    "Melee attacks in the last 4 s",
    "最近 4 秒内使用近战攻击次数",
    "最近 4 秒內使用近戰攻擊次數",
  ],
  prior_melee_attacks: [
    "Melee attacks 4–8 s ago",
    "4 至 8 秒前使用近战攻击次数",
    "4 至 8 秒前使用近戰攻擊次數",
  ],
  prior_slams: ["Previous self-used Slams", "此前亲自使用猛击的次数", "先前親自使用重擊的次數"],
  seconds_since_ancestral_boost: ["Since last Ancestral Boost (s, blank if ready)", "距上次先祖加持（秒，就绪留空）", "距上次先祖強化（秒，就緒留空）"],
  seconds_since_rare_heavy_stun: ["First attack after heavy stunning a rare or unique (s)", "重晕稀有或传奇敌人后至首次攻击（秒）", "重暈稀有或傳奇敵人後至首次攻擊（秒）"],
  seconds_since_parry_consumed: ["First Strike or Slam after consuming Parried (s)", "消耗被招架后至首次打击或猛击（秒）", "消耗受招架後至首次打擊或重擊（秒）"],
  missing_companion_life_pct: ["Missing pack life (%)", "兽群已损失生命（%）", "獸群已損失生命（%）"],
  persistent_minion_types_in_presence: ["Distinct persistent minion types in your Presence", "存在范围内的常驻召唤生物种类数", "存在範圍內的永久召喚物種類數", count],
  normal_kills_during_skill: [
    "Normal enemies killed this use",
    "本次技能击杀普通敌人数",
    "這次技能擊殺普通敵人數",
  ],
  magic_kills_during_skill: [
    "Magic enemies killed this use",
    "本次技能击杀魔法敌人数",
    "這次技能擊殺魔法敵人數",
  ],
  rare_or_unique_kills_during_skill: [
    "Rare or unique kills this use",
    "本次技能击杀稀有或传奇敌人数",
    "這次技能擊殺稀有或傳奇敵人數",
  ],
  seconds_since_shield_wall_placed: [
    "Shield wall age at shatter (s)",
    "盾墙破碎时已存在（秒）",
    "盾牆破碎時已存在（秒）",
  ],
  seconds_since_raised_shield_block: ["Seconds since blocking with Raise Shield", "架盾格挡后经过的秒数", "舉盾格擋後經過的秒數"],
  shield_wall_segment_damage: [
    "Damage taken by one wall segment",
    "单段盾墙已承受伤害",
    "單段盾牆已承受傷害",
  ],
  endurance_charges: ["Endurance Charges", "耐力球", "耐力球"],
  rage: ["Rage", "怒火层数", "盛怒層數", observed],
  demon_flame_stacks: ["Demonflame stacks", "恶魔之焰层数", "惡魔之焰層數", observed],
  withered_stacks: ["Withered Stacks", "死亡凋零层数", "凋零層數", { max: 10 }],
  enemy_shock_effect: ["Current shock on enemy (%)", "敌人当前感电效果（%）", "敵人當前感電效果（%）"],
  external_decay_per_second: ["Decay per second from other sources", "其他来源每秒施加的腐蚀", "其他來源每秒施加的衰敗"],
  consumed_decay: ["Decay consumed by the explosion", "爆炸消耗的腐蚀量", "爆炸消耗的衰敗量"],
  enemy_blood_loss: ["Blood Loss on the slain enemy", "被击杀敌人的失血量", "被擊殺敵人的失血量"],
  critical_weakness_stacks: ["Critical Weakness", "暴击弱点层数", "暴擊弱點層數"],
  poison_stacks_on_enemy: ["Poison Stacks", "敌人中毒层数", "敵人中毒層數"],
  poison_stacks_on_self: ["Poisons on you", "你身上的中毒层数", "你身上的中毒層數"],
  poisons_applied_recently: ["Poisons inflicted in the last 4 s", "过去 4 秒内施加中毒的次数", "過去 4 秒內施加中毒的次數"],
  curses_on_enemy: ["Curses on Enemy", "敌人诅咒数量", "敵人詛咒數量"],
  strength_motes: ["Strength Motes", "美德壁垒·力量层数", "高尚禦盾·力量層數"],
  dexterity_motes: ["Dexterity Motes", "美德壁垒·敏捷层数", "高尚禦盾·敏捷層數"],
  intelligence_motes: ["Intelligence Motes", "美德壁垒·智慧层数", "高尚禦盾·智慧層數"],
  wind_dancer_stacks: ["Wind Dancer Stages", "风舞者层数", "風舞者層數"],
  mountain_teachings: ["Mountain’s Teachings stacks", "山之教诲层数", "山嶺教誨層數"],
  seconds_since_mountain_teaching: ["Since last Teaching gained (s)", "距上次获得山之教诲（秒）", "距上次獲得山嶺教誨（秒）"],
  scavenged_plating_stacks: ["Scavenged Plating", "拾荒护甲层数", "拾荒護甲層數"],
  trinity_resonance: ["Trinity Resonance", "三相共鸣", "三相共鳴"],
  nearby_enemies: ["Enemies within 3 m", "3 米内的敌人数量", "3 公尺內的敵人數量", count],
  marked_target_enemies: ["Enemies of marked target within 6 m", "印记目标 6 米内的敌对单位数", "印記目標 6 公尺內的敵對單位數", count],
  nearby_rare_or_unique_enemies: ["Nearby Rare or Unique Enemies", "附近稀有或传奇敌人数量", "附近稀有或傳奇敵人數量"],
  nearby_secondary_enemies: [
    "Other enemies in splash radius",
    "溅射范围内的其他敌人数",
    "擴散範圍內的其他敵人數",
    count,
  ],
  socketed_runes: ["Socketed Runes", "已镶嵌符文数", "已鑲嵌符文數"],
  socketed_idols: ["Socketed Idols", "已镶嵌雕像数", "已鑲嵌魔偶數"],
  different_warcries_used_recently: [
    "Different warcries used recently",
    "近期使用的不同战吼数",
    "近期使用的不同戰吼數",
  ],
  cooldown_skills_used_last_eight_seconds: [
    "Distinct cooldown skills used in the last 8 s",
    "过去 8 秒使用的不同冷却技能数",
    "過去 8 秒使用的不同冷卻技能數",
  ],
  skills_on_cooldown: [
    "Different skills on cooldown now",
    "当前冷却中的不同技能数",
    "目前冷卻中的不同技能數",
  ],
  unique_spells_cast_recently: [
    "Distinct spells cast in the last 8 s",
    "过去 8 秒施放的不同法术数",
    "過去 8 秒施放的不同法術數",
  ],
  warcries_used_recently: ["Warcries used recently", "近期使用战吼次数", "近期使用戰吼次數"],
  attacks_used_recently: ["Attacks used recently", "近期使用攻击次数", "近期使用攻擊次數"],
  enemies_killed_recently: ["Enemies killed recently", "近期击杀敌人数", "近期擊殺敵人數"],
  enemy_armour_removed: ["Armour removed by Armour Break (0 for full)", "已粉碎的护甲量（0 表示完全破损）", "已破壞的護甲量（0 表示完全破甲）"],
  enemy_hits_taken_recently: ["Enemy hits taken recently", "近期受到敌人击中次数", "近期受到敵人擊中次數"],
  hits_dealt_recently: ["Hits dealt in the last 4 s", "过去 4 秒内的击中次数", "過去 4 秒內的擊中次數"],
  enemy_bleed_age: ["Age of existing bleed (s)", "敌人已有流血的经过时间（秒）", "敵人現有流血的經過時間（秒）"],
  blocks_last_ten_seconds: ["Blocks in the last 10 s", "过去 10 秒格挡次数", "過去 10 秒格擋次數"],
  damage_blocked: ["Damage prevented by the last block", "上次格挡阻止的伤害", "上次格擋阻止的傷害", observed],
  seconds_since_block: ["Seconds since last block", "距上次格挡的秒数", "距上次格擋的秒數"],
  seconds_since_enemy_entered_presence: [
    "Since enemy entered your presence (s)",
    "敌人进入存在范围后（秒）",
    "敵人進入你的存在範圍後（秒）",
  ],
  seconds_since_enemy_left_presence: ["Seconds since enemy left your Presence", "敌人离开存在范围后（秒）", "敵人離開存在範圍後（秒）"],
  seconds_since_power_charge_gained: ["Seconds since gaining a Power Charge", "获得暴击球后经过的秒数", "獲得暴擊球後經過的秒數"],
  seconds_since_max_rage_charge: ["Seconds since the last charge from maximum Rage", "距上次怒火达到上限获得能量球的秒数", "距上次盛怒達到上限獲得能量球的秒數"],
  seconds_since_enemy_hit_you: [
    "Since this enemy last hit you (s)",
    "该敌人上次击中你后（秒）",
    "該敵人上次擊中你後（秒）",
  ],
  seconds_since_kill: ["Seconds since a kill", "击杀后经过的秒数", "擊殺後經過的秒數"],
  seconds_since_boosted_kill: ["Since a killing blow with a Boosted skill (s)", "距上次用受加持技能击杀（秒）", "距上次用受強化技能擊殺（秒）"],
  seconds_since_long_sprint: ["Seconds since ending a sprint of at least 4 s", "冲刺至少 4 秒并结束后经过的秒数", "衝刺至少 4 秒並結束後經過的秒數"],
  seconds_since_mark_activation: ["Seconds since a Mark activated", "印记生效后经过的秒数", "印記生效後經過的秒數"],
  seconds_since_hit_on_target: ["Since your last hit on this target (s)", "你上次击中该目标后（秒）", "你上次擊中該目標後（秒）"],
  seconds_since_blinding_target: ["Since you blinded this target (s)", "你使该目标致盲后（秒）", "你使該目標致盲後（秒）"],
  seconds_since_shocking_target: ["Since you shocked this target (s)", "你使该目标感电后（秒）", "你使該目標感電後（秒）"],
  seconds_since_immobilising_target: ["Since you immobilised this target (s)", "你定身该目标后（秒）", "你定身該目標後（秒）"],
  seconds_since_stealth_broken: ["Since stealth broke (s)", "潜行被打破后（秒）", "潛行被打破後（秒）"],
  seconds_since_glory_skill: ["Since you used a Glory skill (s)", "你使用荣耀技能后（秒）", "你使用榮耀技能後（秒）"],
  seconds_since_es_recharge_start: [
    "Time since shield recharge began (s)",
    "距能量护盾开始充能（秒）",
    "距能量護盾開始充能（秒）",
  ],
  seconds_since_crit: ["Time since critical hit (s)", "距上次暴击（秒）", "距上次暴擊（秒）"],
  seconds_since_supported_cull: ["Time since this skill culled (s)", "距此技能上次扑杀（秒）", "距此技能上次撲殺（秒）"],
  seconds_since_melee_hit: ["Time since melee hit (s)", "距上次近战命中（秒）", "距上次近戰命中（秒）"],
  seconds_since_power_charge_consumed: [
    "Time since power charge use (s)",
    "距上次消耗暴击球（秒）",
    "距上次消耗暴擊球（秒）",
  ],
  seconds_since_corpse_consumed: ["Seconds since consuming a corpse", "消耗尸体后经过的秒数", "消耗屍體後經過的秒數"],
  seconds_since_frenzy_charge_consumed: [
    "Time since frenzy charge use (s)",
    "距上次消耗狂怒球（秒）",
    "距上次消耗狂怒球（秒）",
  ],
  seconds_since_life_flask_use: [
    "Since life flask use (s)",
    "距上次使用生命药剂（秒）",
    "距上次使用生命藥劑（秒）",
  ],
  seconds_since_life_flask_end: ["Seconds since Life Flask effect ended", "生命药剂效果结束后经过的秒数", "生命藥劑效果結束後經過的秒數"],
  ward_at_flask_expiry: ["Runic Ward just before flask effect ended", "药剂效果结束前的符文结界", "藥劑效果結束前的符文保護", observed],
  expended_charm_slot: ["Charm slot with insufficient charges (1–6)", "充能不足的咒符槽位（1–6）", "充能不足的護符欄位（1–6）", { max: 6 }],
  seconds_since_mana_flask_use: [
    "Since mana flask use (s)",
    "距上次使用魔力药剂（秒）",
    "距上次使用魔力藥劑（秒）",
  ],
  seconds_since_spending_max_mana: [
    "Seconds since spending 100% of max mana",
    "距累计消耗 100% 魔力上限（秒）",
    "距累計消耗 100% 最大魔力（秒）",
  ],
  seconds_since_archon_lost: [
    "Seconds since losing an Archon buff",
    "距失去执政官增益的秒数",
    "距失去統治者增益的秒數",
  ],
  seconds_since_ignited_ground_dropped: [
    "Age of ignited ground under the enemy (s)",
    "敌人脚下的点燃地面已存在（秒）",
    "敵人腳下的點燃地面已存在（秒）",
  ],
  seconds_since_supported_mana_threshold: [
    "Seconds since reaching the linked mana threshold",
    "距辅助技能达到魔力消耗门槛（秒）",
    "距輔助技能達到魔力消耗門檻（秒）",
  ],
  seconds_since_reaching_low_mana: [
    "Seconds since reaching Low Mana",
    "距进入低魔状态（秒）",
    "距進入低魔狀態（秒）",
  ],
  seconds_since_minion_death: [
    "Seconds since a minion died",
    "距召唤生物死亡（秒）",
    "距召喚物死亡（秒）",
  ],
  seconds_since_supported_ignite: [
    "Seconds since supported skill ignited the enemy",
    "距被辅助技能使敌人点燃的秒数",
    "距被輔助技能使敵人點燃的秒數",
  ],
  seconds_since_combustion_kill: ["Since killing a foe ignited by a Combustion skill (s)", "距上次击杀被燃烧辅助技能点燃的敌人（秒）", "距上次擊殺被燃燒輔助技能點燃的敵人（秒）"],
  seconds_since_supported_shock: [
    "Seconds since supported skill shocked the enemy",
    "距被辅助技能使敌人感电的秒数",
    "距被輔助技能使敵人感電的秒數",
  ],
  seconds_since_supported_electrocute: [
    "Seconds since supported skill electrocuted the enemy",
    "距被辅助技能使敌人触电的秒数",
    "距被輔助技能使敵人觸電的秒數",
  ],
  seconds_since_supported_freeze: [
    "Seconds since supported skill froze the enemy",
    "距被辅助技能使敌人冻结的秒数",
    "距被輔助技能使敵人冰凍的秒數",
  ],
  seconds_since_freezing_mark_activated: ["Time since Freezing Mark activated (s)", "距冰冻印记激活（秒）", "距冰凍印記啟動（秒）"],
  seconds_since_voltaic_mark_activated: ["Time since Voltaic Mark activated (s)", "距流电印记激活（秒）", "距電流印記啟動（秒）"],
  seconds_since_warcry_hit: [
    "Seconds since supported warcry hit",
    "距被辅助战吼击中的秒数",
    "距被輔助戰吼擊中的秒數",
  ],
  warcry_power: ["Enemy power in range before modifiers", "战吼范围内敌人的原始威力", "戰吼範圍內敵人的原始威力", observed],
  linked_targets: ["Targets linked by Whispers of the Damned", "亡者低语连接的目标数", "詛亡低語連結的目標數"],
  seconds_since_remnant_pickup: ["Since remnant pickup (s)", "距拾取残片（秒）", "距拾取痕跡（秒）"],
  seconds_since_fire_infusion: ["Since Fire Infusion pickup (s)", "距拾取火焰灌注（秒）", "距拾取火焰灌注（秒）"],
  seconds_since_cold_infusion: ["Since Cold Infusion pickup (s)", "距拾取冰霜灌注（秒）", "距拾取冰冷灌注（秒）"],
  seconds_since_lightning_infusion: ["Since Lightning Infusion pickup (s)", "距拾取闪电灌注（秒）", "距拾取閃電灌注（秒）"],
  purple_flames: ["Purple Flame stacks (0–10)", "紫焰层数（0–10）", "紫炎層數（0–10）", { max: 10 }],
  sacrificial_flames: ["Sacrificial Flames before use (0–3)", "使用前的奉献之焰层数（0–3）", "使用前的獻祭之火層數（0–3）", { max: 3 }],
  frost_bomb_pulses: ["Frost Bomb pulses after initial Exposure", "寒霜爆初始曝露后的脉冲数", "寒霜爆初始曝曬後的脈衝數", count],
  seconds_since_rod_attached: ["Seconds since Electrocuting Arrow attached", "电殛箭附着后经过的秒数", "電極箭矢附著後經過的秒數"],
  seconds_since_inside_mana_tempest: ["Seconds since leaving Mana Tempest (0 inside)", "离开魔力风暴后的秒数（场内填 0）", "離開魔力暴風後的秒數（範圍內填 0）"],
  seconds_since_pinnacle_of_power: ["Seconds since using Pinnacle of Power", "施放力量巅峰后经过的秒数", "施放力量巔峰後經過的秒數"],
  sigil_stages: ["Sigil of Power stages while inside", "威能法印内当前阶段数", "咒符之力範圍內的當前階段數"],
  restoration_stages: ["Rite of Restoration stages while inside", "恢复圣仪内当前阶段数", "新生之儀範圍內的當前階段數"],
  shot_number: ["Shot number (0 for cycle average)", "第几发（0 为周期平均）", "第幾發（0 為週期平均）"],
  skill_life_cost: ["Upfront skill life cost", "技能预付生命消耗", "技能預付生命消耗", observed],
  trigger_rate: ["Observed triggers of this spell per second", "此法术每秒实际触发次数", "此法術每秒實際觸發次數"],
  trigger_events_per_second: ["Energy events per second", "每秒获得能量的事件数", "每秒獲得能量的事件數"],
  trigger_energy_per_event: ["Base energy per event", "每次事件的基础能量", "每次事件的基礎能量"],
  khatal_stacks: [
    "Khatal's Rejuvenation stacks (last 10 s)",
    "卡哈塔的复苏层数（过去 10 秒）",
    "卡塔爾的恢復層數（過去 10 秒）",
    { max: 8 },
  ],
  wildshards: ["Wildshards at the roll", "判定时的狂野碎片层数", "判定時的野性碎片層數", observed],
  blinded_enemies_in_presence: [
    "Blinded enemies in your presence",
    "你周围致盲的敌人数",
    "你周圍致盲的敵人數",
  ],
  enemies_ignited_last_eight_seconds: [
    "Enemies ignited in the last 8 seconds",
    "过去 8 秒点燃的敌人数",
    "過去 8 秒點燃的敵人數",
  ],
  enemies_frozen_last_eight_seconds: [
    "Enemies frozen in the last 8 seconds",
    "过去 8 秒冻结的敌人数",
    "過去 8 秒冰凍的敵人數",
  ],
  missing_life_pct: ["Missing unreserved life (%)", "已损失的未保留生命（%）", "已損失的未保留生命（%）", observed],
  missing_ward_pct: ["Missing Runic Ward (%)", "已损失符文结界（%）", "已損失符文保護（%）"],
  reserved_nightguard: ["Reserved Nightguard", "已保留的夜卫", "已保留的夜禦", observed],
  seconds_since_nightguard_reservation: ["Seconds since a single Nightguard reservation", "单次夜卫保留后经过的秒数", "單次夜禦保留後經過的秒數"],
  seconds_since_low_life_recovery: [
    "Since last low-life recovery (s)",
    "距上次低血回复（秒）",
    "距上次低血回復（秒）",
  ],
  missing_mana_pct: ["Missing mana (%)", "已损失魔力 (%)", "已損失魔力 (%)", observed],
  missing_energy_shield_pct: ["Missing energy shield (%)", "已损失能量护盾（%）", "已損失能量護盾（%）"],
  barkskin_es_lost: ["Energy Shield lost to enemy hits within Barkskin duration", "树肤术持续时间内因敌人击中损失的能量护盾", "木質外膚持續時間內因敵人擊中而損失的能量護盾", observed],
  seconds_since_runic_influx: [
    "Since Runic Influx began (s)",
    "符文涌流已持续（秒）",
    "符文湧動已持續（秒）",
  ],
} satisfies Record<string, Field>;

// Keep the literal IDs for type-checked translation keys. Only the first three columns are text.
function keys<K extends string>(rows: Record<K, Field>) {
  return Object.keys(rows) as K[];
}

function labels<P extends string, K extends string>(prefix: P, rows: Record<K, Field>) {
  return Object.fromEntries(keys(rows).map((id) => [`${prefix}.${id}`, rows[id].slice(0, 3)])) as
    Record<`${P}.${K}`, Labels>;
}

const conditions = { ...player, ...combat, ...enemy };
export const scenarioMessages = { ...labels("cond", conditions), ...labels("var", variables) };
export const CONDITION_GROUPS = [
  ["scenario.condGroupPlayer", keys(player)],
  ["scenario.condGroupCombat", keys(combat)],
  ["scenario.condGroupEnemy", keys(enemy)],
] as const;
export const CONDITION_KEYS = keys(conditions);
export type ConditionKey = typeof CONDITION_KEYS[number];
export const SCENARIO_VARS = keys(variables);

const fields: Readonly<Partial<Record<string, Field>>> = variables;

export function variableOptions(key: string) {
  const options = fields[key]?.[3];
  const optional = key.startsWith("seconds_since_") || key.startsWith("trigger_") ||
    key.endsWith("_motes") || !!options?.keepZero;
  const percent = key.endsWith("_pct");
  return { optional, max: percent ? 100 : options?.max, step: options?.step ?? (optional || percent ? "any" : 1) };
}

export function variableIsSet(key: string, value: number | undefined) {
  return value != null && (value !== 0 || variableOptions(key).optional);
}
