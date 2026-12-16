# 失落珠宝搜索与天赋珠宝支持

本功能最初于 2026-09-17 对照 PoB2 `ce566eac45ea8a86477f513c7ee65a1ebe60014e` 实现。
下文固定链接保留当时依据，不表示该提交仍是最新 HEAD。当前计算以活动数据和代码为准；
Time-Lost（失落）范围词缀搜索不等于 Timeless 种子搜索，不能套用 PoE1 的种子算法。

## 使用方式

在「升级」页选择一个已分配的珠宝插槽，将「珠宝类型」设为「失落珠宝搜索」，
选择 DPS、生命或自定义目标后计算词缀分数。天赋树的珠宝编辑器也提供此入口。
已装备失落珠宝会自动识别类型。搜索按当前武器组、该插槽周围已分配的小型及显著
天赋实际重算，再生成官方交易网站的加权查询；价格、服务器和赛季沿用现有设置。

在天赋树上点击珠宝孔，或在「选择已分配的珠宝孔」中选孔，即可编辑孔内珠宝。
桌面上的选孔入口在侧栏顶部，窄屏上的入口在树图上方。
可以粘贴完整物品文本，也可以点「选择传奇珠宝」搜索浮华等传奇、选择变体和词条数值，
或点「制作珠宝」选基底、稀有度并添加多条词缀。点「填入珠宝草稿」后，再点「应用修改」
即可替换孔内珠宝，并在插槽详情中看到当前珠宝名称。从物品库改选或选择卸下也先填入草稿。
点「取消」保留原物品；应用失败时草稿可重试。导入 PoB 构筑时会保留原有珠宝文本。

选择插槽后会显示受影响的圆形或环带，环带内可独立分配的节点有高亮。转换后的节点名称和词条用于
搜索、悬浮提示与实际计算。仅提供范围属性加成的珠宝若无法确定半径，画圈与计算同样按 Large 估算；
无法确定几何范围的特殊珠宝不会凭这个估算授予加点权限。
替代职业起点不占天赋点；未连回职业起点的环带节点
不能作为向外加点的路径起点。取下或替换珠宝会回收失去支持的已知依赖点，保留
正常连接、其他珠宝仍支持的点和无法解释的导入节点。「撤销天赋编辑」可一次恢复原珠宝和这次替换回收的天赋点。

