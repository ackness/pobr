# PoBR 数据管线（pipeline）

本目录按唯一活动数据锁 [`data.lock.json`](data.lock.json)（`pobr-data-lock/v3`）下载不可变外部输入——RePoE 的中性游戏事实包（`facts/<patch>-<n>`）、翻译库的语言包（`locale/<patch>-<m>`）与固定兼容底表 `compat_seed`——并结合本仓常青规则 [`rules/`](../rules/README.md) 通过 [`tools/pobr-pack`](../tools/README.md) 本地编译为运行目录与精简发行包。

PoBR 不直接解码游戏客户端或生产原始游戏事实。原始 DAT/CSD/PSG 解码与中性 `facts/<patch>-<n>`（以及异步 `china-text/*`）由 RePoE 生产；将中性事实投影为 PoBR 运行时 JSON（含特殊制作目录、天赋树、技能、宝石说明、物品类别名称与策展传奇等）已由本仓 `tools/pobr-pack/` 与 `rules/` 完成（历史 `0.5.5.x` v2 路径曾由 RePoE 的 `tools/pobr-data-adapter` 投影后打包发布）。尚未完全迁源的极少数兼容字段保留在固定 `--compat-seed`（`handoff/rollback-0.5.5.4.2-20261101`）的 3 个文件中（`COMPAT_SEED_FROZEN` 原样拷贝 `generated/special_vendor.json`、`overlay/trade_catalog.json`，以及 `overlay/uniques.json` 兼容底表），不称为已从客户端自主再生。

三仓库职责与存储边界见[数据架构](../docs/data-architecture.md)，当前接入状态见[数据现状](../docs/data-status.md)，
换数据、发版与回退的步骤见 [RELEASING.md](../RELEASING.md)。

## 功能目录

| 目录 | 内容与入口 |
| --- | --- |
| [data.lock.json](data.lock.json) | 唯一活动生产锁（`pobr-data-lock/v3` 纯输入锁）：目标、locale、`inputs.facts` 与 `inputs.locale` 的 Release 附件与 SHA-256、固定 `compat_seed` 及可选 `test_fixtures`（派生输出身份由输入与 `rules/`/`tools/pobr-pack/` 可复现计算，写入忽略的 `generated/prepared-receipt.json`，不入锁；历史 v2 锁仍支持回放） |
| [data.lock.v3.json](data.lock.v3.json) | 单文件审阅锁：由 `patch:sync:pr` / `patch-sync-pr.yml` 更新并经 `candidate` 作业验证，合入后再通过严格回放与 `mise run data:adopt` 晋升至 `data.lock.json` |
| [runtime/](runtime/build-data.md) | 按锁编译／准备运行快照、写入回执与精简发行包（`data:prepare`、`data:pack`）；按另一份锁的本地选择与回退演练（`data:update`，见[锁驱动的本地选择](runtime/locked-update.md)） |
| [imports/](imports/sources.lock.json) | Release 附件与固定 Git 传输、测试夹具导入、数据归属与自有规则同步检查（`check_data_ownership.py`），以及历史 v2 锁工具 `data:bump`；台账仅存消费范围接受决定 |
| [diagnostics/](diagnostics/README.md) | 数据版本差异、描述来源核对与词条审计；不自动采用数据 |

各功能的说明、锁和测试与实现放在一起。Python 从仓库根目录以模块运行，
例如 `mise exec -- python3 -m pipeline.runtime.runtime_pack --help`；日常优先使用上表中保持稳定的 mise 任务。

`data.lock.json` 是唯一的生产数据声明，CI 与本地准备都只读它。
测试夹具只供测试读取，不能代替真实来源或运行验收。

历史来源收据中的路径按记录时的 Git 版本解释，不为整理目录重写原始 pins、命令或接受范围。
临时脚本、报告、下载、测试目录和物化运行包放在忽略的 `.cache/`。

## 活动数据来源与生产

