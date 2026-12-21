# 机制约定：伤害、技能与 buff

命中与技能类型、伤害转换、敌人抗性与曝露、条件与 buff、使用速率与范围。索引与写法见[机制约定](README.md)，与 PoB2 的差异另见 [pob2-differences.md](../pob2-differences.md)。

## 命中、技能类型与无伤害效果

Leave No Trace（52001）有两项独立效果。非持续性火焰范围技能获得 Detonator 类型，适用 Detonator Area 等词缀。只有选中由 Detonator 引爆的伤害形态，才有 20% 更多伤害。按 1.0 技能说明，毒气箭等技能的气云爆炸和 Rapid Assault 的矛头爆炸满足这个条件。箭矢、毒云本身和定时爆炸均不算。若同一形态也可由其他方式引爆，现有输入不能区分来源，暂不计入。这里不推算引爆频率。

Wildsurge Incantation（49363，`keystone_wildsurge_incantation`）的标题和三个项目合为一条完整词条，只作用于 `Spell AND (Storm OR Plant)`：50% more Damage、50% less Cost、75% less Duration。沿用天赋换行合并与现有三条数值通道；单独的项目不解析成全局加成，同时具备 Storm 与 Plant 也只应用一次。它不假设植物过度生长、风暴覆盖率或额外命中。

技能的无值 stat `global_always_hit`（“Your Hits can't be Evaded”，掌套的隐式 stat 也是它）让命中不检查闪避（`CannotBeEvaded`），暴击也不再按命中率折算。Mace Strike 的 `skill_double_hits_when_dual_wielding` 在双持时两把武器各命中一次：DPS 按两次命中计，每次命中的伤害与暴击率不变。所选 stat set 带 `base_deal_no_damage` 时该效果不造成伤害（`DealNoDamage`），武器与附加伤害也不能把 buff、放置动作或技能容器变成命中：Conductive Runes 的放置、Rolling Slam、Spearfield、Tempest Bell 的主 stat set 与 Hollow Focus 的 Bells 为 0，伤害分别在同一技能另选的 Explosion、Slam、Hazard、Shockwave、Nova stat set。

Explosive Demise 引爆生命低于阈值的友方召唤生物（`command_minion_target_ally_below_x_life`），没有召唤生物时不造成伤害（以上见 `rules::skill_stats::skill_modifiers`）。Raise Shield 与 Parry 用盾牌的伤害攻击（`replace_off_hand_unarmed_attack_stats_with_shield_type`，盾牌每满 N 点护甲或闪避为一组，两者的 N 为 5），主手武器不提供伤害或攻击时间（`skill_env::weapon::weapon_contribution`）。

Raise Shield 的说明 “Release immediately after Blocking when an enemy is close to perform a Shield Bash” 要求先格挡，它的 250 毫秒最短引导与 35 毫秒释放是举盾的过程、不是盾击频率，所以不走引导周期，按自己 550 毫秒的攻击时间计，假设每次能盾击时都有一次可格挡的命中到达；Parry 没有引导阶段的 stat，按等级行的 750 毫秒（`base_parry_duration_ms` 是敌人身上减益的持续时间）。

这两条**没有游戏内实测**，不模拟敌人的攻击或格挡频率。

`chance_for_extra_damage_roll_with_lightning_damage_%` 映射到 `LightningLuckyHitsChance`，不是附加闪电伤害。按导入值使用已有的逐类型幸运命中计算；通用幸运与闪电幸运只在闪电伤害上合并，不改异常自己的伤害取值规则。

