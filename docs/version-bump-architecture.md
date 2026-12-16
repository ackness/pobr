# 数据版本与覆盖层

PoBR 将应用版本、基础库版本和游戏数据版本分开。数据来自 RePoE 与翻译库的固定发布（[数据架构](data-architecture.md)）；版本目录由 `mise run data:prepare` 按锁临时组合，不提交到 Git。本页说明 `data/` 的分层。

数据目录的职责如下：

| 路径 | 职责 |
| --- | --- |
| `data/CURRENT` | 运行时默认使用的游戏数据版本 |
| `data/<version>/base/` | 按锁编译或导入的该版本游戏基础数据 |
| `data/<version>/overlay/` | 该版本的补充、修正与兼容数据（v3 由 `tools/pobr-pack` 结合 `rules/` 与 `compat_seed` 生成） |
| `data/<version>/generated/` | 从固定输入生成的派生数据（`special_derived.json`、`special_vendor.json`；历史 v2 中的 `overlay/stat_id_map.json` 亦属维护资料，不进 runtime manifest） |
| `data/<version>/i18n/` | 独立语言产物的临时运行投影，保留来源和精确身份 |
| `data/overlay-common/` | 两份入 Git 的 PoBR 自有规则（`special_mods.json`、`local_mods.json`，与 `rules/common/` 逐字节同步），以及 `data:prepare` 安装的其余两份共享覆盖文件（`buff_definitions.json`、`high_precision_mods.json`，来自 `rules/common/`）；其余按 `pobr-gamedata` loader 各自读取。PoBR 的十五份构筑配置选项 JSON（`crates/pobr-gamedata/src/domains/config_options/`：14 份 `*_config_options.json` 与 `poe_1_0.json`）与 PoE2 触发规则（`crates/pobr-gamedata/src/domains/trigger_configs.rs`）编译进 `pobr-gamedata` |
| `data/<version>/patch/` | manifest 清单之外的补丁层，镜像版本目录的相对路径 |

<a id="p1-3-version-independent-curated-overlay-dataoverlay-common"></a>

## 共享规则与版本覆盖

源码中的旧标记 **P1-3** 指共享覆盖层约定：稳定的语义规则放在
`overlay-common/`，不随每次数据升版复制。支持按稳定键合并的数据域由版本层覆盖同键，
其余保留共享项；整文件回退的数据域在版本文件存在时使用版本文件，缺失时读取共享文件。
具体选择以 `pobr-gamedata` 各域的加载器为准，不能把一种合并方式推广到所有文件。

## 当前实现与后续工作

v3 路径下 PoBR 按锁下载 RePoE 的 `facts` Release、翻译库的 `locale` Release 与固定 `compat_seed`，由 `tools/pobr-pack` 与 `rules/` 编译出完整快照与紧凑数据包；原始客户端事实与语言包生产仍在 RePoE 与翻译库。
默认构建重放锁；换数据经审阅锁 `pipeline/data.lock.v3.json` 严格回放后由 `mise run data:adopt` 写入生产锁（历史 v2 锁仍保留 `mise run data:bump`），PoBR 不自动采用 owner 发布。
字段／语义和玩家流程的剩余范围统一维护在[数据现状](data-status.md)，不在本页复制阶段待办。

## 开发入口

- 数据版本选择、manifest 校验、身份摘要及快照生命周期见[构筑模型](build-model.md#数据快照身份与会话)。
- 当前／旧版的临时导入及完整身份校验见[构建数据](../pipeline/runtime/build-data.md)；换数据、本地选择和离线的 `mise run data:check` 见[数据管线](../pipeline/README.md)。
- 语言产物由翻译库生成并发布，PoBR 经[数据锁](../pipeline/data.lock.json)导入。锁与 `data/CURRENT` 只由审阅过的采用 PR（`data:adopt`，历史 v2 为 `data:bump`）改变；合并它也不认证来源。
- 历史 Git 树的独立输入包由 RePoE 保存，只用于诊断候选，不能据其旧版本标签切换活动数据。
- 当前工具、缓存和验证范围见[开发工作流](development-workflow.md)。

本页说明当前目录职责；操作步骤和 schema 细节由上述文档分别维护。
