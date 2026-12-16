<a id="change-recipes"></a>

# 常见改动步骤

本文列出常见小改动要改的文件、可选检查，以及交给协调者的集成验证。先按这里操作，
不必从头搜索整个仓库。通用约定见[维护者指南](maintainer-guide.md)，机制规则见
[机制约定](mechanics/README.md)，词条语法见[词条贡献指南](contributing-mods.md)。

各步骤的检查按[验证分层](maintainer-guide.md#验证分层)选择，交付时说明已审阅、实际执行和未运行项。
普通 worker 不必逐项编译，也不要默认启动 parity、CLI、WASM 或整组构筑的分析。
协调者汇总后统一验收，优先远端 CI。Rust、data 或 pipeline 改动合并前须有绿色的自动 `PR integration / Full gate`；
PR 自动检查与 master 合并验证 的职责见[开发工作流](development-workflow.md#ci-的责任与触发)。

<a id="find-what-already-exists-no-compilation"></a>

## 查找已有实现（不编译）

| 要查什么 | 命令 |
|----------|------|
| 一行文本的游戏 stat id、完整原文、来源、逐行使用记录和附近规则 | `mise run gap "<line or template>"`；新 worktree 先设置下文的 `POBR_BIN` 和 `POBR_CACHE_DIR`，避免编译 CLI 或重算记录 |
| 游戏数据里的技能、stat、基底、节点或传奇 | `mise run lookup <id or name>` |
| 哪些代码读取 modifier 名称 `X` | `rg -n '"X"' crates/pobr-calc/src crates/pobr-rules/src crates/pobr-build/src`；常见读取形式是 `named("X")`、`sum(.., "X")`、`flag(.., "X")` |
| 类似文本是否已有规则 | `rg -n -i '<a distinctive word>' data/overlay-common/special_mods.json` |
| 技能 stat 是否已有含义映射 | `rg -n '<stat_id>' crates/pobr-rules/src/rules/skill_stats.rs` |
| 有哪些测试套件 | `mise run targets` |

<a id="add-one-game-line-item-passive-jewel-flaskcharm-text"></a>

## 添加一行游戏词条（物品、天赋、珠宝、药剂或咒符）

1. 按上表查游戏 stat id 和现有读取方。
2. 根据词条选择位置：

   | 情况 | 修改位置 |
   |------|----------|
   | 已有 modifier 名称，只需提供数值或条件 | `rules/common/special_mods.json` 与 `data/overlay-common/special_mods.json`（两者保持逐字节一致） |
   | 技能或辅助宝石 stat | `crates/pobr-rules/src/rules/skill_stats.rs` 的 stat id → modifier 映射，并用其中的 `exporter_rule` 记录来源 |
   | JSON 无法表达的逻辑 | `crates/pobr-rules/src/rules/handlers/` 中的 handler，并在条目中填写 `handler_id` |
   | 能识别，且不影响任何计算输出 | `"mods": []`、`"batch": "S0"` |
   | 能识别，但机制尚未实现 | `"mods": []`、`"batch": "unmodelled"`，用 `source_note` 说明缺少什么计算 |

3. 写入条目：`id`、`pattern`（小写、匹配整行的 Rust 正则）、`mods`、
   `batch`（新人工规则用 `S2`）、`verified: false`、`game_source`（游戏 stat id）、
   `exporter`（PoB2 未实现用 `"absent"`，行为不同用 `"differs"`，相同可省略）和
   `examples`（游戏原文）。`source_note` 记录可追溯的来源或缺失机制。
   下一步会逐条匹配 `examples`，因此它们就是解析回归样本。
4. 协调者在整批规则汇总后先运行 `mise run data:prepare` 刷新本地运行快照与忽略的 `generated/prepared-receipt.json`，再运行 `mise exec -- cargo run -p pobr-parity -- mod-audit --data "data/$(cat data/CURRENT)" --check`
   与 `mise exec -- cargo test -p pobr-parity --test real_data` 校验合并规则与 `examples`。
5. 只有 modifier 名称没有读取方，或读取方需要新行为时，才添加读取代码，并在
   `crates/pobr-calc/tests/<suite>/` 或 `crates/pobr-rules/tests/<suite>/` 最近的现有文件中补引擎测试。需要提前运行时用
   `mise exec -- cargo test -q -p pobr-calc --test <suite> <test name>`（或 `-p pobr-rules`）。
6. 词条引入新的约定、假设或尚未实测的游戏行为时，在对应的
   [docs/mechanics/](mechanics/README.md) 文件写一段说明。与 PoB2 有意不同且已定位到
   构筑数值的情况，写入 [pob2-differences.md](pob2-differences.md) 和
   `devs/scripts/known-differences.json`。

worker 可先提交实现和未运行用例，交接给协调者校验与验收；不手改生成产物。
parity/reference 基线由远端完整 CI 验证，调查性逐行记录和 accuracy 按批次选择。

<a id="add-one-calcs-display-field"></a>

## 添加一个 Calcs 展示字段

1. 数值必须已经存在于 `OutputTable`（`crates/pobr-calc/src/calc/output.rs`），
   或能从计算阶段保留的中间项得到。不要重复计算已有数值。
2. 依次修改：
   - `crates/pobr-build/src/display/catalog.rs`：添加
     `computed("<Id>", Cat::…, Vt::…)` 和 `"<Id>" => output.<field>` 分支；若 PoB2 键名不同或需对账，另在 `tools/pobr-parity/src/pob_keys.rs` 登记映射。
   - 明细：在 `crates/pobr-build/src/display/detail_views.rs` 添加派生公式，并把 id
     加入 `DERIVED_STATS`；公式输入必须能重建结果。也可使用与原计算相同的 ModDb 查询
     提供来源分组。`pobr_build::breakdown::detail::detail_kind` 必须与之对应。
   - 标签：`web/src/locales/<lang>.json` 的 `detail` 命名空间。
   - 不固定 catalog 的条目数。现有检查会验证活动数据版本上的 id 唯一性、标签、数值和明细连接。
3. 添加能验证数值正确、派生输入能重建它的引擎用例。需要提前检查 catalog 时可运行
   `mise exec -- cargo test -q -p pobr-build --test display display_catalog`。
4. 如有未解决的数值疑问，用少量构筑交叉核对 PoB2，并复用已有 parity CLI：
   `target/debug/pobr-parity calculate-build --file <code.txt> --reference-basis --json` 对照
   `.cache/pob2-oracle/<code hash>-<inputs hash>.json` 的 `calcsOutput.<PoB key>`。
   完整 `python3 -m devtools output-coverage` 留给批次验证。

<a id="implement-a-missing-mechanic"></a>

## 实现缺失机制

先按[静态模拟的范围与取舍](maintainer-guide.md#静态模拟的范围与取舍)确认实际需求，
再按上面的步骤实现。依据来自 `data/<version>/base/` 的游戏 stat、常量、词条文本或官方
patch notes，并写入对应[机制文档](mechanics/README.md)。
PoB2（`vendor/`）只用于交叉核对，不引用其行号来解释游戏规则。
所有没有游戏内实测的假设都要明确写出。

<a id="batches-and-the-gate"></a>

## 批量改动与门禁

同一领域的多个条目放在一个分支，依次实现；每项按实际风险选择审阅、编译或测试。
最后一次规则修改后统一运行 `mise run data:prepare`（刷新本地忽略的 `generated/prepared-receipt.json`）、`pobr-parity mod-audit --check` 与 `cargo test -p pobr-parity --test real_data` 再提交，无需改动 `pipeline/data.lock.json`。
若对 `tools/pobr-pack/` 或 `crates/pobr-data/` 做**纯重构**且预期输出快照逐字节不变，因活动 v3 锁不再固定派生输出 pin，请在本地额外运行 `mise exec -- python3 -B -m devtools patch:sync --lock pipeline/data.lock.json --baseline-data data` 核对 `snapshot_byte_identical`（确认零字节漂移）。

协调者汇总多个分支后核对 PR 自动运行结果。
需要本地批次诊断时，在 warm checkout 选择一次门禁：

```bash
mise run check:pr                # 推送前检查当前分支和未提交变更（装了 `mise run hooks:install` 后由 pre-push 自动运行）
mise run ci-status --branch <pushed-ref>  # 查看已触发的检查
mise run gate                    # 按需本地验证，含额外accuracy报告
mise run gate --only core,parity # 修复后只重跑失败项
```

<a id="working-in-a-new-worktree"></a>

## 在新 worktree 中工作

新 worktree 的 `target/` 和 `.cache/` 为空。第一次测试会重新编译依赖；分析工具
（`gap`、`gaps`、`triage`、`compare`、`config:coverage`、`skills:sweep`、
`devtools output-coverage`）默认会准备自己的 CLI，并重算逐行使用记录和 PoB2 结果。
如果确需这些工具或本地编译，再按需复用已有缓存；仅审阅或文档工作不必预热：

```bash
mise run warm /path/to/warm/checkout                         # 首次运行：复制其 target/debug（写时复制，否则 cp -a）
export POBR_BIN=/path/to/warm/checkout/target/debug/pobr-parity  # 分析工具使用现有 parity CLI，不另行编译
export POBR_CACHE_DIR=/path/to/warm/checkout/.cache          # 共用逐行记录和 oracle 结果
```

`POBR_BIN` 运行的是那份 checkout 的引擎。用它读取游戏数据、旧记录和 PoB2 对照值；
本 worktree 的修改由实际选择的检查与集成 CI 验证；复用旧 CLI 不证明新代码已运行。
