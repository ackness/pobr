# 统一数据架构与维护设计

本文规定 PoBR 数据的长期架构：三个仓库的职责、数据进入 PoBR 的方式、身份与存储边界、
更新与回滚流程、来源规则和验收标准。本文不记录进度、提交或计数。

<a id="5-当前已有数据与实际缺口"></a>
<a id="51-剩余字段与关闭条件"></a>
<a id="52-源码候选采用与玩家验收分别记账"></a>

当前接入情况、剩余缺口和近期顺序见[数据现状](data-status.md)。
命令与文件格式以[数据管线](../pipeline/README.md)、[构筑模型](build-model.md)和代码为准；
本文与实现不一致时，先核对代码，再修正其中一方。

<a id="1-架构决策与三仓库职责"></a>

## 1. 目标与三仓库职责

PoBR 的游戏与语言数据只来自两个自有数据仓库的不可变发布，只在本地实物测试、CI 和发版时按固定身份临时导入。
PoBR Git 不保存数据副本。上游未及时实现的字段和修正由拥有它的仓库维护，
不以 PoB2 或 RePoE 当前的覆盖范围限制产品能力。

| 仓库 | 唯一主要职责 | 边界 |
| --- | --- | --- |
| [ackness/repoe](https://github.com/ackness/repoe) | 客户端资源解码、游戏事实和关系导出（v3 发布 `facts/<patch>-<n>`）；以及历史 v2 路径的 `tools/pobr-data-adapter` 与来源记录 | 不实现 PoBR 的伤害计算、敌人场景默认值或构筑配置语义 |
| [ackness/poe2-zh-cn-stats](https://github.com/ackness/poe2-zh-cn-stats) | 国服/国际服词条模板、必要的术语补充、匹配来源、人工修正与 `locale/<patch>-<n>` 语言包发布 | 不以翻译替代游戏 stat 身份；现有词条库不冒充完整游戏名词库 |
| [ackness/pobr](https://github.com/ackness/pobr) | 数据契约（`pobr-data` 等类型）、按锁导入与 `tools/pobr-pack` + `rules/` 本地编译、Rust 语义与计算、玩家使用流程和精简发行包 | 不直接解码客户端或生产原始游戏事实；Rust/Web 消费 PoBR 数据契约，不直接拼接多个站点的私有格式 |

- **事实归 RePoE，投影规则与构筑语义在 PoBR。** v3 路径中 RePoE 发布原始游戏事实（`facts/<patch>-<n>`），
  PoBR 用入库的常青策略 `rules/`（含 `rules/policies/`、`rules/engine/`、`rules/common/`）和 `tools/pobr-pack`
  将 `facts`、语言包与固定 `compat_seed` 编译为运行快照与精简 Web 包；`data/overlay-common/` 中的自有规则和 Rust 规则表达构筑语义。
  历史 v2 包经不可移动的 tag `contract/<n>.<m>` 由 RePoE 的 `pobr-data-adapter` 依赖 PoBR 的数据契约 `pobr-data`（见 [§3.1](#31-数据契约版本)）；
  parser、skill stat 映射与配置／敌人／诅咒预设已迁入本仓 `rules/engine/`（5 份文件：`base/enemy_presets.json`、`overlay/config_options.json`、`overlay/curse_priority.json`、`overlay/mod_parser_rules.json`、`overlay/skill_stat_map.json`），随 `compat_seed` 保留的仅余 3 份冻结／底表文件（`COMPAT_SEED_FROZEN` 原样拷贝的 `generated/special_vendor.json`、`overlay/trade_catalog.json`，以及作为底表的 `overlay/uniques.json`）；新的解析能力写进 PoBR 的 Rust 规则与 `rules/common/`。
- **PoB2 参考与兼容来源分开登记。** PoBR 的 `vendor/` 固定检出供 oracle、parity、`compare`／`triage` 与构筑码兼容使用；
  PoBR 不直接从 vendor 生产事实或规则。生产者的有限兼容例外只按[已登记兼容来源](#已登记兼容来源)处理；
  现存字段清单见[与 PoB2 的差异](pob2-differences.md#数据来源现状与退出顺序)。
- **不另建第四个数据镜像仓库。** 沿用社区已发布数据作初始输入时，标为固定社区产物，不声称已由我们从客户端完整重生。
- **统一的是身份、入口、契约和责任。** 每个事实域只有一个明确生产者；核对源不在运行时覆盖主源，
  补充项必须有出处和优先级。同一字段出现不同值时，先核对服别、补丁、单位和作用域，再按证据决定，
  不做多数投票或最后写入者获胜。人工修正绑定实体与字段、适用版本、原值预期、理由和证据；升级后原值不符时重新审查。

### 1.1 跨仓问题归属

统一架构不要求合并仓库。修复放在拥有该事实或契约的一层，其他仓库只更新固定产物与消费接线：

| 问题 | 首要修改位置 | 下游责任 |
| --- | --- | --- |
| DAT/CSD/PSG 解码、原始槽位、关系、字节范围或未知字段丢失 | RePoE 及其固定 schema/解码依赖 | PoBR 更新产物 pin，并验证运行数据契约 |
| 交易模板配对、译文冲突、人工补译、客户端描述的语言候选 | 翻译库；原始 CSD 转录缺陷先在 RePoE 修复 | PoBR 更新固定语言产物、匹配与显示回退，不复制第二张人工工作表 |
| 稳定 ID 适配、源字段单位/作用域与运行 JSON 投影 | PoBR 的 `tools/pobr-pack` 与 `rules/policies/`（历史 v2 包归 RePoE 的 `pobr-data-adapter`） | PoBR 定义数据类型，更新锁与验证既有消费者 |
| stat 含义、Modifier 映射、构筑准入和数值 | PoBR Rust 规则与构筑层 | CLI/WASM/Web 验证同一契约和来源归因 |
| 已有译文未消费、属性标签遗漏、语言切换或显示分组 | PoBR 显示接线 | 保留原始导入文本；不为 UI 缺陷改写事实或重做翻译采集 |

翻译来源分为交易模板、客户端原始描述、固定名词/说明词典和人工策展，不能互相冒充。
固定外部词典到只读显示资产的转换由翻译库生产，保留来源修订、原文、文件摘要、生成命令和缺译原因；
PoBR 按锁导入产物并接入显示。新增人工补译归回翻译库。按技能 ID 连接时仍核对完整原文与版本，
同名、近似文本或字形转换不算同一来源证据。

### 已登记兼容来源

已登记的兼容 codec 与传奇模板可以保留固定的 PoB2 来源。实际刷新需求出现时，由 RePoE 恢复该次所需的生成工具，
固定来源提交并在 receipt 记录出处，经 owner 的正常发布与采用流程交付；不预排恢复所有旧工具。
这一范围不允许 PoBR 直接从 vendor 生产事实或规则，也不扩展为任意 PoB2 生产来源，不改写已冻结的包。

客户端没有完整的传奇 → 基底／词条／roll／变体关联；传奇保留已登记的兼容模板，客户端只验证可证连接。
完整 `unique_relations.json` 是否进入游戏包与消费者另行评估，不能因候选存在就认定已迁为客户端事实。

## 2. 数据流与导入时机

```text
RePoE 发布 ───┐
              ├─► PoBR 数据锁 ─► 临时导入（按摘要校验、可缓存）─► schema-3 快照 ─► 紧凑发行包
翻译库发布 ───┘                                                        │
                                  CLI／WASM／Web ◄─ GameData／BuildData ◄┘
```

| 场景 | 导入方式 |
| --- | --- |
| 本地实物测试与开发 | `mise run data:prepare` 按数据锁导入到忽略的 `data/<版本>/`；下载按摘要缓存在 `.cache/`，可离线重放 |
| CI | 需要实物数据的作业临时导入；下载缓存只用于加速，命中后仍逐文件校验摘要 |
| 发版 | tag 触发完整验证，发布同次构建的 CLI／WASM／Web 产物；数据随产物分发，不回写 Git |
| 纯 fixture 测试 | 只读声明的合成夹具，不导入 owner 数据 |

默认导入只读取 owner 仓库的精确 Git revision，不读同级 checkout 或可变分支内容。
尚未发布的 owner 交付只能用显式的本地文件参数提供，并且仍须匹配锁中的摘要；这条路径只用于发布前的验证，不能产生正式数据锁。
缺失、摘要不符或未声明的输入直接失败，不回退到旧快照、旧 artifact 或较早的"最新"结果；离线模式只使用已认证缓存。

## 3. 发布与导入契约

- **owner 发布。** v3 路径中，RePoE 在 `facts/<patch>-<n>` 下发布统一事实归档（`repoe-facts-<patch>.zip` 与 GNU 格式的 `SHA256SUMS`）；
  翻译库在 `locale/<patch>-<n>` 下发布语言包（`pobr-locale-<patch>.zip`、`receipt.json` 与 `SHA256SUMS`，包为
  `pobr-build-data-part/v1`、`kind: "language"` 的 STORED ZIP，且正式锁要求 `source.facts` 与所选 `facts` 归档精确绑定）。
  发布方的历史由它自己的 Release 列表承担，PoBR 锁不复制发布索引、序号或描述哈希链。
  历史 `pobr-data-lock/v2` 与 `game/<patch>-<n>` 路径仍由 `data:bump` 与 `build_data.py` 保留用于历史回放：
  该路径要求 `receipt.json` 写明 `target`、`producer`（40 位 `commit`、`dirty: false`）与 `package` 绑定，
  且新游戏快照必须声明 `contract_version`。
- **测试夹具。** 可选的 `test_fixtures` 是 RePoE 保留的 PoBR API 响应样本，与补丁无关：换目标时保留原条目，
  并在条目中记下它们发布时的 `target`（不改夹具或其 manifest）。条目可读旧 `handoff/*` 的 commit + 路径，
  或 Release 附件（`repository` + `tag` + `asset`）；没有条目时跳过夹具导入。
- **宝石说明（契约 1.3）。** 主动、精魂、元技能与辅助宝石的说明：英文源自 RePoE `facts` 并由 v3 的 `tools/pobr-pack`（`projections/gem_descriptions.rs`）投影到快照（历史 v2 由 RePoE Python release job 生成），译文属于语言 owner，
  两边用同一套作用域与 id，Web 的查找、回退与显示规则见 [Web 契约](web-contracts.md#宝石天赋与珠宝规划)。
  - 运行快照的可选成员 `overlay/gem_descriptions.json`（snapshot manifest 里是 overlay domain `gem_descriptions`）：

    ```json
    {
      "_meta": {"schema": "repoe-gem-descriptions/v1", "generator": "…", "facts_manifest_sha256": "…", "game_patch": "0.5.5.5"},
      "scopes": {
        "ActiveSkills.Description": {"<ActiveSkills.Id>": "<英文原文>"},
        "GemEffects.SupportText": {"<GemEffects.Id>": "<英文原文>"}
      }
    }
    ```

    `scopes` 恰好这两个键，每个作用域把 id 映射到非空字符串。只收玩家宝石能到达的行：`GemEffects.SupportText` 的 id 是同一快照
    `overlay/gem_effects.json` 里出现的 `variant_id`（即 GemEffects.Id，只有辅助有文本）；`ActiveSkills.Description`
    的 id 是 `base/granted_effects.json` 里 `id` 等于这些条目 `granted_effect_id` 的记录的 `active_skill`
    （即 ActiveSkills.Id）。客户端文本为空或只有空白的行不写。英文保留客户端原文：`[A]`／`[A|B]` 标记、末尾空格和 `\r\n` 都不改，
    语言 owner 据此逐字节比对英文。标记只有这两种形式（不嵌套，没有 `<…>`、`{…}`），出现别的形式时构建阶段直接拒绝，
    而不是发布显示不了的文本。`_meta` 只作审计（紧凑发行包会去掉它），消费方只读 `scopes`。
    包里没有这个文件表示没有说明（`game/0.5.5.5-3` 之前的历史包），不是错误；引擎不读取它，只校验 manifest pin。
  - 译文在语言包 `i18n/<locale>/display_texts.json`（`pobr-native-display-texts/v1`）的同名作用域
    `GemEffects.SupportText`、`ActiveSkills.Description` 中，id 规则同上，记录为 `[英文原文, 译文原文]`；
    英文与游戏成员逐字节相同才算同一条，译文同样保留原文标记。语言 owner 只写有官方译文的 id、不写 `null`
    （繁中记录明确留空会阻断 zh-TW 回退到 zh-CN），也不写 `origins`（官方文本）。简中缺译时的显示规则见[Web 契约](web-contracts.md)。
    zh-CN 与 zh-TW 同形状（`i18n/zh-TW/display_texts.json`，`locale: "zh-TW"`，均已随语言包分发并按 manifest
    `files` 读取），作用域还可以包括已有的 `MonsterVarieties.Name` 等。
- <a id="item-class-names"></a>**物品类别名称（契约 1.4）。** 英文源自 RePoE `facts` 并由 v3 的 `tools/pobr-pack`（`projections/item_class_names.rs`）投影到快照（历史 v2 由 RePoE Python release job 生成），译文属于语言 owner；这是由 `contract/1.4` 固定的可选显示文本契约，
  不改变既有数值成员。契约版本规则见 [§3.1](#31-数据契约版本)，输入及新成员仍须通过各 owner 的发布审核。
  - 运行快照可带 `overlay/item_class_names.json`，在 snapshot manifest 的 overlay 域登记 `item_class_names`，
    并列出实际成员及 SHA-256。`_meta` 必须含 `schema: "repoe-item-class-names/v1"`、`game`、`game_patch`、`realm`，
    三项目标身份必须与运行快照及所选 facts manifest 相符。`scopes` 恰好只有 `ItemClasses.Name`，其值为稳定 Id 到英文 Name 原文的映射。
    数据取自所选 facts 表 `ItemClasses` 的 `rows[].values.Id`／`Name`；`_row` 是物理行号，不能用作稳定键。
  - 生成前校验全表，包括最后会因 Name 为空而跳过的行：Id 缺失、非字符串、空串、纯空白或重复均拒绝；
    即使重复 Id 对应相同 Name 也拒绝。Name 缺失、`null` 或非字符串均拒绝。Name 为空串或纯空白时跳过，分别计数；
    其余 Id 和 Name 原文保留，不 trim、不造别名。同名不同 Id 全部保留。输出按稳定键排序并确定性编码。
  - v3 路径由 `pobr-pack` 编译收据记录所选 `facts` 与输出摘要；历史 v2 路径的 provenance 由 RePoE 旁置生产收据固定：所选 facts manifest、表路径／字节数／SHA-256、原来源链及状态、历史 facts producer 及实际 commit／dirty 与跳过计数。历史 producer 和来源状态不得改写为新生成器身份或升级为已接受。
    成员本身无需嵌入整个输入锁。
  - 旧包缺少该文件合法，行为保持不变。语言 owner 生成 `ItemClasses.Name` 时，基于锁定的目标 `facts`（或历史 v2 目标游戏包中已由 manifest 声明并校验的实物成员），
    只接受稳定 Id 存在且源英文与目标英文逐字相等的记录，不能把 Id 当英文，也不能用源表反造目标映射。
    译文写入 `i18n/<locale>/display_texts.json` 的同名作用域，值为 `[目标英文原文, 译文原文]`，两者均保留原文。
    新增成员或英文匹配不赋予来源发布资格，也不认证未知的源补丁／服别。
- **宝石显示补译。** 语言包可在 `display_texts.json` 的 `PoBR.BaseItemTypes.Name`、
  `PoBR.ActiveSkills.Description` 和 `PoBR.GemEffects.SupportText` 中附带经复核的补译。
  客户端译文优先。补译按稳定 ID 和完全一致的原文匹配，仅供展示，不能用于导入时反查宝石。
  指令宝石没有自身说明时，`PoBR.Command.ShortDescription` 按宝石变体 ID 提供关联技能的英文短说明及译文。
  关联由语言包按 facts 摘要锁定。多个变体不一致时不显示短说明。
- **职业及装备显示。** 职业和升华名称按当前游戏数据的英文与身份核对。物品原文含单一
  `Base Type Id` 时，`localizeNamesDetailedJson` 的 `base` 请求可传 `id`；
  基底 ID 和名称必须同时匹配。不传 ID 时，同名基底须有一致译名才可采用。
  `Grants Skill:` 和 `Grants Skill: Level` 的补译只用于显示，技能名按完整名称和宝石基底核实。
  原文、物品词缀、技能身份及计算不因显示语言而改变。
- **寻址。** Release 产物按 `repository` + `tag` + `asset` 下载（匿名 HTTPS；私有仓库设
  `POBR_RELEASE_TRANSPORT=gh` 用 `gh` 的登录），按锁中的字节数与 SHA-256 校验后按内容缓存。
  已锁定的旧 `handoff/*` 产物继续按 40 位 commit SHA + 路径浅拉取；这些 tag 保活被钉住的 commit，不得删除或移动，
  owner 合并包含被下游钉住 commit 的 PR 时用 merge commit。锁中不写分支名。
- **唯一数据锁。** [`pipeline/data.lock.json`](../pipeline/data.lock.json)（当前为 `pobr-data-lock/v3`）是 PoBR 唯一的数据输入声明：
  目标游戏／补丁／服别、语言、`inputs.facts` 与 `inputs.locale` 的 Release 附件 pin、固定不可变的 `compat_seed`，
  以及可选的 `test_fixtures`。v3 活动锁不再把由 `tools/pobr-pack` 与 `rules/` 派生的 `snapshot_manifest`、
  `runtime_identity`、`release_id` 写入 Git（活动 v3 锁拒绝携带派生输出 pin；历史 `pobr-data-lock/v2` 锁仍支持回放，历史不可变发版 tag 仅在 `patch:status` 局部读取），
  避免规则与编译器 PR 在锁文件上串行冲突。
  待采用的新输入先写入审阅锁 [`pipeline/data.lock.v3.json`](../pipeline/data.lock.v3.json)，严格回放后由 `mise run data:adopt` 晋升至活动锁
  （历史 `pobr-data-lock/v2` 锁仍由 `mise run data:bump` 与 `build_data.py` 支持回放）。
- **快照 manifest 与准备回执。** v3 下由 `tools/pobr-pack` 根据锁定的外部输入与受控 `rules/` 编译出完整 schema-3 `data/<patch>/manifest.json`
  （含 `contract_version`、`languages` 与全部游戏及 `i18n/**` 成员的 SHA-256）和精简 Web 包，
  `data:prepare` 逐项校验输出完整性并写入忽略的 `data/<patch>/generated/prepared-receipt.json`
  （记录 `lock_sha256`、`compiler_inputs_sha256`、`snapshot_manifest`、`runtime_identity`、`release_id`）；
  下游测试、L2、打包与 CI 恢复据此核对本地快照与当前锁、规则及编译器源码是否一致。
  历史 v2 路径仍按 owner 组合 manifest：游戏快照只列游戏成员，由 `build_data.prepare` 并入语言包的 `i18n/**`
  并推出 `languages`，拒绝仍列 `i18n/` 或写 `languages` 的旧快照（`game/0.5.5.5-1` 及更早）。锁的 `locale` 可以是任何语言标签（`zh-CN`、`ja`、`pt-BR` 形状），
  只要语言包提供该语言；加语言不需要改 PoBR 代码。
- **身份。** schema-3 `manifest.json` 列出全部运行文件及 SHA-256，未列出的文件视为不存在；
  `GameData::identity()` 标识快照、共享覆盖层和有效 patch，并进入计算结果的 `provenance`。
  完整快照与紧凑 release 是不同投影，身份分别记录，不能互换。
- **回滚。** 回滚单位是完整数据锁：恢复上一份已验证的锁字节，恢复后核验身份，不能只回退版本目录或 `CURRENT`。
  回退目标必须仍被当前代码接受（契约版本、按 owner 组合的 manifest），所以 `game/0.5.5.5-1` 及更早的锁不能作回退目标。
  用户 `patch/` 是单独的本地覆盖身份，回滚后重新校验，不兼容时拒绝该数据锁并保留原文件。
- **owner 代码。** 需要运行 owner 提供的生成或校验代码时，只按 pin 取回声明的文件并校验字节；
  运行包不携带这些代码，收据保留其身份。

### 3.1 数据契约版本

`base/passive_tree_meta.json` 的职业记录可带 `integer_id`，由当前补丁 `Characters.IntegerId` 提供。PoB 分享码中的 `Spec.classInternalId` 使用这个数字，`ascendancyInternalId` 使用升华的字符串 ID。职业列表按名称排序，不能用数组位置代替职业编号。缺少此字段时不会从列表位置推断编号。

数据包里的运行 JSON 由 `pobr-data` 的类型定义，`pobr-gamedata` 读取；两边对"一个包是什么意思"的约定
用 `pobr_data::CONTRACT_VERSION`（`crates/pobr-data/src/lib.rs`）表示，当前为 **1**。

- **何时加 1。** 数据包所含任一序列化类型发生不兼容变化，或加载器对已有字节的解释改变：字段改名、删除、
  改类型、由可选变必填、枚举拼写改变、已有取值含义改变。只新增可选字段（`#[serde(default)]`，旧包里缺失、
  缺失时含义与以前一致）不加 1。加 1 的 PR 同时更新本节与测试。
- **manifest 声明。** 快照 `data/<patch>/manifest.json` 的顶层字段 `contract_version`（整数）记录生产方构建时
  依赖的契约版本。加载器先单独读取这个字段，再解析完整 manifest（契约不同的包即使外壳形状已变，也报告契约不符）：
  声明了且不等于本构建的 `CONTRACT_VERSION` 就拒绝加载，错误信息给出两个数字，并提示在 `pipeline/data.lock.json`
  换用按本契约构建的数据包；schema 3 的 manifest 未声明也拒绝（锁定的 `game/0.5.5.5-2` 起每个包都声明它）。
  `contract_version` 不进入 `GameData::identity()` 的指纹；
  紧凑发行包（`pipeline/runtime/runtime_pack.py`）与重新封存（`data_snapshot.manifest`）原样保留这个字段，
  浏览器里的加载器同样检查。
- **采用新数据。** `build_data.prepare`（`data:prepare`／`data:update`）要求锁定的快照 manifest 声明的
  `contract_version` 等于 `crates/pobr-data/src/lib.rs` 里的 `CONTRACT_VERSION`，没有例外。
- **tag 约定。** tag 名为 `contract/<n>.<m>`：`n` 等于 `CONTRACT_VERSION`；`m` 是同一契约内的增量修订，从 0 开始
  （`contract/1.0`），用于数据仓库应当产出的新可选字段、可选文件或作用域，或 `pobr-data` 里供数据仓库调用的
  辅助代码修正（如 `pobr_data::text`）。契约加 1 时 `m` 归零。两者都不可移动、不删除。tag 打在 master 上
  "`pobr-data` 已完整包含该契约修订"的那个提交上——不一定是引入版本号的 PR 的合并提交，修订依赖的改动全部合并
  之后再打；只定义可选文件或作用域、不需要 `pobr-data` 代码的修订，在定义它的文档合并后即可打，数据仓库也不必
  为它升级依赖。只改引擎、不改契约的提交不需要 tag，数据仓库也不需要跟进；增量的契约改动打下一个 `.m`。数据仓库把 `pobr-data` 依赖固定在
  它需要的最新 `contract/<n>.<m>` 上。旧的 `engine-crates/<日期>` tag 不再新建，已有的保留不动。
- **修订记录。** `contract/1.0`：首个契约 tag。`contract/1.1`（RePoE 的 adapter 当前固定于此）：新增可选字段
  `base/game_constants.json` 的 `game.base_maximum_rage`（游戏常量 `BaseMaximumRage`，缺省 30）与可选文件
  `base/active_skill_types.json`（`active_skill_types/v1`，客户端 `ActiveSkillType` 表，按行序给出技能类型名与
  1 起的序号；`GameData` 为每个快照构造独立的 `SkillTypeTable`，保留具名常量的引擎位，并诊断缺失的具名类型）；
  天赋节点原生 stat 包里有引擎不认识的 stat 时按没有包处理（数据仓库因此可以给全部符合条件的节点发包）。
  引擎不内嵌技能类型名表：契约 1 的包必须带
  `active_skill_types.json`，引擎只认得自己具名常量（`SkillTypes::ATTACK` 等）的名字，其余名字由各快照的表解析；最大怒气读 `game.base_maximum_rage`。
  `contract/1.2`：`i18n/<locale>/stat_lines.json` 的行可带可选 `origin`
  （`"agent"`／`"human"`：翻译仓库自己的补译；缺省、`null` 或 `"official"` 为官方或历史词典）；
  其他取值按 `agent` 读取，这一行照常可用但不算官方，也不会让整个文件失效。
  整条回退链的官方模板排在全部补译之前（各自保持链与文件顺序），同一匹配渠道内官方优先（锚点更长的补译也不例外）；
  更具体的整行模板（数值桶，范围显示行连同其去掉括号的桶）先于通用的字符串模板，翻译库保证补译行不与官方行同英文，
  所以补译行只填空缺。`display_texts.json` 可带可选顶层 `origins`，见[Web 契约](web-contracts.md)。
  `contract/1.3`（打在定义它的 #322 合并提交上）：游戏包可带可选文件 `overlay/gem_descriptions.json`（英文宝石说明），
  语言包 `display_texts.json` 可带作用域 `GemEffects.SupportText`、`ActiveSkills.Description`，另有新的
  `i18n/zh-TW/display_texts.json`，定义见上文"宝石说明"。这是新增的可选文件与作用域：缺失时含义与以前相同
  （没有说明），已有类型、字段和加载器对已有字节的解释都不变，所以 `CONTRACT_VERSION` 不加 1，与 1.1 新增
  `base/active_skill_types.json` 同类。`pobr-data` 没有新类型：引擎不读这个文件，v3 下由 `tools/pobr-pack` 直接从 `facts` 投影生成（历史 v2 由 RePoE Python release job 生成，adapter 无需新契约代码，固定在 `contract/1.1`）。
  `contract/1.4`：可选文件 `overlay/item_class_names.json` 及语言作用域 `ItemClasses.Name`，定义见
  [物品类别名称](#item-class-names)。旧包缺失时行为不变，`CONTRACT_VERSION` 保持 1；本修订仅定义显示成员，v3 下同样由 `tools/pobr-pack` 直接投影生成（历史 v2 无需新增 Rust DTO／API 或升级 adapter 的契约依赖）。
- **快照编译一侧。** v3 下由本仓 `tools/pobr-pack` 封存快照 manifest 时直接写入 `pobr_data::CONTRACT_VERSION`（历史 v2 路径中由 RePoE 的 `pobr-data-adapter` 与 release build 按所依赖 `pobr-data` 的 `CONTRACT_VERSION` 写入），不手写；契约加 1 时同步更新消费加载器并重新编译快照。

## 4. 存储边界

| 内容 | 位置 | Git |
| --- | --- | --- |
| 代码、契约、数据锁、审阅锁、消费范围接受决定 | `crates/`、`tools/`、`pipeline/` | 跟踪 |
| 常青领域策略、引擎预设与自有规则 | `rules/`、`data/overlay-common/` 中的自有文件（`local_mods.json`、`special_mods.json`） | 跟踪 |
| 活动版本标记 | `data/CURRENT` | 跟踪 |
| 小型合成夹具 | 各 crate 与工具的 `tests/fixtures/` | 跟踪 |
| 运行快照 | `data/<版本>/` | 忽略 |
| 其余共享覆盖文件（编译/导入产出） | `data/overlay-common/` 中的非自有文件 | 忽略 |
| 下载缓存、候选与报告 | `.cache/` | 忽略 |
| Web 同步数据与导入的测试夹具 | `web/public/data/`、`web/src/fixtures/` | 忽略 |
| PoB2 参考检出 | `vendor/` | 忽略 |

- `pipeline/imports/check_data_ownership.py` 只允许 `data/` 下跟踪 `CURRENT` 和自有共享规则（v3 由 `pipeline/runtime/v3_lock.py` 的 `OWNED_SHARED` 指定，v2 读取锁的 `shared_files`），并校验 `rules/common/` 与 `data/overlay-common/` 中的自有规则逐字节一致。
- 导入后工作树必须保持干净；出现未忽略的新文件，说明忽略规则漏项或脚本写错了位置，应当失败。
- 发布产物可随应用分发，但不因此成为 Git 内的数据副本；PoBR 自己的 artifact 也不能替代外部事实或语言库。
- 未接受的领域候选与漂移报告不能封存为运行包，也不进入发布的 `data/`。
- 已移除的快照不改写 Git 历史，也不作生产回退。调查报告与机器测量放在 `.cache/` 或仓库外，不作为来源锁。

## 5. 更新、采用与发布

本节是规则；新补丁、只换语言、发版与回退的操作步骤只写在 [RELEASING.md](../RELEASING.md)。

1. **owner 生产。** RePoE 发布 `facts/<patch>-<n>`，翻译库发布 `locale/<patch>-<m>`，各自运行完整检查后发布不可变的 GitHub Release。PoBR 不直接解码游戏客户端。
2. **审阅锁与改锁。** 新发布先由 `patch:sync:pr` / `patch-sync-pr.yml` 更新单文件审阅锁 [`pipeline/data.lock.v3.json`](../pipeline/data.lock.v3.json)
   并经 `candidate` 作业验证；合入后再用 `patch:sync --lock pipeline/data.lock.v3.json --fetch --strict --verify-display --verify-l2` 严格回放，
   运行 `mise run data:adopt <replay-dir>` 核验回放收据与全部输出后，将纯输入 v3 锁原子写入
   `pipeline/data.lock.json`、`data/CURRENT` 与受影响的 `web/src/lib/configGameRelevance.json`（历史 v2 锁仍用 `mise run data:bump`）。
   当前发布情况与阻塞项见[数据现状](data-status.md#发布与采用)，执行前提见 [RELEASING.md](../RELEASING.md)。
   PoBR 不自动采用 owner 发布；owner 尚无完整新发布时保留现有默认。
3. **验证。** 候选在精确 head 上通过 PR gate 和 Full gate：完整快照按锁编译并校验摘要、
   同次生成的紧凑发行包由 `runtime` 作业与 Rust 编译器产出的 `release_id` 交叉核验，以及同次构建的 WASM 消费该包。生产锁 PR 自动运行完整 CI，
   包含普通 Web 流程的冒烟 E2E（[开发工作流](development-workflow.md)）。
4. **采用。** 采用就是合并第 2 步的采用 PR：数据锁只经受保护的 PR 改变；编译得到的 `snapshot_manifest`、`runtime_identity` 与 `release_id`
   由 `prepare` 写入运行摘要、由 `runtime` 交叉核验，并在发版 tag 的 `wasm-size.json`（含于 `SHA256SUMS`）中随不可变 Release 留痕。
   `data:update` 不是采用路径：它只在本地按另一份锁准备候选或显式选择（回退演练、多版本实测），并携带期望的旧身份做 CAS，
   见[锁驱动的本地选择](../pipeline/runtime/locked-update.md)。
5. **发版与部署。** 数据采用与发版分开：bump PR 不升版本，锁变化合并到 master 只运行完整 CI，不部署网站。
   发版是单独的升版 PR，发布 master 上当时已有的数据与代码；合并后在该提交推送稳定 `v0.x.y` tag，
   release workflow 重新运行完整验证、发布同次产物并部署（[发布与部署](development-workflow.md#发布与部署)）。

每次失败都保留上一套已验证数据。不用版本字符串、源码合并日期或部分新表冒充完整更新；
翻译未变化时可复用旧修订，不为每个补丁制造空提交；数据修复不要求同步升级引擎，除非 schema、语义或消费者行为改变。

## 6. 来源规则

- 自有 RePoE 的主导出链是**解析官方客户端资源**（PyPoE 与社区 dat-schema），不是读取服务端数据库；
  没有证据表明它掌握服务端公式或隐藏规则，schema 与字段命名也需要验证。
- 上游 RePoE 的描述模块会实时请求交易 API。自有 RePoE 将纯客户端描述导出与可选交易关联分开：
  默认不联网，交易关联只读显式固定的响应快照，并记录 URL、服别/语言、采集时间与摘要
  （见 RePoE 的 [stat_translations 契约](https://github.com/ackness/repoe/blob/master/RePoE/docs/stat_translations.md#poe2-offline-trade-candidates)）。
  文本匹配只产生候选，trade ID 不冒充游戏 stat ID。
- 上游的已发布 JSON 未固定 RePoE/PyPoE revision，版本发现与导出分别查询资源地址；
  我们固定一次发现结果和实际输入，不凭 `exported-version.txt` 宣称可重放。

| 需要的数据 | 主来源 | 补充与核对 |
| --- | --- | --- |
| 表内 ID、数值和关系 | 对应补丁的官方 CDN 资源或同补丁本地客户端，由自有 RePoE 导出 | 固定社区原始表可作过渡输入；另一路解码抽查关键字段 |
| 天赋图成员、拓扑和布局 | 客户端 PSG、被动定义与替换表 | GGG 官方 skilltree-export 核对布局、文本和关系；精确补丁未确认时只作旁证 |
| 描述、继承属性和对象定义 | 客户端 CSD、`.it`、`.ot` 等资源 | 官方文本、维护中的社区解析工具与具体游戏观测 |
| 客户端未完整公开的内容 | 有出处的有限策展与游戏证据 | 官方 patch notes、受控实测；PoB2 只作交叉核对 |
| 交易目录和描述关联 | 官方 API 的固定原始响应快照 | 不把采集时间当游戏补丁 |
| 简中词条和术语 | 自有翻译库及经核实的国服资源 | 保留每条来源与歧义；不以繁转简冒充国服译文 |

官方公开 API 只用于其支持的功能；GGG 的数据导出说明只把天赋树列为 PoE2 游戏数据导出的例外，
客户端字节与官方支持的数据接口是不同的来源类别。第三方网站只有来源、版本、许可和接入方式明确时才进入候选，
同源转存不增加独立证据。旧补丁资源可能不再可下载，因此原始输入、schema 和导出工具的可核实归档属于持续维护能力；
不能用最新资源贴旧版本标签。

## 7. 身份与目标结构

目标按领域组织，而不是按"来自哪家工具"组织：物品与词缀、技能与品质、天赋与珠宝、角色与召唤生物、
描述与本地化、规则与场景、兼容映射。复用现有类型、快照和加载器，逐域调整；目录改名不算完成架构统一。

- **主键**：优先使用游戏稳定字符串 ID；表行号只用于本次导出的外键连接。树 graph ID、定义 ID、交易 stat ID、PoB 编号各自保留，不能互换。
- **stat**：保留原始 stat ID、数值、缩放单位和来源，读取全部实际 stat 槽并正确连接外键；不能只剩英文描述再反推数值，也不为已发现节点手填数值。
- **关系**：显式表达 gem→effect→stat-set→等级/品质、item→base/mod/augment、召唤技能→实体→技能/成长等关联。
- **条件**：对象、技能分支、装备部位与条件作用域随数值保留，不能扁平化为全局加成。
- **树**：区分"被动定义存在"和"该补丁的图内实例存在"；节点、替换、别名、拓扑与几何属于同一树身份。
- **语言**：稳定 ID 与显示模板分开；缺译回退不改变计算身份。翻译库主表以完整交易 ID 加英文分支为键，trade ID 与游戏 stat 的对应只在证据充分时建立。
- **状态**：区分未知、缺失、不适用、尚未支持与已验证，不统一默认成 0、空列表或不生效。

一份包同时标识游戏、服别、客户端补丁、树修订、领域 schema、导出与适配版本和翻译修订；
同一客户端补丁可以因数据修复产生新修订，但不能覆盖既有发布物。国际服与国服的数值差异以实际输入核对，
未核实的国服资源明确标记验证边界。

技能分支迁移须同时覆盖选择与规则查询。构筑模型与 `pobr_rules::skill_env`（`crates/pobr-rules/src/skill_env/`）的 `stat_set_index` 仍是 PoB 构筑码的
1-based 兼容编号（`BuildData::select_stat_set` 经 `StatSetDef::vendor_set_index` 选择），既不是表行号也不是原生分支 ID。
目标是在导入边界经固定兼容映射解析为 `GrantedEffectStatSets.Id`，内部选择、等级数据和自有规则按此查询，
导出时再还原；辅助、buff 与未选分支的作用域一并迁移，映射缺失或冲突显式诊断。


品质领域已读取 `overlay/gem_quality_stats.json` 的 `_meta.unapplied_stat_set_scopes`。
字段名保留生产端兼容拼写，内容是原生作用域事实；DTO 同时保留显式生产端排除原因。
作用域位置经基础 DTO 中的主 set／additional set 顺序解析为稳定 ID。
兼容覆盖只提供选择编号与 stat-map key，不改变原生身份或顺序。

空数组表示所有分支，显式缺字段表示未知；旧包无 metadata 时保留原有的 effect-wide 约定。
有效成员可独立生效，未知关系／越界成员通过现有 Compare 记录诊断，详见
[品质语义](mechanics/items.md#宝石等级品质与授予技能)。
这是品质资格消费，不改变构筑导入／导出的 `stat_set_index` 契约。

**筛选原则。** “全”指目标版本 BD 构筑所需的完整定义、数值和关联，不是把全部素材送进浏览器。
原始证据保留；按公开的产品范围选择目录并保留依赖闭包；排除项各有理由；
玩家可遇到但引擎尚不支持的定义保留身份和诊断；历史构筑使用独立历史身份；筛选结果有可审阅清单，数量相同不能证明完整。

## 8. 质量目标与领域退出条件

| 目标 | 验收依据 | 不能代替验收的信号 |
| --- | --- | --- |
| 全 | 目标补丁的定义清单、所有 stat 槽与分支、关联闭包、历史与服别边界；排除项有出处，未支持项保留诊断 | 文件存在、条目数量相近、PoB 已收录 |
| 准确 | 固定原始字节和 schema；关键字段独立核对；转换、单位、作用域和受影响计算有证据 | hash 一致、同源网站相同、只与 PoB 一致 |
| 可用 | 加载后可搜索、选择、编辑、计算、保存和重开；CLI/WASM/Web 契约不变；真实输入的损失可见 | exporter 运行成功、目录可浏览 |
| 规范 | 一套领域 schema、稳定 ID、单位与空值语义、明确的 provenance/版本/服别、兼容迁移 | 换目录名、把 Lua 改成 JSON |
| 高效 | 实测包体、冷加载、峰值内存、首次与非缓存计算和批量换装 | 只测热缓存、只引用 Rust 语言性能 |

容差按字段、显示舍入和目标设备制定，并保留可重跑基线；没有证据时不承诺固定准确率或毫秒目标。
影响受支持输出的来源或数值疑点阻止对应候选激活；目录收录、字段转换和计算支持分别验收。

验收使用[当前赛季构筑](../examples/reference-builds/README.md)，记录解码、导入、计算、未支持诊断和保存后重新打开的结果。
逐项核对装备、技能、辅助、天赋和配置是否保留，列出实际执行数与跳过原因。
同补丁同语义比较迁移前后结果；新补丁的游戏改值、旧参考差异与迁移缺陷分开报告。

| 领域 | 退出旧写入路径的条件 |
| --- | --- |
| 来源与契约 | 新原料与新补丁可持续重放；目标设备的性能预算明确 |
| 天赋 | 文本、几何、armour、资格与语言缺口关闭，范围珠宝与加点消费者通过验证 |
| 技能与物品 | 分支编码、品质作用域、咒符、基底资格与完整传奇关系有证据并经消费者验证 |
| 语义与规则 | parser／config／special、stat 映射、handler 与 buff 上下文按真实输出逐项改为自有依据 |
| actor 与策展 | OT 合并与 `mod_list`、目录策展、完整召唤生物与传奇关系有独立依据，不由物理行齐全推定 |
| 双服与持续维护 | 专用凭据、一次真实新发布的全链演练、浏览器与部署回滚、国服身份与数值、设备性能分别验收 |

同一域验收通过后才退出旧写入路径；每域标明"自主生产""固定社区输入，依赖仍存在"或"仅参考／兼容"。
只有目标范围的再生不再读取或执行 vendor 时，才能宣称该生产依赖已退出；PoB2 oracle 与历史兼容仍可保留。
迁移按依赖顺序逐步进行，每一步保持可运行，不把源格式迁移与大量机制变化混在一起。

## 9. 维护责任与协作

上游是可同步的来源，我们的 fork 是可独立维护的生产者。通用导出修复保持小范围、便于回馈上游；
未合入的修复留在自己的修订中，升级时检查是否仍需要。独立维护还包括 PyPoE、schema 和原始资源可用性：
先固定可用版本，出现实际格式变化再维护窄补丁。原始 stat 的含义与 Rust 规则仍由 PoBR 负责。
RePoE 代码按其许可维护，游戏数据与素材的权利属于 GGG；原始大文件归档与公开产物的可分发范围分别记录。

跨仓交接至少包含：生产者提交、产物摘要与 schema、游戏补丁与服别（未知时明确保留）、改变的字段／关系／语义、
消费方所需变更、已跑检查和未验证范围。源码合并、事实发布、PoBR 采用和活动数据切换是不同动作，
不因上游合并自动执行后续动作。已有来源缺陷应在拥有它的仓库修复，而不是在 PoBR 永久增加无出处的补丁值。

已通过验收的阶段独立提交 PR，逐步合并，不等整个迁移形成一个大 PR；合并不自动启用候选。
被取代的状态在[数据现状](data-status.md)中原地更新，不在本文或其他契约中累积阶段记录。