| 域 | 当前来源 | 生产与保留边界 |
| --- | --- | --- |
| 物品基底／词缀／Stat／技能宝石／符文／actor | RePoE 中性 `facts/<patch>-<n>`（客户端 DAT/OT 事实） | 本仓 `tools/pobr-pack` 结合 `rules/policies/` 直接投影到 PoBR 运行 DTO；仅少量策展名单或历史构筑码编号覆盖保留在常青政策中 |
| 宝石品质 | 目标 `GrantedEffectQualityStats`／`GrantedEffects`／`Stats` 事实 | `tools/pobr-pack` + `rules/policies/gem-quality.json` 投影（历史设计说明见[上游品质文档](https://github.com/ackness/repoe/blob/master/tools/pobr-data-adapter/policies/gem-quality/README.md)）；不认证全部细分 scope |
| 词条显示文本与可缩放性 | 目标客户端 CSD 与查表事实 | `tools/pobr-pack` + `rules/policies/stat-descriptions.json` 投影 `overlay/stat_descriptions.json`（global/passive/aura）与 `overlay/mod_scalability.json`；未表达项保留显式诊断 |
| 被动天赋树与珠宝 | 目标 DAT／PSG 事实、天赋树 CSD 与同版本官方树参考 | `tools/pobr-pack` + `rules/policies/{passive-tree,jewel-radii,passive-jewels}.json` 直接投影（退出 `compat_seed`）；`base/jewel_tables.json` 另收录 4 张亲和表（97 条预解析 `affinities`）与 7 张永恒珠宝原始表 |
| 特殊制作目录 | RePoE 打包于 `facts` 的七表中立制作事实 | `tools/pobr-pack` 投影为 `overlay/trade_crafting_sources.json`，保留八槽与未表达原值诊断；来源语言缺失保持 unknown；不代表完整效果或概率 |
| 规则／兼容目录／传奇／翻译 | `rules/common/`（4 份）与 `rules/engine/`（5 份）本仓规则、固定 `--compat-seed` 剩余 3 份文件（`special_vendor`、`trade_catalog` 与 `uniques` 435 件底表，叠加 3 件查表钻石与 `rules/policies/uniques.json` 10 件策展传奇共 448 件）、翻译库 `locale/<patch>-<m>` | 逐项记录来源和适用边界；保留输入不代表全部自主生产，SC 客户端身份与 CN 数值不因中文显示而认证 |

## 来源与 owner 工具

原料来源、采集证据与语言策展归 owner 仓库：游戏侧见 RePoE
[`sources/`](https://github.com/ackness/repoe/tree/master/sources)，语言侧见翻译库
[`sources/`](https://github.com/ackness/poe2-zh-cn-stats/tree/main/sources)。
[sources.lock.json](imports/sources.lock.json) 只保留 PoBR 消费范围的接受决定（shared、compat 两类保留输入），
不认证全部机制、SC 客户端身份或分发许可。PoB2 的测试参考版本独立登记在
[devs/reference-sources.json](../devs/reference-sources.json)。

客户端采集、官方版本发现、DAT 列名与 schema 映射，以及中性事实发布 `facts/<patch>-<n>`（与异步 `china-text/*`）都在 RePoE，
入口见其[客户端资源获取](https://github.com/ackness/repoe/blob/master/RePoE/docs/client/client-sources.md)与
[RePoE RELEASING.md](https://github.com/ackness/repoe/blob/master/RELEASING.md)。
这些步骤不改 PoBR 的锁，也不切换活动数据。活动数据中仍保留的 PoB2 兼容字段（`rules/engine/` 与 `--compat-seed` 3 份文件）按字段的现状见
[与 PoB2 的差异](../docs/pob2-differences.md#数据来源现状与退出顺序)。

## 运行时数据组合封存

运行包的版本文件与共享规则可独立封存并核验，见[运行时数据组合封存](runtime/runtime-bundle.md)。
精简发行包由 `mise run data:pack build` 直接从已准备的快照组装，并与 `data:prepare` 编译写入 `generated/prepared-receipt.json` 的 `release_id`（历史 v2 锁直接比对锁内身份；CI `runtime` 作业强制校验 `--expected-id`）核对一致；
Full CI 在 `prepare` 作业中通过 `prepare-data`（`share` 模式）只编译一次生产快照，下游分片与 `runtime` 通过 `restore` 复用并核验，不重复编译或重跑 owner 生产。

## 词条审计

审计已准备数据中的词条规则，并与固定版本的 PoB2 parser 对照：

```bash
mise exec -- bash pipeline/diagnostics/modifier-audit.sh
```

命令先严格校验完整有效规则，再用完整来源语料对照 PoB2，并与上一份审计比较。
它只做审计：不提取或改写规则，不下载游戏数据、不切换游戏版本，也不修改数值 golden。
没有 vendor 时用 `--offline`，报告明确不含 PoB2 对照。
可用 `--data data/<version>` 指定数据，`--baseline <audit.json>` 指定历史审计。

语料来源包括 StatDescriptions 的稳定 stat ID、装备/珠宝/药剂/咒符词缀、特殊制作词缀、
基底隐式、传奇装备各变体、天赋树，以及中文导入实际输出的英文模板。
数值范围抽取低/高样本，复合描述使用不同的占位值；特殊规则的 `examples` 也进入语料，无法渲染的条目另计数。
这是**解析样本覆盖率**，包含地图和怪物描述，不能当作玩家机制或 DPS 覆盖率。

产物：

- `data/<version>/generated/modifier-audit.json`（已准备的忽略目录）：可重现的完整审计与来源，作为下一次比较的快照；不进入 Web 下载清单。
- `.cache/modifier-audit/<version>/validation.json`：严格校验报告，记录 common / version / patch / derived / vendor 文件的 SHA-256、有效规则顺序和覆盖来源；审计的 `rule_validation` 内嵌同一信息。
- `.cache/modifier-audit/<version>/current.delta.json`：退化、新增缺口、已解决和移除条目。
- 同目录的 `corpus.txt` / `oracle.jsonl`：本次 PoB2 对照的输入与输出。

报告中的 `pobr_gap` 表示 PoB2 完整解析而 PoBR 未完整解析，优先检查 PoBR 规则、枚举、标签映射。
`upstream_gap` 表示 PoB2 也不能完整解析，需查游戏机制并实现对应计算，不能靠空规则消除提示。
`recognized_empty` 单列零 modifier 的规则；有残余文本或丢失条件标签也不计为完整支持。
`no_effect` 是登记为不影响任何计算输出的 S0 规则（`"mods": []`、`"batch": "S0"`）匹配的行，与 `parsed` 一样计为完整支持：从 `parsed` 变成 `no_effect` 不算退化。
没有 oracle 时缺口为 `uncompared_gap`。`mod_names` 便于定位计算消费者，但识别出名称不证明消费者已实现。

每条样本的 `special_rule_id` 关联规则文件来源，`matching_special_rules` 按优先级列出所有候选，多个 ID 表示后续规则被遮蔽。该检查只覆盖样本，不证明任意文本都无重叠。结构化 LIST 等未参与计算的字段在 `non_effective_fields` 单列；现有装备 / 天赋的 `SourceId` 不由规则来源替代。严格校验与合并契约见[维护者规则说明](../docs/contributing-mods.md#7-validate-test-and-open-a-pr)。

以前完整解析的文本退化，或同一来源移除旧措辞后新增无法解析的措辞，会使命令失败。
失败时保留 `.cache` 报告，**不覆盖上一份已通过的审计快照**；新增机制缺口单独列出。
既有示例角色覆盖率及数值 parity 门禁仍独立保留。

PoB2 本身把两层工作分开：`Data/StatDescriptions` 等从游戏数据导出文本，
`Modules/ModParser.lua` 将文本映射到 modifier，`Modules/Calc*.lua` 消费这些 modifier。
PoBR 沿用这个边界：原由 PoB2 转换的解析规则中，`mod_parser_rules.json` 已迁入本仓 `rules/engine/overlay/mod_parser_rules.json`，`special_vendor.json` 保留在固定 `--compat-seed` 中；
PoBR 自有修正维护在 `rules/common/special_mods.json` 与 `data/overlay-common/special_mods.json`（两者逐字节同步），更新数据后自动继承；真正的新机制仍需要实现和数值回归测试。

## 语言数据与宝石说明

语言包由[翻译库](https://github.com/ackness/poe2-zh-cn-stats)生成并发布为 `locale/<patch>-<n>` Release，
PoBR 按锁导入，不在本仓库重新生成、下载词典或跟踪上游 HEAD；运行时不联网取词典。
交易模板、译文、人工补译与 `translation-audit.json` 都在翻译库维护，见[翻译库 README](https://github.com/ackness/poe2-zh-cn-stats#readme)；
翻译问题在那里修正。技能标签、物品结构行及导入语法仍由 PoBR 按上下文解释，不把 UI 文案或计算规则混入词条表。
翻译可用不等于机制已计算：新增英文语料仍由词条审计报告解析缺口。

选定 locale 的显示侧表 `i18n/<locale>/display_texts.json` 随语言包导入，接入普通 Web `translateLines`：
精确来源查询、跨表同名冲突和缺译保留，不改原始构筑文本或计算。审核补译只消费精确绑定的已审核记录，草稿不生效。

宝石说明的英文由 `tools/pobr-pack`（`projections/gem_descriptions.rs`）从目标 `facts` 投影至运行快照的可选成员 `overlay/gem_descriptions.json`（历史 v2 路径随游戏包分发），译文来自语言包
`display_texts.json` 的 `GemEffects.SupportText` 与 `ActiveSkills.Description` 作用域。
Web 的宝石选择器与辅助推荐共用说明面板，按稳定 ID 和完整英文查询译文；没有英文文件时不显示说明。
文件形状与来源约定见[数据架构](../docs/data-architecture.md#3-发布与导入契约)，显示与语言回退见
[Web 契约](../docs/web-contracts.md#宝石天赋与珠宝规划)。

## 固定输入、版本与候选

当前输入只由[数据锁](data.lock.json)声明（编译与导入细节见[build-data](runtime/build-data.md)）；
`data/CURRENT` 只选择本地运行版本。PoBR 不安装表导出工具，也不下载原始索引或导出官方原表；
成功观察到一个补丁号也不能认证全部原料、机制或改变 CURRENT。

```sh
mise run patch:sync --lock pipeline/data.lock.v3.json --fetch --strict --verify-display --verify-l2 --out .cache/<replay>
mise run data:adopt .cache/<replay>     # 把严格回放通过的 v3 审阅锁写入生产锁（历史 v2 锁用 data:bump）
mise run data:version                   # 本地选中版本
mise run data:prepare                   # 按锁编译／导入当前固定目标，写入 prepared-receipt.json，不更改 CURRENT
mise run data:check                     # 离线检查：跟踪数据归属、rules/common 同步，导入后工作树干净
mise run data:pack build --out .cache/runtime-pack   # 从已准备的快照组精简发行包
mise run data:update --lock <另一份锁> --out .cache/update-review   # 只在本地：准备候选或演练回退
```

`data:check` 不联网、不导入：先由 `pipeline.imports.check_data_ownership`（`check` 与 `check_owned_shared_sync`）确认 `data/` 只跟踪 `CURRENT`
与自有共享规则（v3 由 `pipeline/runtime/v3_lock.py` 的 `OWNED_SHARED` 指定，即 `local_mods.json`、`special_mods.json`，并断言它们与 `rules/common/` 同名文件逐字节一致；历史 v2 读取锁的 `shared_files`），
再断言准备后没有未忽略的新文件或被改动的跟踪文件。产物忽略规则集中在根 `.gitignore` 的同一区块。
Full CI 中由 `prepare` 作业通过 `prepare-data`（`share` 模式，复用 `.cache/data-import-downloads` 内容寻址缓存并逐项校验摘要）只编译一次生产快照并输出 `bundle_id`/`runtime_identity`/`release_id`；
下游作业以 `restore` 模式恢复并校验同一快照，再运行 `check-data.sh`。

`data:update` 不改数据锁，不是采用路径：它按另一份锁准备完整候选，或经 `--activate` 与预期 CURRENT
在本地原子选择它（保留隔离的版本／GameData／L2 parity 门禁、失败回滚及同版本目标 patch），见
[锁驱动的本地选择](runtime/locked-update.md)。它不会修改 vendor pin、来源接受、数值 golden 或部署。

schema-3 manifest 封存默认运行字节；维护报告、`generated/prepared-receipt.json` 和本地 patch 不进入玩家包。
完整游戏／语言输入、运行目录与缓存均为临时或忽略内容，不进入 PoBR Git／data artifact refs。

## 扩展 / 升版

新补丁、只换语言、发版与回退的步骤只写在 [RELEASING.md](../RELEASING.md)。v3 主流程的校验规则：

- **审阅锁与正式采用（`patch:sync` / `patch:sync:pr` / `data:adopt`）**：待采用的 `facts/<patch>-<n>` 与 `locale/<patch>-<m>` 先经 `patch:sync:pr`（或 `patch-sync-pr.yml`）写入单文件审阅锁 [`data.lock.v3.json`](data.lock.v3.json)，校验目标一致、`locale` 的 `source.facts` 与所选 `facts` 精确绑定，并由 `candidate` 作业验收。合入后在本地运行严格回放，由 `mise run data:adopt <replay-dir>` 拒绝补丁或 owner 序号降级、核验严格显示审计与零差异 L2，并原子写入纯输入 v3 `data.lock.json`、`data/CURRENT` 与受影响的 `web/src/lib/configGameRelevance.json`。
- **测试夹具**：可选的 `test_fixtures` 是与补丁无关的 API 响应样本；`data:adopt` 换目标时保留既有 pin，条目保留它们发布时的 `target`；缺省时跳过。
- **契约**：`tools/pobr-pack` 封存快照 manifest 时写入当前 `pobr_data::CONTRACT_VERSION`，`data:prepare` 与加载器均严格校验一致。
- **数据派生消费者**：`web/src/lib/configGameRelevance.json`（由 `pobr-pack config-relevance` 与 `data:adopt` 统一生成）与 `examples/output-snapshot.json` 仅在各自规则或构筑计算输出实际变化时随采用 PR 更新，不再因补丁号、`runtime_identity` 或纯输入 v3 锁刷新而机械改写；做法见 [RELEASING.md](../RELEASING.md)；计算语义、vendor 参考与数值 golden 的更新分别维护。
- **新数据域**：在 RePoE 的固定 schema／中性事实导出（`facts/*`）中补齐原始表与补充表；在 PoBR 定义数据类型（[数据契约版本](../docs/data-architecture.md#31-数据契约版本)），在 `tools/pobr-pack/` 与 `rules/policies/` 实现投影与常青策略并验证消费者。采集失败时，固定 `--compat-seed` 中的 PoB2 兼容文件只能作为显式保留依赖，不能静默充当目标补丁的官方事实。
- **历史 v2 兼容工具（`data:bump`）**：`mise run data:bump` 仅保留用于历史 `pobr-data-lock/v2` 锁（对 v3 锁会直接拒绝并提示改用 `patch:sync` + `data:adopt`）；其仍保留双 owner 同步改锁、`repoe-release-receipt/v2` `package` 绑定与 `contract_version` 检查。
