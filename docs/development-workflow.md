<a id="development-and-ci-workflow"></a>

# 开发与 CI 工作流

开发命令是根 `mise.toml` 中的 mise task：`mise tasks` 列出全部，`mise run <task> [参数]` 执行，
任务名之后的参数原样传递。Python 开发与工作流任务直接进入统一 Python 包 `devtools/`
（`python3 -m devtools ...`）；Cargo/shell 包装任务由 `devtools/dev.py` 实现；
run skill 正本在 `.agents/skills/`，`.claude/skills/` 下的同名软链仅保留为兼容入口。
游戏 CLI（`mise exec -- cargo run -p pobr-cli`，二进制 `pobr`）只提供游戏计算命令，不包含任何开发命令。
本文维护构建、测试、缓存、CI、合并与发版机制；验证范围、review 取舍与计算约定见 [maintainer-guide.md](maintainer-guide.md)，
Web 初次准备见 [Web README](../web/README.md)，数据管线见 [pipeline/README.md](../pipeline/README.md)，
换数据与发版的步骤见 [RELEASING.md](../RELEASING.md)。

## 环境：本地统一 mise，CI 使用原生安装 Action

先按 [mise 官方说明](https://mise.jdx.dev/getting-started.html) 安装/更新工具管理器。
本地和 agent 使用当前稳定版 mise；仓库声明最低兼容版本。
`mise.toml` 以 `latest` 请求 Node、pnpm、Python、wasm-pack、actionlint 与 gh 的稳定版本，
提交的 `mise.lock` 固定本次解析的精确版本、下载来源与校验和。
`rust-toolchain.toml` 仍唯一声明精确 Rust 版本、fmt/Clippy 和 wasm target。
本地命令用 `mise run <任务>`，没有命名任务时用 `mise exec -- <命令>`；
不要由每个 agent 临时安装另一套 runtime。CI 可使用官方或受维护的工具 Action，
由 [setup-tools](../.github/actions/setup-tools/action.yml) 校验配置请求与锁文件的绑定后读取精确版本，CI 不安装 mise。
锁项缺失、过时或含糊时直接失败；CI 不自行把 `latest` 解析成另一个版本。
测试套件与临时数据导入使用这些固定版本；只做 stdlib 选路与结果汇总的 jobs 使用 runner Python，
不重复安装测试工具链。host Rust job 不安装 WASM target，纯 Web 检查不恢复 Rust 缓存。

新环境只需一次：

```bash
mise trust
mise bootstrap --only packages,tools,task    # 主机依赖 → 精确工具 → 日常依赖，不编译产品
# 兼容的简短入口；已有环境重复执行同样安全。
mise run setup
```

支持当前 Unix 工具链：macOS 与 Debian/Ubuntu。主机包由 mise 原生 bootstrap 声明，
setup 检查 Git、make、C 编译器；macOS 的 Apple SDK/Command Line Tools 仍由系统提供。
mise 按工具锁安装版本，setup 按 Web 的依赖锁安装包，
不下载浏览器、不编译 CLI、不默认获取大型参考数据。

按工作需要自动准备额外依赖：

| 工作 | 入口与自动准备 |
| --- | --- |
| Web 日常开发/测试 | `mise run web <命令>`，例如 `mise run web test <文件>`；手动验收用 [`mise run web:preview`](#web-本地预览与临时分享) |
| Web 界面文字 | 新增界面语言时，将 `web/src/locales/en-US.json` 复制为 `<语言代码>.json`，翻译各键并设置 `language.name`。在同目录的 `index.ts` 登记后，语言选择器和类型随之更新。`mise run i18n:check` 核对各语言的键集、`{占位符}` 和回退配置。未译完时可在本机用 `mise exec -- node web/scripts/check-locales.mjs --allow-missing`。PR、完整 CI 和 gate 的 Web 步骤均执行检查。界面可在 `language.fallback` 设置回退，游戏文本使用数据包及 `language.gameTextFallback`。 |
| 独立数据 | `mise run data:prepare`按`pipeline/data.lock.json`临时导入固定owner输入；`data:check`离线检查；原料采集、导出与领域生产在owner仓库 |
| PoB2 对照、triage、词条审计 | 对应任务依赖 `setup:oracle`，自动准备固定 LuaJIT commit 与固定 vendor；重复运行复用缓存 |
| 浏览器回归 | `mise run e2e [browser\|smoke\|affected\|default\|release]`（见[浏览器测试](#浏览器测试)）：`browser` 运行 Vitest Browser Mode（无需数据/WASM/dist）；其余层级先检查并按需重建 WASM、同步数据与 dist；缺浏览器时提示 `mise run setup:e2e` |

`setup:oracle` 将兼容的 LuaJIT 暴露到 `.cache/runtime/bin`；mise 将该目录加入 PATH
并配置 vendor 的 `LUA_PATH`，无需各自修改 shell。
默认安装使用固定上游 commit，保留 `POBR_LUAJIT` / `LUAJIT` 显式覆盖的调试用途。
PoB2 的固定仓库与 commit 由 `devs/reference-sources.json` 管理，独立于 owner 包中解析规则
`_meta` 记录的历史 vendor 版本。PoBR 不从 vendor 生成数据；需要 PoB2 解析对照时运行
`mise exec -- bash pipeline/diagnostics/modifier-audit.sh`，没有 vendor 时用 `--offline`，报告明确不含对照。
首次源码构建会自动处理 macOS deployment target；缺依赖的任务失败会给出具体原因。
`mise run status` 只报告工具与数据状态，不下载、不构建。

日常安装遵循已提交的锁文件。显式刷新常用工具时运行：

```bash
mise lock --bump --platform linux-x64,macos-arm64 node pnpm python gh actionlint aqua:wasm-bindgen/wasm-pack
mise install --locked
mise current
```

检查并提交新的 `mise.lock`；这不会修改 npm/pnpm/uv 的依赖锁或历史来源收据。
固定采集解码器的旧虚拟环境保留供证据重放，普通工具升级不隐式重建它。
同一输入下复用已通过检查；只有显式升级工具/依赖时才更新 pins 和 lock。
工具链改动由完整 CI 验证，不把整套产品编译变成日常 setup 前提。

## 日常命令

推送前运行 `mise run check:pr`：复用 `devtools/ci_plan.py` 的区域规则，检查
`merge-base(origin/master, HEAD)` 到 HEAD 的全部变更，加上暂存、未暂存和未跟踪文件；
纯文档改动立即结束。Rust 先检查格式，失败即停，再检查 workspace、对涉及的 crate 及其所有传递反向依赖
运行完整 CI 同样的 Clippy flags（启用所选 crate 的 benchmarks/diagnostics）和测试。
依赖关系从离线 Cargo metadata 读取；`mise run check:pr --plan-only` 只打印区域和包，不执行检查。
仅在干净的 `release/v<版本>` 分支、基于当前 `origin/master`、且恰好只改应用版本、继承该版本的工作区包锁记录和更新说明时，
本地推送前改查离线版本策略、Rust 格式与锁定工作区编译。依赖、工具链、数据、代码或其他文件有变更仍按常规计划检查。
版本 PR 的自动完整 CI、远端标签检查和本地 `e2e release` 全部保留。
涉及自动化契约时，先用实际子进程的 `python3` 检查 `venv` 和 `ensurepip`，避免到最后一步才发现解释器不对。

数据、共享输入及 full 改动检查所有 crate，full 还运行全部本地区域；架构边界改动另执行 `devs/scripts/test_architecture.py`。
Web 运行 i18n（含 `--unused-ui`）、lint（`oxlint`）、类型（本地已构建 WASM 时顺带校验 `tsconfig.e2e.json`）、单测（含真实数据套件 `test:real-data`）、Worker 检查，以及本机已安装锁定 Chromium 时的组件浏览器测试 `test:browser`（缺浏览器时显式打印 `SKIP`），脚本运行离线自动化契约。`*.real-data.test.ts` 套件依赖 `data:prepare` 的快照与导入的 API fixtures，不属于默认 `pnpm test`：全新源码副本无需任何生成物即可 typecheck 与运行默认单测；CI 在 prepare-data 后显式运行两套件。
任务跳过依赖安装、数据下载和远端 tag 校验，使用已准备的依赖、WASM 和 fixtures，缺失时检查失败并显示原因。
编辑中的快速检查用 `mise run check:pr --quick`：Rust 只查格式并对涉及的包运行 `cargo check`（不跑 Clippy 与测试），
Web 运行 i18n（含 `--unused-ui`）、lint、类型与变更文件相关的单测／浏览器测试（`--changed origin/master --passWithNoTests`，含未提交文件），不运行真实数据、Worker 测试与自动化契约；
推送前仍运行完整的 `check:pr`。

可运行一次 `mise run hooks:install`，把 `core.hooksPath` 设为 `devs/hooks`，
pre-push hook 会自动执行上述检查；同一 clone 的所有 worktree **共享此设置**，各自使用本地的
`devs/hooks`。临时跳过可用 `POBR_SKIP_PREPUSH=1 git push`。
旧分支若没有 `devs/hooks/pre-push`，Git 会跳过缺失的 hook，直接推送而不检查。
`core.hooksPath` 会取代 `.git/hooks` 中的所有 hook。
Rust、生产数据和管线 PR 自动执行完整验证。开 PR 后直接查看本次运行，无需再派发 `ci.yml`。
已安装钩子时由钩子执行推送前检查，避免手动重复。

```bash
mise run check:pr                             # Before pushing: changed areas, offline
mise run check:pr --quick                     # While editing: fmt, cargo check, i18n, types, changed unit tests
mise run e2e                                  # Browser: @smoke + specs mapped from the change (see below)
mise run data:migrate                         # Offline migration candidates after data:adopt / data:bump
mise run data:accept                          # New-patch acceptance (see 新补丁验收)
mise run hooks:install                        # Opt in once per clone; shared by worktrees
mise run targets                              # List current suites without compiling
mise run verify build skills support_gating:: # Selected tests, fmt and Clippy
mise run test rules parser mod_parser::       # One integration suite and filter
mise run test item lib                        # Library unit tests
mise run lint build skills                    # fmt and selected Clippy target
mise run build                                # Application CLI only
mise run cache                                # Read-only storage and file counts
mise run gate                                 # Optional local batch validation on a warm checkout
mise run gate --only core,parity              # Rerun only the failed steps
mise run warm <warm checkout>                 # New worktree: copy its target/debug (CoW, else cp -a)
```

### 补丁交接状态（只读）

`mise run patch:status [<patch>]` 汇总 RePoE → 翻译库 → PoBR → 部署的当前证据，不执行采集、构建、改锁、Git fetch、CI dispatch 或发布。
默认调用 RePoE 的 `client:version` 实现观察官方 endpoint，选择其广告补丁号；观察不可用时回退到本地锁，并明确报告未知。显式 `<patch>` 不受广告版本改变影响。第一版只检查 `poe2 / international` 目标。

```sh
mise run patch:status <patch>
mise run patch:status --offline --json
mise run patch:status <patch> --repoe /path/to/repoe --locale /path/to/poe2-zh-cn-stats
```

- `--pobr` 指定要检查的 PoBR checkout，默认是命令所在树；两个 owner 默认在 PoBR 主 checkout 的同级目录，也可显式指定。无需借用另一棵树的数据。
- 在线读取明确仓库的远端 refs、Release 附件元数据、小型 `SHA256SUMS`/`receipt.json`、Actions 记录及两个生产站点的 `/data/manifest.json`。不下载 ZIP，不写下载缓存或报告文件；缺 `gh`、网络失败、缺少本地远端 Git 对象都报告 `unknown`，不隐式 fetch。重复检查末尾再读 refs，期间变化时要求重跑。
- `ready` 仅表示该项描述的元数据/小型收据检查通过；`observed` 是范围受限的观察；`pending` 是确认尚未走完；`blocked` 是观测到不匹配/失败；`unknown` 是证据不足。首个未完成阶段给出下一步提示，**不是自动执行指令**。本地未发布候选及较新的未完成远端 tag 单列，不隐藏已核对的正式 Release。
- 已发布游戏的契约使用 receipt 的 tag/commit/version，本地 adapter 当前依赖另列，不要求追到最高文档修订 tag。游戏/语言的附件及收据 pins 必须相互一致；producer 提交上的声明字节与包 pin 另作核对，本地脏/旧声明单列，不用于推翻正式发布证据。采用状态按远端 master 的锁读取，脏本地锁另列。CI 仅接受精确 SHA 和必需 jobs/steps；PoBR 的完整验证也识别 `pr.yml`/`release.yml` 中的 `Full gate`，不把 `PR gate` 当作完整 CI。
- 应用 Release 的附件除必需名称及 uploaded 状态外，在活动锁为 v3 纯输入锁时还会按 `SHA256SUMS` 校验 `wasm-size.json` 的摘要、`packageVersion`、`dataVersion` 与 `dataRuntimeIdentity`（摘要或元数据错配时 `release` 与 `sites` 均报 `blocked`，远端资产不可达或字段缺失时 `sites` 报 `unknown`）。上线状态绑定最高稳定 v0 tag 的锁和该 tag 的真实部署步骤；站点比较其公布的普通数据清单与期望 `runtime_identity`（历史不可变 tag 从 tag 的 `pipeline/data.lock.json` 读取，v3 纯输入锁从上述经校验的 `wasm-size.json` 读取）。站点没有独立的应用版本 JSON 接口，因此不声称核对了页面版本、页面资源字节或浏览器行为。
- `--json` 向 stdout 输出 `pobr-patch-status/v1`，含观察时间、目标、checkout/远端身份、所选包、分阶段证据和 `first_incomplete`/`next`；`attention` 单列未核验的较新 tag、本地/producer 声明等问题，不因旧的发布链完整而隐去它们。可重定向到忽略目录保存交接。`--offline` 禁止网络及官方观察，远端结论保留未知。报告正常生成退出 0（即使有未知/阻断项）；参数或无法选出目标时退出 2，不能用退出 0 当验收通过。

该报告不替代 owner 发布资格检查（包括 D40）、ZIP 重现、L2 逐行归因、本地 `e2e release` 和发布后的严格显示审计。正式采用及上线仍按 [RELEASING.md](../RELEASING.md) 执行。

基准和手动诊断按需编译，普通测试不编译 Criterion 或八个 WASM 诊断/fixture 生成目标：

```bash
mise exec -- cargo bench -p pobr-calc --features benchmarks --bench mod_db_bench
mise exec -- cargo bench -p pobr-rules --features benchmarks --bench mod_parser_bench
mise exec -- cargo bench -p pobr-build --features benchmarks --bench perform_bench
mise exec -- cargo test -p pobr-wasm --features diagnostics --test perf_timing -- --ignored --nocapture
```

完整 CI 和 `mise run full` 的 Clippy 显式启用 `pobr-calc/benchmarks`、`pobr-rules/benchmarks`、`pobr-build/benchmarks`、`pobr-wasm/diagnostics` 与 `pobr-wasm/wasm`，继续检查手动工具与 WASM 绑定；
日常定向测试不启用基准和诊断 feature（`check:pr` 按受影响包启用对应 feature）。`gen_fixtures` 同样需要 `--features diagnostics`。

小改动的文件与验证选项见[改动配方](recipes.md)；该跑哪些检查由维护者指南的[验证分层](maintainer-guide.md#验证分层)决定，
本节只说明命令。本地 `mise run verify`、`mise run gate` 和 `mise run full` 都是按需工具，
不与相同输入的云端结果固定串联。

短参数 `build` 对应 `pobr-build`，`calc` 对应 `pobr-calc`，`rules` 对应 `pobr-rules`；完整包名也可用。
`lib` 选择单元测试，其他名字选择 `--test <suite>`。不传目标会显示用法并退出。
需要检查一个 Rust 包或明确执行测试时，例如：

```bash
mise exec -- cargo check --locked -p pobr-calc --lib  # Optional; dependencies/macros may still compile
mise run test rules parser mod_parser::              # Runtime assertions when useful
mise run verify build skills <filter>                # Tests, fmt and Clippy for one target
mise run check:workflows                             # Automation contracts; no Rust build
```

### Rust 单元测试与真实数据集成测试

安装 Rust 工具链并缓存 Cargo 依赖后，`CARGO_NET_OFFLINE=true cargo test --workspace --lib` 可在断网环境运行，不需要 mise、`data:prepare` 或生成 Web JSON。需要游戏数据形状的单元测试使用[合成包](../fixtures/synthetic-pack/README.md)；它不是运行时缺数据时的回退包。

真实技能、规则、翻译与运行包断言位于各包的 `real_data` 集成目标，真实构筑仍由 `pobr-build` 的 `skills`、`parity` 等目标覆盖。先在当前工作树运行 `mise run data:prepare`，再以 `mise exec -- cargo test --locked --workspace --test real_data` 运行新增的真实数据套件。缺少发布数据时这些目标会失败，不会以跳过代替验证。完整 CI 每个 Rust 分片先准备锁定数据，再运行按包选择、不限制测试目标的 `cargo test`，因此会同时收集库测试和这些集成目标。

<a id="repository-layout"></a>

## 目录用途

仓库按维护职责组织。先确认文件的读取方，再决定移动或清理；目录名称或文件日期不能证明它已经无用。

| 目录 | 维护的内容 |
| --- | --- |
| `crates/`、`apps/`、`web/src/` | 计算引擎、应用与 Web 源码；Web 的生成输入另见下表 |
| [tools/](../tools/README.md) | 有固定入口的 Rust 工具与 Lua 参考引擎桥接 |
| [pipeline/](../pipeline/README.md) | 数据锁、组合声明、导入/适配程序及其测试 |
| [devs/](../devs/README.md) | 开发/CI 命令、有效基线与 fixtures |
| `rules/` | 常青领域策略、引擎预设与共享覆盖规则（供 `tools/pobr-pack` 编译快照） |
| [data/](data-directory.md) | 活动版本指针与自有规则；完整运行快照按锁临时准备 |
| [examples/](../examples/README.md) | 构筑输入、来源和回归语料；保留仍被动态遍历的组 |
| [docs/](README.md)（含保留出处的早期机制资料 `mechanics/reference/`） | 当前指南与契约 |
| [docs/assets/](assets/README.md)、`web/public/` | README 图片、带来源的界面说明、应用静态资源；不是临时截图目录 |
| `.github/`、`.agents/skills/` | CI 与贡献流程、可复现的代理操作入口 |

下面这些是本地准备物，不随 PoBR Git 提交。它们仍可能是下一次开发或验证需要的输入，
不能将整个目录当作已完成任务的垃圾删除。

| 本地路径 | 用途与恢复入口 |
| --- | --- |
| `target/` | 本 worktree 的编译复用目录；按下文存储决策保留 warm 产物 |
| `web/node_modules/` | frozen Web 依赖；`mise run setup` 准备 |
| `data/<版本>/`、外部 shared 文件、`web/src/fixtures/*.json` | 固定 owner 输入；`mise run data:prepare` 准备当前组合，旧版仅按显式历史锁准备 |
| `web/src/wasm/pkg/`、`web/public/data/` | Web 构建、数据同步与打包准备物；入口见 [Web 安装说明](../web/README.md) |
| `vendor/` | 按 `devs/reference-sources.json` 固定的 PoB2 参考检出；`mise run vendor` 准备 |
| `.cache/`、可选的 `study/` | 临时导入、报告与本地研究；不维护第二份“当前产品说明” |

完成的个人计划和历史收据需要长期保留时，可以移至仓库外的本地归档并保留路径索引；
将有效约定更新到相应指南或测试。归档中的旧进度记录不作为当前状态，公开文档也不链接机器专属的归档路径。

## 缓存与磁盘占用

本地由 mise 提供工具，CI 由官方或受维护的 Actions 安装；两者读取相同的版本声明，
使用同一份 lockfile 与构建配置，各检查按其既定 profile/features 执行。缓存用于减少下载和编译，
不改变应执行的安装、校验和测试。

<a id="storage-decisions"></a>

### Agent 的存储决策

需要本地构建且要创建新的缓存、运行大批检查，或发现空间不足时，先运行 `mise run cache` 与 `mise exec -- df -h .`。
前者不编译、不删除，按目录定位占用；后者查看所在卷的实际剩余空间。
普通小改动继续使用既有定向检查，不增加存储检查门禁。

- 优先复用当前 worktree 的产物；确需新 worktree 时用下文的 warm 预热，
  不为单项修复另建 target，也不让并行 writer 共用可写 target。
- 工具链、profile、features、target 与编译环境改变会产生不同产物；保持日常设置稳定，
  需要诊断或发布配置时才使用对应任务，不为“加速”临时轮换配置。
- 本 checkout 的报告不含其他 worktree、全局 mise/Rustup 安装、Cargo registry/git、
  pnpm store 或编译器缓存。需要时分别查看；`mise exec -- pnpm store path` 可定位包存储。
  写时复制或硬链接可共享数据块，多个目录的统计不能直接相加为独占空间或预计可释放量。
- 清理前确认目录的用途、仍在运行的构建和保留需求。优先处理已结束任务的临时输出、
  确认废弃的 worktree/构建配置；保留有后续用途的编译缓存、发布产物与用户资料。
  全局 Cargo/pnpm 清理和 `cargo clean` 不作为 setup、测试或空间不足时的自动补救。

### 本地复用

每个 worktree 复用一个默认 `target/`。同一 worktree 的会话共用它、串行运行 Cargo，
不按会话、测试或门禁创建 `target-gate` 等副本；不同 worktree 不共享可写 target。
看到 `Blocking waiting for file lock` 时检查已有进程，不再叠加 Cargo。

新 worktree 的 `target/` 为空，第一次测试会重新编译全部依赖。选择空闲、版本兼容的
已编译 checkout 作为来源，在新 worktree 运行 `mise run warm <已编译的 checkout>`，
复制 `target/debug`。优先写时复制（APFS clonefile 或 Linux reflink）：开始时复用数据块，修改时才占用新块。
文件系统不支持时回退为保留 mtime 的 `cp -a`（Cargo 指纹比较 mtime），按实际大小占用磁盘（主 checkout 约 5.5 GB），
并在剩余空间不足两倍时拒绝；不使用硬链接或符号链接，也不复制 `incremental/`。已有 `target/debug` 时不覆盖。
Cargo 复用输入未变的依赖，路径不同的 workspace crate 仍会重编译（实测 Rust 测试套件冷 61 s、预热 42 s）。
WASM 构建和 `target/release` 不预热：WASM 的 LTO 与 wasm-opt 主导耗时，实测冷热都约 90–100 s。
分析工具（`gap`、`gaps`、`triage`、`compare`、`config:coverage`、`skills:sweep`、`devtools output-coverage`）
默认会准备 `pobr-parity`，并把台账与 PoB2 结果缓存在本 checkout 的 `.cache/`。设 `POBR_BIN=<checkout>/target/debug/pobr-parity`
使用已编译的 `pobr-parity`，设 `POBR_CACHE_DIR=<checkout>/.cache` 共用已有缓存（台账按程序内容、PoB2 结果按构筑码与 vendor 失效）。
`POBR_BIN` 运行的是那份 checkout 的引擎，用于读取游戏数据、台账和 PoB2 结果，不用于测量本 worktree 的改动。

根 `Cargo.toml` 的 dev/test 对第三方依赖使用 `opt-level = 3`，workspace crate 保持未优化。
游戏数据快照加载包含 JSON 解析和 SHA-256 校验，依赖优化有助于降低重复加载成本。
依赖首次编译后可长期复用；日常只改 workspace 源码时，无需重新优化依赖。
`pobr-build --test skills` 的当前快照由套件内一个只读 `LazyLock` 共享，修改数据的测试显式 clone，
合成数据 fixture 保持独立。新增此套件测试复用 `crate::test_data()`，不要重复加载同一版本。
日常测试和完整门禁统一使用 `mise exec -- cargo test`，套件内复用快照，同时覆盖 doctest；无需额外安装测试 runner。
规则校验测试用同两次生成结果检查确定性与规则契约。
物品往返测试在同一次语料遍历中检查数量、语义并报告字节差异，不删减原有断言。

根 `Cargo.toml` 的 dev/test 还使用 `debug = "line-tables-only"` 和 `incremental = false`。
前者保留回溯行号，后者停止积累每个 crate 的增量对象图和中间文件。
Cargo 仍按输入指纹复用未变的依赖、库和测试程序；重复相同测试无需重新编译。
修改源码时会重新编译受影响的 crate，关闭增量编译可能增加这一步的耗时。
长期连续编辑同一 crate 时可显式选择 `CARGO_INCREMENTAL=1`，但应保持设置稳定，
避免反复切换产生两组产物。test 继承 dev 配置；WASM 使用独立的 `wasm-release` profile（见下），普通 release 不变。
参见 [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html#incremental)
和 [build cache](https://doc.rust-lang.org/cargo/reference/build-cache.html)。

首次采用新 profile 时，已有 workspace 产物会重新编译一次。
新设置不会删除此前的 incremental、旧工具链或旧 features 产物。
不要把 `cargo clean` 当构建前置步骤；改变工具链、profile、features、RUSTFLAGS 或 target
都会影响缓存复用。调试变量时可临时使用 `CARGO_PROFILE_DEV_DEBUG=2`，
测试使用 `CARGO_PROFILE_TEST_DEBUG=2`，完成后恢复日常设置。

```bash
mise run cache
mise run web build-wasm                   # Verify and reuse unchanged output
mise run web build-wasm --force           # Rebuild through Cargo, without cleaning
```

`cache` 通过离线 Cargo metadata 解析当前 target/build 目录，统计占用与文件数，
细分 host/WASM profile 的 deps、incremental 等目录；同时统计 `.cache`、Web 依赖、
dist、WASM 包和同步数据。不编译、不删除、不跟随符号链接。
支持文件系统时显示分配块大小，否则显示文件字节数；硬链接、写时复制或压缩可能影响与真实占用的差异。
本地 Cargo 配置和 `CARGO_INCREMENTAL` / `CARGO_PROFILE_*` 可以覆盖仓库默认设置。
全局 Cargo registry/git、pnpm store 和编译器缓存另行存储，未计入本仓库的统计。
已配置 sccache 时用 `sccache --show-stats` 查看位置、命中率、占用及上限；
本仓库沿用已有 wrapper，不安装缓存服务或修改全局设置。

`build-wasm` 使用 `wasm-release`：继承 release 并改用 `opt-level = "s"` 体积优化，启用全量 LTO 和单个 codegen unit。
这只影响 WASM 发布构建，不改变日常 dev/test 缓存。

WASM 构建记录校验 Rust 源码、共享配置 JSON、manifest/lockfile、JSON 契约、
工具版本、相关环境/Cargo 配置，以及绑定哈希与实际 schema。
输入和产物未变时跳过 wasm-pack，保留原编译 commit 与 dirty 标记；
缺失、损坏或旧格式记录需要一次正常重建。普通 UI、文档和运行时游戏数据修改不会触发 WASM 重编译；
PoBR 自有的配置选项 JSON 位于 `crates/pobr-gamedata/src/domains/config_options/`（十五份文件：14 份 `*_config_options.json` 含 `enemy_encounter_config_options.json` 与 `poe_1_0.json`），编译进引擎，
随 crate 源码一起计入输入，修改或新增会重新构建；
游戏数据变化仍需 `mise run web sync-data`。

这些设置减少后续产物，并非磁盘配额或自动清理器。`.cache/` 中历史诊断、
发布包以及旧 worktree 仍可能累积；先确认具体目录及保留需求，再显式清理。
脚本不会自动删除发布资产、用户资料或其他 worktree。

### CI 恢复与跳过

Rust 使用 `Swatinem/rust-cache`，按平台、工具链与用途隔离；完整 Clippy 使用 `host-check` 依赖缓存，三个测试分片分别缓存。PR、特性分支手动 CI 与 tag 构建只读 Rust 缓存，避免为不可复用引用消耗 10 GiB 配额；仅默认分支 `master` 上的运行（合并 push、手动运行与定时回归）负责更新。兼容前缀命中后仍由 Cargo 判断需要重编译的内容。
完整 key 命中时不重复保存同一份缓存是正常行为。核查时看恢复 key、命中结果、保存结果和实际构建日志，
不因工作流使用了 cache Action 就认定已经复用。

WASM 另外缓存体积较小的绑定与构建记录，key 直接来自源码指纹和构建输入，不能用 commit SHA
或仅 lockfile 代替；`ci.yml`（`wasm-build`）、`pr.yml`（独立 `web` 与 `candidate`）及 [warm-cache.yml](../.github/workflows/warm-cache.yml)
使用完全相同的 `setup-tools` 输入与 `wasm-bindings-v2` 缓存前缀，避免跨工作流反复重建。命中后 `build-wasm` 仍验证源码、环境、绑定哈希及实际 schema。
CI 的 key 与构建都直接用 Node 执行，避免 pnpm 为脚本注入的临时 PATH 使构建记录每次失效。
真实 WASM 契约、同步数据、站点构建、打包与解包后的真实计算每次照常执行。Rust 依赖缓存还保存 wasm-pack 下载的
预编译 bindgen/Binaryen 工具；固定 LuaJIT 无官方二进制，只缓存源码 pin 对应的可执行文件，
仅缺失时编译。Playwright Chromium headless shell 缓存（`~/.cache/ms-playwright`，`playwright-shell-v1` 前缀按 `web/pnpm-lock.yaml` 分键，仅安装 `--only-shell chromium`）仅由默认分支的 `warm-cache.yml` 与 `data-smoke` 保存，PR 作业只读恢复且命中时跳过安装步骤，不占用 PR 缓存配额。工具安装不使用 `cargo install` / `go install`。
当 PR 合并到 `master` 且 `pr.yml` 复用原 PR 结果跳过 `ci.yml` 时，`warm-cache.yml` 在 WASM 输入或 `web/pnpm-lock.yaml` 变化后独立于 `PR gate` 在 `master` 上刷新上述两份默认分支缓存（直接从 `master` 构建，不复制 PR 产物）。PR 独立 `web` 路径与完整 CI 共用 3 分片 `web-smoke`，并通过 `web/scripts/run-playwright-smoke.mjs` 只把含 `@smoke` 标记的文件交给 Playwright，避免收集非冒烟用例。
按仓库 10 GiB 缓存预算控制存储，不缓存 dist、node_modules、已导入的 `data/<版本>/` 或历史诊断产物。

完整 CI 通过 [prepare-data](../.github/actions/prepare-data/action.yml) 的 `share` 模式只编译一次生产快照。
三个 Rust 分片、Web 构建与浏览器冒烟（`web-build`、`web-smoke`、`data-smoke`）、脚本和运行包验证使用本次运行内的 `prepared-data`，分别核对生产锁字节、生产作业输出的 bundle ID、所有文件摘要、运行身份、契约与独立测试夹具。
缺失或不一致即失败。该产物保留 14 天，过期后需要重跑整个工作流。独立 Web 或脚本检查仍从锁准备数据。
所有路径都执行 `check-data.sh` 核对数据归属和工作树。审阅锁的候选快照与当前生产数据分开验证。

`setup-node` 恢复 pnpm store，不恢复 `node_modules`。相关 job 仍须运行
`pnpm install --frozen-lockfile`，再执行项目脚本；恢复缓存不能替代依赖安装。
PR merge ref 的缓存供该 PR 后续运行复用，默认分支缓存也可供 PR 恢复；
PR 缓存不会反向成为默认分支或其他 PR 的缓存。

同一仓库的 PR 完整通过时，`PR gate` 记录实际测试的合并树和两个父提交。
master 收到合并提交后，按第二父提交查询最近的 PR 运行，核实工作流、仓库、运行结果、两个 gate 和记录的树与双亲。
只有完全一致才复用通过结论。直接推送、多个合并一起推送、外部 PR、缺少证明或查询失败都保留完整验证。
复用只涉及运行结果。发布与部署只用标签工作流自己生成的产物。

项目专属 [.agents/skills/workflow](../.agents/skills/workflow/SKILL.md) 为 agent 提供三仓库分流，并指向各条规则所在的文档。
本页与仓库内的 skill 足够完成日常开发，不依赖贡献者的个人 skills 或委派工具。

## CI 的责任与触发

workflow 负责事件、环境、权限；`mise.toml` / `devs/scripts` 负责命令。
本地按实际需要验证，默认不重复远端集成构建。

| 入口 | 触发与职责 | 成功出口 |
| --- | --- | --- |
| [pr.yml](../.github/workflows/pr.yml) | PR 按整个变更范围自动选择验证，master 核实合并证据 | `PR gate` |
| [ci.yml](../.github/workflows/ci.yml) | 可复用完整门禁、手动 dispatch、每日 19:00 UTC 的 master 回归 | `Full gate` |
| [warm-cache.yml](../.github/workflows/warm-cache.yml) | `master` 上 WASM 输入或 `web/pnpm-lock.yaml` 变化后（或手动 `workflow_dispatch` 于 `master`）异步预热默认分支 WASM 与 Playwright 缓存（不阻断门禁） | 非门禁 |
| [release.yml](../.github/workflows/release.yml) | `v*` tag；校验发布身份、完整验证后发布同次产物并按条件部署 | Release / deploy jobs |
| [patch-sync-pr.yml](../.github/workflows/patch-sync-pr.yml) | 响应翻译库 `pobr-locale-published` 派发或手动 `workflow_dispatch`，校验已发布 owner 资产并准备／更新单文件 v3 审阅锁 PR | 审阅 PR（触发 `pr.yml`） |

PR 比较被测试的 merge commit 与 base parent，包含整个 PR；master 比较 push 的 before/after，
覆盖一次推送的全部提交，重命名按删除和新增两侧处理。PR 无法读取比较基线时快速失败，
不生成绿色空计划；master 首次 push 或缺基线时保守全量。
PR 新提交替换旧运行；master 每个增量 push 独立，后续文档提交不会取消前一次代码验证。
master 的普通 Markdown/文档图片通过事件路径过滤，不创建 CI；fixture Markdown 仍保留触发。
PR 不在 workflow 层过滤文档，以免必需检查永久 pending：只运行轻量选路与成功结束的 `PR gate`。

[ci_plan.py](../devtools/ci_plan.py) 是事件和路径选路的唯一实现：

| 变更 | PR 自动检查 | master push |
| --- | --- | --- |
| Rust、规则、生产数据、构筑输入、共享配置、`web/src/api/{types.ts,generated/*.ts}`、工具链、工作流、未知输入 | 一次 `PR integration / Full gate`，含严格显示审计和 `@smoke` | 核验原结果，无法确认就跑完整集成 |
| 单独修改审阅锁 `pipeline/data.lock.v3.json` | 候选快照的严格重建、L2、显示与浏览器冒烟 | 无生产数据变更 |
| Web | Web 检查与冒烟；`web/scripts/`、`web/public/`、`web/worker-tests/` 与 `web/src/lib/configGameRelevance.json` 另含自动化契约 | 完整集成 |
| 开发脚本 | shell、Actions、Python 和 Node 契约 | 完整集成 |
| 普通文档、模板、说明图片 | 无产品构建，保留稳定 gate；fixture 文本仍视为输入 | 普通文档不触发；其余 inert 输入只报告 gate |

完整 Rust 测试按包分成 build/CLI、WASM、其余库和工具三组并行，保留每个包默认的单元、集成
与 doctest；新 workspace 成员自动进入第三组。`ci-rust-tests.py` 和回归测试保证所有包恰好覆盖一次。
分片 `fail-fast: false`，一个失败不会取消其他组；完整 gate 必须收到所有分片成功才通过。
每个分片用固定 Python 验证并安装同一次运行的快照。
格式、Clippy、WASM 绑定构建（`wasm-build`）、离线 Web 检查（`web-checks`）与快照编译（`prepare`）从零时刻并行启动；
`web-build` 等待 `prepare` 与 `wasm-build` 完成后运行真实数据单测、E2E 类型检查、真实 WASM 契约、Vite 打包、严格显示审计与独立 WASM 打包，
随后 `runtime` 与 3 分片的 Playwright `@smoke`（`web-smoke`，PR）或 `data-smoke`（分支锁变更）并行收尾。
当 PR 的非文档改动完全限定在 `tools/pobr-pack/`（不含 `Cargo.toml`）、`rules/` 或 `data/overlay-common/` 时，
`ci_plan.py` 可跳过离线 `web-checks`（i18n/lint/tsc/vitest/worker），其余真实数据单测、WASM 契约、严格显示审计与 `@smoke` 全部保留；
涉及 `crates/` 时不跳过 `web-checks`（部分 Web 单测直接读取 `crates/` 文件）。产物发布仍等待全部验证。

`PR gate` 要求检测器与每个选中的 job 成功，拒绝失败、取消、缺失与意外跳过。
选中完整 CI 的 PR 不再并行运行内容重叠的单独 Rust、Web、脚本作业。
`Full gate` 要求 Rust、Web、自动化及声明式运行包组合全部成功。组合任务（`runtime`）从已准备的 owner 快照组出紧凑发行包，
校验并物化后由同次运行的 WASM 实际消费；它不切换站点活动数据。fork 和 Dependabot 使用同样的只读、无发布密钥路径；
首次外部贡献是否批准执行由 GitHub 设置决定，执行许可不代表正确性批准。

完整 CI 包括 fmt/Clippy（含基准／诊断／WASM features）、workspace tests/doctest、parity/reference 退步断言、
已准备数据上派生规则的逐字节复现与规则校验、数据兼容、Web 类型/单测/Worker、真实 WASM 契约与打包计算。
缺少 vendor 的项目会明确跳过，不能将其描述为已验收。
它不等同于本地 `mise run gate` 的额外 accuracy 报告和全部本地输入。
自动 PR 的 `web-smoke`（3 分片 Playwright `@smoke`）已包含 [data-bump-smoke.spec.ts](../web/e2e/data-bump-smoke.spec.ts)，同一运行不再单独执行第二次。
`data-smoke` 在 `master` 兜底或分支手动 `workflow_dispatch` 且生产锁变更（或比较范围不明）时单跑该用例。标签和夜间 CI 不跑浏览器。
全量浏览器矩阵在本地运行，详见[浏览器测试](#浏览器测试)。

默认 Playwright 配置（[playwright.config.ts](../web/playwright.config.ts)）不运行带标签的用例，标签定义在
[e2e/tags.ts](../web/e2e/tags.ts)：`@quarantine` 留给界面已改、等待重写或等待决定的用例（目前没有用例使用它），`@extended` 是矩阵中额外的
语言／宽度／同路径变体（英文 1440px 与简体中文 390px 等代表格仍在默认集），或默认运行嫌慢的穷举扫描（如全部配置控件，分成 4 份在不同 worker 上运行）。`POBR_E2E_ALL=1` 连同它们一起运行，
再加 `--grep @quarantine` 只运行隔离的用例（当前为空）；有用例被隔离时修好后去掉标签。产品缺陷导致的失败不打标签，照常报告。
本地 `mise run e2e release` 设 `POBR_E2E_ALL=1` 并 `--grep-invert @quarantine`：运行全部矩阵格，隔离的用例（若有）不运行。
默认配置还给单个操作与导航设 30 秒超时（等待真实 WASM 导入或计算的地方写在显式的 `expect(...)` 超时里）；本地直接运行 `playwright test` 默认 4 个 worker、不录 trace，
`POBR_E2E_TRACE=1` 开启，CI 保留失败用例的 trace。同一 spec 文件的用例也分到不同 worker（`fullyParallel`），一个长文件不再拖住整次运行；
每个用例从全新的浏览器上下文开始，不依赖同文件其他用例留下的状态，确需按顺序在同一 worker 上运行的文件用
`test.describe.configure({ mode: 'default' })` 退出并写明原因。独立真实 WASM 夹具配置（`controls.config.ts`）保持自己的 worker 设置；无需 WASM 的组件浏览器测试放在 `web/src/**/*.browser.test.tsx`，由 `pnpm --dir web test:browser` 在 Vitest Browser Mode（Chromium）中运行。

### 浏览器测试

验收补丁候选时，在已准备 Web 依赖、当前源码的 WASM 包和 Playwright Chromium 的工作树运行 `mise exec -- node web/scripts/test-candidate.mjs <patch:sync 输出目录>`。命令读取候选回执、快照和配置相关性文件，在独立目录构建站点并同步三个 Web 分块。浏览器测试核对实际响应的清单与分块地址，再用真实构筑验证导入、计算、工艺、天赋和重开存档。在输出目录参数后追加 `--smoke` 可在同一候选上运行所有 `@smoke` 用例。v3 候选 PR 的 CI 使用 `--smoke`，不安装当前生产锁。L2 报告缺失或身份错误时立即失败；报告有效但数值有变化时，仍执行浏览器测试，然后将该次候选检查标为失败，保留逐项差异和浏览器日志供审阅。每次结果保存在 `.cache/browser-candidates/`。

`mise run e2e [层级] [--workers N] [Playwright 参数]`（[e2e.py](../devtools/e2e.py)）按层级运行浏览器测试：

| 层级 | 运行什么 | 何时用 |
| --- | --- | --- |
| `browser` | `pnpm test:browser`（Vitest Browser Mode，真实 Chromium + mock 后端，不准备数据/WASM/dist，本机约 15 秒） | 纯 UI/布局/弹窗组件改动，或定位 `*.browser.test.tsx` |
| `smoke` | 只把含 `@smoke` 的约 20 个文件交给 Playwright：每个顶层页面与核心流程一次，真实 WASM，只取代表格（本机约 35 秒） | 任何 UI 改动后先跑；挑选规则见 [e2e/tags.ts](../web/e2e/tags.ts) |
| `affected`（默认） | `@smoke` 加上由变更映射到的 spec（传显式文件列表避免收集无关 spec）：变更范围同 `check:pr`（merge-base 到 HEAD 加未提交文件），映射表在 `e2e.py` 的 `AFFECTED`。仅改动 `*.browser.test.tsx`、`vitest.browser.config.ts` 或 `browserSetup.ts` 时只运行 `browser`（跳过 WASM/数据/dist）；改动的 spec 跑它自己，spec 读取的示例文件跑读取它的 spec；共用样式表跑布局相关用例和独立配置 `controls`，表里没有的 Web 文件仍跑 `default`；引擎、WASM 输入与数据锁跑 calc/import 类 spec；文档、Node 单测和脚本不跑并说明原因 | 日常改动，推送前 |
| `default` | 今天的默认 Playwright 集（不含 `@extended`／`@quarantine`，本机约 8.5 分钟，接近串行用例时间除以 4 个 worker 的下限） | 共享代码（hooks、lib、locales）或大改动 |
| `release` | 先运行 Vitest Browser Mode（`browser`），再运行全部 Playwright 矩阵格（`POBR_E2E_ALL=1 --grep-invert @quarantine`）与独立真实 WASM 配置（`controls`），合并汇总（本机约 12 分钟） | 每次发版前，见 [RELEASING.md](../RELEASING.md#4-发版上线) |

运行前的检查：缺 `node_modules` 时离线安装；缺 lockfile 对应的 Chromium 时停止并提示 `mise run setup:e2e`（默认 headless 仅校验 `--only-shell` 与 CI 一致，传入 `--headed`/`--debug`/`--ui` 时要求完整 Chromium）；仅运行 `browser` 时跳过数据/WASM/dist 检查；
数据锁、manifest、`data/<版本>/patch`、`data/overlay-common` 与 `web/scripts/sync-data.mjs` 的哈希变化
（或缺 `web/public/data`）时，按锁离线校验安装（`build_data --install data --offline`）、检查归属并运行 `pnpm sync-data`，
没变时不再校验；每次都运行 `build-wasm.mjs`，它自己核对指纹、绑定哈希、schema 与构建输入，新鲜时约 0.2 秒直接复用；
源码（含 `src/wasm/pkg`）、构建配置、`VITE_*` 或数据变化、`dist/index.html` 被替换时运行 `vite build`，不重复 typecheck；
哈希记在 `.cache/e2e/inputs.json`；
worktree 的 Rust `target/` 为空时提示 `mise run warm`。无法廉价修复的问题以一行 `STOP …` 给出要运行的命令。
服务器只绑 127.0.0.1：运行器传入由 worktree 路径推出的 `POBR_E2E_PORT`（4200–4999，被占用时顺延），
直接运行 `playwright test` 时用各配置的固定端口；已有服务器只在 `POBR_E2E_REUSE=1` 时复用，否则端口被占即失败，
不会悄悄测到另一个 worktree 的构建。运行器根据可用 CPU 数默认使用 4–8 个 worker（每 4 个逻辑 CPU 对应一个，限制在该范围内），可用 `--workers N` 覆盖。
汇总按套件列出通过／失败／flaky／跳过与耗时；失败时给出报告（`.cache/e2e/runs/<套件>/html`）与截图、trace 目录。
需要 `visual.spec.ts` 的审图截图时设置 `POBR_E2E_SCREENSHOTS=1`（或 `LAYOUT_REVIEW_PHASE`），截图写入 `web/e2e/screenshots/`；失败截图不受影响。
跨平台键盘测试（如粘贴、全选）须用 `ControlOrMeta+...`，避免硬编码 `Control+...` 在 macOS 上失败。

`mise run web:e2e` 仍是直接调用 Playwright 的旧入口，不做上述准备检查。

PR 独立 `web` 与完整 CI 的 `web-build` 作业在作业摘要里打印游戏文本缺译统计（`devtools/translation_coverage.py`）：
每种语言的名词表、词条模板（与英文 stat 描述模板逐字对照）与原生显示文本覆盖率，缺译只报告、不使检查失败；
读不了的表、语言或快照打印为 `unreadable: <原因>`，脚本仍以 0 退出，CI 步骤另设 `continue-on-error`。缺译在 Web／WASM 中显示英文（`translationFallback.test.ts`、pobr-i18n 渲染测试）。

```bash
mise run check:workflows                   # 自动化契约，不编译 Rust
mise run i18n:check                        # Web 界面文字的键集、占位符与语言登记
mise run i18n:coverage                     # 游戏文本缺译统计（按语言对照英文数据；只报告，不失败）
mise run ci feature/my-change              # 手动补跑，先检查远端同分支、同 SHA 的完整 CI
mise run ci-status --branch feature/my-change
mise run full                             # 显式本地 Rust 全量检查，不含 Web
```

`mise run ci` 先按分支和提交查找完整验证，PR 还核对编号与基线。新 PR 更新后 90 秒内尚未出现检查时先等待。
缺少可复用运行时才请求手动验证，查询失败不派发。手动运行不能替代 PR 所需的检查。
计算修复的统计调查由协调者按批次选择；默认完整 CI 已检查 parity/reference 基线，
需要额外 accuracy/triage 报告时再用本地 warm checkout 或相应分析任务。
工作流迁移用 `mise run check:workflows`，无需 Cargo / WASM / E2E。
其 actionlint 1.7.12 尚不认识 GitHub 已支持的 `queue: max`，只豁免该特定未知键错误，
其余语法与表达式检查仍启用；队列语义见 [GitHub 文档](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)。

完整运行输入由唯一的 [`pipeline/data.lock.json`](../pipeline/data.lock.json) 临时组合。各实物消费者显式准备当前版本。
需要复现旧版本时，在独立工作树使用对应的代码和数据锁。`runtime` 作业从已准备的快照组出精简发行包，由同次 WASM 消费，
不把来源大表打进 `web-dist`，也不把完整快照存回 PoBR Git；见[构建数据](../pipeline/runtime/build-data.md)与
[运行时数据组合封存](../pipeline/runtime/runtime-bundle.md)。

## Web 本地预览与临时分享

在要验收的 PoBR worktree 根目录运行。新 worktree 先执行 `mise trust`、`mise run data:prepare` 和 `mise run setup`。

```bash
mise run web:preview                                 # http://127.0.0.1:4173，含本地 Pages Worker API
mise run web:preview --port 4180 --tunnel            # 临时公网地址（默认允许 WeGame 分享导入），需要 PATH 中有 cloudflared
mise run web:preview --port 4180 --tunnel --no-wegame # 仅静态资源的临时公网地址（禁用 WeGame 导入）
```

任务复用[浏览器测试](#浏览器测试)的构建检查，按需准备锁定数据和真实 WASM，不需要安装或运行 Playwright。本地模式复用 Web `dist`。
本地监听只绑定 `127.0.0.1`，端口占用时停止，不会改用别的端口。

`--tunnel` 通过 Cloudflare Quick Tunnel 分享构建，`cloudflared` 会打印随机的 `https://…trycloudflare.com` 地址。链接没有访问控制，只发给需要测试的人。默认提供静态资源并接通该地址的同源 `POST /api/import/wegame`（沿用正式 Worker 的分享链接校验和响应裁剪，不转发 Cookie 或凭据，也不缓存响应），支持粘贴 PoB 构筑码、导入本地文件、导入 WeGame 分享链接、计算和查看装备；如只需纯静态预览，可传入 `--no-wegame`（旧参数 `--allow-wegame` 仍兼容）。市集和托管构筑链接仍请在本地模式或正式站点测试。
公网模式为每次隧道独立构建，读取当前源码、锁定数据，以及 `HEAD` 的静态资源和公开参考构筑。本地补丁、未提交的 `web/public/` 文件和旧的生成目录不会进入这次构建。分享前检查当前源码，避免把私有数据、凭据或构筑嵌入代码。新地址是不同的浏览器站点，不会读取其他地址的本地存档。

测试完在启动终端按 `Ctrl+C`，预览和隧道会一起停止。重启会分配新地址。这个任务不打 tag、不上传 Release，也不能代替发布验收。

## Agent 提交、review 与合并

何时需要独立 reviewer、回归用例或截图，由维护者指南的[验证分层](maintainer-guide.md#验证分层)决定；
本节是 PR 与合并的操作。没有固定审计 JSON、形式上的批准次数、每个 PR 必须创建 issue 或必须换 reviewer 等要求；
机器人和人工审查都不能替代真实运行结果。

[PR 模板](../.github/pull_request_template.md) 提供 Problem、Change、Validation、Remaining limits
的写作提示，不由 CI 强制正文格式。只写实际执行的命令与结果；界面变化按需要给出前后证据，
机制依据以游戏数据/stat ID 为准。draft 可用于提前获得反馈，不把它当作额外流程阶段。

授权合并前用 `gh pr view <N>` 与 `gh pr checks <N>` 核对 PR 当前状态、`PR gate`、冲突及精确的 head/base commit；
对自动完整验证核对同一运行里的 `PR integration / Full gate`。仅审阅锁的 PR 核对 `v3 data lock preview`。
若基线前进，立即同步后续 PR，并检查新的运行。旧提交通过不能证明新提交已验证。
确认无误后再用 `gh pr merge <N> --merge --match-head-commit <head-sha>` 合并。
合并默认用 merge commit，让分支原始提交继续可从 master 到达：review 证据与 `--match-head-commit`
引用的 head SHA 在删除分支后仍能取回。其他仓库引用的 PoBR 提交（`contract/<n>.<m>`）由不可变 tag 保留，不依赖合并方式。
base 更新后的保障取决于已配置的服务端规则和必要复验，不能从本地文件推断 strict 已启用。

## Issue 与自动化维护

Bug 表单收集可复现步骤、版本/数据版本、环境，以及相关构筑码和对照数值；
功能表单问用户目标和能改善的输出，不要求报告者懂内部实现。
构筑输入先删除不愿公开的信息。维护者先查重、确认范围；证据不足时要求具体资料，
确认的缺陷按原因归并，修复只覆盖一部分时用 Refs，不提前关闭整项问题。
游戏数据与翻译问题按[修复归属](../CONTRIBUTING.md#which-repository-owns-the-fix)转到 owner 仓库。
没有证据证明有用的事件模拟不自动进入实现，遵守静态模拟范围。

Dependabot 每日分组检查 Actions 更新；Cargo、Rust toolchain 与 Web 每月检查。
当前 Action 使用经核对的最新稳定标签。依赖与工具链改动按上方的 PR 路由验证。
没有自动合并或按年龄关闭已确认缺陷的机器人。
不为流程形式引入收费 review 服务、贡献准入名单或带真实密钥的 fork 预览。

## 发布与部署

发版是单独的升版 PR，只改 workspace 版本并在 CHANGELOG.md 写本版一节，不与功能或数据 bump 混在一起；从开 PR 到推 tag、核对部署和回退的步骤见
[RELEASING.md](../RELEASING.md)。本节说明这些步骤背后的检查与 workflow。

应用版本由 `[workspace.package].version` 管理；八个基础库与 `data/CURRENT` 独立版本。
更新应用版本后用 `mise exec -- cargo metadata --format-version 1 > /dev/null` 刷新锁文件。
[release-policy.py](../devs/scripts/release-policy.py) 按 SemVer 判断升级，检查所有继承 workspace
版本的应用/工具锁版本，并要求 CHANGELOG.md 有该版本一节（格式见 RELEASING.md）；
远端 tag 查询失败会报错，不能当作“tag 不存在”。
PR 升版要求 tag 未使用；master 的合并后验证可接受指向同一提交的现有 tag。
版本 PR 自动执行完整验证，合并时按上面的规则核对证据。

推送 `v*` tag 后先验证 tag/version/commit/lock 身份与 CHANGELOG 一节，再完整验证该提交；通过后
从同一 run 下载 WASM 资产并校验 SHA256SUMS；上传前再次核对远端 tag 的 peeled SHA，随后创建 GitHub Release，
说明取自 tag 提交上 CHANGELOG.md 的该版本一节，后接 WASM 体积报告。
已有 Release 重跑只覆盖同名资产、不改说明，适用于同一不可变 tag 的修复性重试，禁止移动已发布 tag。
带 prerelease 后缀的版本发布为 prerelease。手动 CI 只保存 artifact，不会发布或部署。

生产只接受稳定的 `v0.x.y`。部署等待完整门禁及资产发布成功，直接使用同次 `web-dist`，不重建。
所有生产 jobs 用共享队列串行执行且不取消执行中的部署；获得锁后重新读取远端 tags，
只有最高的稳定 v0 tag 可以部署。旧版晚完成会跳过；同 SHA 重试允许，tag 被移动会拒绝。
这是保守策略：较新稳定 tag 即使 CI 失败，也会阻止较旧版本随后部署。
应修复并发布更新版本，不能依靠迟到的旧 run 隐式回滚；有意回滚另行决定。

验证默认只有 `contents: read`；GitHub Release job 单独获取 `contents: write`，
Cloudflare 凭据只交给最终 deploy action。构建、安装、测试不接触发布凭据。
Linux WASM 继续使用 `BINARYEN_CORES=1`，保留优化步骤；原因见 [Binaryen #7570](https://github.com/WebAssembly/binaryen/issues/7570)。
WASM 包身份与使用方式见 [WASM 打包说明](wasm-package.md)。

## GitHub 服务端启用

本地 YAML 提供检查，不会自动配置合并保护。此前（2026-10-30）只读观察时 master 没有 required checks/reviews、
rulesets 为空；当前线上实际强制状态请始终用下方 `gh api` 命令即时核对。在 master protection/ruleset 中应：

- 要求 PR 合并、禁止删除/强推，要求最新 base 的检查（strict）。
- 将稳定状态 `PR gate` 设为 required；不要同时要求会按区域跳过的 jobs。
- 清理被替换的旧状态名；核对管理员/自动化的 bypass 权限和未解决 review thread 的处理。
- 审计 actor 的独立性按团队身份配置；单一账号不能靠“一个形式上的 APPROVED”解决独立审计。

通过 `gh api repos/ackness/pobr/branches/master/protection` 和
`gh api repos/ackness/pobr/rulesets` 核对实际配置，不以文档或 workflow 成功推断已强制执行。
服务端设置、push、PR、合并和发版按任务授权范围执行；本地流程改动不自动发布。

## 处理外部 PR

先阅读完整 diff，再在隔离 checkout 中执行外部代码；不使用真实账户配置或发布凭据。
常规路径是原 PR 的 review → request changes → 作者更新 → 最终 head/base 复验 → 授权合并，
按上面的风险与检查原则处理。需要集成当前 master 时先检查冲突，再按影响运行相关检查，
不为每个外部小改动重复全量构建。

审查机制依据、通用规则、同类受影响技能、诊断与兼容；出处以游戏数据为准。
只有作者不能继续或需要维护者接管时才在原提交上追加提交/另开替代 PR。
保留署名，说明原 PR 与替代 PR 的关系；squash 时确认 coauthor，手动关闭原 PR 并链接合入结果。
不要重写对方提交，也不要把替代 PR 当成每个外部贡献的固定步骤。

## L2 输出快照命令

```bash
mise run test build parity output_snapshot   # 默认验证；也包含在普通 parity / workspace test 中
mise run snapshot:report                    # 对比当前锁的计算与已提交快照，打印待归因表格，不写快照
mise run snapshot:record                    # 同一份比较，审阅后重录并打印 old → new
```

语料、字段、数字格式和接受规则见[维护者指南](maintainer-guide.md#parity-体系回归基准)。
`POBR_SNAPSHOT_REPORT=<绝对路径>` 可让 report / record 另写 `pobr-output-diff/v1` JSON，
其中 `differences` 每行含 `build`、单个元素的 `stats`、`before`、`after` 与空的 `attribution` / `reason`。
`build` 是含语料目录的相对路径；将持久的有意差异转入 `known-differences.json` 时，按该登记表的目录名片段约定缩短 `build`。
`POBR_OUTPUT_SNAPSHOT=<绝对路径>` 选择副本作比较或录制；默认是 `examples/output-snapshot.json`。
`POBR_SNAPSHOT_LOCK=<绝对路径>` 指定报告所用的锁；活动 v3 纯输入锁下，实际数据身份仍须与编译写入的 `generated/prepared-receipt.json`（历史 v2 锁为锁内身份）一致。
`data:adopt`（历史 v2 为 `data:bump`）的流程与失败处理见 [RELEASING.md](../RELEASING.md#2-新游戏补丁pobr-改锁)。

## 数据迁移报告

`mise run data:migrate` 在改锁（`data:adopt` / `data:bump`）后、`data:accept` 前离线核对本地数据与当前锁，
收集迁移候选，不修改已跟踪文件。默认写入新的 `.cache/data-migrate/<timestamp>-<id>/`；
可用 `mise run data:migrate -- --out <path>` 指定本 worktree 的 `.cache/data-migrate/` 下尚不存在的直接子目录。
可传入 `--skip l2`，跳过该项会使结果不完整。

报告目录包含 `report.json`、`inputs.json`、`README.md`、`measurements/` 和 `drafts/`：
配置由 `pobr-pack config-relevance`（经 `devtools/config_relevance.py` 包装）计算，L2 重算并比较，归因和原因留空（`measurements/l2.json` 与 `l2.md`；`data:migrate` 隔离其余 `POBR_*` 环境变量，但会解析并透传 `POBR_SNAPSHOT_BASELINE_DATA`，指向旧数据目录时附带按事实差异分组的根因候选摘要）。
`drafts/` 包含 `configGameRelevance.json`，以及仅当 L2 构筑指标实际变化时才生成的候选 `output-snapshot.json`（0 数值差异时跳过快照草稿）。

退出码 0 只表示收集完成、可供审阅，不代表接受；
缺失、失败或跳过为 `INCOMPLETE` 并以非零退出。候选不会自动应用；树标签由人核实，
不猜测，也不改写 PoB2 或参考身份。Cargo 固定使用本 worktree 的 `target/` 并离线运行，
需要先安装锁定依赖；失败时查看 `logs/`。
按[换数据步骤](../RELEASING.md#2-新游戏补丁pobr-改锁)审阅、归因并应用所需变化，
仍须运行 `data:accept` 和完整 CI。

## 新补丁验收

`mise run data:accept` 按顺序运行当前包元数据测试（`multi_version`）、当前赛季全部构筑的 CLI 计算、
同一语料的 `audit:display --strict`，最后经 `mise run e2e smoke --grep data-bump-smoke.spec.ts`
运行换数据冒烟。命令直接读取 [current/builds](../examples/reference-builds/current/builds/) 中的构筑码，目录为空时验收失败。
显示审计复用 E2E 的依赖、数据同步和 WASM 新鲜度检查，浏览器步骤再按需准备 dist。
数据准备只使用本地缓存中的锁定归档；缺归档时会提示先运行 `mise run data:prepare` 后重试。
新 worktree 的缓存准备见[本地复用](#本地复用)，缺浏览器时运行 `mise run setup:e2e`。

各步骤失败后继续收集结果，最后打印含耗时的 PASS / FAIL / SKIP 表；任一步失败以非零状态退出。
`--skip multi-version|corpus|display|e2e` 可重复，例如 `mise run data:accept --skip e2e`；
有跳过时显示 INCOMPLETE，不算完整验收。命令不比较数值、不重录 L2，也不替代完整 CI 或发版的
`e2e release`。采用新补丁（包括 1.0）时的执行位置见 [RELEASING.md](../RELEASING.md#2-新游戏补丁pobr-改锁)。

## 慢构建与按需报告

```bash
mise run timings build parity                # Compile selected suite with Cargo HTML timings
# Open target/cargo-timings/cargo-timing.html

time mise run test build parity              # Compare unchanged cold/warm inputs

mise run snapshot:report                     # Native L2 output diff against examples/output-snapshot.json
mise exec -- cargo test -p pobr-parity --test parity -- --nocapture  # Reference agreement & canary parity suite

mise run triage [set dir | build dir ...]                         # Every worked build at once: whose differences, and their shared causes
mise run diagnose <build dir | code file | committed build name>   # One build's dropped inputs
mise run compare <build> [Stat ...]                               # One build against the pinned PoB2, stat by stat
mise run lookup <id or name> [--level N]                          # Game data records of a skill, stat, base, node or unique
mise run accuracy [dir of */code.txt]                             # A corpus against the reference its codes carry
mise exec -- cargo run -p pobr-cli -- calculate-build --file <code.txt> --breakdown TotalDPS,Life   # How the stats asked for arrive
```

`triage` 是数值差异的第一步，一次对照当前赛季构筑，`diagnose` / `compare` 只用于它解释不了的单个构筑；
流程见[维护者指南的“排查数值差异”](maintainer-guide.md#排查数值差异诊断闭环)，
各工具输出的含义见[诊断工具与逐行台账](diagnostics.md)。
`triage` 与 `compare` 需要 vendor 与 LuaJIT，PoB2 的结果按构筑码缓存在 `.cache/pob2-oracle/`，两者共用。`lookup` 只读
当前数据版本（`POBR_DATA_ROOT` / `POBR_DATA_VERSION` / `CURRENT`，或 `--version`）。
这些 Python 脚本本身只用标准库；完整对照仍需要 CLI、vendor 和 LuaJIT。

`--timings` 显示编译单元耗时与依赖等待。改变 target 目录后按 Cargo 输出定位报告。
不要为了测量清缓存。测试目标由 `mise run targets` 读取当前 manifest；深层 tests 文件通常是
汇总套件的模块，并非每个文件都会单独链接。

测试耗时应区分编译和执行；不要为每个用例重新加载相同的只读游戏快照。
需要修改 fixture 的测试显式 clone；依赖未初始化状态的测试须独立隔离该状态，不能因执行顺序提前返回。
默认执行的 `output_snapshot_matches`（L2）与 `reference_agreement_does_not_regress`（L3）、golden、契约和
独立语料健康断言继续作为回归门禁，不为加速删减覆盖。

## 其他按需检查

- `mise run smoke`：聚合、解析、Build Code 的代表测试，不先构建整个工作区；不能替代完整门禁。`smoke` 是环境检查，已有相关测试通过后无需再补一次。
- `mise exec -- python3 devs/scripts/test_workflows.py`：`mise run check:workflows` 的子集之一，检查脚本失败传递、临时目录清理与工作区保护，以及 `compare` 的来源对齐和 `lookup` 的查找（用合成数据），不调用真实 Cargo。
- `generated/special_derived.json` 在 v3 路径由 `tools/pobr-pack`（`tools/pobr-pack/src/special_derived.rs`）从目标天赋树编译生成；合并后的词条规则校验与审计通过 `pobr-parity mod-audit`（或 `pipeline/diagnostics/modifier-audit.sh`）执行。
- `mise exec -- node web/scripts/bench-calc.mjs`：用三个已提交构筑测真实 WASM 的非缓存计算和 16 项批量计算。
  需要先构建 WASM、同步数据；`--reference <old-pkg>` 另检查完整输出是否一致，适用于保持行为的优化。
  v2 报告另记录数据读取/校验、WASM 初始化各阶段、任何预热前的首次计算、实际构建收据和进程峰值 RSS。
  单引擎的首次响应耗时从脚本内开始计时，包含文件读取与校验；配对运行不报告该启动耗时。
  构建收据与数据摘要核验失败即停止；它记录实际产物身份，不重新认证当前源码或构建环境。
  文件系统缓存不受控，不能称为冷盘或浏览器加载；峰值 RSS 包括 Node/测量缓冲区及配对时的两个引擎。
  热样本绕过接口响应缓存，内部计算缓存仍可复用。报告不覆盖旧文件；复测须指定新的 `--output` 路径。
  报告保存在 gitignore 的 `.cache/`，只按需运行，不属于 CI 门禁；多次独立 Node 进程才构成启动样本集合。
- 本机性能与响应一致性检查需要 `diagnostics` feature，按需运行，不属于 CI 门禁。
  下列命令均加 `--release -- --ignored --nocapture`：
  - `mise exec -- cargo test -p pobr-wasm --features diagnostics --test perf_uncached`：三个构筑的 Web 重算路径，
    包括完整重算、打开属性解释的后续请求和逐技能摘要。每个样本增加不同词条，避免响应或计算缓存代答。
    `perf_timing` 则重复同一请求，测缓存命中。
  - `mise exec -- cargo test -p pobr-wasm --features diagnostics --test perf_corpus`：遍历
    `examples/reference-builds/current/builds`。样本量以目录实际内容为准，测试无明细重算、默认明细、单属性明细、逐技能摘要和天赋变体，输出响应哈希与耗时。
    `POBR_CORPUS_OUT=<file>` 保存表；在两个引擎版本上比较哈希，可检查响应是否逐字节保持一致。
    `POBR_CORPUS_ONLY` / `POBR_CORPUS_LIMIT` 缩小范围，
    `POBR_CORPUS_DUMP=<dir>` 保存用于定位差异的响应。
    `POBR_CORPUS_STAGED=1` 使用浏览器分阶段注入字节、解析后释放原文件的方式加载数据，哈希应不变。
    `POBR_CORPUS_INLINE_DESCRIPTORS=1` 把明细类型表放回响应，便于与它改为可选前的记录比较。
    同一个二进制重复运行却得到不同哈希时，先修复该构筑的非确定性，再比较版本。
  - `perf record --call-graph dwarf` 可查看上述运行的时间花在哪里。
    优化前先测当前版本，保留输入、工具链、主机与原始采样，避免沿用旧版热点结论。
- `mise run web package-wasm`：将已准备 WASM 与同步数据打包到 `.cache/wasm-release/`；
  `mise run web smoke-wasm-package` 解压后执行真实计算。`build-wasm` 校验源码、工具链、构建设置和产物记录，未变时直接复用；
  `mise run web build-wasm --force` 显式重建但不清 Cargo 缓存。打包继续校验源码／绑定指纹、实际 schema 和数据快照，
  来源 commit 保留编译时值。脚本改动运行 `mise exec -- node --test web/scripts/package-wasm.test.mjs web/scripts/sync-data.test.mjs`；
  发布流程见 [WASM 打包说明](wasm-package.md)。release workflow 在完整门禁通过后自动附加 Release 资产，手动 CI 仅保存 Actions artifact。
- `mise run web test:worker`：在实际 workerd 运行时测试 Worker，使用合成上游响应，无外网依赖。数据 bump 冒烟失败的截图与 trace 由 CI 上传为 `playwright-failure`；本地运行的报告在 `.cache/e2e/runs/<套件>/`。
