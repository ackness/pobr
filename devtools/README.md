# devtools — 统一 Python 开发工具包

PoBR 的开发辅助 Python 包（按 architecture-v2 04/05 方向收拢外围脚本）。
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

旧的脚本入口（`devs/scripts/fetch-reference-builds.py`、`web/scripts/fetch-ninja-benchmarks.py`、
`examples/demo-bd-test/tools/ingest_ninja.py`、`devs/scripts/lookup.py`、`triage.py`、`gaps.py`、
`compare-build.py`、`skill-sweep.py`、`pipeline/diagnostics/diff_data.py`）是薄转发器，保留原参数与默认路径；
`examples/demo-bd-test/tools/make_fixture.py` 复用本包的 PoB 码解码与元数据提取，其 CLI 不变。
`devs/scripts/driver.sh` 的对应子命令同样原样转发到本包；`diagnose`/`accuracy`/`snapshot` 的
实现仍是 `pobr-build` parity 测试，本包只转发参数与环境变量并透传退出码。

## 布局与工作树绑定

- `pobcode.py`：PoB2 构筑码解码与 XML 元数据提取（`make_fixture.py` 的共享层）。
- `ninja_api.py`：poe.ninja PoE2 公开索引 wire format（protobuf 字段读取、索引行、类字典）与通用采集原语。
- `benchmarks.py` / `ascendancy.py`：`benchmarks`（性能基准语料）与 `ascendancy`（按升华取样的参考构筑）两种采集流程。
- `ingest.py`：原始 character JSON → 原 demo-bd-test 语料 schema 的本地转换。用 `--output .cache/demo-ingest` 将新输出写入临时目录。
- `lookup.py` / `compare_build.py` / `triage.py` / `gaps.py` / `skill_sweep.py` / `diff_data.py`：
  从 `devs/scripts/` 与 `pipeline/diagnostics/` 移入的诊断与数据差异实现；包内相互直接 import。
- `diagnostics.py`：数据/诊断命令适配层（参数校验、调用者相对路径解析、parity 转发、退出码）。
- `worktree.py`：目标工作树绑定。仓库内运行始终绑定包所在的工作树；普通（非 editable）
  安装的 CLI 从调用者目录向上寻找带 `mise.toml` 与 `pipeline/data.lock.json` 的 checkout，
  因此可以在任一 PoBR 工作树的子目录里使用同一安装。
- `cli.py` / `__main__.py`：唯一 CLI 组装处。