[Parry 的天赋文本](https://poe2db.tw/us/Parry)中，命中范围与晕眩累积只属于 Parry 技能本身。当前规则按技能名匹配：`Parry Hit Area of Effect` 给 `AreaOfEffect`，`Parry has ... Stun Buildup` 给 `EnemyHeavyStunBuildup`，不会作用到其他技能。对应游戏 stat 为 `parry_hit_area_of_effect_+%`、`parry_stun_buildup_+%`，两条规则均为 `exporter: "absent"`。它们与“正在招架时”的防御、“成功招架后的下一次攻击”不同：后两类仍缺招架事件模型，台账保留 `unmodelled`。规则与回归见 `special_mods.json` 和 [passive_tree_coverage.rs](../../crates/pobr-build/tests/skills/passive_tree_coverage.rs)。

## 武器基底的固有伤害

通过 `BaseItemTypes` 的隐式词缀 ID 读取 `Mods` 中的 `local_weapon_implicit_hidden_*`。分配基础伤害时，各伤害类型都按原始上下限计算，各自向下取整。物理部分再加入本地物理点伤，应用本地物理增幅和品质。额外固定点伤按类型计入对应手。复制武器伤害的召唤物也使用这些范围。

例如 Infernal Crossbow 的原始范围为 29–164，`CrossbowImplicitFireDamageAndIgniteDuration1` 指定其中 35% 为火焰伤害，得到物理 18–106、火焰 10–57。Fanatic Bow 的 `BowImplicitBaseChaosDamage3` 直接附加 28–64 混沌伤害，保留原物理范围。仅凭同名基底无法区分的符文锻造变种不推断伤害类型。

## 1.0 技能使用频率与冻结消耗

国际服 1.0.0 的 `GrantedEffectsPerLevel` 在 `ReservationMultiplier` 后增加了一个毫秒字段。
仅在核对游戏版本、列位置、类型和记录宽度后，打包器才将该列映射到
`additional_weapon_base_attack_time_ms`。以 Sunder 为例，主波增加 700 毫秒，冲击波明确忽略该项。
同名显式数值优先，已排除的继承值不进入子效果。不同等级的新增攻时若不一致，构建会报告错误。

尖刺战吼（Earthshatter）品质按命中时已经存在的土柱数计算。配置中填入非负整数，
以技能当前等级的土柱上限截断。默认按零根计算，不从使用频率推测。该增伤只用于击中，异常状态仍使用原始来源伤害。

抑制灌注辅助（Inhibition）分别判断当前持有的元素灌注和技能能否消耗它。单元素辅助在持有指定灌注时，给另外两种元素的伤害各乘一次倍率。通用辅助按任意一种灌注生效一次。只有兼容的同组辅助能阻止消耗。若所选分段必须消耗受禁止的灌注，则改用基础分段并显示原因。电弧的额外伤害和连锁、烈焰之墙的附加闪电伤害也遵守对应消耗条件。

Quench 在能实际消耗狂怒球的触发技能上计算单次额外冰冷伤害。不会据此给独立选择的埋藏刀刃补上来源事件，也不推算冰缓地面的覆盖率。

战吼、放置旗帜和身边敌人死亡的回复按一次符合条件的事件显示，以最大资源乘词缀比例并向下取整，保留禁止回复条件。消耗荣耀获得勇气只计完整的十点，旗帜到期返还按辅助修正后的荣耀需求计算。荣耀生成与返还显示理论小数值，游戏内的取整顺序尚未实测。保留分段没有放置消耗，也不产生放置回复或到期返还。

威吓、加剧流血、保留球和额外随机球的几率按各自技能条件显示。破隐时前三个陷阱的超越重置几率分别加到基础值上，各顺位互不叠加，允许超过 100%。危害施加的冻结和触电额外消耗次数独立显示。以上结果不推断敌人已经受到减益、事件实际频率或常驻收益。

法术的额外重复施法几率（`ExtraSpellRepeatChance`）与可连锁法术回响几率（`CascadableSpellEchoChance`）在 `calc::scaled_damage` 中按 `1 + (repeat + echo) / 100` 加算并入 `DpsEndFactors.spell_repeat_echo`（`SpellRepeatEchoDpsFactor`），直接乘算 `dps_multiplier` 与 `hit_rate_multiplier`；门控排除触发、瞬发、引导技能及 `CannotRepeat`（未计重复附带的 5% 施法时间惩罚，未做游戏内实测）。

弓的基底词缀 `bow_rain_skills_number_of_arrows_+%` 改变带 `Rain` 类型的弓攻击发射数。箭雨沿用原有落点计算。游戏数据给出了增幅和整数基础数量，必定发射的部分乘算后暂按向下取整处理，小数情形尚未在游戏内实测。

Sharpened Storm 显示所选匕首攻击的投射物数量翻倍几率。带 `CreatesFissure` 类型的攻击分别显示额外生成裂隙和裂隙额外分叉的超越几率。Weapon Mastery 给分叉增加 100 个百分点。没有落点信息时不增加命中次数。

沙盘范围词缀只读取有 `is_sand_disk_stat_set` 标记的分段，`sand_disk_final_area_of_effect_+%_final` 单独乘算。强化攻击获得额外冰霜伤害和冻结累积时沿用已有的强化状态。Riptide 的冻结累积加成要求当前目标有招架减益（`parryActive`），仅近期招架过不算。

陷阱触发的伤害技能（`TriggeredByTrap`）没有独立冷却时，沿用同一宝石当前等级的投掷动作（`ThrowsTrap`）的基础冷却和基础储存次数（`granted_effect_levels`）。投掷冷却恢复词缀和辅助宝石的冷却恢复倍率各生效一次。投掷动作可储存多次时，双方的冷却都不向上取整到服务器帧，额外次数仍只归投掷动作。其他附带技能（如 Freezing Trap 的冰片）不继承投掷冷却。

Expert Planning 给带 `Cooldown` 且不带 `Instant` 类型的技能增加一次冷却储存次数。Engineering Enigma 只给带 `ThrowsTrap` 类型的投掷动作增加次数，陷阱触发的技能本身不继承。法术的固定总施法时间加值在施法速度结算后加入。

1.0 数据包下，交替双持的一轮包括主手和副手各一次攻击，耗时为两手攻击时间之和。同时用两把武器击中的技能先分别计算两手攻速，再取算术平均。`additional_weapon_base_attack_time_ms`（Added Attack Time，包括自带基础攻击时间的技能）先加到基础间隔，再应用全局及对应手别的速度修正，而本地武器攻速只作用于武器本身的时间部分；部分位移攻击若配有最小攻击时间 `MinimumAttackTime` 下限，则在应用 Action Speed 之后封顶使用频率，较慢的攻击与更长的冷却仍按实际值限制。`total_attack_time_+_ms` 最后加到一次动作的耗时。例如两手基础间隔为 1 秒和 0.5 秒，副手攻速提高 50%，各加 0.25 秒基础时间时，两手攻速为每秒 0.8 和 2 次。同时攻击的平均攻速为每秒 1.4 次，再加 0.5 秒最终时间，得到每秒 14/17 次动作。

图腾的放置和图腾使用的技能各自计算每次消耗及使用频率。同一行多个图腾共用该技能的冷却；若多行使用同一冷却技能，Full DPS 会提示总量可能重复计入。内置技能缺少独立消耗数据时，计算明细会说明缺失的来源。

[迫击大炮](https://poe2db.tw/us/Version_1.0.0)的放置冷却取同组唯一受其辅助的已启用榴弹：先在榴弹自身的技能、辅助和装备条件下结算冷却，再直接用于炮台放置，不再次计算冷却恢复或服务器帧取整。放置不继承榴弹储存的使用次数。放置费用读炮台等级行，受支持榴弹的费用读自身等级行与辅助倍率，不在最终结果上额外减半。

旗帜放置效果的时长明细同时显示所需荣耀（包括适用的辅助倍率）。半径、基础时长和基础荣耀按该等级的数据行读取，不从公告端点插值。旗帜的保留效果不需要这笔荣耀；所需荣耀也不代表每秒能获得多少荣耀或旗帜的覆盖率。

Glacial Cascade 只有最终爆发能消耗已配置在敌人身上的冻结。按 1.0 兼容值，消耗冻结使这次爆发造成 250% 更多伤害，各稀有度相同。数据包提供统一的消耗加成时使用包内数值。冻结条件描述本次命中，持续作战中的覆盖率仍需另行确定。规则出处与版本选择见[1.0 敌方减益与旧版兼容](ailments.md#10-敌方减益与旧版兼容)。

必然暴击（`InevitableCriticalHits`，包括仅限攻击的 `Inevitable Attack Critical Hits`）在 1.0 将每次未暴击重掷的暴击伤害加成惩罚由总降 30% 提高到总降 50%（重掷 2 次及以上为 0），双分暴击仍沿用既有倍率缩放；旧版规则保留原有四项几何级数。

弩弹药技能的每秒消耗（`calc::perform::resource_cost_use_rate`）在 1.0 改为按每次使用结算（使用 `reload.effective_rate` 并正常除以 `repeats`，不再在 `ChanceToNotConsumeAmmo >= 100` 时把每秒费用清零）；旧版规则仍按每轮装填一次计算费用。

## 伤害转换、获得与限制

The Taming 的三行地面概率词缀按火焰、闪电、冰霜分别计算。Twister 读取 `twister_gain_%_elemental_damage_of_corresponding_type`，以对应地面的概率乘以技能的额外伤害比例。已从地面或装备获得对应元素时使用完整比例，不叠加概率收益。这里估算的是减伤前的平均额外伤害，未模拟逐次投掷，单次命中阈值与异常状态的期望值可能不同。

Withering Disintegration 的 `You deal no Damage over Time` 使角色的技能持续伤害和伤害型异常状态伤害为零。击中仍结算，也仍可施加异常状态。`chance_to_poison_on_hit_with_attacks_%` 达到 100 时显示为攻击击中必定中毒，仍需有能造成中毒的伤害，且受无法中毒限制。

“Gain #% of Physical Damage as Chaos Damage”（`PhysicalDamageAsChaos`，不带 extra）与 “as extra Chaos Damage” 一样是额外获得的伤害，进入同一张 gain 表（`calc/damage.rs::gain_names`），来源伤害不减少。Embitter（`all_damage_gained_as_cold_instead`，“causing all sources of Damage Gained to instead be treated as Damage Gained as extra Cold”）把这张表里每一行获得的额外伤害都记为冰（`skill_stats::GAINS_ONLY_COLD`）。

Blackflame Covenant（42680，`keystone_fire_spells_become_chaos_spells`）只作用于同时有 Spell 和 Fire 类型的所选技能：将火转混沌、让混沌命中参与点燃来源、让该点燃实际造成混沌伤害。最后一步只改敌人抗性和承伤查询，不重算来源、幅度、时长或几率，也不二次叠加伤害增加。穿透仍不作用于 DoT，归因图保留此天赋。依据为[游戏文本](https://poe2db.tw/us/Blackflame_Covenant)及活动天赋，不需要新事件或触发历史。

剩余连锁加成只描述所选命中：可连锁次数减已用次数，再限制到零与容量之间，不用假想目标数乘 DPS。Twisted Empyrean 按最终最大魔力给该手别附加冰伤；沿用 `PercentStat` 约定，各端点先向上取整再乘伤害效用。当前 `with Mace Skills` 的火转冰用通用转换矩阵，超过 100% 时归一化。导出器只识别旧的 `of ... skills`，此规则为 `exporter: "absent"`。

Brutality 的禁止元素／混沌 stat 经玩家和召唤生物共用映射进入 `DealNo*`。转换后移除被禁止的伤害，保留物理 MORE 和辅助范围。异常按最终造成的类型检查：禁止混沌时，物理命中也不能产生毒；普通点燃检查火，Covenant 点燃检查混沌。被禁止的异常不保留伤害或层数，但保留限制来源的归因。

“几率忽略物理减伤”仍报告未支持，没有概率减伤模型。Second Wind 的额外使用次数也未支持；已有调查语料选择的是 Convalescence 不兼容的保留效果，不能为了生效而自动改选主动效果。

## 敌人抗性、曝露与承伤

强效曝露只放大它所辅助的技能施加的曝露。每份来源先分别应用全局和本技能的倍率，再对同一元素取最高值。明确勾选敌人已有某元素的曝露时，另一武器组中已启用的技能也可能是先前施加它的来源。冰霜炸弹的脉冲按基础曝露计算，不推断此前的脉冲次数。仅携带另一组技能不会自动施放它，也不会自动建立油地面。

1.0 的 Rakiata's Flow 仅在技能受强化时反转元素命中的敌人抗性。
弹幕增益只有在当前攻击确实获得重复次数时才提供强化。配置中手动勾选的强化仅作用于选中的技能效果。
两种来源同时有效时只反转一次。

显式 `enemyFireResist`／`enemyColdResist`／`enemyLightningResist`／`enemyChaosResist` 替换对应敌人等级预设的基础抗性，包括明确填写的零；未填写的类型仍用预设。它们不是最终抗性覆盖，诅咒、曝露和其他增减仍正常生效。Rakiata 的反转只用于元素命中，持续伤害读取未反转的抗性。

Dimensional Weakspot（2344，`treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance`）让 15% 的元素命中反转抗性。普通命中与反转命中各自处理穿透和忽略抗性，再按概率汇总；穿透不能低于其下限，因此不能先平均抗性再穿透。敌人抗性 50%、穿透 8%、反转概率 15% 时，伤害倍率为 `0.85 × 0.58 + 0.15 × 1.5 = 0.718`。

`cannot_penetrate_or_ignore_elemental_resistances` 同时阻止元素穿透与忽略抗性，仍允许反转，混沌穿透不受影响。上述例子在禁止元素穿透时为 `0.85 × 0.5 + 0.15 × 1.5 = 0.65`。

Doryani's Prototype（`enemies_in_presence_lightning_resist_equal_to_yours`、`UniqueNearbyEnemyLightningResistanceEqual1`）用玩家经过 buff、充能和资源派生后的最终电抗，覆盖附近敌人的电抗及诅咒／曝露减抗。召唤生物、DoT、Sacred Flame 都读取同一敌人值。`EnemyInPresence = false` 关闭它；显式敌人覆盖与敌人最大抗性仍优先。玩家 +80%、敌人封顶 +75% 的正抗性交互是保守实现假设，未实测。冻结 `chronomancer-10` 的玩家电抗为 −184%，不涉及此上限。

The Coming Calamity 的敌人抗性覆盖保留 `EnemyInPresence` 条件，嵌套词条也不能变成 `EnemyEnemyInPresence`。Legacy of Northpaw 的 7% 武器基础暴击率先替换本地修正后的基础，再加额外暴击率与全局增加；每把实际武器分别处理。空手、盾牌、法术及自带技能基础暴击率的攻击保留各自基值。

元素曝露在角色的防御算出之后归并（`calc::setup_env::reduce_enemy_exposure`，由 `perform` 调用）：Refraction III 的 “Banner applies {0}% Elemental Exposure per 1000 Armour”（`support_tempered_valour_banner_applies_%_elemental_exposure_per_1000_armour`，旗帜插下时）按角色护甲的每满 1000 点计，与其他曝露一起取最强的一份，再按敌人身上的曝露效果缩放。

配置的 “Is the enemy Exposed to Fire?” 表示角色已施加对应元素的曝露。它需要同元素的来源（条件 `CanApply<元素>Exposure`，`setup_env::with_exposure_sources`），可以是技能及其适用的辅助宝石、角色的击中曝露词条、旗帜或其它已生效的曝露。1.0 起未单独指定幅度的曝露基础值为 30%，早期版本为 20%。同一元素取最强的曝露，因此配置信号与技能曝露不会叠加。[1.0 官方补丁说明](https://pathofexile2.com/community/post/683)

技能直接施加的曝露读取技能自身的数值。油地面使用 `skill_base_oil_exposure_-_to_total_elemental_resistance`，基础值与适用的品质加成合为同一条减益。当前计算对可用的油地面技能假设目标处于油内，要求激活的武器组能使用该技能。目标至少有一项生效的曝露时，Exposed to the Inferno 这类要求敌人已有曝露的词条才会生效。

Crushed 使目标的物理伤害减免降低 15，可以降到负数，目标随之承受更多物理伤害。减益的 stat 是 `base_additional_physical_damage_reduction_%`，由敌人的 `Condition:Crushed` 或配置设置 `EnemyCrushed`。[PoE2DB Crushed](https://poe2db.tw/us/Crushed)

Styrn's Ferocity 的 “Supported Skills Crush targets they Hit for 8 seconds”（`support_knights_ferocity_crush_on_hit_ms`）不论辅助哪个会命中的技能，都让敌人处于 Crushed（`skill_env::skill_crushing_on_hit`）：Raise Shield 打出的命中让 Shield Wall 打的敌人被 Crush，假设 8 秒内用过它。

Culling Strike（Reap 的 `kill_enemy_on_hit_if_under_10%_life`，游戏文本即 “Culling Strike”）在敌人生命降到按稀有度取的阈值时击杀（游戏常量 `culling_strike_<稀有度>_threshold`：普通 35%、魔法 20%、稀有 10%、独特 5%），“increased Culling Strike Threshold” 提高阈值。需要打掉的只是阈值以上的生命，所以 CombinedDPS 乘 100 ÷ (100 − 阈值)（`calc::skill_dot::cull_multiplier_with_crit`），`TotalDPS` 不变，侧栏的 `CullingDPS` 是这一倍率额外贡献的 DPS。Detonate Living 的 `spells_have_culling_strike`（“Your Spells have Culling Strike”）只给法术。

敌人的 `<Element>Resistance` 与 `<Element>Resist` 在减免及明细中是同义名字。因此 Xoph 的 Presence 减抗可与曝露合计；若有获胜的显式抗性覆盖，仍跳过这些基础修正。命中、DoT、召唤生物和 Sacred Flame 共用结果。

## 条件、buff 与光环

备战姿态使用、近期从该姿态使用过技能、在场葬刃数分别读取独立输入。
第一次只判断选中的技能是否具有 `ReadiedSkill` 且由角色直接使用。
近期伤害可以影响其他技能，葬刃的通用伤害和闪电伤害分别在至少五把时生效。
重刃按近期击杀数给剑类攻击每个敌人 3% 范围，最多 30%，不根据击杀速率或单个击杀开关推算数量。

进入裂隙连接兼容的无私残骸时，紫焰收益转给友军，玩家不再获得这份额外混沌伤害。
存在其他未转移的同名来源时，玩家仍能获得一次收益。

Blighted Blade 只在所选匕首攻击满足伏击条件时提供施加凋零的能力。Instilled Venom 要求技能可以击中，且目标身上有至少一层坏死中毒（`multiplierNecroticPoisonsOnEnemy`）。普通中毒不能代替坏死中毒。两项天赋都读取另行设置的凋零层数，不根据命中几率和持续时间估算层数。

Mark Effect（`mark_effect_+%`）缩放敌人身上的标记，也缩放 Freezing/Voltaic Mark 给玩家的额外伤害 buff。后者仍假设 buff 当前激活，不估计触发率或覆盖率。自身 buff 用 `CurseBuff`，同名不叠加，按已有整数截断：30% 在 12% increased 下为 33%，21% 下为 36%。队伍导出保留施法者的 Mark Effect。钉定导出器将此文本读为无消费者的 `LocalEffect`，所以规则为 `absent`；依据为游戏 stat 和技能效果，未做游戏内测量。

`curses_never_expire` 使施法者施加的计时诅咒永久持续。有效模式下，`multiplierCurseDurationExpiredOnEnemy` 表示计时诅咒已过的百分比。达到 100% 时，诅咒到期并从敌人身上移除。已过 50% 至不足 100% 时，`while_curse_is_50%_expired_curse_effect_+%` 提高诅咒效果。队伍导出按施法方的输入保存当前有效的诅咒及效果倍率，收方只应用自己的目标减益修正。静态计算不估计诅咒经过的时间。

条件伤害按已有状态计算。`conditionEnemyFrozen` / `conditionEnemyPinned` 由 `config_resolve::bridge_enemy_conditions` 传入；拥有冻结／钉住来源不自动设置敌人状态。启用 Herald 会在 `calc_orchestrator::inject` 设置 `AffectedByHeraldofAsh` / `AffectedByHeraldofThunder`，Coming Calamity 的 40% 元素加成必须匹配 Herald。所选触发效果由 `prepare::stage_resolve_main_skill` 标为 `Triggered`。Asphyxia's Wrath 等附加攻击伤害只给攻击。

Daze 时长、攻击 Maim 几率见[命中效果视图](ailments.md#破甲与命中效果视图)，临近钉住门槛与时长见[Pin](ailments.md#晕眩钉住与-poise)。依据为 `base/stats.json` 中 `damage_+%_vs_frozen_enemies`、`bleeding_magnitude_+%_against_pinned_enemies`、`triggered_spell_spell_damage_+%`、`hit_damage_stun_multiplier_+%`、`daze_duration_+%`、`maim_on_hit_%`、`pin_almost_pinned_enemies`，及天赋 Coming Calamity、Seeing Stars、Maiming Strike、Constricting Command。Daze 时长和攻击 Maim 规则为 `absent`。

`FireDamage`、`LightningDamage`、`AilmentMagnitude` 需所选技能有对应来源伤害才被读取；Mana Remnants 等无伤害效果会在台账说明不满足的条件，不应补成无条件收益。

内置 buff（Arcane Surge、Onslaught 等，`rules/common/buff_definitions.json`，由 `data:prepare` 安装至 `data/overlay-common/`）都是战斗中的 buff：配置项 “Do you have Arcane Surge?” 写入的条件带 “Combat” 限定，计算在战斗口径下时成立（`rules::buff_expander::expand_misc_buffs`）。词条写明拥有该 buff 时同样触发：“You have Unholy Might” 写入同名条件 `Condition:UnholyMight`；只对某类伤害成立的条件不算，“30% chance to gain Onslaught for 4 seconds on Hit” 带命中标志，是否拥有由配置决定。buff 自己写入的 Multiplier（Unholy Might 的量级 100，“Gain 30% of Damage as extra Chaos Damage” 按它计）在展开后并入 multiplier 表。

武器上的 “+N to Accuracy Rating” 是游戏的本地 stat `local_accuracy_rating`，只计入用这把武器的攻击（`ingest::item::apply_weapon_hand_conditions`）：Shield Wall 用盾攻击，主手武器的命中值不计入。写明 “this Weapon” 的词条（“Attacks with this Weapon Penetrate 15% Elemental Resistances”）解析时带待定的手别条件 `{Hand}Attack`，由武器所在的栏位定为主手或副手（同一函数）。“Damage with Maces” 这类武器类型伤害和主手武器的类型标志只作用于用武器攻击的技能：技能类型有 `Attack` 而没有 `NonWeaponAttack`（`conditions::attacks_with_weapon`）。

Shield Wall 与 Raise Shield 用盾自己的伤害攻击，法术不用武器，都不计入；“while wielding a Mace” 这类持有条件不受影响。Fire Spell on Hit 这类 meta 宝石触发的技能带 `no_cost`，技能本身没有消耗，meta 宝石仍保留精魂。

`buff_time_passed_+%_only_buff_category` 改变 buff 的时间流逝。10% slower 让所选 Buff 技能时长与名义 `ArchonDuration` 在持续时间修正后再除以 0.9；不影响非 Buff 技能、敌人减益或 Archon 恢复期。沿用效果过期减慢的上限，不推算覆盖率。PoB2 将其当增加持续时间，所以标为 `differs`。

Into the Breach 的紫色火焰（“7% of damage as extra Chaos … stacks up to 10 times”，[Into the Breach](https://poe2wiki.net/wiki/Into_the_Breach)）按 `breach_flame_chaos_addition_%` 乘配置的火焰数（`PurpleFlamesCount`，最多 10），每份的数值再乘残骸效果：技能自身与辅助宝石的 `remnant_effect_+%` 加上角色的 “increased effect of Remnants”（生成残骸的技能，`GeneratesRemnants`）。

“Effect and Duration of Flames of Chayula on You is Doubled” 与只取红 / 蓝火焰的词条还没有建模。Decompose 的毒云 “Poisons enemies as though dealing Chaos damage equal to {0}% of Corpse's maximum Life” 必定中毒。它不命中，所以不能暴击，也没有暴击伤害加成（`skill_stats::corpse_damage_without_hit`，所选 stat set 没有自己的基础伤害时带 `NeverCrit`）。

毒云的爆炸带基础火焰伤害，是命中，按技能的暴击率。PoB2 的毒云暴击率为 0 但保留暴击伤害加成，所以 `CritMultiplier` 与参考值不同。

同名普通 buff 先比较所有启用副本的同类词条，再去重，不能直接保留第一份。冻结 Gemling08 的 Cast on Critical 分别有 22% 和 50% 增加暴击率，应只保留 50% 及其来源；关闭的组或宝石不参与。持续 buff 沿用既有另一武器组行为，冻结语料没有显式 false 的 `enableGlobal1/2`，不能用它证明旧状态完全正确。

同名 buff 中相同的 `ExtraAura` 列表，在效果缩放后逐个数值子项取强者，而不是叠加重复 Offering。子项先继承原包装的来源，胜出的子项仍留在该来源下，被替换子项和空包装移除。召唤生物明细与外层词条台账都应保留获胜来源；其他 LIST 类型仍追加。

Mana Remnants 的常驻再生 buff 与拾取残骸是两件事，`RemnantEffect` 不放大常驻再生；普通 `BuffEffect` 和辅助资格仍适用。Clarity II 能否借另一召唤生物效果满足 `Persistent AND Buff` 尚未验证，不因 PoB2 结果而放行。Melting Maelstrom 只报告有限的单次药剂回复，不假设永久覆盖。Time of Need / Ghost Dance 的重复间隔也不等于激活冷却。

War Banner 的 `base_skill_buff_banner_attack_speed_+%_to_apply` 经插旗光环提供攻击速度，要求 `BannerPlanted` 快照，玩家和友军攻击沿用正常光环缩放。不推算 Glory、插旗频率或覆盖率。钉定导出器漏掉速度 stat，所以参考口径只关闭速度，保留原有伤害与命中加成。

## 使用速率、弹药与范围

弩的射击效果读取同组弹药的 `base_number_of_crossbow_bolts` 和 `active_skill_reload_speed_+%_final`，装填速度的品质与等级值先相加（`skill_env::mods::crossbow_reload_modifiers`）。Requiem 的 `crossbow_skill_has_no_ammo` 使激活期间不消耗弹药，也不计装填时间。Magma Spray 的 `off_hand_weapon_*_fire_damage` 与 `off_hand_*_added_fire_damage_per_15_shield_armour/evasion` 使用盾牌自身防御的每满 15 点，技能伤害倍率只乘一次（`skill_env::weapon::shield_elemental_damage_modifiers`）。

Chayula's Will 的 `archon_of_chayula_tornado_attack_interval_ms = 200` 表示单个旋风每秒攻击 5 次。The Stars Answer / Walking Calamity 的陨石读取主效果 `walking_calamity_spawn_meteor_every_ms = 300 / 150`，不受攻击／施法速度影响（`rules::skill_stats::skill_modifiers`、`calc_orchestrator::skill::mods::skill_timing_modifiers`）。

假设全部落点命中，不混合每第 15 发强化形态，不计多目标频率加成或旋风叠加数量。**没有游戏内实测**。

Snap 的 `snap_damage_+%_final_if_created_from_unique`（“{0}% more damage with Hits for blasts originating from a Unique enemy”）只加命中伤害，把所计算的独特敌人当作爆炸源头。Flameblast（`crates/pobr-calc/src/calc/flameblast.rs`）每层按 `charged_blast_spell_damage_+%_final_per_stack` = 75 加更多伤害，层数取 multiplier `FlameblastStage`（默认 1，最多 `flameblast_maximum_stages` = 10）；一次使用是每层施法时间 × 层数与 `base_minimum_channel_time_ms`（490 毫秒）中较大的一个，再加 `channel_skill_end_animation_duration_override_ms`（600 毫秒），仍受冷却限制。

层数由配置输入 `skillFlameblastStages` 设置（Web 技能页的层数输入，`config_resolve::resolve_config` 写入 `FlameblastStage`，留空沿用默认）；PoB2 构筑码里自己的层数选择还没有接入。

Burgeon 辅助（`SupportBurgeonPlayer` / `Two` / `Three`，`rules::spell_hits`、`calc::flameblast::configure_burgeon`）统一使用 `ChannelMilliseconds` 与上限 `BurgeonDamageCap`（不再局限于 Flameblast）：对 Flameblast 读取其有效引导时间，对具备固定引导释放周期的 `ChannelCycle` 技能（含双持分/同手周期）读取该周期的 `channel_time`，对持续引导或无固定释放周期的技能读取用户显式配置的引导时长（`multiplierChannelling` → `ChannellingTime`）；未配置且非触发时，不虚构引导时长，报告缺失引导时长诊断并在 `config_context` 中暴露 `multiplierChannelling`。触发技能不获得 Burgeon 加成。

Spell Echo 的 `echoed_spell_area_of_effect_+%` 只增大回响。`repeatMode` 的 Average 按“回响次数／总施放次数”加权，Final / Final DPS 用完整加成，None 用原始施放范围。20 级 Frost Bomb 半径为 24 + 7 单位，一次回响的 40% increased 与 Spell Cascade 的 20% less 合用，Average 面积 ×0.96、半径 3.0 米；原始施放 2.7 米，回响 3.2 米。实现见 `calc::skill_mechanics::calc_aoe`。

`light_radius_+%` 不自动增大技能范围，必须有明确转移：`light_radius_additive_modifiers_apply_to_area_%_value` 按物品 25–50% 的值复制 INC；命中与伤害分别由 `light_radius_increases_apply_to_accuracy`、`light_radius_additive_modifiers_apply_to_damage` 允许。复制保留条件和来源，只复制 increased/reduced。`LightRadiusMod` 本身也读取光照修正，所以没有转移时台账仍可显示被该视图读取。

Focused Thrust（9227，`projectile_damage_+%_with_spears_while_there_no_enemies_surrounding_you`）在 `enemyDistance >= 30`（3 米）时给长矛投射物命中 40% increased 伤害。缺少距离时保持不生效，台账提示 `enemyDistance`。这里把配置目标视为唯一敌人，未实测；规则为 `absent`。

所选战吼用 `WarcrySpeed` 计算动作率和明细；通用 Skill Speed 已并入一次，Cast Speed 不适用。游戏基础时间、行动速度、冷却恢复和明确忽略战吼冷却仍各自生效。冻结 Warbringer05 在去掉冷却后，以 800 ms 基时、868% increased 速度得到每秒 12.1 次。

`FlameWallAddedDamage` 取已启用、当前武器组可用的 Flame Wall 投射物 buff：固定火伤始终参与；明确选择 `FlameWallInfused` 才另加其闪电伤害。先解来源有效等级，再走受益投射物自己的伤害效用和伤害流程；同名副本取最强。墙自身的伤害与辅助不能直接加到受益技能。两项开关在 buff 构造前解析，表示所选穿墙／灌注快照，不模拟穿墙事件或覆盖率。

Ice Bite 的 `support_ice_bite_buff_grant_%_added_cold_attack_damage` 虽有历史 `attack_damage` 后缀，游戏效果是全局获得冰霜伤害，法术与攻击都受益。兼容的辅助来源在 `FrozenEnemyRecently` 明确选中时提供同名 Ice Bite buff，多份只取最强；不会由配置推断具体冻结来源或六秒覆盖率。

### 能量驱动元宝石与祈唤（`calc::energy`）

能量驱动元宝石与祈唤由 `crates/pobr-calc/src/calc/energy.rs` 与 `crates/pobr-gamedata/src/domains/trigger_configs.rs` 建模，覆盖全部 7 族触发类型：**Cast on Critical**、**Cast on Elemental Ailment**、**Cast on Block**、**Cast on Minion Death**、**Cast on Dodge**、**Spellslinger** 与 **Elemental Invocation**（Barrier Invocation 与 Cast While Channelling 的持续吞吐尚未建模，后者仅展示 `ChannelTimeToTrigger`）。

- 容量读取 `MAXIMUM_ENERGY`（`EnergyTriggerMaximum`）；自动触发按同组受支持法术的总消耗决定上限，Spellslinger 与 Elemental Invocation 的 500 储能与每轮法术消耗分开；半额能量返还读取 `EnergyRefundHalfChance` 并按概率加权期望事件数。
- 外部事件输入由 `crates/pobr-gamedata/src/domains/config_options/energy_config_options.json` 提供（5 项按稳定 meta id 的 `if_skill` 筛选：`energyIncomingHitRate`、`energyInvocationUsesPerSecond`、`energyMinionDeathsPerSecond`、`energyMinionPower`、`energyDodgeRollsPerSecond`）。
- **缺来源归零规则**：当能量事件来源缺失，或缺少格挡／闪避翻滚等必要机制（如 `CannotDodgeRoll`）时，引擎**不再回退法术自身施放速率**，而是产出 **0 触发率与 0 DPS**（保留单次命中伤害），并报告 `at_own_rate: false`、`source: null` 与稳定的 `missing_source`；显式配置零事件同样停止触发。仅在 PoB2 参考口径（`on_reference_basis()`）下借 `reference.at_own_rate_of_use` 回退自身速率以对照旧导出值。各族能量来源近似、与 PoB2 的差异和未实测假设详见 [pob2-differences.md](../pob2-differences.md#energy-触发频率)。

辅助授予的效果（`SkillGrantedBySupport`）不继承宿主的元宝石触发条件或频率。代理和召唤生物沿用各自的计算。Doedre's Undoing 的两片诅咒地面每片每 250 毫秒生成一只 Witchtoad，合计每秒 8 次。若辅助的触发频率未知，保留单次命中伤害和一份不可叠加的持续伤害（如辅助授予的 Blood Ground），不计算持续命中 DPS 或击中斩杀。

### 需要外部事件的触发技能

`GrantedEffectStatSets` 与授予词条规定了触发条件。Molten Shower 要求用授予技能的武器击中，Moonbeam 要求击中时消耗暴击球，Blood Nova 要求使用生命药剂，Curtain Call 要求印记生效，Dart Traps 要求危险区域引爆。在配置中按技能填写每秒满足条件的触发次数，受技能冷却和服务器帧限制。熔岩骤雨使用已计入各武器本地触发几率的成功次数，双持时不相加两条几率。月华碎影按每次一道光束击中目标计算。缺少事件频率时，`skill_env::triggers` 保留能算出的单次击中、暗影生命和冷却上限，报告缺失条件，并将实际触发频率和持续 DPS 记为零。[Blood Nova](https://poe2db.tw/us/Blood_Nova) 的新星形态将消耗的当前生命作为基础物理攻击伤害。按满未保留生命取 `support_blood_nova_%_of_current_life_consumed`，沿用百分比取整规则向上取整，再应用技能伤害倍率。血地面不重复计入击中，未模拟腐化之血、地面伤害或后续生命变化。

Mountain's Wake 的 `UniqueMountainsWake1` 在静止时每 250 毫秒获得一层 Crushing Pressure，移动时每 200 毫秒消耗一层。移动且有层数可消耗时每秒最多触发 5 次。设置移动时间占比 $m$ 后，按 $\min(4(1-m), 5m)$ 次/秒估算，假定短时间交替移动与静止，蓄力未因 15 层上限而浪费。长时间静止、爆发或已有实测值时可以直接填写每秒触发次数，此值优先，填 0 也生效。间隔规则为 `absent`，导出对照关闭 `require_trigger_events`，沿用技能自身速率。以上没有游戏内实测。

### 弩发射榴弹

[1.0 补丁说明](https://poe2db.tw/us/Version_1.0.0)规定弩每发射一颗榴弹消耗 1 次冷却，额外榴弹改为依次发射。[爆炸榴弹](https://poe2db.tw/us/Explosive_Grenade)的技能说明也注明按颗消耗。PoBR 在 1.0 数据规则下、角色用弩直接施放带冷却的 `Grenade` 技能时显示此明细，不套用到图腾、代理、触发技能、其他技能或普通弩弹。

技能数据的 `base_number_of_projectiles` 和附加投射物词缀（如 `grenade_skill_number_of_additional_projectiles`）描述发射需求；`grenade_skill_%_chance_to_explode_twice` 让同一颗榴弹再次起爆，不多消耗冷却。若发射需求能确定，满储存次数最多能为一次动作提供 `min(发射需求, 储存次数)` 颗，不计连发过程中可能发生的回充或额外返还。自然回充每完成一次有效冷却只提供一颗榴弹的用量，与储存上限无关。

缺少可信的连发间隔与命中数，因此不从这些明细推算动作频率、命中、资源消耗速率或 DPS，旧版计算不变。

### 黑暗雕像

Vile Effusion（`DarkEffigyProjectilePlayer`）按目标上不同混沌 DoT 类型数 `N` 发射，对单个图腾的命中 DPS 取 `N` 倍，没有额外基础一发。原生 targeting 数据的额外投射物 100 不表示单目标命中 101 次；普通额外投射物、连锁转换不能改写此数量。依据为 [Dark Effigy 游戏说明](https://poe2db.tw/us/Dark_Effigy)与 [Wiki 交互说明](https://www.poe2wiki.net/wiki/Dark_Effigy)。

Contagion、Essence Drain、Soulrend 和 Profane Ritual 需要正值混沌 DoT、有效来源与兼容辅助。同一类型只计一次，中毒各层合计为一种。旧版数据中，Decaying Hex 的混沌 DoT 随通过限制、最强副本和 Hexproof 检查的诅咒生效，计为一种。1.0 将 Profane Decay 改为非伤害减益，衰败施加量只进入 `DecayInflictedPerSecond`。[1.0 官方补丁说明](https://pathofexile2.com/community/post/683/comment/1494)

DoT 类型标记只来自当前武器组可用的来源。猛扑的掠食者印记有独立的持续效果与 `triggerable_in_any_set`，换回弓或盾后仍按所选状态影响承伤。使用旧版数据时，若另一武器组的较强诅咒在既有选择流程中胜出，较弱副本的 Decaying Hex 随该副本一起落选。计算采用所选状态的快照。

显式 `EnemyPoisoned` 的 true／false 优先。未声明时，已有其他 DoT 目标且雕像能造成正几率、正伤害、正持续时间的中毒，按持续状态快照再计一种；没有初始 DoT 不能靠自身中毒几率启动。此处假设不证明中毒满覆盖，也不模拟时间线。面板模式显示一个假想投射物；标准 DPS 仍为单图腾，保存的数量只由 Full DPS 汇总。

### 沉重投射物

沉重投射物 I、II 的减速和增伤分别取自 `support_slower_projectiles_projectile_speed_+%_final`
和 `support_deceleration_projectile_damage_+%_final`。增伤只作用于投射物伤害，包括明确受投射物伤害加成影响的技能持续伤害。
例如在 1.0 数据包（如 `1.0.0.4.3`）中，充能挥砍的投射物段分别获得 10%、15% 总增伤，普通斩击和预备姿态旋斩保持原伤害。
回归见 [skill_damage_dps.rs](../../crates/pobr-build/tests/skills/skill_damage_dps.rs)。

### 1.0 进攻机制与次级伤害视图

- **近战溅射、击杀溢出与衰败转移**（`calc/combat_effects.rs`）：配置 `nearbySecondaryEnemyCount` 时计算额外目标的 `MeleeSplashTargets`／`MeleeSplashSecondaryDPS`；配置 `killingBlowOverkillDamage`／`killingBlowEnemyDecay` 时分别计算 `OverkillNearbyDamage` 与 `DecayTransferredOnKill`。
- **地形连锁、引爆时间与打击距离**（`calc/skill_mechanics.rs`）：`TerrainChainChance`（0–100%，受 `CannotChain`／`CannotTerrainChain` 门控）、`DetonationTime`（仅具基础引爆时间的技能，按 INC/MORE 缩放）与 `MeleeStrikeRange` 输出到 Calcs，不自动乘算单体命中数。
- **Unravelling**（`calc/env_finalize.rs`）：Threads of Chaos（`Grants Unravelling`）在 `conditionUnravelling` 选定元素（`ColdUnravel`／`FireUnravel`／`LightningUnravel`）时授予对应元素异常施加标志。
- **击中触发荆棘与 Decimating Strike**（`calc/combat_effects.rs`）：Prized Pain 等击中触发荆棘输出 `HitThornsChance` 与单次减伤前期望 `HitThornsAverageDamage`；满血目标击中输出确定性标志 `DecimatingStrikeActive`（客户端数值表不含 5%–30% 随机扣除区间，不硬编码随机值）。

### 基础投射物数量

`base_number_of_projectiles` 是技能自带的总数，由自有 stat 规则直接映射为 BASE `ProjectileCount`。编排只对投射物技能在所选技能及 stat set 没有非零的该 stat 时补一个基础投射物，与主映射跳过零值的规则一致；不从合并后的词条总和判断。装备、辅助和品质的额外数量继续相加，其他技能及未选 stat set 不改变这个基础值。没有投射物来源的技能不展示投射物数量。回归见 [projectile_base.rs](../../crates/pobr-build/tests/skills/projectile_base.rs)。

辅助选中的 stat-set 若可由稳定 ID、明确的 `SkillGrantedBySupport` 类型及共用主 set／附加 set 关系证明属于独立主动效果，其整组数值不会作为辅助词条注入宿主。原始 stat、数值、辅助、独立效果与宿主身份保留在未支持诊断及 Compare 记录中；合法辅助加成和辅助费用倍率仍按原有路径处理。例如 From the Grave 的三个冰碎片不成为 Raise Zombie 的投射物数量。这不模拟次级效果的触发时序，也不将未建模效果声明为无效。

### 投射物经过几次分叉、穿透或连锁

`skillForkCount` / `skillPierceCount` 分别成为 `ForkedCount` / `PiercedCount`，由 `skill_mechanics::snapshot_projectile_interactions_taken` 限制到技能实际可用次数。未填或填零表示初次命中，没有来源时填更大数字也无效。[Fork](https://poe2db.tw/us/Fork) 分叉后 30% less、[Pierce I](https://poe2db.tw/us/Pierce_I) 穿透后 20% less 通过这些状态生效；它们不是对第一次命中的惩罚，也不是额外命中数。

近距离穿透按 `enemyDistance <= 30`（3 米）提供 `PierceChance`。有效模式未填距离时通常使用 20（2 米），因此会生效。

当前天赋树的 Sniper（11526）对箭矢投射物命中提供 `50% × clamp(enemyDistance / 70, 0, 1)` increased 暴击伤害加成，到 7 米封顶。技能用所选 stat set 的 `skill_can_fire_arrows` 区分箭矢，例如冰霜射击的碎片没有此标记。单目标计算用 `enemyDistance` 表示飞行距离，沿用线性插值假设。游戏表给出上限和封顶距离，插值曲线未经游戏内实测。[回归用例](../../crates/pobr-build/tests/skills/passive_tree_coverage.rs)

容量展示也不等于击中次数：`PierceCount` 将穿透几率按 `PierceChance / 100` 并入，全部穿透用 100 作为展示约定；Fork/Chain/Split/Bounce 各遵守禁止标志和对应容量。引擎不会据此假设同一敌人被额外命中，也不会把“分叉时几率多一个投射物”当成 DPS 倍率，该事件仍为 `unmodelled`。

### 重击余震与破釜一击

重击余震与超越几率依据游戏关键字 [Aftershocks](https://www.poe2wiki.net/wiki/Aftershocks) 与 [Surpassing Chance](https://www.poe2wiki.net/wiki/Surpassing_chance)，由 `calc::aftershock` 结算。`your_slam_aftershock_chance_%`、`your_mace_slam_aftershock_chance_%`（按攻击手检查 `Mace`）、`shapeshift_slam_skill_aftershock_chance_%`（要求 `SkillType:Shapeshift`）与 `slam_aftershock_chance_%`（含辅助与品质，也作用于图腾／代理与触发重击）均计入 `AftershockChance`；每满 100% 为必然产生一次余震，超出部分继续掷骰，因此期望余震数为 `AftershockChance / 100`。`SelfUsedSlam` 条件排除 `Triggered`、`UsedByProxy`、`UsedByTotem`、`SummonsTotem`、`Trapped`、`RemoteMined`、`Persistent`、`Minion` 与 `SkillIsTriggered`；投射物、尖刺爆炸、冲击波等非重击主体 stat set 经 `prepare.rs` 的 `skip_slam_aftershocks` 排除。`EarthquakeAftershockPlayer` 本身已是余震形态，不再递归掷额外余震；`SuperchargedSlamPlayer` 的引导层数余震与额外余震相加，不互相乘算。

`your_aftershock_area_of_effect_+%`（天赋 `Aftershocks` 50253）与 `aftershock_area_of_effect_+%_final_from_support_dual_cascade_aftershocks`（辅助 `Tectonic Slams` / `SupportSlamAftershocksPlayer`，`-30%`）经 `AftershockAreaOfEffect` 在 `calc::skill_mechanics::calc_aftershock_aoe` 中与通用范围合并计算，单独输出 `AftershockAreaMod` 与 `AftershockRadiusMetres`，不增大或缩小初始重击范围（`SuperchargedSlamPlayer` 读取 `SuperchargedSlamAftershockPlayer` 的首次余震基础半径 12）。`active_skill_aftershock_damage_+%_final`（如 `VolcanicFissurePlayer` 的 `-70%`）与 `aftershock_damage_+%_final_from_support_dual_cascade_aftershocks`（`-35%`）只经 `AftershockDamage` 缩放余震部分，DPS 系数为 `impact + hits × AftershockDamage`，而击中频率（异常叠层与命中效果视图）继续按 `impact + hits` 计算。

位移余震来源包括泰坦升华 `Mountain Splitter`（59540，`num_cascade_aftershocks_every_third_slam = 3`，排除 `CreatesFissure`，每 3 次重击均摊）与辅助 `Tectonic Slams`（`SupportSlamAftershocksPlayer`，同时自带 `number_of_dual_cascade_aftershocks = 1`、`-35%` 余震伤害、`-30%` 余震范围与 `support_dual_cascade_aftershocks_attack_speed_+%_final = -15%` 攻速，由游戏 `exclude_skill_types` 自动排除 `CreatesFissure`／代理／触发／持续技能）。两者共用“前方及两侧（ahead and to each side）”的游戏文案，PoBR 直接使用各自的游戏 stat 原值（3 与 1），不擅自乘以未经实测的分支倍数。默认假设全部余震与位移余震均覆盖主目标；用户可通过配置 `multiplierAftershockOverlap`（0–100%，默认 100%）、`multiplierThirdSlamAftershockHits`（0–3，默认 3）与 `multiplierCascadeAftershockHits`（0–1，默认 1）调整主目标覆盖情况。以上单目标重叠与位移余震计数均**没有游戏内实测**。钉定 PoB2 未将余震计入 DPS，也未映射上述余震伤害／范围／破釜一击技能 stat，因此对应词条标为 `exporter: absent`，5 条技能 stat 列入 `ABSENT_SKILL_STATS`，参考口径关闭 `slam_aftershocks`。

## 静态上限与暗影持续时间

天赋 36776（`your_shades_are_spectral`）按 [Spectral Shade](https://poe2db.tw/us/Spectral_Shade) 将幽影的物理伤害全部转为混沌伤害。与幽影伤害加成共用 `apply_modifiers_to_damage_with_shades` 标记，只计算标记所在的技能形态。创建幽影的角色攻击不继承转换。规则为 `absent`，没有游戏内实测。

当前 1.0 数据包（`1.0.0.4.3`）的 `GameConstants.datc64` 给出 `TrapBaseLimit = 5`、`BaseMaximumNumberOfShadesLimit = 3` 和 `BaseShadeLifetimeMs = 6000`。`base_number_of_traps_allowed` 和 `base_number_of_shades_limit_+` 分别增加全角色共享的陷阱和暗影上限。`shade_duration_+%` 缩放暗影本身的持续时间。暗影持续时间和上限随创建暗影的技能显示，暗影生命继续取所选技能形态的 `skill_shade_base_maximum_life`。

`orb_skill_limit_+` 增加所选 Orb 技能可以同时维持的法球个数。Orb of Storms 和 Solar Orb 的 `GrantedEffectStatSets` 各给出 1 个的基础上限。缺少基础上限的 Orb 技能只显示已知的增减个数。两类上限均独立于技能的冷却储存次数。

## 评估后不建模

Thorns 受击反击路径（`ThornsPlayer`）当前有意不建模（注：Prized Pain／Serle's Grit 等由玩家主动击中触发的荆棘已见上文 `HitThornsChance`／`HitThornsAverageDamage`，此处仅指受击反击）。调查时游戏数据有其伤害、暴击、偷取和转换 stat（47 条 mods、38 个缺口模板），但没有独立 Thorns 技能。钉定 PoB2 在发现 Thorns 伤害时由 `CalcSetup.lua` 合成 `ThornsPlayer`，不是游戏技能定义。

反击频率需要敌人成功命中的频率，现有输入没有给出；`enemySpeed` 也不是通用 EHP／反击倍率。此前 100 个 worked 构筑中只有两个带单条 Thorns 伤害增加附魔／珠宝，没有对应参考输出，台账报 `inactive`（needs Thorns）。这些是该次调查的样本数，不代表全部玩家构筑。

以后若有实际需求，可先提供每次反击伤害，明确装备、胸甲、生命、魔力份额、增加与转换；只有明确的受击频率才能推算 DPS。当前保留未生效／未建模诊断，不把游戏中的反击机制标成全局无效果。
