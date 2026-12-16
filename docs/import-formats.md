# 构筑导入格式

PoBR 把不同来源的角色方案（BD）转换为同一个 `Build`。各格式携带的信息不同。
导入成功只表示文件可读，不表示装备、技能和战斗条件都完整，也不表示所有效果都能计算。
本文说明各格式读到了什么、缺少什么，以及导入器怎样报告问题。

导入器把 PoB XML 跳过的物品和无模型栏位写入 `ImportReport`，把计算不能应用的词条保留在
`unsupported_modifier_texts`（Web 响应为 `unsupported_modifiers`）。WeGame 导入时的非致命警告
（如缺底子/解析失败而跳过的单件物品、无法识别的宝石或珠宝孔、未应用的羁绊词缀）会以结构化列表写入
`DecodedBuild.import_warnings`（可选字段，无警告时省略，不改变握手版本），同时在 BD 库的「笔记」中以
`[import]` 标明以保持兼容。导入回执按结构化警告提示跳过件数并可跳到笔记，概览的未计入词缀清单
单独核对已保留但未参与计算的词缀。

<a id="where-each-format-is-decided"></a>
## 怎样识别格式

| 输入 | 识别条件 | 读取入口 |
|---|---|---|
| PoB2 分享码 | 可解码为压缩的 XML（zlib + URL-safe Base64） | `pobr-build` 的 `decode_pob_code`、`xml_build` |
| 分享链接 | `web/public/build-import.mjs` 的固定站点与路径白名单 | Pages Worker 取回原始码，再交给普通 PoB2 解码器 |
| WeGame 分享链接 | `www.wegame.com.cn/helper/poe2/#/share/<key>` | Worker 合并五个公开接口，`crates/pobr-build/src/wegame.rs` 读取结果 |
| WeGame 分享 JSON | 对象含 `format` 字段，再校验格式、版本和角色 | 同上 |
| 游戏 Build Planner v1 `.build` | 没有 `items`，有 `name`，再校验 Planner 结构 | `crates/pobr-build/src/planner_file.rs` |
| PoBR 单阶段存档、全部阶段文件、工作区备份 | 由存档加载器校验版本及 `state`／`workspace` 等结构 | 从文件导入，不交给 `.build` 解码器猜测 |

### 在 BD 库选择入口

- **粘贴**：PoB2 代码、下表支持的分享链接，或 `.build`／WeGame JSON 的正文。
- **从文件导入**：游戏内规划器 `.build`、PoBR 单阶段存档、全部阶段文件或工作区备份。也可以选含 PoB2 代码的文本文件。

