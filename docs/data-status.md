# 数据现状

最后核对：2026-12-16。本页原地更新：状态变化时直接改写，不追加历史。
长期设计与规则见[数据架构](data-architecture.md)，命令见[数据管线](../pipeline/README.md)。

活动目标与不可变外部输入包以[数据锁](../pipeline/data.lock.json)（`pobr-data-lock/v3`）和 `data/CURRENT` 为准；运行 manifest、运行身份与紧凑发行身份由 `tools/pobr-pack` 根据锁定的外部输入与 `rules/` 可复现编译并写入忽略的 `generated/prepared-receipt.json`，
换数据走审阅锁 [`pipeline/data.lock.v3.json`](../pipeline/data.lock.v3.json) 与 `mise run data:adopt`（历史 v2 锁才使用 `mise run data:bump`）。
各 owner 发布见 [RePoE Releases](https://github.com/ackness/repoe/releases)（`facts/<patch>-<n>`，流程见 [RELEASING.md](https://github.com/ackness/repoe/blob/master/RELEASING.md)）
与[翻译库 Releases](https://github.com/ackness/poe2-zh-cn-stats/releases)（`locale/<patch>-<n>`，带 `receipt.json`，流程见 [RELEASING.md](https://github.com/ackness/poe2-zh-cn-stats/blob/main/RELEASING.md)）；本页不复制版本号、哈希与发布记录。
PoBR 一侧的换数据、发版与回退步骤见 [RELEASING.md](../RELEASING.md)。

## 发布与采用

| 能力 | 状态 | 阻塞项 |
| --- | --- | --- |
| 游戏输入与编译 | 由[数据锁](../pipeline/data.lock.json)从 `facts/<patch>-<n>` Release 固定，并配合固定 `compat_seed` 由 `tools/pobr-pack` 与 `rules/` 本地编译成运行快照。包含英文宝石说明、技能类型表、原生 stat packet，以及按目标 facts 投影的 `overlay/item_class_names.json`（`contract/1.4`）；引擎内嵌数据的保留项见 `crates/pobr-data/tests/no_embedded_data.rs` | `compat_seed` 仍来自 `0.5.5.4.2` 回退包，未迁出的 PoB2 兼容解释文件按[退出清单](pob2-differences.md#数据来源现状与退出顺序)逐步迁出 |
| 语言包 | 由[数据锁](../pipeline/data.lock.json)从 `locale/<patch>-<n>` Release 固定，正式 v3 锁校验 `source.facts` 与当前 `facts` 归档精确绑定。沿用已登记的简中词条、宝石说明与繁中显示来源，简中和繁中均提供与目标游戏成员按稳定 ID、精确英文核对的 `ItemClasses.Name` 作用域。同一 `facts` 上只换语言发布不需要新的 `facts` 发布；锁的 `locale` 须是语言包提供的语言（当前支持英文、简中、繁中） | 无 |
| 测试夹具 | `test_fixtures` 按 `handoff/*` tag + commit 拉取，保留发布时的原始 `target`；换活动目标不重贴夹具身份 | 无 |
| 运行 manifest | v3 下由 `tools/pobr-pack` 根据锁定的外部输入与 `rules/` 编译产出含游戏与 `i18n/**`、`languages` 与 `contract_version` 的 schema-3 manifest 与精简 Web 包；`data:prepare` 校验完整性并写入忽略的 `generated/prepared-receipt.json`（含 `lock_sha256`、`compiler_inputs_sha256`、`snapshot_manifest`、`runtime_identity` 与 `release_id`），供本地与 CI 下游核验陈旧性，活动 v3 锁拒绝携带派生输出 pin（历史 `pobr-data-lock/v2` 锁仍保留回放路径） | 无 |
| PoBR 自有规则 | `local_mods.json`、`special_mods.json` 由 `pipeline/runtime/v3_lock.py` 的 `OWNED_SHARED` 指定，在 `data/overlay-common/` 与 `rules/common/` 保持逐字节一致；常青领域策略、引擎预设与其余共享表放在 `rules/`（由 `pobr-pack verify-rules` 校验）；自有构筑配置选项（`crates/pobr-gamedata/src/domains/config_options/`，含 `poe_1_0.json`）与 PoE2 触发规则（`crates/pobr-gamedata/src/domains/trigger_configs.rs`，原冻结 `overlay/trigger_configs.json` 已退出 `compat_seed`）编译进 `pobr-gamedata`，计入引擎身份 | 无 |
| 采用流程 | 审阅锁 `pipeline/data.lock.v3.json` 经 `patch:sync` 严格回放后由 `mise run data:adopt` 写入生产锁；真实数据测试采用结构不变量（精确计数迁至合成夹具），L2 在 0 数值变化时允许跨锁自动通过 | 每次数据采用须通过审阅、PR gate 与 Full CI |
| 新补丁迁移与回退 | 换目标时同步完成双包改锁、组合安装、消费者绑定迁移与四步组合验收；正式包与本地已验组合保持成员、运行及紧凑身份一致 | 线上回退须在发版窗口手动验收；数据 PR 与应用发版分别完成采用和上线 |
| 部署 | 锁合并到 master 只跑 Full CI；生产站点只由稳定 `v0.x.y` tag 部署（[RELEASING.md](../RELEASING.md)）。线上数据是该 tag 提交上的锁（`git show v0.x.y:pipeline/data.lock.json`），站点顶栏显示版本号 | 无 |
| 发行包 | Web 与独立 WASM 发布逐文件快照；紧凑发行身份须与当前锁编译产出的 `generated/prepared-receipt.json`（及 CI `runtime --expected-id`）一致，本地 release E2E 与 CI 验证对应应用候选 | 见下表“玩家验收与性能” |

## 领域现状

数量描述当前锁的产物，不是全游戏覆盖率；细节与计数在各链接的 owner 文档里。
仍依赖的冻结输入及其退出顺序只维护在[与 PoB2 的差异](pob2-differences.md#数据来源现状与退出顺序)。

| 能力 | 状态 | 阻塞项 |
| --- | --- | --- |
| 基底／词缀／制作 | 来自游戏事实（[基底](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/docs/ordinary-base-items.md#remaining-source-and-consumer-contracts)、[制作](https://github.com/ackness/repoe/blob/master/RePoE/docs/release/pobr_crafting_catalog.md)）；`overlay/base_item_overrides.json`（含全部 13 件护符 `charm_buff` 由 `Flasks.UtilityBuff -> UtilityFlaskBuffs -> BuffDefinitions` + CSD 投影，以及基于 `ArmourTypes`/`ItemClasses` 常青策略的 `sub_type`/`socket_limit`，已退出 `compat_seed`）、`overlay/catalysts.json`（`AlternateQualityTypes` + `ModEffectStats` + `BaseItemTypes` + `Tags`）与 `base/weapon_types.json`（`WeaponClasses` + `WieldableClasses` + `ItemClasses`）均已由 `tools/pobr-pack` 直接从客户端事实投影生成 | 制作权重与部分词缀资格未全部迁源 |
| 亲和与永恒珠宝 | 当 facts 包提供对应原始物理表时，`pobr-pack` 将 4 张亲和表（含预解析的 97 条 `affinities` 目录，供 `Pale Sovereign's Demand` 消费）和 7 张永恒珠宝相关表收录到完整快照的 `base/jewel_tables.json` 和 Web 的 `blocks/core.json`，保留物理行号、原始引用、重复属性、数值范围、零权重和空位（缺失时不输出该成员）；`pobr-gamedata`、`pobr-build` 与 `calc_orchestrator/affinity.rs` 已加载并计算 `affinities` 目录；`overlay/passive_jewel_slots.json`（`PassiveJewelSlots` + `PassiveSkills`）、`base/jewel_radii.json`（`PassiveJewelRadii` + `GameConstants.PassiveTreeJewelDistanceMultiplier`）与 `overlay/passive_jewels.json`（`PassiveSkills` + `Characters` + `AlternateTreeVersions` + `AlternatePassiveSkills` + `AlternatePassiveAdditions` + `PassiveJewelRadii` + `Stats` + 天赋树 CSD）均已由 `tools/pobr-pack` 直接从客户端事实投影生成。 | `jewel_tables` 中的 7 张永恒珠宝原始表尚未替换 `jewel_tree.rs` 当前读取 `overlay/passive_jewels.json` 的路径；游戏表不包含种子到节点的映射，`seed_tables` 仍为 `unavailable`。 |
| 技能／品质 | 等级、品质与 gem 关系使用原生作用域，`overlay/gem_effects.json`、`overlay/skill_overrides.json` 与 `overlay/stat_set_labels.json`（原生 `GrantedEffectLabels` 非 `Hidden` 编号叠加 `rules/policies/stat-set-codec.json` 3 项历史 PoB2 序号覆盖）均已由 `tools/pobr-pack` 直接从目标事实与常青策略生成并退出 `compat_seed` 重放（[技能覆盖](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/docs/ordinary-skill-overrides.md)、[品质](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/policies/gem-quality/README.md)、[限制](mechanics/items.md#宝石等级品质与授予技能)） | `rules/policies/stat-set-codec.json` 保留 3 项历史 PoB2 构筑码序号覆盖；少数品质分支越界或没有显示编号 |
| 天赋 | `base/passive_tree.json`（5,421 节点）与 `base/passive_tree_meta.json`（12 职业／27 活跃升华）已由 `tools/pobr-pack` 直接从目标客户端 `facts`（`PassiveSkills`、`Stats`、`Characters`、`ClassPassiveSkillOverrides`、PSG 图、supplement `Ascendancy`/`AscendancyPassiveSkillOverrides`/`ClientStrings`/`SkillGems`/`BaseItemTypes` 与天赋树 CSD）及目标版本官方树参考（`official-tree-*.json`，用于平面坐标、`variantEffects` 以及极少数无 CSD 伴生 stat／buff／歧义描述符的原文回退）投影生成，彻底退出 `compat_seed` 重放并清退 5,181 条 0.5 遗留绑定哈希（[天赋树](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/docs/ordinary-passive-tree.md)） | `rules/policies/passive-tree.json` 保留 `maximum_resistances1` 整行上下文校验（守护无条件 `native_stats`）与 `apply_to_armour` 判定 stat；39 个节点与 3 个覆盖项因客户端无 CSD 辅助 stat、被动 buff 或歧义描述符回退至同版本官方树文本 |
| 符文／灵核 | 全部条目由 `tools/pobr-pack` 直接从目标事实（`SoulCores`/`SoulCoreStats`）与全局 CSD 投影，退出 `compat_seed`（[符文](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/docs/ordinary-socketables.md)） | 3 个条目的客户端无 CSD 伴生 stat 由 `rules/policies/socketables.json` 显式登记（若未来客户端补齐 CSD 则失败提醒） |
| 描述／tier | `overlay/stat_descriptions.json`（完整分支、显示缩放、查表与显式 `unrendered` 诊断，覆盖 global/passive/aura 三个作用域）与 `overlay/mod_scalability.json`（`Stats.IsScalable` + `stat_descriptions.csd`）均已由 `tools/pobr-pack` 直接从目标 CSD 与查表事实投影生成，退出 `compat_seed`（[描述](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/docs/ordinary-stat-descriptions.md)） | 极少数存在重复 owner 或未支持 handler 的 CSD 记录记入 receipt 诊断 |
| actor／常量／关系 | `overlay/minions.json`（41 召唤物）、`overlay/spectres.json`（609 灵体）与 `overlay/granted_effect_minions.json`（全量目标 `GrantedEffects.IgnoreMinionTypes` + 40 条技能链接，直接校验生成后的 `minions.json`）已全部改为由 `tools/pobr-pack` 直接从目标客户端 `facts` 叠加常青策展策略 `rules/policies/actors-*.json` 投影生成并退出 `compat_seed` 重放；怪物、图腾、Boss 数值、`overlay/item_granted_skills.json`、`base/unarmed_data.json` 与 `base/game_constants.json`/`base/character_constants.json` 亦均已直接投影并退出 `compat_seed`（[actor](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/docs/ordinary-actors.md#observed-three-root-ot-draft)） | 策展召唤物/灵体成员名单、历史 `mod_list` 与灵体 `spawn_location` 留在 `rules/policies/actors-*.json`，新增或刷新仍需独立依据 |
| 传奇 | `overlay/uniques.json` 保留 435 件 `compat_seed` 兼容底表，并由 `tools/pobr-pack` 直接从目标 `facts` 与全局 CSD 投影 3 件查表钻石珠宝（`From Nothing`、`Pale Sovereign's Demand`、`Prism of Belief`）及 `rules/policies/uniques.json` 策展的 10 件 1.0/深渊传奇（`Aegis Aurora`、`The Hallowed Monarch`、`Duskblight`、`Kaom's Roots`、`Molten Tenet`、`Riptide`、`The Flame of Hope`、`Winter's Bite`、`Heart of the Well`、`Grip of Kulemak`，共 448 件）；RePoE 已投影关系候选（[传奇](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/docs/ordinary-uniques.md)） | 客户端无服务端 `Unique -> Base/Mods/Rolls` 装配表，新增传奇仍需经 `rules/policies/uniques.json` 策展与 `poe2-zh-cn-stats` 补译 |
| PoB2 解释与 buff | 保留项按字段登记 | 按[冻结输入清单](pob2-differences.md#数据来源现状与退出顺序)的顺序退出 |
| 语言／显示 | 简中与繁中接入，辅助说明与审核补译已接线（[翻译库](https://github.com/ackness/poe2-zh-cn-stats/tree/main/docs)；缺译统计 `mise run i18n:coverage`，真实构筑显示审计 `mise run audit:display`）；当前锁已接入 `ItemClasses.Name`，制作编辑器按稳定 ID 与精确英文显示类别。本地真实 UI 覆盖全部 26 类的三语标签、语言切换、草稿及保存重开，旧包缺成员的行为另有回归验证（[成员契约](data-architecture.md#item-class-names)、[显示行为](web-contracts.md#装备打造与传奇目录)） | 仍有天赋行、装备词缀与少量名称缺译，具体缺口以 `mise run i18n:coverage` 与 `mise run audit:display` 的实测输出为准；未知国服源客户端的版本与数值等价仍未认证，已接入的词条行、宝石说明、召唤生物名及类别译文不扩大认证范围 |
| 玩家验收与性能 | 锁改变时完整 CI 跑 Web 冒烟；正式包继续用逐文件快照（[加载对比](wasm-package.md#web-data-load-comparison)） | 回滚需手动验证；真实玩家设备未测 |

原料与采集记录在 [RePoE `sources/`](https://github.com/ackness/repoe/tree/master/sources) 与[翻译库 `sources/`](https://github.com/ackness/poe2-zh-cn-stats/tree/main/sources)；`pipeline/imports/sources.lock.json` 只保留 PoBR 消费范围的接受决定。

## 近期顺序

1. 按可复现缺陷和明确的数据采用需求选择完整小批次；发版上线、线上回退等条件触发操作不阻塞无关应用修复发布。
2. 对影响现有构筑的缺口补语义或精确资源，再做最小的消费者修改；不因旧冻结清单或未知未来输入扩大范围，性能只针对实测瓶颈优化。
