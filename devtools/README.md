# devtools — 统一 Python 开发工具包

PoBR 的开发辅助 Python 包，统一承载外围开发与自动化脚本。
应用 CLI（`pobr`）与 WASM 只含游戏计算能力；本包承载开发采集、诊断与数据辅助命令。

## 使用

在仓库根目录直接运行，无需安装：

```bash
python3 -m devtools --help
python3 -m devtools data --help
python3 -m devtools diag --help
python3 -m devtools ninja --help
```

`--help`（包括 `diag`/`data` 各子命令）不需要准备数据、vendor 或编译；
oracle 任务的 `setup:oracle` 准备在参数解析之后执行。

或用 `pip install -e .` 安装为 `pobr-devtools` 后使用 `devtools` 入口（包无第三方依赖，只需 Python 3.11+，在线采集还需要 curl）。

## 命令

| 命令 | 用途 |
|------|------|
| `devtools dev <子命令>` | 仓库开发包装：`targets`、`test`、`lint`、`verify`、`timings`、`build`、`smoke`、`full`、`gate`、`warm`、`vendor` 等（对应各 `mise run` 任务） |
| `devtools data lookup <id 或名字>` | 游戏数据里的技能、stat、基底、天赋节点、传奇（`mise run lookup`） |
| `devtools data diff <A> <B>` | 两个已准备数据版本的语义差异（`mise run data:diff`） |
| `devtools diag diagnose <构筑>` | 一个构筑的导入损耗、参考差异与丢掉的输入（`mise run diagnose`） |
| `devtools diag compare <构筑>` | 一个构筑与固定 PoB2 逐 stat 对照（`mise run compare`） |
| `devtools diag triage` | 全部参与修复的构筑对照参考与固定 PoB2（`mise run triage`） |
| `devtools diag gaps` / `gap` | 游戏文本缺口队列与单行研究卡（`mise run gaps` / `gap`） |
| `devtools diag skills:sweep` | 合成单技能构筑对照两个计算器（`mise run skills:sweep`） |
| `devtools diag accuracy` | 构筑码对照自带参考值（`mise run accuracy`） |
| `devtools diag snapshot:report` / `record` | L2 输出快照报告与重录（`mise run snapshot:*`） |
| `devtools ninja benchmarks` | 从 poe.ninja 当前公开索引采集每基础职业一个 WASM 基准 fixture（`base-class-first-v1` 选择，8 个职业，--selection-file 可 replay 钉定的快照与候选） |
| `devtools ninja ascendancy` | 从 poe.ninja 当前公开索引按升华采集参考构筑（`--pick first|last`，排除 examples 已收语料，`--replay` 重放 selection.json） |
| `devtools ninja ingest` | 把 poe.ninja character API 原始 JSON 转成本仓库的标准 fixture（code.txt / decoded.xml / meta.json / stats.json / notes.md） |
| `devtools ci-plan` | PR / push / workflow_dispatch 的变更区域选路单一事实来源（`.github/workflows/pr.yml` 与 `check:pr` 共用） |
| `devtools check-pr` | 推送前本地离线区域检查（`mise run check:pr`） |
| `devtools e2e` | 本地分级 Playwright 运行器（`mise run e2e`） |
| `devtools web-preview` | 本地 Web 预览与 Cloudflare Quick Tunnel 分享（`mise run web:preview`） |
| `devtools data:accept` / `data:migrate` | 换数据后的离线迁移收集与组合验收（`mise run data:migrate` / `data:accept`）；`python3 -B -m devtools.adopt_data` 执行 v3 锁采用（`mise run data:adopt`） |
| `devtools patch:status` / `patch:sync` / `patch:sync:pr` | 跨仓补丁状态只读报告、v3 候选锁隔离回放与单文件审阅 PR 准备（`mise run patch:status` / `patch:sync` / `patch:sync:pr`） |
| `devtools check-docs` | 跟踪文档链接、锚点与过时引用检查（由 `mise run check:workflows` 调用） |
| `devtools translation-coverage` | 游戏文本各语言缺译统计（`mise run i18n:coverage` 与 CI web job） |
| `devtools config-coverage` / `config-relevance` | 配置控件覆盖统计与游戏相关性过滤表生成 |
| `devtools output-coverage` | `pobr-parity pob-keys --json` 对照 oracle 完整输出的覆盖统计 |
| `devtools cache-report` | `.cache/`、`target/` 等本地缓存体积只读汇总（`mise run cache`） |

`mise.toml` 与 GitHub Actions 中的 Python 开发任务直接调用 `python3 -m devtools ...`；
旧的 `devs/scripts/` 重复入口与独立 poe.ninja 包装脚本已收拢移除。
`devtools/dev.py` 实现 Cargo/shell 包装子命令；`diagnose`/`accuracy`/`snapshot`/`mod-audit` 的
实现位于独立的离线工具 crate `tools/pobr-parity`，本包只转发参数并透传退出码。

## 布局与工作树绑定

- `common.py`：跨脚本公共工具（活动数据版本、缓存根目录、`pobr-parity` 路径与构建、语料构筑目录发现、原子 JSON 写入与 PoB2 参考配置读取）。
- `pobcode.py`：PoB2 构筑码编解码与 XML 元数据提取（供 `ninja_api.py`、`ascendancy.py`、`ingest.py`、`compare_build.py`、`skill_sweep.py` 共用）。
- `ninja_api.py`：poe.ninja PoE2 公开索引 wire format（protobuf 字段读取、索引行、类字典）与通用采集原语。
- `benchmarks.py` / `ascendancy.py`：`benchmarks`（性能基准语料）与 `ascendancy`（按升华取样的参考构筑）两种采集流程。
- `ingest.py` 将原始 character JSON 转换为本地构筑。默认写入 `.cache/ninja-ingest/builds`。
- `dev.py`：Cargo / shell 开发命令包装（`targets`、`test`、`lint`、`verify`、`gate`、`warm`、`vendor` 等）。
- `ci_plan.py` / `ci_data.py` / `ci_reuse.py` / `check_pr.py` / `e2e.py` / `web_preview.py`：CI 选路、CI 数据准备/恢复、合并证据复用、推送前检查、分级 E2E 与本地预览。
- `adopt_data.py` / `accept_data.py` / `config_relevance.py` / `data_migrate.py` / `patch_status.py` / `patch_sync.py` / `patch_sync_pr.py`：补丁状态、候选同步、单文件审阅 PR、v3 锁采用、迁移收集与验收。
- `check_docs.py` / `translation_coverage.py` / `config_coverage.py` / `output_coverage.py` / `cache_report.py`：文档、翻译、配置、输出覆盖率与缓存统计。
- `lookup.py` / `compare_build.py` / `triage.py` / `gaps.py` / `skill_sweep.py` / `diff_data.py`：
  诊断与数据差异实现；包内相互直接 import。
- `diagnostics.py`：数据/诊断命令适配层（参数校验、调用者相对路径解析、parity 转发、退出码）。
- `worktree.py`：目标工作树绑定。仓库内运行始终绑定包所在的工作树；普通（非 editable）
  安装的 CLI 从调用者目录向上寻找带 `mise.toml` 与 `pipeline/data.lock.json` 的 checkout，
  因此可以在任一 PoBR 工作树的子目录里使用同一安装。
- `cli.py` / `__main__.py`：唯一 CLI 组装处。
- `tests/`：`devtools` 的离线单元测试套件（由 `mise run check:workflows` 运行）。