分享链接支持 `pobb.in`、`poe.ninja/poe2/pob`、`pastebin.com`、`rentry.co`、
`poe2db.tw/pob`、`maxroll.gg/poe2/pob` 和 WeGame。poe.ninja 的**角色页**没有可直接读取的构筑码；
请改用 `/pob/` 分享链接或复制构筑码。下载和备份的内容见 [Web 存档契约](web-contracts.md#web-build-workspace)。

无关 JSON、缺少数组或数组类型错误的旧 `.build` 会在修改当前 BD、阶段或物品库前失败。
数组可以为空。PoBR 存档和备份请使用“从文件导入”。

<a id="what-each-one-carries"></a>
## 各格式携带什么

| 内容 | PoB2 码（含上述分享站点） | WeGame 分享 | Planner v1 `.build` |
|---|---|---|---|
| 角色等级、职业、升华 | 有 | 有；升华角色的 `class_name` 是升华名 | 等级固定默认 1；可带升华 |
| 天赋树 | 节点 id、树版本、武器组专属点、属性选择、分支选择（`VariantOverride`） | 节点 hash、`specialisations`（`set1`–`set3`）专属点、`skill_overrides` 属性选择 | 游戏节点 id、武器组；识别属性提示 |
| 装备 | 完整文本，含变体、数值范围、符文、纹身符文（`<RuneSlot>`）与捕获野兽伙伴（`<BeastCompanion>`） | 按栏位的 JSON（含 `Weapon2`/`Weapon3` 与活跃装备插槽珠宝），由导入器重建文本 | 只有提示，不生成物品 |
| 技能和辅助 | 稳定 id、等级、品质、启用状态、效果序号、配置组 | 只有简中名；等级和品质来自属性字符串 | 游戏宝石 id；默认 1 级、0 品质，精确的 `Level N, Q% Quality` 提示可恢复数值 |
| 主技能选择 | 有 | 无 | 无 |
| 天赋／物品授予技能的来源 | `Tree:<node>`、物品来源、`enableGlobal` 等 | 无来源标记，作为普通组出现 | 不携带 |
| 技能的武器组绑定 | 有 | 无 | 可携带（导入与导出保留 `weapon_set`） |
| 战斗配置和参考值 | 有配置及 `PlayerStat` 等参考值 | 只有任务奖励 | 无 |
| 树上珠宝 | 插槽节点 id | `PassiveJewel_<n>` 或节点 id | 无 |

<a id="per-field-differences-the-importer-normalises"></a>
## 导入器怎样处理写法差异

### PoB2 金币槽、纹身符文与野兽伙伴

分享码中 `Prospero's Coin 1`、`Prospero's Coin 2` 对应装备槽 `coin1`、`coin2`。
导入和导出保留所选装备组里的金币原文。只有分配 Prospero's Blade（`has_ascendancy_assassin_contracts`）后，
`AssassinCoin` 类物品的词缀才参与计算。空槽没有加成，未解锁或物品类别不符时，逐行台账说明跳过原因。

活动 `<ItemSet>` 中的 `<RuneSlot slotName="..." runeName="..."/>` 导入为 `tattoo_runes`（跳过空名或 `"None"`），
`<Build>` 内的 `<BeastCompanion id="..."/>` 导入为 `beast_companion`；两者均随 PoB2 XML 导出与结构化 WASM 请求完整往返。
`Runic Meridians`（`enable_chakras`）启用时按对应护甲槽容量与 `limit`／`limit_id` 注入符文词缀；
`CanCaptureUniqueBeasts` 且 `SummonBeastPlayer` 未手工指定怪物时回退使用 `beast_companion`。

<a id="wegame"></a>
### WeGame

- 等级、品质可以带注释。导入器读取开头的数字：`20(最高等级)` 为 20 级，`+20%` 为 20 品质。
- 宝石按“简中名、是否辅助”查找。同名的普通宝石优先于物品授予的变体和 `Unique` 前缀效果。
  例如 Coming Calamity 授予的版本不会挤掉普通 Herald of Ice。同名仍有歧义时
  （如各武器的默认攻击），导入器报告 `Unknown or ambiguous gem`。
- `PassiveJewel_<n>` 的 `n` 是游戏 `PassiveJewelSlots` 表的行号，不是插槽顺序或节点号。
  该行经 `Slot` 指向天赋节点；映射读取活动版本 `overlay/passive_jewel_slots.json`。
  找不到有效插槽时报告问题，不放入该珠宝。
- 单件装备、备用武器或珠宝缺少基底类型或生成的物品文本无法解析时，导入器跳过该件并在 `import_warnings`
  （`kind: "skipped_item"`）与 `[import]` 笔记中记录栏位和原因，其余可导入装备、天赋、技能与提示继续保留。
- 第三武器组专属天赋（`specialisations.set3`）和武器（`Weapon3`/`Offhand3`）分别导入到
  `weapon_swap.third_exclusive_nodes` 与 `weapon_swap.third_items`；其他未知 `specialisations` 键仍报告省略。
- 活跃装备与肢体上的珠宝插槽（`sockets[].type == "jewel"`）中已镶嵌的珠宝导入到 `items.equipment_jewels`
  （按 `<PoB 槽名> Jewel Socket <n>` 编号，仅统计珠宝孔）；空珠宝孔不产生警告。非活动武器组（`Weapon2`/`Weapon3`）
  上的装备珠宝因当前 `equipment_jewels` 通道不按武器组区分，保留在 Set 1 之外并报告 `equipment_jewels_review`。
- 羁绊（`Bonded`）符文行依赖特定职业，导入器不应用，并在 `import_warnings` 与笔记中说明。
- 任务奖励按文本读取；`N Broken Boss Faces` 是进度计数，标为未建模，不作为普通词条。
- WeGame 分享不指定计算技能，也不提供命名技能集或技能武器组绑定。Web 首次计算后会在已启用、可计算的技能中
  选综合 DPS 最高项；没有可计算技能就不选。可到「概览 → 技能伤害」改选，到「技能 → 对应技能组 → 技能武器组」核对绑定。

完整的请求边界和限制见 [WeGame 导入](wegame-import.md)。

<a id="pob2-codes-poeninja-and-the-others"></a>
### PoB2 码

从游戏导出的授予技能有时又列为普通技能组。导入器按组首效果、授予等级等信息识别它，
让已有组优先于自动生成的 `Tree:` 组，避免重复。找不到对应启用组的授予技能仍保留未支持提示。

`<PlayerStat>` 是导出工具在导出时得到的参考值，可能来自旧版工具。
它不是游戏真值；差异排查用 `mise run diagnose` 和 `mise run compare`。

物品读取支持变体标签、范围数值及换行的游戏词条。`Implicits: N` 是序列化后的行边界，
其中的附魔和符文行也消耗计数。导入器仍把它们放入 `enchant_texts`，再正确区分后面的外延词条。
只理解一部分的词条行保留原文并报告，不应用已读懂的片段。

<a id="planner-v1-and-older-cn-build"></a>
### Planner v1 .build

Planner 的装备栏仅保存建议，宝石等级可能使用默认值。旧版国服装备文档已停止支持，导入会直接报错。
Planner 保留作者、链接、说明、等级区间和提示，供本地保存与再导出；等级区间不参与计算。
PoB 分享码按所选天赋方案的职业和升华解码并保留分支选择。导出为游戏内 `.build` 时，当前格式只能保存天赋节点，无法保存分支选择。下载区域会列出省略的节点和效果编号。需要保留这些选择时请使用 PoB 分享码。
导出会跳过 meta 宝石、无游戏映射的条目和无栏位映射的珠宝／肢体，并列出警告。
显式指定旧树版本的构筑无法导入。格式测试使用合成数据，尚未在游戏内验证导入。

<a id="rules-for-a-new-or-changed-format"></a>
## 新增或修改导入格式时

1. 在导入器中统一平台写法，例如把 `20(最高等级)` 转为 20，不让后续计算识别平台格式。
2. 优先使用游戏表。无法解析 id 时先补表和来源记录，不猜映射关系。
3. 无法放入模型的内容写入笔记或 `ImportReport`，不能静默丢失。
4. 回归测试覆盖数据形状，使用合成数据。`apps/pobr-wasm/tests/wegame.rs` 不包含账号、分享令牌或玩家导出。
5. 来源没有主技能或授予标记时明确提示，不能把默认选择说成来源提供的信息。