新珠宝的词缀探测使用 Small 半径，与 PoB2 的 Radius 搜索参考物品一致。
同基础的已装备珠宝保留实际半径和升级词缀。加权分数不能完整表达所有词缀间的
交互，购买前可把完整商品文本粘贴到换装比较中重算。当前装备只识别一部分时，仍用
已识别部分设置交易最低分，并提示评分不完整，见[交易评分规则](trade-special-affixes.md#搜索与评分规则)。

下图保留 v0.0.26 的合成构筑示例，用于说明环带，不代表当前界面截图。

![合成构筑中的珠宝环带与编辑器](assets/jewel-ring-v0.0.26.png)

## 实现依据

- [TradeQueryGenerator.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Classes/TradeQueryGenerator.lua)：
  Base/Radius 类型过滤、Small 半径参考珠宝、按计算目标探测交易词缀。
- [Data.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Modules/Data.lua)：
  原始 `ModJewel` 的 `nodeType` 决定补上小型或显著天赋 grant 前缀。
- [ModParser.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Modules/ModParser.lua) 与
  [CalcSetup.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Modules/CalcSetup.lua)：
  grant 的目标类型、半径升级、局部小型/显著天赋效果；全局与局部小型效果相加后统一取整。

基础物品、生成权重、词缀数值、交易 ID 来自当前数据包的 `trade_catalog.json`；
半径及乘数来自 `jewel_radii.json`，节点及坐标来自所选树。
半径表按数字版本选择不晚于目标版本的一组，不能按字符串排序，也不能套用未来版本。
新数值和同类 grant 词缀无需新增 Rust 分支。grant（向范围内天赋追加词条）解析为结构化属性后逐项缩放，
恢复等小数词缀复用 `high_precision_mods.json`，伤害区间的两端都参与缩放。
新机制仍需有实际读取它的计算逻辑与验证；能解析不代表有数值效果。

`overlay/passive_jewels.json` 由 `tools/pobr-pack` 直接从目标客户端 `PassiveSkills`、`Characters`、`AlternateTreeVersions`、`AlternatePassiveSkills`、`AlternatePassiveAdditions`、`PassiveJewelRadii`、`Stats` 与天赋树 CSD 投影生成（常青策略位于 `rules/policies/passive-jewels.json`）。`base/jewel_tables.json` 另提供预解析的 97 条亲和目录（`affinities`，供 `Pale Sovereign's Demand` 由 `calc_orchestrator/affinity.rs` 计算）及 7 张永恒珠宝原始表；3 件查表钻石传奇（`From Nothing`、`Pale Sovereign's Demand`、`Prism of Belief`）在 `overlay/uniques.json` 中由 `tools/pobr-pack` 直接从目标 `facts` 投影。职业起点以稳定 ID 匹配所选树，环带选择、
征服者、基石名称和词条都来自数据，不能在代码中沿用旧常数。
旧包缺少此文件仍可加载；新增的独立分配和征服功能保持禁用，原有半径词条授予不受影响。
没有环带选择数据时不会猜测有歧义的 Variable 半径。
替换节点词条和属性点附加词条同时进入词条审计，分别保留节点／家族来源及范围端点样本。
半径授予词条与计算共用目标解析器，审计单独记录 `radius_grant` 载荷并验证其解析结果，
不会把半径效果记作普通全局词条；未知目标或载荷仍报缺口。

计算视图按 PoB 的 Variant、Alt Variant、Version 和分组选择筛选词条，再处理范围
取值；原始物品文本仍保留用于编辑和导出。范围取值沿用现有线性解析器，复杂的
多值联动／催化数值转换仍属于其既有限制。

## 传奇珠宝支持范围

| 类别 | PoB2 的机制 | PoBR 当前范围 |
| --- | --- | --- |
| Against the Darkness / 失落 grant | 向半径内对应类型天赋添加词缀 | 导入后按分配节点展开，包括小型效果、半径升级及重叠效果处理。失落搜索只取普通生成词缀池，尚无该传奇的独立专属词缀搜索 |
| Voices | 额外 Sinister 插槽 | 按所选树稳定 ID 和分配数量启用，不使用固定版本数字节点数组；导入与手动编辑共用路径 |
| The Adorned | 腐化魔法或腐化稀有珠宝效果提高 | 已有计算（同时支持腐化魔法与腐化稀有变体）；Crystalline Phylactery 不受其放大；其他特殊插槽资格仍需分别核对，不能由普通搜索测试推导完全支持 |
| Grand Spectrum | 按同名已镶嵌珠宝数缩放 | 不属于天赋点替换；已有计数／词条路径，并读取隐式、显式及附魔中的识别行 |
| Controlled Metamorphosis | 可变环带内允许断开分配 | 已接入环带边界、单点分配、路径限制、回收及自动规划 |
| Split Personality / From Nothing | 从其他职业起点或指定核心周围分配 | 已接入额外起点／核心半径分配（`From Nothing` 变体由 `pobr-pack` 从目标 `facts` 投影），随提供珠宝启用或撤销 |
| Pale Sovereign's Demand | 按亲和词条与周围节点计算亲和加成 | 已由 `tools/pobr-pack` 从目标 `facts` 投影全部变体与 `base/jewel_tables.json` 的 97 条亲和目录，引擎 `calc_orchestrator/affinity.rs` 完整参与计算 |
| Prism of Belief | 为指定主动技能提供额外宝石等级 | 已由 `tools/pobr-pack` 直接从目标 `facts`（`SkillGemsForUniqueStat`）投影全部变体，并走既有宝石等级加成通道 |
| Heroic Tragedy | 征服、核心替换、种子相关显著节点变换（普通小点不变） | 三种固定基石已参与计算，包含移除属性固有收益；普通小天赋不被替换（`replaces_small_normal = false`，不产生未支持诊断）；被征服显著天赋已支持玩家通过 `timeless_choices`（`<Socket pobrTimeless="…"/>`）手动选择实测结果，仅未选的显著节点进入 `unresolved` 诊断 |
| Undying Hate | 深渊核心替换、Tribute、种子相关变换 | 已替换固定核心、普通点和属性点附加 Tribute；核心的复杂效果仍按现有计算支持范围处理，未解析词条明确诊断；被征服显著天赋同样支持通过 `timeless_choices` 手动选择实测结果，仅未选的显著节点进入 `unresolved` 诊断 |

[PassiveSpec.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Classes/PassiveSpec.lua)
包含征服、部分核心/深渊节点替换及手动覆盖逻辑，但显著节点种子表相关分支仍注释为待获得数据。
[TreeTab.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/ce566eac45ea8a86477f513c7ee65a1ebe60014e/src/Classes/TreeTab.lua)
的 `Find Timeless Jewel` 按钮也被注释禁用。它与这里的 Time-Lost / Radius 搜索是两个功能。
PoB2 的固定数据写明 Circular Teachings 移除敏捷的固有收益，但上述固定参考版本的解析器
尚未识别其单独词条。PoBR 通过 `NoDexBonusToAccuracy` 规则和属性计算，按该词条
语义移除敏捷命中收益；这项修复不宣称与该版本 PoB2 的遗漏行为数值一致。

尚未经 `timeless_choices` 手动选定实测结果的被征服显著节点（`unresolved`）不能被自动规划新增或退点；已导入构筑会保留诊断，不把原始天赋
数值当作已验证的完整种子结果。多个受数量限制的传奇珠宝同时装备的合法性检查尚未
覆盖，已有测试使用合法单件配置。

半径效果使用当前树的坐标。缺少坐标时不推测距离。
目前搜索覆盖已分配的普通树插槽，额外授予的特殊插槽可以计算已导入珠宝，搜索界面尚不枚举它们。

代码核对入口：`pobr-build` 的 `jewel_tree`、`pobr-tree` 的 `allocation`、`crates/pobr-build/tests/skills/passive_jewels.rs`、`web/src/lib/tradeOptimizer.ts`。种子缺失与未知词条仍保留诊断，搜索或自动规划不能将它们当作零效果。
